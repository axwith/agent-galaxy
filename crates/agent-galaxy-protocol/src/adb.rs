//! Pure-Rust async ADB transport (`adb` CLI + direct TCP 5037 smart-socket RPC).
//!
//! Includes fast USB raw RGBA `exec-out screencap` (16-byte API >= 28 & 12-byte legacy
//! header auto-detection), Wireless `-p` PNG fallback, safe `push`/`pull` (`0600`),
//! Wireless Debugging `pair`/`connect` (with pairing-code redaction), and settings helpers.

use std::io::Cursor;
use std::path::{Path, PathBuf};
use std::time::Duration;

use image::codecs::png::{CompressionType, FilterType as PngFilter, PngEncoder};
use image::{ColorType, ImageEncoder};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio::process::Command;

use crate::error::{ProtocolError, ProtocolResult};
use crate::types::{AdbDevice, AppInfo, MdnsService, classify_transport};

pub const ADB_PATH_ENV: &str = "AGENT_GALAXY_ADB_PATH";
pub const SERIAL_ENV: &str = "AGENT_GALAXY_SERIAL";
pub const MAX_PUSH_BYTES: u64 = 512 * 1024 * 1024;
pub const SAFE_REMOTE_PREFIXES: &[&str] = &[
    "/data/local/tmp/",
    "/sdcard/Download/",
    "/storage/emulated/0/Download/",
];

/// Validate a remote Android path for `push` (blocks traversal and system partitions).
pub fn validate_remote_push_path(remote_path: &str) -> ProtocolResult<String> {
    let cleaned = remote_path.trim();
    if cleaned.is_empty()
        || cleaned.contains('\0')
        || cleaned.contains("..")
        || !cleaned.starts_with('/')
    {
        return Err(ProtocolError::coded(
            "UNSAFE_REMOTE_PATH",
            format!("Invalid or unsafe remote push path: {remote_path:?}"),
        ));
    }
    if !SAFE_REMOTE_PREFIXES
        .iter()
        .any(|prefix| cleaned.starts_with(prefix))
    {
        return Err(ProtocolError::coded(
            "UNSAFE_REMOTE_PATH",
            format!(
                "Remote push path must be under /data/local/tmp/ or /sdcard/Download/: {remote_path:?}"
            ),
        ));
    }
    Ok(cleaned.to_string())
}

/// Validate a remote Android path for read-only `pull`.
pub fn validate_remote_pull_path(remote_path: &str) -> ProtocolResult<String> {
    let cleaned = remote_path.trim();
    if cleaned.is_empty()
        || cleaned.contains('\0')
        || cleaned.contains("..")
        || !cleaned.starts_with('/')
    {
        return Err(ProtocolError::coded(
            "UNSAFE_REMOTE_PATH",
            format!("Invalid remote pull path: {remote_path:?}"),
        ));
    }
    Ok(cleaned.to_string())
}

/// Parse `adb devices -l` output into `AdbDevice` entries.
pub fn parse_adb_devices(output: &str) -> Vec<AdbDevice> {
    let mut devices = Vec::new();
    for line in output.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with("List of devices") || trimmed.starts_with('*')
        {
            continue;
        }
        let mut parts = trimmed.split_whitespace();
        let Some(serial) = parts.next() else { continue };
        let Some(state) = parts.next() else { continue };
        let mut model = None;
        let mut product = None;
        let mut device = None;
        let mut transport_id = None;
        let mut usb = None;
        for token in parts {
            if let Some((k, v)) = token.split_once(':') {
                match k {
                    "model" => model = Some(v.to_string()),
                    "product" => product = Some(v.to_string()),
                    "device" => device = Some(v.to_string()),
                    "transport_id" => transport_id = Some(v.to_string()),
                    "usb" => usb = Some(v.to_string()),
                    _ => {}
                }
            }
        }
        devices.push(AdbDevice {
            serial: serial.to_string(),
            state: state.to_string(),
            transport: classify_transport(serial),
            model,
            product,
            device,
            transport_id,
            usb,
        });
    }
    devices
}

/// Parse `adb mdns services` output into `MdnsService` entries.
pub fn parse_mdns_services(output: &str) -> Vec<MdnsService> {
    let mut out = Vec::new();
    for line in output.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with("List of discovered") {
            continue;
        }
        let parts: Vec<&str> = trimmed.split_whitespace().collect();
        if parts.len() >= 3 {
            out.push(MdnsService {
                instance: parts[0].to_string(),
                service_type: parts[1].to_string(),
                endpoint: parts[2].to_string(),
            });
        }
    }
    out
}

