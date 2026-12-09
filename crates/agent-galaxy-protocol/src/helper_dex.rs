//! Embedded clean-room MIT `agent-android-helper.dex` `app_process` bridge.
//!
//! Runs under Android `shell` (UID 2000) in `/data/local/tmp/agent-android-helper.dex`
//! with **zero APK installation**, providing:
//! 1. Fast multi-window `UiAutomation` AX dumps (`waitForIdle=0`, TalkBack-safe, API 34+
//!    `clearCache()`, Compose `testTag`, 2.5s bounded connect detecting `UIAUTOMATION_CONFLICT`).
//! 2. Shell-context `IClipboard` + Samsung One UI `semclipboard` get/set for IME-safe Korean typing.
//! 3. `AccessibilityNodeInfo.ACTION_SET_TEXT` + read-back verification.
//! 4. `InputManager.injectInputEvent` (`inject_key`) for Android 8–16 modifier combos (`ctrl+a`).

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use base64::Engine;
use base64::engine::general_purpose::STANDARD as B64;
use serde_json::Value;
use sha2::{Digest, Sha256};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::TcpStream;
use tokio::process::{Child, Command};
use tokio::sync::Mutex;
use uuid::Uuid;

use crate::adb::AdbClient;
use crate::ax::parse_helper_ax_json;
use crate::error::{ProtocolError, ProtocolResult};
use crate::types::AxNode;

/// Compiled clean-room MIT `agent-android-helper.dex` embedded directly in the binary.
pub const EMBEDDED_HELPER_DEX: &[u8] = include_bytes!("../assets/agent-android-helper.dex");
pub const HELPER_DEX_ENV: &str = "AGENT_GALAXY_HELPER_DEX";
pub const HELPER_REMOTE_DEX: &str = "/data/local/tmp/agent-android-helper.dex";
pub const HELPER_MAIN_CLASS: &str = "dev.agentandroid.helper.AgentHelper";

/// SHA-256 hex digest of the embedded `agent-android-helper.dex`.
pub fn embedded_helper_dex_sha256() -> String {
    let mut h = Sha256::new();
    h.update(EMBEDDED_HELPER_DEX);
    format!("{:x}", h.finalize())
}

/// Materialize the helper DEX to a local path (honoring `AGENT_GALAXY_HELPER_DEX` override).
pub fn materialize_helper_dex(runtime_dir: &std::path::Path) -> ProtocolResult<PathBuf> {
    if let Ok(raw) = std::env::var(HELPER_DEX_ENV) {
        let p = PathBuf::from(raw.trim());
        if p.is_file() {
            return Ok(p);
        }
    }
    std::fs::create_dir_all(runtime_dir)?;
    let target = runtime_dir.join("agent-android-helper.dex");
    let expected = embedded_helper_dex_sha256();
    let needs_write = match std::fs::read(&target) {
        Ok(existing) => {
            let mut h = Sha256::new();
            h.update(&existing);
            format!("{:x}", h.finalize()) != expected
        }
        Err(_) => true,
    };
    if needs_write {
        let tmp = target.with_extension("dex.tmp");
        std::fs::write(&tmp, EMBEDDED_HELPER_DEX)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(0o600));
        }
        std::fs::rename(&tmp, &target)?;
    }
    Ok(target)
}

fn extract_json_line(raw: &str) -> ProtocolResult<Value> {
    for line in raw.lines().rev() {
        let trimmed = line.trim();
        if trimmed.starts_with('{') && trimmed.ends_with('}') {
            if let Ok(val) = serde_json::from_str::<Value>(trimmed) {
                if val.is_object() {
                    return Ok(val);
                }
            }
        }
    }
    Err(ProtocolError::coded(
        "HELPER_BAD_RESPONSE",
        format!(
            "No JSON object found in helper output: {:?}",
            raw.trim().chars().take(200).collect::<String>()
        ),
    ))
}

struct HelperConn {
    socket_name: String,
    local_port: u16,
    child: Child,
    stream: BufReader<TcpStream>,
}

/// Manages `agent-android-helper.dex` in persistent socket mode with `--once` fallback.
#[derive(Clone)]
pub struct HelperDexClient {
    adb: AdbClient,
    serial: String,
    runtime_dir: PathBuf,
    pushed: Arc<Mutex<bool>>,
    conn: Arc<Mutex<Option<HelperConn>>>,
}