/// Decode raw RGBA `adb exec-out screencap` payload (16-byte API >= 28 or 12-byte legacy header)
/// into `(png_bytes, width, height)` using fast lossless PNG compression.
pub fn decode_raw_screencap_to_png(raw: &[u8]) -> ProtocolResult<(Vec<u8>, u32, u32)> {
    if raw.len() < 16 {
        return Err(ProtocolError::coded(
            "SCREENCAP_ERROR",
            format!("Raw screencap payload too small ({} bytes).", raw.len()),
        ));
    }
    let width = u32::from_le_bytes([raw[0], raw[1], raw[2], raw[3]]);
    let height = u32::from_le_bytes([raw[4], raw[5], raw[6], raw[7]]);
    let format = u32::from_le_bytes([raw[8], raw[9], raw[10], raw[11]]);
    if width == 0 || height == 0 || width > 16_384 || height > 16_384 {
        return Err(ProtocolError::coded(
            "SCREENCAP_ERROR",
            format!("Invalid raw screencap dimensions {width}x{height}."),
        ));
    }
    if format != 1 {
        return Err(ProtocolError::coded(
            "SCREENCAP_ERROR",
            format!("Unsupported raw screencap pixel format {format} (expected RGBA_8888=1)."),
        ));
    }
    let expected = (width as usize) * (height as usize) * 4;
    let pixels = if raw.len() >= 16 + expected {
        &raw[16..16 + expected]
    } else if raw.len() >= 12 + expected {
        &raw[12..12 + expected]
    } else {
        return Err(ProtocolError::coded(
            "SCREENCAP_ERROR",
            format!(
                "Truncated raw screencap: got {} bytes for {width}x{height} RGBA.",
                raw.len()
            ),
        ));
    };

    let mut png = Vec::with_capacity(expected / 4);
    {
        let encoder = PngEncoder::new_with_quality(
            Cursor::new(&mut png),
            CompressionType::Fast,
            PngFilter::Adaptive,
        );
        encoder
            .write_image(pixels, width, height, ColorType::Rgba8.into())
            .map_err(|e| ProtocolError::coded("PNG_ENCODE_ERROR", e.to_string()))?;
    }
    Ok((png, width, height))
}

/// Direct TCP 5037 ADB server smart-socket client (zero subprocess fork for quick queries).
#[derive(Debug, Clone)]
pub struct AdbServerRpc {
    pub host: String,
    pub port: u16,
}

impl Default for AdbServerRpc {
    fn default() -> Self {
        Self {
            host: "127.0.0.1".into(),
            port: 5037,
        }
    }
}

impl AdbServerRpc {
    pub async fn query(&self, cmd: &str, timeout: Duration) -> ProtocolResult<String> {
        let addr = format!("{}:{}", self.host, self.port);
        let fut = async {
            let mut stream = TcpStream::connect(&addr).await?;
            let wire = format!("{:04x}{cmd}", cmd.len());
            stream.write_all(wire.as_bytes()).await?;
            stream.flush().await?;

            let mut status = [0u8; 4];
            stream.read_exact(&mut status).await?;
            let mut len_hex = [0u8; 4];
            stream.read_exact(&mut len_hex).await?;
            let len_str = std::str::from_utf8(&len_hex).unwrap_or("0");
            let payload_len = usize::from_str_radix(len_str, 16).unwrap_or(0);
            let mut buf = vec![0u8; payload_len];
            if payload_len > 0 {
                stream.read_exact(&mut buf).await?;
            }
            let body = String::from_utf8_lossy(&buf).to_string();
            if &status != b"OKAY" {
                return Err(ProtocolError::coded("ADB_RPC_FAILED", body));
            }
            Ok(body)
        };
        tokio::time::timeout(timeout, fut)
            .await
            .map_err(|_| ProtocolError::coded("ADB_TIMEOUT", "ADB TCP 5037 RPC timed out."))?
    }
}

/// Async ADB binary wrapper with explicit timeout & structured error mapping.
#[derive(Debug, Clone)]
pub struct AdbClient {
    explicit_path: Option<PathBuf>,
    /// Last auto-resolved serial and when: every backend call (geometry, foreground, call probe, the input
    /// itself) resolves the serial, and with USB + Wi-Fi both online that was `adb devices` + one `getprop` per
    /// transport each time — several times per action (A53 2026-12-15). Kept for a few seconds.
    resolved: std::sync::Arc<std::sync::Mutex<Option<(std::time::Instant, String)>>>,
}

const RESOLVE_TTL_SECS: u64 = 5;

impl Default for AdbClient {
    fn default() -> Self {
        Self::new(None)
    }
}

impl AdbClient {
    pub fn new(explicit_path: Option<PathBuf>) -> Self {
        Self { explicit_path, resolved: Default::default() }
    }

    pub fn resolve_adb_path(&self) -> ProtocolResult<PathBuf> {
        if let Some(ref p) = self.explicit_path {
            if p.is_file() {
                return Ok(p.clone());
            }
            return Err(ProtocolError::with_hint(
                "ADB_NOT_FOUND",
                format!("Configured adb binary not found at {}", p.display()),
                "Install Android Platform-Tools or update AGENT_GALAXY_ADB_PATH.",
            ));
        }
        if let Ok(env_path) = std::env::var(ADB_PATH_ENV) {
            let trimmed = env_path.trim();
            if !trimmed.is_empty() {
                let p = PathBuf::from(trimmed);
                if p.is_file() {
                    return Ok(p);
                }
                return Err(ProtocolError::with_hint(
                    "ADB_NOT_FOUND",
                    format!("{ADB_PATH_ENV} points to missing binary: {}", p.display()),
                    "Install Android Platform-Tools or fix AGENT_GALAXY_ADB_PATH.",
                ));
            }
        }
        if let Some(found) = find_in_path(if cfg!(windows) { "adb.exe" } else { "adb" }) {
            return Ok(found);
        }
        if let Some(home) = dirs::home_dir() {
            let candidates = [
                home.join("Android/Sdk/platform-tools/adb"),
                home.join("Library/Android/sdk/platform-tools/adb"),
                home.join("AppData/Local/Android/Sdk/platform-tools/adb.exe"),
            ];
            for c in candidates {
                if c.is_file() {
                    return Ok(c);
                }
            }
        }
        Err(ProtocolError::with_hint(
            "ADB_NOT_FOUND",
            "Android Platform-Tools `adb` binary was not found on PATH.",
            "Install Android Platform-Tools or set AGENT_GALAXY_ADB_PATH.",
        ))
    }

    pub async fn run_bytes(
        &self,
        args: &[&str],
        timeout: Duration,
    ) -> ProtocolResult<(Vec<u8>, String, i32)> {
        let adb = self.resolve_adb_path()?;
        let mut cmd = Command::new(&adb);
        cmd.args(args)
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped())
            .kill_on_drop(true);

        let output = tokio::time::timeout(timeout, cmd.output())
            .await
            .map_err(|_| {
                ProtocolError::coded(
                    "ADB_TIMEOUT",
                    format!("adb command timed out after {:.1}s", timeout.as_secs_f64()),
                )
            })?
            .map_err(ProtocolError::Io)?;