impl HelperDexClient {
    pub fn new(adb: AdbClient, serial: impl Into<String>, runtime_dir: PathBuf) -> Self {
        Self {
            adb,
            serial: serial.into(),
            runtime_dir,
            pushed: Arc::new(Mutex::new(false)),
            conn: Arc::new(Mutex::new(None)),
        }
    }

    pub async fn ensure_pushed(&self) -> ProtocolResult<()> {
        let mut pushed = self.pushed.lock().await;
        if *pushed {
            return Ok(());
        }
        let local_dex = materialize_helper_dex(&self.runtime_dir)?;
        self.adb
            .push_file(
                &self.serial,
                &local_dex,
                HELPER_REMOTE_DEX,
                Duration::from_secs(15),
            )
            .await?;
        *pushed = true;
        Ok(())
    }

    async fn start_conn(&self, timeout: Duration) -> ProtocolResult<HelperConn> {
        self.ensure_pushed().await?;
        let adb_bin = self.adb.resolve_adb_path()?;
        let short = Uuid::new_v4().simple().to_string();
        let socket_name = format!("agent_galaxy_helper_{}", &short[..12]);
        let local_port = self
            .adb
            .forward_tcp(&self.serial, &format!("localabstract:{socket_name}"))
            .await?;

        let shell_cmd = format!(
            "CLASSPATH={HELPER_REMOTE_DEX} app_process / {HELPER_MAIN_CLASS} --socket {socket_name}"
        );
        let mut child = Command::new(&adb_bin)
            .args(["-s", &self.serial, "shell", &shell_cmd])
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped())
            .kill_on_drop(true)
            .spawn()?;

        let deadline = tokio::time::Instant::now() + timeout;
        while tokio::time::Instant::now() < deadline {
            if let Ok(Some(_)) = child.try_wait() {
                let _ = self.adb.remove_forward(&self.serial, local_port).await;
                return Err(ProtocolError::coded(
                    "HELPER_START_FAILED",
                    "Helper app_process exited early.",
                ));
            }
            if let Ok(Ok(stream)) = tokio::time::timeout(
                Duration::from_millis(600),
                TcpStream::connect(("127.0.0.1", local_port)),
            )
            .await
            {
                let mut reader = BufReader::new(stream);
                if reader.get_mut().write_all(b"ping\n").await.is_ok()
                    && reader.get_mut().flush().await.is_ok()
                {
                    let mut line = String::new();
                    if let Ok(Ok(n)) = tokio::time::timeout(
                        Duration::from_millis(1200),
                        reader.read_line(&mut line),
                    )
                    .await
                    {
                        if n > 0 {
                            if let Ok(v) = serde_json::from_str::<Value>(&line) {
                                if v.get("ok").and_then(Value::as_bool) == Some(true) {
                                    return Ok(HelperConn {
                                        socket_name,
                                        local_port,
                                        child,
                                        stream: reader,
                                    });
                                }
                            }
                        }
                    }
                }
            }
            tokio::time::sleep(Duration::from_millis(80)).await;
        }