        let code = output.status.code().unwrap_or(-1);
        let stderr = String::from_utf8_lossy(&output.stderr).to_string();
        Ok((output.stdout, stderr, code))
    }

    fn map_adb_failure(args: &[&str], code: i32, stderr: &str) -> ProtocolError {
        let lower = stderr.to_ascii_lowercase();
        if lower.contains("device unauthorized") {
            return ProtocolError::with_hint(
                "DEVICE_UNAUTHORIZED",
                stderr.trim().to_string(),
                "Unlock the Android device and accept the 'Allow USB debugging' prompt.",
            );
        }
        if lower.contains("device offline") {
            return ProtocolError::coded("DEVICE_OFFLINE", stderr.trim().to_string());
        }
        if lower.contains("not found") && lower.contains("device") {
            return ProtocolError::coded("DEVICE_NOT_FOUND", stderr.trim().to_string());
        }
        // Redact pairing codes if present
        let redacted = if args.first().copied() == Some("pair") {
            "pair <host:port> <REDACTED>".to_string()
        } else {
            args.join(" ")
        };
        let detail = if stderr.trim().is_empty() {
            format!("adb command failed with exit code {code}: {redacted}")
        } else {
            format!(
                "adb command failed with exit code {code}: {} ({redacted})",
                stderr.trim()
            )
        };
        ProtocolError::coded("ADB_COMMAND_FAILED", detail)
    }

    pub async fn adb_version(&self) -> ProtocolResult<String> {
        let (out, err, code) = self.run_bytes(&["version"], Duration::from_secs(5)).await?;
        if code != 0 {
            return Err(Self::map_adb_failure(&["version"], code, &err));
        }
        Ok(String::from_utf8_lossy(&out).trim().to_string())
    }

    pub async fn devices(&self) -> ProtocolResult<Vec<AdbDevice>> {
        let (out, err, code) = self
            .run_bytes(&["devices", "-l"], Duration::from_secs(8))
            .await?;
        if code != 0 {
            return Err(Self::map_adb_failure(&["devices", "-l"], code, &err));
        }
        Ok(parse_adb_devices(&String::from_utf8_lossy(&out)))
    }

    pub async fn mdns_services(&self) -> ProtocolResult<Vec<MdnsService>> {
        let (out, _err, code) = self
            .run_bytes(&["mdns", "services"], Duration::from_secs(6))
            .await?;
        if code != 0 {
            return Ok(Vec::new());
        }
        Ok(parse_mdns_services(&String::from_utf8_lossy(&out)))
    }

    pub async fn resolve_serial(&self, explicit: Option<&str>) -> ProtocolResult<String> {
        if let Some(s) = explicit.map(str::trim).filter(|s| !s.is_empty()) {
            return Ok(s.to_string());
        }
        if let Ok(env_ser) = std::env::var(SERIAL_ENV) {
            let trimmed = env_ser.trim();
            if !trimmed.is_empty() {
                return Ok(trimmed.to_string());
            }
        }
        if let Some((at, s)) = self.resolved.lock().unwrap().clone() {
            if at.elapsed() < Duration::from_secs(RESOLVE_TTL_SECS) {
                return Ok(s);
            }
        }
        let s = self.resolve_serial_uncached().await?;
        *self.resolved.lock().unwrap() = Some((std::time::Instant::now(), s.clone()));
        Ok(s)
    }

    /// Forget the cached serial (after a transport error the next call re-resolves).
    pub fn forget_resolved_serial(&self) {
        *self.resolved.lock().unwrap() = None;
    }

    async fn resolve_serial_uncached(&self) -> ProtocolResult<String> {
        let devs = self.devices().await?;
        let online: Vec<&AdbDevice> = devs.iter().filter(|d| d.is_online()).collect();
        if online.len() == 1 {
            return Ok(online[0].serial.clone());
        }
        if online.is_empty() {
            return Err(ProtocolError::with_hint(
                "DEVICE_NOT_FOUND",
                "No online Android devices found via ADB.",
                "Connect a USB device with USB Debugging enabled or run `agent-galaxy connect`.",
            ));
        }
        // Over Wireless Debugging one phone is listed twice (`ip:port` and the mDNS
        // `adb-XXXX._adb-tls-connect._tcp` alias). Collapse by hardware serial (`ro.serialno`;
        // `adb get-serialno` echoes the transport name), and prefer physical phones over emulators.
        // Observed on a Galaxy A53 / Android 16, 2026-12-07.
        let mut probes = tokio::task::JoinSet::new();
        for (i, d) in online.iter().enumerate() {
            let me = self.clone();
            let serial = d.serial.clone();
            probes.spawn(async move {
                let hw = me
                    .shell(&serial, &["getprop", "ro.serialno"], Duration::from_secs(5))
                    .await
                    .map(|s| s.trim().to_string())
                    .ok()
                    .filter(|s| !s.is_empty());
                (i, hw)
            });
        }
        let mut hw_by_idx: Vec<Option<String>> = vec![None; online.len()];
        while let Some(Ok((i, hw))) = probes.join_next().await {
            hw_by_idx[i] = hw;
        }
        let mut groups: Vec<(String, Vec<&AdbDevice>)> = Vec::new();
        for (i, d) in online.iter().enumerate() {
            let hw = hw_by_idx[i].clone().unwrap_or_else(|| d.serial.clone());
            match groups.iter_mut().find(|(k, _)| *k == hw) {
                Some((_, v)) => v.push(d),
                None => groups.push((hw, vec![d])),
            }
        }
        let physical: Vec<&(String, Vec<&AdbDevice>)> = groups
            .iter()
            .filter(|(_, v)| v.iter().any(|d| d.transport != "emulator"))
            .collect();
        let pool: Vec<&(String, Vec<&AdbDevice>)> =
            if physical.is_empty() { groups.iter().collect() } else { physical };
        if pool.len() == 1 {
            let mut cands = pool[0].1.clone();
            // Prefer USB over Wi-Fi for the same phone: each `adb shell` round trip is shorter
            // (tree read 0.40 s vs 0.66 s, A53 2026-12-15). Then the fixed ip:port over the mDNS alias.
            cands.sort_by_key(|d| (d.serial.contains("._adb-tls-connect"), d.serial.contains(':'), d.serial.clone()));
            return Ok(cands[0].serial.clone());
        }
        let list: Vec<&str> = online.iter().map(|d| d.serial.as_str()).collect();
        Err(ProtocolError::with_hint(
            "MULTIPLE_DEVICES",
            format!(
                "Multiple online Android devices detected ({}).",
                list.join(", ")
            ),
            "Pass `--serial <SERIAL>` or set AGENT_GALAXY_SERIAL.",
        ))
    }

    pub async fn shell(
        &self,
        serial: &str,
        args: &[&str],
        timeout: Duration,
    ) -> ProtocolResult<String> {
        let mut full: Vec<&str> = Vec::with_capacity(args.len() + 3);
        full.push("-s");
        full.push(serial);
        full.push("shell");
        full.extend_from_slice(args);
        let (out, err, code) = self.run_bytes(&full, timeout).await?;
        if code != 0 {
            return Err(Self::map_adb_failure(&full, code, &err));
        }
        Ok(String::from_utf8_lossy(&out).to_string())
    }

    pub async fn exec_out(
        &self,
        serial: &str,
        args: &[&str],
        timeout: Duration,
    ) -> ProtocolResult<Vec<u8>> {
        let mut full: Vec<&str> = Vec::with_capacity(args.len() + 3);
        full.push("-s");
        full.push(serial);
        full.push("exec-out");
        full.extend_from_slice(args);
        let (out, err, code) = self.run_bytes(&full, timeout).await?;
        if code != 0 {
            return Err(Self::map_adb_failure(&full, code, &err));
        }
        Ok(out)
    }

    /// Capture a PNG frame via fast USB raw RGBA `exec-out screencap` with `-p` PNG fallback.
    pub async fn screencap_png(
        &self,
        serial: &str,
        prefer_raw: bool,
        timeout: Duration,
    ) -> ProtocolResult<(Vec<u8>, u32, u32, String)> {
        // Fastest path: `screencap -j` (JPEG, undocumented but present on Android 14-16). Over Wireless ADB on a
        // Galaxy A53 it took 0.45-0.6 s for ~1 MB, vs 2.4 s for `-p` PNG (2.5 MB) and 4.0 s for raw RGBA (10 MB).
        // Decode and re-encode as a fast PNG on the host so downstream code (SoM, grounding) is unchanged.
        if std::env::var("AGENT_GALAXY_NO_JPEG_CAPTURE").is_err() {
            if let Ok(jpg) = self.exec_out(serial, &["screencap", "-j"], timeout).await {
                if jpg.len() > 4 && jpg[0] == 0xFF && jpg[1] == 0xD8 {
                    if let Ok(img) = image::load_from_memory_with_format(&jpg, image::ImageFormat::Jpeg) {
                        let rgb = img.to_rgb8();
                        let (w, h) = (rgb.width(), rgb.height());
                        let mut out = Vec::with_capacity(rgb.len() / 4);
                        let enc = PngEncoder::new_with_quality(&mut out, CompressionType::Fast, PngFilter::NoFilter);
                        if enc.write_image(rgb.as_raw(), w, h, ColorType::Rgb8.into()).is_ok() {
                            return Ok((out, w, h, "jpeg_screencap".into()));
                        }
                    }
                }
            }
        }
        if prefer_raw {
            if let Ok(raw) = self.exec_out(serial, &["screencap"], timeout).await {
                if let Ok((png, w, h)) = decode_raw_screencap_to_png(&raw) {
                    return Ok((png, w, h, "raw_rgba".into()));
                }
            }
        }
        let png = self.exec_out(serial, &["screencap", "-p"], timeout).await?;
        if png.len() < 24 || &png[..8] != b"\x89PNG\r\n\x1a\n" {
            return Err(ProtocolError::coded(
                "SCREENCAP_BLOCKED",
                "Device returned empty or invalid PNG screencap (possible FLAG_SECURE window).",
            ));
        }
        let w = u32::from_be_bytes([png[16], png[17], png[18], png[19]]);
        let h = u32::from_be_bytes([png[20], png[21], png[22], png[23]]);
        Ok((png, w, h, "png".into()))
    }

    pub async fn get_setting(
        &self,
        serial: &str,
        namespace: &str,
        key: &str,
    ) -> ProtocolResult<Option<String>> {
        let out = self
            .shell(
                serial,
                &["settings", "get", namespace, key],
                Duration::from_secs(5),
            )
            .await?;
        let trimmed = out.trim();
        if trimmed.is_empty() || trimmed.eq_ignore_ascii_case("null") {
            Ok(None)
        } else {
            Ok(Some(trimmed.to_string()))
        }
    }

    pub async fn put_setting(
        &self,
        serial: &str,
        namespace: &str,
        key: &str,
        value: &str,
    ) -> ProtocolResult<()> {
        self.shell(
            serial,
            &["settings", "put", namespace, key, value],
            Duration::from_secs(5),
        )
        .await?;
        Ok(())
    }

    pub async fn delete_setting(
        &self,
        serial: &str,
        namespace: &str,
        key: &str,
    ) -> ProtocolResult<()> {
        let _ = self
            .shell(
                serial,
                &["settings", "delete", namespace, key],
                Duration::from_secs(5),
            )
            .await;
        Ok(())
    }

    pub async fn list_apps(
        &self,
        serial: &str,
        query: Option<&str>,
        include_system: bool,
    ) -> ProtocolResult<Vec<AppInfo>> {
        let args: &[&str] = if include_system {
            &["pm", "list", "packages", "-f"]
        } else {
            &["pm", "list", "packages", "-f", "-3"]
        };
        let out = self.shell(serial, args, Duration::from_secs(12)).await?;
        let q = query.map(|s| s.trim().to_ascii_lowercase());
        let mut apps = Vec::new();
        for line in out.lines() {
            let trimmed = line.trim();
            let Some(rest) = trimmed.strip_prefix("package:") else {
                continue;
            };
            let (apk_path, pkg) = match rest.rsplit_once('=') {
                Some((p, name)) => (Some(p.to_string()), name.trim().to_string()),
                None => (None, rest.trim().to_string()),
            };
            if let Some(ref needle) = q {
                if !needle.is_empty() && !pkg.to_ascii_lowercase().contains(needle) {
                    continue;
                }
            }
            let is_system = apk_path
                .as_deref()
                .map(|p| {
                    p.starts_with("/system/")
                        || p.starts_with("/product/")
                        || p.starts_with("/vendor/")
                        || p.starts_with("/apex/")
                })
                .unwrap_or(false);
            apps.push(AppInfo {
                package: pkg,
                apk_path,
                is_system,
            });
        }
        apps.sort_by(|a, b| a.package.cmp(&b.package));
        Ok(apps)
    }

    pub async fn forward_tcp(&self, serial: &str, remote_spec: &str) -> ProtocolResult<u16> {
        let (out, err, code) = self
            .run_bytes(
                &["-s", serial, "forward", "tcp:0", remote_spec],
                Duration::from_secs(8),
            )
            .await?;
        if code != 0 {
            return Err(Self::map_adb_failure(
                &["-s", serial, "forward", "tcp:0", remote_spec],
                code,
                &err,
            ));
        }
        let port: u16 = String::from_utf8_lossy(&out).trim().parse().map_err(|_| {
            ProtocolError::coded("ADB_FORWARD_ERROR", "ADB did not return forwarded port.")
        })?;
        Ok(port)
    }

    pub async fn remove_forward(&self, serial: &str, local_port: u16) -> ProtocolResult<()> {
        let spec = format!("tcp:{local_port}");
        let _ = self
            .run_bytes(
                &["-s", serial, "forward", "--remove", &spec],
                Duration::from_secs(5),
            )
            .await;
        Ok(())
    }

    pub async fn push_file(
        &self,
        serial: &str,
        local_path: &Path,
        remote_path: &str,
        timeout: Duration,
    ) -> ProtocolResult<u64> {
        let remote = validate_remote_push_path(remote_path)?;
        let meta = std::fs::metadata(local_path).map_err(|e| {
            ProtocolError::coded(
                "LOCAL_FILE_NOT_FOUND",
                format!("{}: {e}", local_path.display()),
            )
        })?;
        if !meta.is_file() {
            return Err(ProtocolError::coded(
                "INVALID_PARAMS",
                format!("Local path is not a regular file: {}", local_path.display()),
            ));
        }
        if meta.len() > MAX_PUSH_BYTES {
            return Err(ProtocolError::coded(
                "FILE_TOO_LARGE",
                format!("Push file exceeds 512 MiB limit ({} bytes).", meta.len()),
            ));
        }
        if let Some(parent) = Path::new(&remote).parent().and_then(Path::to_str) {
            if parent != "/" && !parent.is_empty() {
                let _ = self
                    .shell(serial, &["mkdir", "-p", parent], Duration::from_secs(5))
                    .await;
            }
        }
        let local_str = local_path.to_string_lossy().to_string();
        let (_, err, code) = self
            .run_bytes(&["-s", serial, "push", &local_str, &remote], timeout)
            .await?;
        if code != 0 {
            return Err(Self::map_adb_failure(
                &["-s", serial, "push", &local_str, &remote],
                code,
                &err,
            ));
        }
        Ok(meta.len())
    }

    pub async fn pull_file(
        &self,
        serial: &str,
        remote_path: &str,
        local_path: &Path,
        overwrite: bool,
        timeout: Duration,
    ) -> ProtocolResult<u64> {
        let remote = validate_remote_pull_path(remote_path)?;
        if local_path.exists() && !overwrite {
            return Err(ProtocolError::coded(
                "FILE_EXISTS",
                format!("Destination file already exists: {}", local_path.display()),
            ));
        }
        if let Some(parent) = local_path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let local_str = local_path.to_string_lossy().to_string();
        let (_, err, code) = self
            .run_bytes(&["-s", serial, "pull", &remote, &local_str], timeout)
            .await?;
        if code != 0 {
            return Err(Self::map_adb_failure(
                &["-s", serial, "pull", &remote, &local_str],
                code,
                &err,
            ));
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(local_path, std::fs::Permissions::from_mode(0o600));
        }
        let size = std::fs::metadata(local_path)?.len();
        Ok(size)
    }

    pub async fn pair_wifi(&self, host_port: &str, pairing_code: &str) -> ProtocolResult<String> {
        let hp = host_port.trim();
        let pc = pairing_code.trim();
        if hp.is_empty() || !hp.contains(':') || pc.is_empty() {
            return Err(ProtocolError::coded(
                "INVALID_PARAMS",
                "pair-wifi requires `<ip>:<port>` and `<pairing_code>`.",
            ));
        }
        let (out, err, code) = self
            .run_bytes(&["pair", hp, pc], Duration::from_secs(20))
            .await?;
        let text = String::from_utf8_lossy(&out).trim().to_string();
        if code != 0 || text.to_ascii_lowercase().contains("failed") {
            return Err(Self::map_adb_failure(
                &["pair", hp, "<REDACTED>"],
                code,
                &err,
            ));
        }
        Ok(text)
    }

    /// True when something accepts a TCP connection at `host:port`. A port number that is merely
    /// remembered (setting/property left behind) is not proof adbd listens there - Shizuku-Next
    /// issue #71 connected to such a dead socket. Probe first, then `adb connect`.
    pub async fn port_listening(endpoint: &str, timeout: Duration) -> bool {
        let ep = endpoint.trim().to_string();
        if !ep.contains(':') || ep.contains("._adb-tls-connect") {
            return true; // mDNS names are resolved by adb itself; let it try.
        }
        matches!(
            tokio::time::timeout(timeout, tokio::net::TcpStream::connect(ep)).await,
            Ok(Ok(_))
        )
    }

    /// `adb -s <serial> tcpip <port>`: switch adbd to the classic TCP port (cleared on reboot;
    /// stock Samsung refuses the persistent `persist.adb.tcp.port` to the shell uid).
    pub async fn tcpip(&self, serial: &str, port: u16) -> ProtocolResult<String> {
        let p = port.to_string();
        let (out, err, code) = self
            .run_bytes(&["-s", serial, "tcpip", &p], Duration::from_secs(15))
            .await?;
        if code != 0 {
            return Err(Self::map_adb_failure(&["tcpip", &p], code, &err));
        }
        Ok(String::from_utf8_lossy(&out).trim().to_string())
    }

    /// The device's IPv4 on wlan0 (None when Wi-Fi is off).
    pub async fn wlan_ip(&self, serial: &str) -> Option<String> {
        let out = self
            .shell(serial, &["ip", "-4", "-o", "addr", "show", "wlan0"], Duration::from_secs(5))
            .await
            .ok()?;
        let tok = out.split_whitespace().skip_while(|t| *t != "inet").nth(1)?;
        Some(tok.split('/').next()?.to_string())
    }

    pub async fn connect_wifi(&self, endpoint: &str) -> ProtocolResult<String> {
        let ep = endpoint.trim();
        if ep.is_empty() {
            return Err(ProtocolError::coded(
                "INVALID_PARAMS",
                "connect requires an endpoint.",
            ));
        }
        if !Self::port_listening(ep, Duration::from_millis(1500)).await {
            return Err(ProtocolError::with_hint(
                "ADB_PORT_NOT_LISTENING",
                format!("Nothing is listening at {ep}."),
                "The phone rebooted, changed network, or wireless debugging restarted on a new port. Re-pair, or plug USB and run `agent-galaxy connect keep`.",
            ));
        }
        let (out, err, code) = self
            .run_bytes(&["connect", ep], Duration::from_secs(15))
            .await?;
        let text = String::from_utf8_lossy(&out).trim().to_string();
        let lower = text.to_ascii_lowercase();
        if code != 0 || lower.contains("failed") || lower.contains("unable to connect") {
            return Err(ProtocolError::coded(
                "ADB_CONNECT_FAILED",
                if text.is_empty() {
                    err.trim().to_string()
                } else {
                    text
                },
            ));
        }
        Ok(text)
    }

    pub async fn disconnect_wifi(&self, endpoint: &str) -> ProtocolResult<String> {
        let ep = endpoint.trim();
        let (out, err, code) = self
            .run_bytes(&["disconnect", ep], Duration::from_secs(10))
            .await?;
        if code != 0 {
            return Err(Self::map_adb_failure(&["disconnect", ep], code, &err));
        }
        Ok(String::from_utf8_lossy(&out).trim().to_string())
    }

    pub async fn pidof(&self, serial: &str, package: &str) -> ProtocolResult<Vec<u32>> {
        let out = self
            .shell(serial, &["pidof", package], Duration::from_secs(4))
            .await
            .unwrap_or_default();
        Ok(out
            .split_whitespace()
            .filter_map(|t| t.parse::<u32>().ok())
            .collect())
    }
}

pub fn find_in_path(binary: &str) -> Option<PathBuf> {
    let path_var = std::env::var_os("PATH")?;
    for dir in std::env::split_paths(&path_var) {
        let candidate = dir.join(binary);
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_adb_devices_and_classifies_transports() {
        let out = "List of devices attached\nFAKEUSB123 device usb:1-2 product:p model:Pixel_9 device:tokay transport_id:1\nemulator-5554 device product:sdk model:sdk_gphone64\n192.0.2.10:5555 offline\n";
        let devs = parse_adb_devices(out);
        assert_eq!(devs.len(), 3);
        assert_eq!(devs[0].transport, "usb");
        assert_eq!(devs[0].model.as_deref(), Some("Pixel_9"));
        assert_eq!(devs[1].transport, "emulator");
        assert_eq!(devs[2].transport, "wifi");
        assert!(!devs[2].is_online());
    }

    #[test]
    fn decodes_16byte_and_12byte_raw_rgba_screencap() {
        let mut raw16 = Vec::new();
        raw16.extend_from_slice(&2u32.to_le_bytes());
        raw16.extend_from_slice(&2u32.to_le_bytes());
        raw16.extend_from_slice(&1u32.to_le_bytes());
        raw16.extend_from_slice(&0u32.to_le_bytes());
        raw16.extend_from_slice(&[255u8; 16]);
        let (png, w, h) = decode_raw_screencap_to_png(&raw16).unwrap();
        assert_eq!((w, h), (2, 2));
        assert_eq!(&png[..8], b"\x89PNG\r\n\x1a\n");

        let mut raw12 = Vec::new();
        raw12.extend_from_slice(&2u32.to_le_bytes());
        raw12.extend_from_slice(&2u32.to_le_bytes());
        raw12.extend_from_slice(&1u32.to_le_bytes());
        raw12.extend_from_slice(&[128u8; 16]);
        let (_, w2, h2) = decode_raw_screencap_to_png(&raw12).unwrap();
        assert_eq!((w2, h2), (2, 2));
    }

    #[test]
    fn remote_push_path_validation_blocks_system_and_traversal() {
        assert!(validate_remote_push_path("/data/local/tmp/a.txt").is_ok());
        assert!(validate_remote_push_path("/sdcard/Download/b.txt").is_ok());
        assert!(validate_remote_push_path("/system/bin/evil").is_err());
        assert!(validate_remote_push_path("/data/local/tmp/../etc/passwd").is_err());
    }
}