        let _ = child.kill().await;
        let _ = self.adb.remove_forward(&self.serial, local_port).await;
        Err(ProtocolError::coded(
            "HELPER_START_TIMEOUT",
            "Timed out connecting to agent-android-helper.dex socket.",
        ))
    }

    async fn run_once(&self, cmd: &str, payload: &str, timeout: Duration) -> ProtocolResult<Value> {
        self.ensure_pushed().await?;
        let shell_cmd = if payload.is_empty() {
            format!("CLASSPATH={HELPER_REMOTE_DEX} app_process / {HELPER_MAIN_CLASS} --once {cmd}")
        } else {
            let b64 = B64.encode(payload.as_bytes());
            format!(
                "CLASSPATH={HELPER_REMOTE_DEX} app_process / {HELPER_MAIN_CLASS} --once {cmd} {b64}"
            )
        };
        let out = self.adb.shell(&self.serial, &[&shell_cmd], timeout).await?;
        extract_json_line(&out)
    }

    /// Send a command over the persistent socket (starting lazily), falling back to `--once`.
    pub async fn request(
        &self,
        cmd: &str,
        payload: &str,
        timeout: Duration,
    ) -> ProtocolResult<Value> {
        let mut guard = self.conn.lock().await;
        if guard.is_none() {
            match self.start_conn(timeout.min(Duration::from_secs(5))).await {
                Ok(c) => *guard = Some(c),
                Err(_) => {
                    drop(guard);
                    return self.run_once(cmd, payload, timeout).await;
                }
            }
        }
        let wire = if payload.is_empty() {
            format!("{cmd}\n")
        } else {
            format!("{cmd} {}\n", B64.encode(payload.as_bytes()))
        };

        let send_res: ProtocolResult<Value> = async {
            let conn = guard.as_mut().expect("conn initialized");
            let _ = &conn.socket_name;
            conn.stream.get_mut().write_all(wire.as_bytes()).await?;
            conn.stream.get_mut().flush().await?;
            let mut line = String::new();
            let n = tokio::time::timeout(timeout, conn.stream.read_line(&mut line))
                .await
                .map_err(|_| {
                    ProtocolError::coded("HELPER_TIMEOUT", format!("Helper `{cmd}` timed out."))
                })??;
            if n == 0 {
                return Err(ProtocolError::coded("HELPER_EOF", "Helper socket EOF."));
            }
            let val: Value = serde_json::from_str(&line)?;
            if !val.is_object() {
                return Err(ProtocolError::coded(
                    "HELPER_BAD_RESPONSE",
                    "Helper returned non-object JSON.",
                ));
            }
            Ok(val)
        }
        .await;

        match send_res {
            Ok(val) => Ok(val),
            Err(_) => {
                if let Some(old) = guard.take() {
                    self.teardown_conn(old).await;
                }
                drop(guard);
                self.run_once(cmd, payload, timeout).await
            }
        }
    }

    pub async fn dump_ax(
        &self,
        interactive_only: bool,
        include_empty: bool,
        timeout: Duration,
    ) -> ProtocolResult<Vec<AxNode>> {
        let resp = self.request("dump", "", timeout).await?;
        parse_helper_ax_json(&resp, interactive_only, include_empty)
    }

    pub async fn get_clipboard(&self, timeout: Duration) -> ProtocolResult<String> {
        let resp = self.request("get_clipboard", "", timeout).await?;
        if !resp.get("ok").and_then(Value::as_bool).unwrap_or(false) {
            return Err(ProtocolError::coded(
                resp.get("error")
                    .and_then(Value::as_str)
                    .unwrap_or("CLIPBOARD_ERROR"),
                resp.get("message")
                    .and_then(Value::as_str)
                    .unwrap_or("get_clipboard failed"),
            ));
        }
        Ok(resp
            .get("text")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string())
    }

    pub async fn set_clipboard(&self, text: &str, timeout: Duration) -> ProtocolResult<Value> {
        let resp = self.request("set_clipboard", text, timeout).await?;
        if !resp.get("ok").and_then(Value::as_bool).unwrap_or(false) {
            return Err(ProtocolError::coded(
                resp.get("error")
                    .and_then(Value::as_str)
                    .unwrap_or("CLIPBOARD_ERROR"),
                resp.get("message")
                    .and_then(Value::as_str)
                    .unwrap_or("set_clipboard failed"),
            ));
        }
        Ok(resp)
    }

    pub async fn set_text(&self, text: &str, timeout: Duration) -> ProtocolResult<Value> {
        let resp = self.request("set_text", text, timeout).await?;
        if !resp.get("ok").and_then(Value::as_bool).unwrap_or(false) {
            return Err(ProtocolError::coded(
                resp.get("error")
                    .and_then(Value::as_str)
                    .unwrap_or("SET_TEXT_FAILED"),
                resp.get("message")
                    .and_then(Value::as_str)
                    .unwrap_or("ACTION_SET_TEXT failed"),
            ));
        }
        Ok(resp)
    }

    pub async fn inject_key(
        &self,
        keycode: i32,
        metastate: i32,
        hold_ms: u32,
        timeout: Duration,
    ) -> ProtocolResult<Value> {
        let payload = format!("{keycode} {metastate} {hold_ms}");
        let resp = self.request("inject_key", &payload, timeout).await?;
        if !resp.get("ok").and_then(Value::as_bool).unwrap_or(false) {
            return Err(ProtocolError::coded(
                resp.get("error")
                    .and_then(Value::as_str)
                    .unwrap_or("INJECT_KEY_FAILED"),
                resp.get("message")
                    .and_then(Value::as_str)
                    .unwrap_or("inject_key failed"),
            ));
        }
        Ok(resp)
    }

    async fn teardown_conn(&self, mut conn: HelperConn) {
        let _ = conn.stream.get_mut().write_all(b"quit\n").await;
        let _ = conn.stream.get_mut().flush().await;
        drop(conn.stream);
        if tokio::time::timeout(Duration::from_millis(800), conn.child.wait())
            .await
            .is_err()
        {
            let _ = conn.child.kill().await;
        }
        let _ = self.adb.remove_forward(&self.serial, conn.local_port).await;
    }

    /// Gracefully disconnect `AgentHelper` (`quit\n`) and remove forwarded TCP port.
    pub async fn close(&self) {
        let existing = self.conn.lock().await.take();
        if let Some(conn) = existing {
            self.teardown_conn(conn).await;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn embedded_helper_dex_has_valid_dex_magic() {
        assert!(EMBEDDED_HELPER_DEX.len() > 8_000);
        assert_eq!(&EMBEDDED_HELPER_DEX[0..4], b"dex\n");
        let dir = tempfile::tempdir().unwrap();
        let path = materialize_helper_dex(dir.path()).unwrap();
        assert!(path.is_file());
        assert_eq!(std::fs::read(&path).unwrap(), EMBEDDED_HELPER_DEX);
    }
}

/// Helper processes (`app_process … AgentHelper --socket <name>`) from `ps -A -o PID,ARGS` whose socket has no
/// Mac-side `adb forward` any more — left behind by a client that died without `quit` (a 22 h-old one held
/// UiAutomation and made `read` fail with UIAUTOMATION_CONFLICT on the A53, 2026-12-08).
pub fn orphan_helper_pids(ps_out: &str, forward_list: &str) -> Vec<(u32, String)> {
    let mut out = Vec::new();
    for line in ps_out.lines() {
        let t = line.trim();
        if !t.contains(HELPER_MAIN_CLASS) || !t.contains("app_process") || t.starts_with("sh ") || t.contains(" sh -c ") {
            continue;
        }
        let mut parts = t.split_whitespace();
        let Some(pid) = parts.next().and_then(|p| p.parse::<u32>().ok()) else { continue };
        let Some(sock) = t.split("--socket").nth(1).map(|r| r.trim().split_whitespace().next().unwrap_or("").to_string()) else { continue };
        if sock.is_empty() {
            continue;
        }
        if !forward_list.contains(&format!("localabstract:{sock}")) {
            out.push((pid, sock));
        }
    }
    out
}

/// Kill orphaned helpers on `serial`; returns what was killed.
pub async fn reap_orphan_helpers(adb: &AdbClient, serial: &str) -> Vec<(u32, String)> {
    let ps = adb.shell(serial, &["ps", "-A", "-o", "PID,ARGS"], Duration::from_secs(5)).await.unwrap_or_default();
    let fw = match adb.run_bytes(&["forward", "--list"], Duration::from_secs(5)).await {
        Ok((out, _, 0)) => String::from_utf8_lossy(&out).to_string(),
        _ => return Vec::new(), // cannot tell live from dead: do nothing
    };
    let victims = orphan_helper_pids(&ps, &fw);
    for (pid, _) in &victims {
        let p = pid.to_string();
        let _ = adb.shell(serial, &["kill", &p], Duration::from_secs(3)).await;
    }
    victims
}

#[cfg(test)]
mod reap_tests {
    use super::*;

    #[test]
    fn stale_helper_cleanup() {
        let ps = "  PID ARGS\n\
            20433 sh -c CLASSPATH=/data/local/tmp/agent-android-helper.dex app_process / dev.agentandroid.helper.AgentHelper --socket agent_galaxy_helper_live1\n\
            20435 app_process / dev.agentandroid.helper.AgentHelper --socket agent_galaxy_helper_live1\n\
            9001 app_process / dev.agentandroid.helper.AgentHelper --socket agent_galaxy_helper_dead22h\n\
            777 com.android.systemui\n";
        let fw = "172.30.1.95:5555 tcp:51234 localabstract:agent_galaxy_helper_live1\n";
        let v = orphan_helper_pids(ps, fw);
        assert_eq!(v, vec![(9001, "agent_galaxy_helper_dead22h".to_string())]);
        assert!(orphan_helper_pids(ps, "x tcp:1 localabstract:agent_galaxy_helper_live1\nx tcp:2 localabstract:agent_galaxy_helper_dead22h").is_empty());
    }
}

