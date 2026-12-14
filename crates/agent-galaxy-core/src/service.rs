//! Async Source-of-Truth `AndroidClient` orchestrating perception, safety guards,
//! control actions, flows, captures, control locks, and daemon RPC dispatch.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use agent_galaxy_protocol::{
    AdbClient, AxNode, LogcatCapture, LogcatFilter, ScreenRecorder, directional_swipe_coords,
    embedded_helper_dex_sha256, find_ffmpeg_bin, find_in_path, resolve_key_spec,
    scroll_swipe_coords,
};
use agent_galaxy_vision::{
    BBox, CoordinateSpace, InlineImageBlock, OcrEngine, RegionCrop, ScreenDimensions,
    TesseractOcrEngine, UiElement, diff_elements, draw_coordinate_grid, draw_som_markup,
    encode_inline_image, find_tesseract_bin, frame_diff_ratio, fuse_ax_and_vision, transform_png,
    vision_capabilities, visual_top_banner_hint,
};
use base64::Engine;
use base64::engine::general_purpose::STANDARD as B64;
use chrono::Utc;
use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use sha2::{Digest, Sha256};

use crate::backend::{AdbBackend, AndroidBackend, MockAndroidBackend};
use crate::control_lock::{
    ControlLock, ControlLockResponse, ControlLockWaitResponse, KeepAwakeManager, WaitLockOptions,
};
use crate::error::{CoreError, CoreResult, Outcome};
use crate::ipc::RpcDispatcher;
use crate::policy::ControlPolicy;
use crate::runtime_paths::{
    ensure_private_dir, resolve_runtime_dir, validate_mcp_output_path, write_private_bytes,
};
use crate::selector::SelectorQuery;

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ObserveOptions {
    pub serial: Option<String>,
    pub output_path: Option<String>,
    pub elements_mode: Option<String>,
    pub ocr_lang: Option<String>,
    pub max_dim: Option<u32>,
    pub region: Option<RegionCrop>,
    #[serde(default)]
    pub grid: bool,
    pub grid_step: Option<u32>,
    #[serde(default)]
    pub som: bool,
    #[serde(default)]
    pub wait_stable: bool,
    pub stable_timeout: Option<f64>,
    pub stable_settle: Option<f64>,
    #[serde(default)]
    pub include_diff: bool,
    #[serde(default)]
    pub include_image: bool,
    pub image_format: Option<String>,
    pub image_quality: Option<u8>,
    #[serde(default)]
    pub point_coords: bool,
    #[serde(default)]
    pub include_base64: bool,
    #[serde(default)]
    pub prefer_png: bool,
    #[serde(default)]
    pub restrict_output_to_runtime: bool,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct AndroidAction {
    pub action: String,
    pub serial: Option<String>,
    pub x: Option<f64>,
    pub y: Option<f64>,
    pub x2: Option<f64>,
    pub y2: Option<f64>,
    pub coord_space: Option<String>,
    #[serde(rename = "ref")]
    pub element_ref: Option<String>,
    pub selector: Option<Value>,
    pub label: Option<String>,
    pub text: Option<String>,
    pub direction: Option<String>,
    pub duration: Option<f64>,
    pub hold: Option<f64>,
    pub key: Option<String>,
    pub button: Option<String>,
    pub count: Option<u32>,
    pub package: Option<String>,
    pub component: Option<String>,
    pub uri: Option<String>,
    /// `launch_app` by intent action, e.g. `android.settings.DEVICE_INFO_SETTINGS` — only `android.settings.*`
    /// (opens a Settings sub-screen directly: ~1.1 s vs ~5 s by tapping through, A53 2026-12-09).
    pub intent_action: Option<String>,
    #[serde(default)]
    pub kill_existing: bool,
    pub type_method: Option<String>,
    #[serde(default)]
    pub clear: bool,
    #[serde(default)]
    pub submit: bool,
    #[serde(default)]
    pub verify: bool,
    pub until: Option<Value>,
    pub max_steps: Option<usize>,
    pub observation_id: Option<String>,
    #[serde(default)]
    pub confirm_risky: bool,
    #[serde(default)]
    pub call_guard: bool,
    #[serde(default)]
    pub banner_guard: bool,
    #[serde(default)]
    pub observe_after: bool,
    /// Taps return the changed screen by default (wait up to 2.5 s for a change, then for it to settle);
    /// `no_wait` returns right after the tap.
    #[serde(default)]
    pub no_wait: bool,
    pub observe_delay: Option<f64>,
    #[serde(default)]
    pub som: bool,
    pub local_path: Option<String>,
    pub remote_path: Option<String>,
    pub session_key: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct WaitOptions {
    pub serial: Option<String>,
    pub text: Option<String>,
    pub gone_text: Option<String>,
    pub selector: Option<Value>,
    pub screen_changed: Option<bool>,
    pub since_observation_id: Option<String>,
    pub timeout: Option<f64>,
    pub interval: Option<f64>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct WaitAuthOptions {
    pub serial: Option<String>,
    #[serde(default)]
    pub until_unlocked: bool,
    pub timeout: Option<f64>,
    pub interval: Option<f64>,
    pub settle: Option<f64>,
}

/// Zero-screenshot readiness wait options (`android_wait_ready` / `wait-ready`).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WaitReadyOptions {
    pub serial: Option<String>,
    pub session_key: Option<String>,
    pub owner: Option<String>,
    pub reason: Option<String>,
    pub ttl: Option<u64>,
    #[serde(default = "default_true")]
    pub wait_lock: bool,
    #[serde(default = "default_true")]
    pub wait_unlocked: bool,
    #[serde(default = "default_true")]
    pub wait_unpaused: bool,
    #[serde(default = "default_true")]
    pub avoid_sensitive_apps: bool,
    pub gone_package: Option<String>,
    #[serde(default)]
    pub gone_packages: Vec<String>,
    #[serde(default)]
    pub auto_acquire: bool,
    pub timeout: Option<f64>,
    pub interval: Option<f64>,
}

impl Default for WaitReadyOptions {
    fn default() -> Self {
        Self {
            serial: None,
            session_key: None,
            owner: None,
            reason: None,
            ttl: None,
            wait_lock: true,
            wait_unlocked: true,
            wait_unpaused: true,
            avoid_sensitive_apps: true,
            gone_package: None,
            gone_packages: Vec::new(),
            auto_acquire: false,
            timeout: None,
            interval: None,
        }
    }
}

fn default_true() -> bool {
    true
}

#[derive(Debug, Clone)]
struct CachedObservation {
    observation_id: String,
    sha256: String,
    elements: Vec<UiElement>,
    foreground_package: Option<String>,
}

/// Embeddable async Source-of-Truth client for physical Android devices and `--mock`.
pub struct AndroidClient {
    backend: Arc<dyn AndroidBackend>,
    policy: ControlPolicy,
    runtime_dir: PathBuf,
    serial: Option<String>,
    control_lock: ControlLock,
    keep_awake: KeepAwakeManager,
    logcat: LogcatCapture,
    recorder: ScreenRecorder,
    obs_seq: AtomicU64,
    last_obs: Mutex<Option<CachedObservation>>,
    prior_zen: Mutex<HashMap<String, String>>,
    /// When set (CLI with a live daemon), device requests are forwarded over IPC so the daemon's warm helper
    /// session is reused: the helper DEX accepts one connection per process, so a fresh CLI process otherwise
    /// pays ~1-2 s to push/spawn it again.
    remote: Mutex<Option<PathBuf>>,
    resident: std::sync::atomic::AtomicBool,
    /// Set when an action ended with `Outcome::Unknown` (it may or may not have reached the phone). Further actions
    /// are refused until a fresh `read`/`observe`, so a blind retry cannot double-send a tap or text
    /// (idea from lidge-jun/agent-iphone TaintTracker, MIT OR Apache-2.0).
    taint: Mutex<Option<String>>,
}

impl AndroidClient {
    pub fn adb(
        serial: Option<String>,
        allow_control: bool,
        strict_block: bool,
        dry_run: bool,
        lock_package: Option<String>,
        runtime_dir: Option<&Path>,
    ) -> Self {
        let rt = resolve_runtime_dir(runtime_dir);
        let backend: Arc<dyn AndroidBackend> =
            Arc::new(AdbBackend::new(AdbClient::default(), rt.clone(), true));
        Self::with_backend(
            backend,
            serial,
            allow_control,
            strict_block,
            dry_run,
            lock_package,
            rt,
        )
    }

    pub fn mock(
        allow_control: bool,
        strict_block: bool,
        dry_run: bool,
        lock_package: Option<String>,
        runtime_dir: Option<&Path>,
    ) -> Self {
        let rt = resolve_runtime_dir(runtime_dir);
        let backend: Arc<dyn AndroidBackend> = Arc::new(MockAndroidBackend::new());
        Self::with_backend(
            backend,
            None,
            allow_control,
            strict_block,
            dry_run,
            lock_package,
            rt,
        )
    }

    pub fn with_backend(
        backend: Arc<dyn AndroidBackend>,
        serial: Option<String>,
        allow_control: bool,
        strict_block: bool,
        dry_run: bool,
        lock_package: Option<String>,
        runtime_dir: PathBuf,
    ) -> Self {
        let is_mock = backend.is_mock();
        let policy = ControlPolicy::from_flags(
            allow_control,
            strict_block,
            dry_run,
            lock_package,
            Some(&runtime_dir),
        );
        let control_lock = ControlLock::new(&runtime_dir, is_mock);
        let logcat = LogcatCapture::new(is_mock);
        let recorder = ScreenRecorder::new(runtime_dir.clone(), is_mock);
        Self {
            backend,
            policy,
            runtime_dir,
            serial,
            control_lock,
            keep_awake: KeepAwakeManager::default(),
            logcat,
            recorder,
            obs_seq: AtomicU64::new(0),
            last_obs: Mutex::new(None),
            prior_zen: Mutex::new(HashMap::new()),
            remote: Mutex::new(None),
            resident: std::sync::atomic::AtomicBool::new(false),
            taint: Mutex::new(None),
        }
    }

    /// Forward status/read/find/observe/act to a running daemon at `endpoint` (CLI only; never set in the daemon).
    pub fn set_remote(&self, endpoint: Option<PathBuf>) {
        *self.remote.lock().unwrap() = endpoint;
    }

    /// Kill phone-side helper processes whose Mac-side forward is gone (see helper_dex::orphan_helper_pids).
    pub async fn reap_orphan_helpers(&self, serial: Option<&str>) -> Value {
        let Some(adb) = self.backend.adb_client() else { return json!({ "reaped": [] }) };
        let Ok(target) = adb.resolve_serial(self.eff_serial(serial)).await else { return json!({ "reaped": [] }) };
        let v = agent_galaxy_protocol::helper_dex::reap_orphan_helpers(adb, &target).await;
        json!({ "reaped": v.iter().map(|(p, s)| json!({ "pid": p, "socket": s })).collect::<Vec<_>>() })
    }

    /// After a tap: wait up to 2.5 s for the interactive tree to change, then up to 5 s for it to settle, and
    /// return the new screen so the caller needs no separate `read` (iphone-cli MIT `src/actions.rs:43-45` idea).
    async fn wait_changed_screen(&self, serial: Option<&str>, before: u64) -> Value {
        let mut w = ChangeWatcher::new(before);
        let start = Instant::now();
        let mut nodes = Vec::new();
        loop {
            tokio::time::sleep(Duration::from_millis(250)).await;
            let Ok(d) = self.backend.dump_ax_tree(serial, true, false, Some(Duration::from_secs(5))).await else { break };
            let sig = screen_signature(&d.nodes);
            nodes = d.nodes;
            match w.feed(sig, start.elapsed()) {
                WatchStep::Continue => continue,
                WatchStep::Unchanged => return json!({ "changed": false, "waited_ms": start.elapsed().as_millis() as u64 }),
                WatchStep::Settled | WatchStep::GaveUp => break,
            }
        }
        let elements: Vec<Value> = nodes
            .iter()
            .filter(|n| !n.label.is_empty())
            .take(60)
            .map(|n| json!({ "label": n.label, "role": n.role, "center": n.bounds.center() }))
            .collect();
        json!({ "changed": w.changed, "settled": w.settled, "waited_ms": start.elapsed().as_millis() as u64, "elements": elements })
    }

    /// This process is a long-lived daemon or MCP server (helper session stays warm).
    pub fn mark_resident(&self) {
        self.resident.store(true, std::sync::atomic::Ordering::Relaxed);
    }

    /// One-call readiness report: may an agent act now, and if not, what must a human do.
    pub async fn ready(&self, serial: Option<&str>, check_grounding: bool) -> CoreResult<Value> {
        let mut inp = crate::ready::ReadyInputs {
            paused: self.policy.is_paused(),
            pause_reason: self.policy.pause_reason(),
            resident: self.resident.load(std::sync::atomic::Ordering::Relaxed) || self.remote_ep().is_some(),
            ..Default::default()
        };
        let eff = self.eff_serial(serial);
        let grounding = async {
            if !check_grounding {
                return None;
            }
            let model = crate::grounding::current_model();
            if crate::grounding::is_cloud(&model) {
                return Some(true);
            }
            let url = std::env::var(crate::grounding::URL_ENV).unwrap_or_else(|_| crate::grounding::DEFAULT_URL.to_string());
            let hostport = url.trim_start_matches("http://").split('/').next().unwrap_or("127.0.0.1:8391").to_string();
            Some(AdbClient::port_listening(&hostport, Duration::from_millis(800)).await)
        };
        let (st, pw, gr) = tokio::join!(self.backend.get_status(eff), self.backend.power_state(eff), grounding);
        inp.grounding_up = gr;
        match st {
            Ok(st) => {
                inp.fixed_port = st.serial.ends_with(":5555") || std::fs::read_to_string(self.runtime_dir.join("wifi_devices.json"))
                    .map(|s| s.contains(&format!("\"{}\"", st.serial)) && !st.serial.contains("._adb-tls-connect")).unwrap_or(false);
                inp.transport = Some(if st.serial.contains(':') || st.serial.contains("._adb-tls-connect") { "wifi".into() } else { "usb".into() });
                inp.serial = Some(st.serial.clone());
                inp.locked = st.locked;
                inp.biometric_prompt = st.biometric_prompt;
                inp.power = pw.unwrap_or_default();
            }
            Err(e) => inp.device_error = Some(e.to_string()),
        }
        Ok(crate::ready::evaluate(&inp))
    }

    fn remote_ep(&self) -> Option<PathBuf> {
        self.remote.lock().unwrap().clone()
    }

    pub fn policy(&self) -> &ControlPolicy {
        &self.policy
    }

    pub fn runtime_dir(&self) -> &Path {
        &self.runtime_dir
    }

    pub fn is_mock(&self) -> bool {
        self.backend.is_mock()
    }

    fn eff_serial<'a>(&'a self, override_serial: Option<&'a str>) -> Option<&'a str> {
        override_serial.or(self.serial.as_deref())
    }

    pub async fn devices(&self, include_mdns: bool) -> CoreResult<Value> {
        let devs = self.backend.list_devices().await?;
        let mut payload = json!({
            "ok": true,
            "outcome": Outcome::Done.as_str(),
            "backend": self.backend.backend_name(),
            "count": devs.len(),
            "devices": devs,
        });
        if include_mdns {
            let mdns = self.backend.list_mdns_services().await?;
            payload["mdns_services"] = serde_json::to_value(mdns)?;
        }
        Ok(payload)
    }

    pub async fn capabilities(&self) -> Value {
        let has_adb = AdbClient::default().resolve_adb_path().is_ok();
        let has_ffmpeg = find_ffmpeg_bin().is_some();
        let has_tess = find_tesseract_bin().is_some();
        json!({
            "ok": true,
            "outcome": Outcome::Done.as_str(),
            "implementation": "rust",
            "version": env!("CARGO_PKG_VERSION"),
            "control_enabled": self.policy.allow_control,
            "read_only": !self.policy.allow_control,
            "strict_block": self.policy.strict_block,
            "paused": self.policy.is_paused(),
            "lock_package": self.policy.lock_package,
            "mock_mode": self.is_mock(),
            "binaries": {
                "adb": has_adb,
                "ffmpeg": has_ffmpeg,
                "tesseract": has_tess,
            },
            "transports": self.backend.capabilities(),
            "vision": vision_capabilities(),
            "helper_dex_sha256": embedded_helper_dex_sha256(),
            "features": {
                "embedded_mit_helper_dex": true,
                "samsung_semclipboard_sync": true,
                "android8_11_inject_key": true,
                "uiautomation_conflict_detection": true,
                "raw_rgba_screencap": true,
                "scrcpy_v5_protocol": true,
                "ime_safe_korean_typing": true,
                "cobalt_som_badges": true,
                "hybrid_ax_vision_fusion": true,
                "wait_ready_zero_screenshot": true,
                "control_lock_fifo": true,
                "cross_platform_daemon_ipc": true,
                "quickjs_code_mode": cfg!(feature = "scripting"),
                "mcp_four_schema_profiles": true,
            }
        })
    }

    pub async fn doctor(&self, include_device: bool, serial: Option<&str>) -> CoreResult<Value> {
        let has_adb = AdbClient::default().resolve_adb_path().is_ok();
        let has_ffmpeg = find_ffmpeg_bin().is_some();
        let has_tess = find_tesseract_bin().is_some();
        let has_scrcpy = find_in_path(if cfg!(windows) {
            "scrcpy.exe"
        } else {
            "scrcpy"
        })
        .is_some();

        let mut hints: Vec<String> = Vec::new();
        if !has_adb && !self.is_mock() {
            hints.push(
                "Install Android Platform-Tools (`adb`) or set AGENT_GALAXY_ADB_PATH.".into(),
            );
        }
        let mut payload = json!({
            "ok": true,
            "outcome": Outcome::Done.as_str(),
            "implementation": "rust",
            "version": env!("CARGO_PKG_VERSION"),
            "host": {
                "os": std::env::consts::OS,
                "arch": std::env::consts::ARCH,
            },
            "checks": {
                "adb_found": has_adb,
                "scrcpy_found": has_scrcpy,
                "ffmpeg_found": has_ffmpeg,
                "tesseract_found": has_tess,
                "helper_dex_embedded": true,
            },
            "vision": vision_capabilities(),
            "runtime_dir": self.runtime_dir.display().to_string(),
            "control_enabled": self.policy.allow_control,
            "read_only": !self.policy.allow_control,
            "strict_block": self.policy.strict_block,
            "lock_package": self.policy.lock_package,
            "mock_mode": self.is_mock(),
            "hints": hints,
        });

        if include_device {
            let dev = self.backend.doctor_device(self.eff_serial(serial)).await?;
            if let Some(dev_hints) = dev.get("hints").and_then(Value::as_array) {
                if let Some(arr) = payload.get_mut("hints").and_then(Value::as_array_mut) {
                    for h in dev_hints {
                        if !arr.contains(h) {
                            arr.push(h.clone());
                        }
                    }
                }
            }
            let dev_ok = dev.get("ok").and_then(Value::as_bool).unwrap_or(false);
            payload["device"] = dev;
            // Same item shape as `ready` (required · status · user_action) so agents read one format.
            if let Ok(r) = self.ready(serial, false).await {
                payload["readiness"] = json!({ "ready": r["ready"], "items": r["items"], "blockers": r["blockers"], "warnings": r["warnings"] });
            }
            if !dev_ok {
                payload["ok"] = Value::Bool(false);
                payload["error"] = Value::String("DEVICE_DOCTOR_FAILED".into());
                payload["message"] =
                    Value::String("One or more Android device readiness checks failed.".into());
            }
        }
        Ok(payload)
    }

    pub async fn status(
        &self,
        serial: Option<&str>,
        session_key: Option<&str>,
    ) -> CoreResult<Value> {
        if let Some(ep) = self.remote_ep() {
            return crate::ipc::call_ipc(&ep, "status", json!({ "serial": serial, "session_key": session_key })).await;
        }
        let st = self.backend.get_status(self.eff_serial(serial)).await?;
        let lock = self.control_lock.status(session_key)?;
        let last_obs_id = self
            .last_obs
            .lock()
            .unwrap()
            .as_ref()
            .map(|o| o.observation_id.clone());
        let mut val = serde_json::to_value(&st)?;
        if let Some(map) = val.as_object_mut() {
            map.insert("ok".into(), Value::Bool(true));
            map.insert(
                "outcome".into(),
                Value::String(Outcome::Done.as_str().into()),
            );
            map.insert(
                "control_enabled".into(),
                Value::Bool(self.policy.allow_control),
            );
            map.insert("read_only".into(), Value::Bool(!self.policy.allow_control));
            map.insert("strict_block".into(), Value::Bool(self.policy.strict_block));
            map.insert("paused".into(), Value::Bool(self.policy.is_paused()));
            map.insert("pause_reason".into(), json!(self.policy.pause_reason()));
            map.insert("lock_package".into(), json!(self.policy.lock_package));
            map.insert("control_lock".into(), serde_json::to_value(lock)?);
            map.insert(
                "keep_awake_active".into(),
                Value::Bool(self.keep_awake.is_active()),
            );
            map.insert("last_observation_id".into(), json!(last_obs_id));
        }
        Ok(val)
    }

    pub async fn apps(
        &self,
        serial: Option<&str>,
        query: Option<&str>,
        include_system: bool,
    ) -> CoreResult<Value> {
        let items = self
            .backend
            .list_apps(self.eff_serial(serial), query, include_system)
            .await?;
        Ok(json!({
            "ok": true,
            "outcome": Outcome::Done.as_str(),
            "count": items.len(),
            "query": query,
            "include_system": include_system,
            "apps": items,
        }))
    }

    pub async fn icons(&self, serial: Option<&str>) -> CoreResult<Value> {
        let ax = self
            .backend
            .dump_ax_tree(
                self.eff_serial(serial),
                true,
                false,
                Some(Duration::from_secs(10)),
            )
            .await?;
        let icons: Vec<Value> = ax
            .nodes
            .iter()
            .filter(|n| !n.label.is_empty())
            .map(|n| {
                json!({
                    "ref": n.element_ref,
                    "label": n.label,
                    "role": n.role,
                    "package": n.package,
                    "resource_id": n.resource_id,
                    "bounds": n.bounds,
                })
            })
            .collect();
        Ok(json!({
            "ok": true,
            "outcome": Outcome::Done.as_str(),
            "source": format!("ax:{}", ax.source),
            "foreground_package": ax.foreground_package,
            "count": icons.len(),
            "icons": icons,
        }))
    }

    pub async fn read(
        &self,
        serial: Option<&str>,
        app_only: bool,
        interactive_only: bool,
        include_empty: bool,
        include_raw: bool,
        max_elements: Option<usize>,
    ) -> CoreResult<Value> {
        let r = self.read_unchecked(serial, app_only, interactive_only, include_empty, include_raw, max_elements).await;
        if r.is_ok() {
            self.set_taint(None);
        }
        r
    }

    async fn read_unchecked(
        &self,
        serial: Option<&str>,
        app_only: bool,
        interactive_only: bool,
        include_empty: bool,
        include_raw: bool,
        max_elements: Option<usize>,
    ) -> CoreResult<Value> {
        if let Some(ep) = self.remote_ep() {
            return crate::ipc::call_ipc(
                &ep,
                "read",
                json!({ "serial": serial, "app_only": app_only, "interactive_only": interactive_only,
                        "include_empty": include_empty, "raw": include_raw, "max_elements": max_elements }),
            )
            .await;
        }
        let ax = self
            .backend
            .dump_ax_tree(
                self.eff_serial(serial),
                interactive_only,
                include_empty,
                Some(Duration::from_secs(12)),
            )
            .await?;
        let mut nodes = ax.nodes;
        if app_only {
            if let Some(ref fg) = ax.foreground_package {
                nodes.retain(|n| n.package == *fg);
            }
        }
        if let Some(limit) = max_elements {
            nodes.truncate(limit);
        }
        let mut out = json!({
            "ok": true,
            "outcome": Outcome::Done.as_str(),
            "source": ax.source,
            "foreground_package": ax.foreground_package,
            "flag_secure": ax.flag_secure,
            "count": nodes.len(),
            "elements": nodes,
        });
        if include_raw {
            out["raw_xml"] = json!(ax.raw_xml);
        }
        Ok(out)
    }

    pub async fn find(
        &self,
        selector: &Value,
        serial: Option<&str>,
        include_empty: bool,
        limit: Option<usize>,
        unique: bool,
    ) -> CoreResult<Value> {
        if let Some(ep) = self.remote_ep() {
            return crate::ipc::call_ipc(
                &ep,
                "find",
                json!({ "selector": selector, "serial": serial, "include_empty": include_empty, "limit": limit, "unique": unique }),
            )
            .await;
        }
        let query = SelectorQuery::parse_value(selector)?;
        let ax = self
            .backend
            .dump_ax_tree(
                self.eff_serial(serial),
                false,
                include_empty,
                Some(Duration::from_secs(12)),
            )
            .await?;
        let mut matches: Vec<AxNode> = query.find_matches(&ax.nodes).into_iter().cloned().collect();
        if let Some(lim) = limit {
            matches.truncate(lim);
        }
        if unique && matches.len() != 1 {
            return Err(CoreError::coded(
                if matches.is_empty() {
                    "ELEMENT_NOT_FOUND"
                } else {
                    "AMBIGUOUS_SELECTOR"
                },
                format!("Expected unique match, found {} node(s).", matches.len()),
            ));
        }
        Ok(json!({
            "ok": true,
            "outcome": Outcome::Done.as_str(),
            "source": ax.source,
            "count": matches.len(),
            "matches": matches,
        }))
    }

    /// Capture screenshot + AX/Vision/OCR elements + optional Cobalt SoM + grid + diff + inline JPEG.
    pub async fn observe(
        &self,
        opts: &ObserveOptions,
    ) -> CoreResult<(Value, Option<InlineImageBlock>)> {
        let r = self.observe_unchecked(opts).await;
        if r.is_ok() {
            self.set_taint(None);
        }
        r
    }

    async fn observe_unchecked(
        &self,
        opts: &ObserveOptions,
    ) -> CoreResult<(Value, Option<InlineImageBlock>)> {
        if let Some(ep) = self.remote_ep() {
            if !opts.include_image {
                let params = serde_json::to_value(opts).unwrap_or(Value::Null);
                return Ok((crate::ipc::call_ipc(&ep, "observe", params).await?, None));
            }
        }
        let mode = opts
            .elements_mode
            .as_deref()
            .unwrap_or("auto")
            .trim()
            .to_ascii_lowercase();
        if !matches!(mode.as_str(), "auto" | "ax" | "vision" | "ocr" | "none") {
            return Err(CoreError::coded(
                "INVALID_PARAMS",
                format!("Unsupported elements_mode '{mode}' (expected auto|ax|vision|ocr|none)."),
            ));
        }

        let validated_out: Option<PathBuf> = match opts.output_path.as_deref() {
            Some(raw) => Some(if opts.restrict_output_to_runtime {
                validate_mcp_output_path(raw, &self.runtime_dir, ".png")?
            } else {
                PathBuf::from(raw)
            }),
            None => None,
        };

        let target_serial = self.eff_serial(opts.serial.as_deref());
        let mut wait_stable_meta: Option<Value> = None;
        let mut pre_ax: Option<CoreResult<agent_galaxy_protocol::AxDumpResult>> = None;

        let capture = if opts.wait_stable {
            let timeout =
                Duration::from_secs_f64(opts.stable_timeout.unwrap_or(4.0).clamp(0.3, 30.0));
            let settle =
                Duration::from_secs_f64(opts.stable_settle.unwrap_or(0.6).clamp(0.1, 10.0));
            let start = Instant::now();
            let mut prev = self
                .backend
                .capture_screen(
                    target_serial,
                    !opts.prefer_png,
                    Some(Duration::from_secs(10)),
                )
                .await?;
            let mut quiet_since: Option<Instant> = None;
            let mut polls = 1u32;
            let mut last_diff = 1.0f64;
            while start.elapsed() < timeout && !prev.capture_blocked {
                tokio::time::sleep(Duration::from_millis(250)).await;
                let curr = self
                    .backend
                    .capture_screen(
                        target_serial,
                        !opts.prefer_png,
                        Some(Duration::from_secs(10)),
                    )
                    .await?;
                polls += 1;
                if curr.capture_blocked {
                    prev = curr;
                    break;
                }
                last_diff =
                    frame_diff_ratio(&prev.png_bytes, &curr.png_bytes, 0.06, 12).unwrap_or(0.0);
                prev = curr;
                if last_diff <= 0.005 {
                    let qs = quiet_since.get_or_insert_with(Instant::now);
                    if qs.elapsed() >= settle {
                        break;
                    }
                } else {
                    quiet_since = None;
                }
            }
            wait_stable_meta = Some(json!({
                "settled": quiet_since.is_some(),
                "polls": polls,
                "elapsed_s": (start.elapsed().as_secs_f64() * 1000.0).round() / 1000.0,
                "last_diff_ratio": last_diff,
            }));
            prev
        } else if matches!(mode.as_str(), "auto" | "ax" | "vision") {
            // Capture and tree read are independent device round-trips: run them together (A53 daemon observe
            // was ~capture + tree, 2026-12-08). The tree is dropped below if the capture turns out blocked.
            let (cap, ax) = tokio::join!(
                self.backend.capture_screen(target_serial, !opts.prefer_png, Some(Duration::from_secs(10))),
                self.backend.dump_ax_tree(target_serial, false, false, Some(Duration::from_secs(10)))
            );
            pre_ax = Some(ax);
            cap?
        } else {
            self.backend
                .capture_screen(
                    target_serial,
                    !opts.prefer_png,
                    Some(Duration::from_secs(10)),
                )
                .await?
        };

        let mut elements: Vec<UiElement> = Vec::new();
        let mut elements_source = "none".to_string();
        let mut ax_fallback_reason: Option<String> = None;
        let ocr_lang = opts.ocr_lang.as_deref().unwrap_or("eng");

        if !capture.capture_blocked && mode != "none" {
            let need_ax = matches!(mode.as_str(), "auto" | "ax" | "vision");
            let mut ax_elems = Vec::new();
            let mut ax_src = String::new();
            if need_ax {
                let ax_res = match pre_ax.take() {
                    Some(r) => r,
                    None => self.backend.dump_ax_tree(target_serial, false, false, Some(Duration::from_secs(10))).await,
                };
                match ax_res {
                    Ok(ax) => {
                        ax_src = ax.source;
                        ax_elems = ax
                            .nodes
                            .into_iter()
                            .enumerate()
                            .map(|(i, n)| UiElement {
                                element_ref: n
                                    .element_ref
                                    .unwrap_or_else(|| format!("@e{}", i + 1)),
                                label: n.label,
                                role: n.role,
                                source: ax_src.clone(),
                                center: n.bounds.center(),
                                bounds: BBox::new(
                                    n.bounds.x,
                                    n.bounds.y,
                                    n.bounds.width,
                                    n.bounds.height,
                                ),
                                resource_id: if n.resource_id.is_empty() {
                                    None
                                } else {
                                    Some(n.resource_id)
                                },
                                package: if n.package.is_empty() {
                                    None
                                } else {
                                    Some(n.package)
                                },
                                clickable: n.clickable,
                                enabled: n.enabled,
                                confidence: None,
                            })
                            .collect();
                    }
                    Err(err) => {
                        ax_fallback_reason = Some(err.code().to_string());
                    }
                }
            }

            let run_ocr = |png: &[u8]| -> Vec<UiElement> {
                TesseractOcrEngine {
                    min_confidence: 35.0,
                }
                .extract(png, ocr_lang)
                .unwrap_or_default()
            };

            match mode.as_str() {
                "ax" => {
                    elements = ax_elems;
                    elements_source = if ax_src.is_empty() {
                        "none".into()
                    } else {
                        ax_src
                    };
                }
                "ocr" => {
                    elements = run_ocr(&capture.png_bytes);
                    elements_source = "ocr".into();
                }
                "vision" => {
                    let ocr = run_ocr(&capture.png_bytes);
                    if !ax_elems.is_empty() && !ocr.is_empty() {
                        elements = fuse_ax_and_vision(&ax_elems, &ocr, 0.45);
                        elements_source = format!("hybrid({ax_src}+tesseract)");
                    } else if !ax_elems.is_empty() {
                        elements = ax_elems;
                        elements_source = ax_src;
                    } else {
                        elements = ocr;
                        elements_source = "tesseract".into();
                    }
                }
                _ => {
                    // auto: AX first, seamless OCR fallback on UIAUTOMATION_CONFLICT or AX_IDLE_TIMEOUT!
                    if !ax_elems.is_empty() {
                        elements = ax_elems;
                        elements_source = ax_src;
                    } else {
                        elements = run_ocr(&capture.png_bytes);
                        elements_source = if elements.is_empty() {
                            "none".into()
                        } else {
                            "ocr".into()
                        };
                    }
                }
            }
        }

        // Render overlays & save screenshot PNG (0600)
        let mut final_png = capture.png_bytes.clone();
        if !final_png.is_empty() {
            if opts.som && !elements.is_empty() {
                final_png = draw_som_markup(&final_png, &elements)?;
            }
            if opts.grid {
                final_png = draw_coordinate_grid(&final_png, opts.grid_step.unwrap_or(200))?;
            }
            if opts.region.is_some() || opts.max_dim.is_some() {
                let (transformed, _, _) = transform_png(&final_png, opts.region, opts.max_dim)?;
                final_png = transformed;
            }
        }

        let mut h = Sha256::new();
        h.update(&final_png);
        let sha256 = format!("{:x}", h.finalize());
        let seq = self.obs_seq.fetch_add(1, Ordering::Relaxed) + 1;
        let obs_id = format!("obs_{seq}_{}", &sha256[..8]);

        let saved_path = if !final_png.is_empty() {
            let path = match validated_out {
                Some(p) => p,
                None => {
                    let dir = ensure_private_dir(&self.runtime_dir.join("observations"))?;
                    dir.join(format!("{obs_id}.png"))
                }
            };
            write_private_bytes(&path, &final_png)?;
            Some(path)
        } else {
            None
        };

        let inline_block = if opts.include_image && !final_png.is_empty() {
            Some(encode_inline_image(
                &final_png,
                opts.image_format.as_deref(),
                opts.max_dim,
                opts.image_quality,
            )?)
        } else {
            None
        };

        let diff_val = if opts.include_diff {
            self.last_obs.lock().unwrap().as_ref().map(|prev| {
                serde_json::to_value(diff_elements(&prev.elements, &elements))
                    .unwrap_or(Value::Null)
            })
        } else {
            None
        };

        *self.last_obs.lock().unwrap() = Some(CachedObservation {
            observation_id: obs_id.clone(),
            sha256: sha256.clone(),
            elements: elements.clone(),
            foreground_package: capture.foreground_package.clone(),
        });

        let mut payload = json!({
            "ok": true,
            "outcome": Outcome::Done.as_str(),
            "observation_id": obs_id,
            "timestamp": Utc::now().to_rfc3339(),
            "sha256": sha256,
            "width": capture.width,
            "height": capture.height,
            "geometry": capture.geometry,
            "capture_format": capture.capture_format,
            "flag_secure": capture.flag_secure,
            "capture_blocked": capture.capture_blocked,
            "foreground_package": capture.foreground_package,
            "elements_source": elements_source,
            "element_count": elements.len(),
            "elements": elements,
            "image_path": saved_path.as_ref().map(|p| p.display().to_string()),
            "point_coords": opts.point_coords,
        });
        if let Some(reason) = ax_fallback_reason {
            payload["ax_fallback_reason"] = Value::String(reason);
        }
        if let Some(ws) = wait_stable_meta {
            payload["wait_stable"] = ws;
        }
        if let Some(d) = diff_val {
            payload["diff"] = d;
        }
        if opts.include_base64 && !final_png.is_empty() {
            payload["image_base64"] = Value::String(B64.encode(&final_png));
        }

        Ok((payload, inline_block))
    }

    pub async fn pull(
        &self,
        remote_path: &str,
        local_path: &Path,
        serial: Option<&str>,
        overwrite: bool,
    ) -> CoreResult<Value> {
        let res = self
            .backend
            .pull_file(remote_path, local_path, self.eff_serial(serial), overwrite)
            .await?;
        Ok(json!({
            "ok": true,
            "outcome": Outcome::Done.as_str(),
            "remote_path": res.remote_path,
            "local_path": res.local_path,
            "size_bytes": res.size_bytes,
            "mode": res.mode,
        }))
    }

    /// Execute a policy-checked mutating action (`tap`, `swipe`, `scroll`, `type_text`,
    /// `fill`, `press_key`, `press_button`, `home`, `back`, `rotate`, `launch_app`,
    /// `terminate_app`, `push_file`, `dnd`).
    pub async fn act(&self, req: &AndroidAction) -> CoreResult<Value> {
        if self.remote_ep().is_none() {
            if let Some(why) = self.taint() {
                return Err(CoreError::with_details(
                    "SESSION_TAINTED",
                    format!("An earlier action ended with an unknown result ({why}); read or observe the screen before acting again so it is not sent twice."),
                    Some("agent-galaxy read (or observe), check the screen, then act".into()),
                    json!({ "taint": why }),
                ));
            }
        }
        let res = self.act_unchecked(req).await;
        if let Err(e) = &res {
            if e.outcome() == Outcome::Unknown && self.remote_ep().is_none() {
                self.set_taint(Some(format!("{} → {}", normalize_action_name(&req.action), e.code())));
            }
        }
        res
    }

    /// Whether a fresh observation is required before the next action (see `taint`). Kept in the runtime dir as
    /// well, like the pause flag, so a CLI process and the daemon see the same state.
    pub fn taint(&self) -> Option<String> {
        std::fs::read_to_string(self.runtime_dir.join("session-taint")).ok().map(|s| s.trim().to_string()).filter(|s| !s.is_empty())
    }

    fn set_taint(&self, v: Option<String>) {
        let path = self.runtime_dir.join("session-taint");
        match &v {
            Some(s) => {
                let _ = std::fs::write(&path, s);
            }
            None => {
                let _ = std::fs::remove_file(&path);
            }
        }
        *self.taint.lock().unwrap() = v;
    }

    async fn act_unchecked(&self, req: &AndroidAction) -> CoreResult<Value> {
        if let Some(ep) = self.remote_ep() {
            // Client-side gate first: a CLI call without --allow-control must not mutate even if the daemon allows it.
            let name = normalize_action_name(&req.action);
            self.policy.check_action(&name, None, &[], None, None, true)?;
            let params = serde_json::to_value(req).unwrap_or(Value::Null);
            return crate::ipc::call_ipc(&ep, "act", params).await;
        }
        let act_name = normalize_action_name(&req.action);
        let serial_opt = self.eff_serial(req.serial.as_deref());

        // Control lock admission check
        self.control_lock
            .check_admitted(req.session_key.as_deref())?;

        // Stale-screen guard when caller pins `observation_id`
        if let Some(ref pinned_id) = req.observation_id {
            let current = self
                .last_obs
                .lock()
                .unwrap()
                .as_ref()
                .map(|o| o.observation_id.clone());
            if current.as_deref() != Some(pinned_id.as_str()) {
                return Err(CoreError::with_details(
                    "STALE_OBSERVATION",
                    format!(
                        "Pinned observation_id '{pinned_id}' does not match latest observation ({current:?})."
                    ),
                    Some("Call `observe` again before acting on stale coordinates/refs.".into()),
                    json!({ "expected": pinned_id, "latest": current }),
                ));
            }
        }

        // Gather live foreground state for real-device financial/scope gates
        let is_input = !matches!(act_name.as_str(), "press_key" | "press_button" | "home" | "back");
        let (fg_res, in_call) = tokio::join!(self.backend.get_foreground_state(serial_opt), async {
            if is_input { self.backend.in_call(serial_opt).await } else { false }
        });
        // One UI 8.5 keyguard reports focused_window=NotificationShade while visible_packages only
        // lists the app behind it (issue #3, Galaxy A35), so read the focus too.
        let (fg_pkgs, keyguard_hint) = match fg_res {
            Ok(fg) => {
                let win = fg.focused_window.clone().unwrap_or_default();
                let hint = fg.visible_packages.iter().any(|p| p == "com.android.systemui")
                    || fg.focused_package.as_deref() == Some("com.android.systemui")
                    || win.contains("NotificationShade")
                    || win.contains("Keyguard")
                    || win.contains("StatusBar");
                (fg.visible_packages, hint)
            }
            // Unknown foreground: be conservative and probe the lock state.
            Err(_) => (Vec::new(), true),
        };
        // In a messenger, Enter sends the message (PR #1 by Bongrak).
        if act_name == "press_key"
            && !req.confirm_risky
            && req.key.as_deref().is_some_and(|k| matches!(k.trim().to_ascii_lowercase().as_str(), "enter" | "return"))
            && fg_pkgs.iter().any(|p| crate::policy::is_messenger_package(p))
        {
            return Err(CoreError::policy_with_details(
                "APPROVAL_REQUIRED",
                "Enter in a messenger sends the message; pass --confirm-risky only with the owner's approval.".to_string(),
                json!({ "foreground": fg_pkgs, "key": req.key }),
            ));
        }
        // Never touch the screen during a call (PR #1 by Bongrak); keys like back/home stay allowed.
        if in_call && !req.confirm_risky {
            return Err(CoreError::policy_with_details(
                "IN_CALL",
                format!("Refusing '{act_name}' while a phone call is active; ask the human."),
                json!({ "in_call": true }),
            ));
        }

        // Lock gate: never tap/type/launch behind the keyguard (apps opened "successfully" behind the
        // lock screen on a Galaxy A53). Only pay for a full status probe when SystemUI is in front.
        if !matches!(act_name.as_str(), "press_key" | "press_button" | "home" | "back") && keyguard_hint {
            if let Ok(st) = self.backend.get_status(serial_opt).await {
                if st.locked || st.biometric_prompt {
                    return Err(CoreError::policy_with_details(
                        "AUTH_REQUIRED",
                        "Device is locked or showing an auth prompt. Hand off to the human (`wait-auth`); never enter PIN/biometrics.".to_string(),
                        json!({ "locked": st.locked, "biometric_prompt": st.biometric_prompt }),
                    ));
                }
            }
        }

        // Call-guard & banner-guard preflight
        if req.call_guard || req.banner_guard {
            if let Ok(st) = self.backend.get_status(serial_opt).await {
                if req.call_guard && st.in_call {
                    return Err(CoreError::policy_with_details(
                        "INCOMING_CALL_ACTIVE",
                        format!(
                            "Aborted '{act_name}' because a phone/VoIP call is active ({}).",
                            st.call.state
                        ),
                        serde_json::to_value(&st.call)?,
                    ));
                }
                if req.banner_guard && st.has_banner {
                    let geom = st.geometry;
                    let cx = (geom.width / 2) as i32;
                    let _ = self
                        .backend
                        .swipe(
                            cx,
                            (geom.height as f64 * 0.12) as i32,
                            cx,
                            20,
                            serial_opt,
                            0.25,
                        )
                        .await;
                    tokio::time::sleep(Duration::from_millis(250)).await;
                } else if req.banner_guard {
                    if let Ok(cap) = self
                        .backend
                        .capture_screen(serial_opt, true, Some(Duration::from_secs(5)))
                        .await
                    {
                        if !cap.png_bytes.is_empty()
                            && visual_top_banner_hint(&cap.png_bytes).unwrap_or(false)
                        {
                            let cx = (cap.width / 2) as i32;
                            let _ = self
                                .backend
                                .swipe(
                                    cx,
                                    (cap.height as f64 * 0.12) as i32,
                                    cx,
                                    20,
                                    serial_opt,
                                    0.25,
                                )
                                .await;
                            tokio::time::sleep(Duration::from_millis(250)).await;
                        }
                    }
                }
            }
        }

        // Resolve target element label / coordinates before policy check so risky-label gate sees it!
        let mut resolved_xy: Option<(i32, i32)> = None;
        let mut resolved_label: Option<String> = req.label.clone();

        if matches!(
            act_name.as_str(),
            "tap" | "double_tap" | "long_press" | "fill"
        ) {
            // Coordinates from `locate` pinned with its `observation_id`: refuse if another app came to the front
            // since then (idea from lidge-jun/agent-iphone, MIT OR Apache-2.0 — grounding bound to its snapshot).
            if req.element_ref.is_none() && req.observation_id.is_some() && req.x.is_some() && req.y.is_some() {
                let obs_fg = self.last_obs.lock().unwrap().as_ref().and_then(|o| o.foreground_package.clone());
                if let Some(ref was) = obs_fg {
                    if !fg_pkgs.is_empty() && !fg_pkgs.iter().any(|p| p == was) && !req.confirm_risky {
                        return Err(CoreError::policy_with_details(
                            "STALE_OBSERVATION",
                            format!("Foreground changed since the point was located ({was} -> {}); locate again.", fg_pkgs.join(",")),
                            json!({ "observed_foreground": was, "current_foreground": fg_pkgs }),
                        ));
                    }
                }
            }
            if let Some(ref r) = req.element_ref {
                // A popup / call screen / other app came to the front after `observe`: the ref now points at
                // something else (PR #1 by Bongrak). Refuse unless the caller re-observes or confirms.
                let obs_fg = self.last_obs.lock().unwrap().as_ref().and_then(|o| o.foreground_package.clone());
                if let Some(ref was) = obs_fg {
                    if !fg_pkgs.is_empty() && !fg_pkgs.iter().any(|p| p == was) && !req.confirm_risky {
                        return Err(CoreError::policy_with_details(
                            "STALE_OBSERVATION",
                            format!("Foreground changed since observe ({was} -> {}); run `observe` again.", fg_pkgs.join(",")),
                            json!({ "observed_foreground": was, "current_foreground": fg_pkgs }),
                        ));
                    }
                }
                let found = self.last_obs.lock().unwrap().as_ref().and_then(|o| {
                    o.elements
                        .iter()
                        .find(|e| e.element_ref.eq_ignore_ascii_case(r))
                        .cloned()
                });
                let el = found.ok_or_else(|| {
                    CoreError::coded(
                        "ELEMENT_NOT_FOUND",
                        format!("Element ref '{r}' not found in latest observation; run `observe` first."),
                    )
                })?;
                resolved_xy = Some(el.center);
                if resolved_label.is_none() {
                    resolved_label = Some(el.label);
                }
            } else if let Some(ref sel_val) = req.selector {
                let q = SelectorQuery::parse_value(sel_val)?;
                let ax = self
                    .backend
                    .dump_ax_tree(serial_opt, false, false, Some(Duration::from_secs(10)))
                    .await?;
                let matches = q.find_matches(&ax.nodes);
                let first = matches.first().copied().ok_or_else(|| {
                    CoreError::coded("ELEMENT_NOT_FOUND", "No AX element matched selector.")
                })?;
                resolved_xy = Some(first.center());
                if resolved_label.is_none() {
                    resolved_label = Some(first.label.clone());
                }
            } else if let (Some(rx), Some(ry)) = (req.x, req.y) {
                let space_name = req.coord_space.as_deref().unwrap_or("pixel");
                if space_name.eq_ignore_ascii_case("pixel") && rx >= 0.0 && ry >= 0.0 {
                    // Pixel coordinates need no conversion: skip the geometry round-trip (~0.2 s over Wi-Fi).
                    let (px, py) = (rx.round() as i32, ry.round() as i32);
                    resolved_xy = Some((px, py));
                    // A bare coordinate skipped the risky-label gate (issue #3: tapping the voice-search
                    // spot opened the mic permission prompt). Borrow the label of the smallest labeled
                    // element under the point from the latest observation, if it is still the same app.
                    if resolved_label.is_none() {
                        let guard = self.last_obs.lock().unwrap();
                        if let Some(o) = guard.as_ref() {
                            let same_app = match &o.foreground_package {
                                Some(was) => fg_pkgs.is_empty() || fg_pkgs.iter().any(|p| p == was),
                                None => true,
                            };
                            if same_app {
                                resolved_label = o
                                    .elements
                                    .iter()
                                    .filter(|e| !e.label.trim().is_empty())
                                    .filter(|e| {
                                        let b = &e.bounds;
                                        px >= b.x && px < b.x + b.width && py >= b.y && py < b.y + b.height
                                    })
                                    .min_by_key(|e| e.bounds.width as i64 * e.bounds.height as i64)
                                    .map(|e| e.label.clone());
                            }
                        }
                    }
                } else {
                    let geom = self.backend.get_geometry(serial_opt).await?;
                    let space = CoordinateSpace::parse(space_name)?;
                    let dims = ScreenDimensions::new(geom.width, geom.height, geom.density_dpi);
                    resolved_xy = Some(dims.to_pixel(rx, ry, space)?);
                }
            } else if let Some(ref lbl) = req.label {
                let q = SelectorQuery::parse_str(lbl)?;
                let ax = self
                    .backend
                    .dump_ax_tree(serial_opt, false, false, Some(Duration::from_secs(10)))
                    .await?;
                let matches = q.find_matches(&ax.nodes);
                let first = matches.first().copied().ok_or_else(|| {
                    CoreError::coded(
                        "ELEMENT_NOT_FOUND",
                        format!("No element matched label '{lbl}'."),
                    )
                })?;
                resolved_xy = Some(first.center());
            }
        }

        // Enforce ALL fail-closed ControlPolicy gates
        let policy_res = self.policy.check_action(
            &act_name,
            req.package.as_deref(),
            &fg_pkgs,
            resolved_label.as_deref(),
            req.uri.as_deref(),
            req.confirm_risky,
        );
        if let Err(err) = policy_res {
            self.policy.record_audit(
                &act_name,
                &serde_json::to_value(req).unwrap_or(Value::Null),
                Outcome::NotSent.as_str(),
                false,
                Some(err.code()),
            );
            return Err(err);
        }

        if self.policy.dry_run {
            let out = json!({
                "ok": true,
                "outcome": Outcome::Done.as_str(),
                "dry_run": true,
                "action": act_name,
                "resolved_xy": resolved_xy,
            });
            self.policy.record_audit(
                &act_name,
                &serde_json::to_value(req).unwrap_or(Value::Null),
                "done",
                true,
                None,
            );
            return Ok(out);
        }

        let watch_change = !req.no_wait && !req.observe_after && !self.policy.dry_run
            && matches!(act_name.as_str(), "tap" | "double_tap" | "long_press");
        let before_sig = if watch_change {
            self.backend.dump_ax_tree(serial_opt, true, false, Some(Duration::from_secs(5))).await.ok().map(|d| screen_signature(&d.nodes))
        } else {
            None
        };
        // Dispatch fence (idea from lidge-jun/agent-iphone DispatchFence, MIT OR Apache-2.0): the policy check ran
        // earlier and pre-tap reads can take a second; re-check pause / emergency stop right before input is sent.
        if !self.policy.dry_run && self.policy.is_paused() {
            return Err(CoreError::policy_with_details(
                "PAUSED_BY_HUMAN",
                "AI control was paused before this input was sent; nothing was sent.",
                json!({ "reason": self.policy.pause_reason(), "fence": "pre-dispatch" }),
            ));
        }
        let exec_res: CoreResult<Value> = match act_name.as_str() {
            "tap" | "double_tap" | "long_press" => {
                let (x, y) = resolved_xy.ok_or_else(|| {
                    CoreError::coded(
                        "INVALID_PARAMS",
                        "tap requires coordinates (x, y), ref, selector, or label.",
                    )
                })?;
                let double = act_name == "double_tap";
                let hold = if act_name == "long_press" {
                    req.hold.unwrap_or(0.8)
                } else {
                    req.hold.unwrap_or(0.04)
                };
                self.backend.tap(x, y, serial_opt, double, hold).await
            }
            "fill" => {
                let (x, y) = resolved_xy.ok_or_else(|| {
                    CoreError::coded(
                        "INVALID_PARAMS",
                        "fill requires target ref, selector, label, or (x, y).",
                    )
                })?;
                let text = req
                    .text
                    .as_deref()
                    .ok_or_else(|| CoreError::coded("INVALID_PARAMS", "fill requires `text`."))?;
                self.backend.tap(x, y, serial_opt, false, 0.04).await?;
                tokio::time::sleep(Duration::from_millis(180)).await;
                self.backend
                    .type_text(
                        text,
                        serial_opt,
                        req.type_method.as_deref().unwrap_or("auto"),
                        req.clear,
                        req.submit,
                        req.verify,
                    )
                    .await
            }
            "swipe" | "drag" => {
                let geom = self.backend.get_geometry(serial_opt).await?;
                let (x1, y1, x2, y2) =
                    if let (Some(a), Some(b), Some(c), Some(d)) = (req.x, req.y, req.x2, req.y2) {
                        let space =
                            CoordinateSpace::parse(req.coord_space.as_deref().unwrap_or("pixel"))?;
                        let dims = ScreenDimensions::new(geom.width, geom.height, geom.density_dpi);
                        let (px1, py1) = dims.to_pixel(a, b, space)?;
                        let (px2, py2) = dims.to_pixel(c, d, space)?;
                        (px1, py1, px2, py2)
                    } else if let Some(ref dir) = req.direction {
                        directional_swipe_coords(dir, geom)?
                    } else {
                        return Err(CoreError::coded(
                            "INVALID_PARAMS",
                            "swipe/drag requires direction or (x, y, x2, y2).",
                        ));
                    };
                let dur = req
                    .duration
                    .unwrap_or(if act_name == "drag" { 0.55 } else { 0.35 });
                self.backend.swipe(x1, y1, x2, y2, serial_opt, dur).await
            }
            "scroll" => {
                let geom = self.backend.get_geometry(serial_opt).await?;
                let dir = req.direction.as_deref().unwrap_or("down");
                let (x1, y1, x2, y2) = scroll_swipe_coords(dir, geom)?;
                if let Some(ref until_sel) = req.until {
                    let q = SelectorQuery::parse_value(until_sel)?;
                    let max_steps = req.max_steps.unwrap_or(8).clamp(1, 30);
                    for step in 0..=max_steps {
                        if let Ok(ax) = self
                            .backend
                            .dump_ax_tree(serial_opt, false, false, Some(Duration::from_secs(8)))
                            .await
                        {
                            let found = q.find_matches(&ax.nodes);
                            if !found.is_empty() {
                                return Ok(json!({
                                    "ok": true,
                                    "outcome": Outcome::Done.as_str(),
                                    "action": "scroll",
                                    "direction": dir,
                                    "found": true,
                                    "steps_taken": step,
                                    "match": found[0],
                                }));
                            }
                        }
                        if step < max_steps {
                            self.backend
                                .swipe(x1, y1, x2, y2, serial_opt, req.duration.unwrap_or(0.4))
                                .await?;
                            tokio::time::sleep(Duration::from_millis(350)).await;
                        }
                    }
                    Ok(json!({
                        "ok": false,
                        "outcome": Outcome::Done.as_str(),
                        "action": "scroll",
                        "direction": dir,
                        "found": false,
                        "steps_taken": max_steps,
                        "error": "SCROLL_TARGET_NOT_FOUND",
                    }))
                } else {
                    self.backend
                        .swipe(x1, y1, x2, y2, serial_opt, req.duration.unwrap_or(0.35))
                        .await
                }
            }
            "type_text" => {
                let text = req.text.as_deref().ok_or_else(|| {
                    CoreError::coded("INVALID_PARAMS", "type_text requires `text`.")
                })?;
                self.backend
                    .type_text(
                        text,
                        serial_opt,
                        req.type_method.as_deref().unwrap_or("auto"),
                        req.clear,
                        req.submit,
                        req.verify,
                    )
                    .await
            }
            "press_key" => {
                let key = req.key.as_deref().ok_or_else(|| {
                    CoreError::coded("INVALID_PARAMS", "press_key requires `key`.")
                })?;
                let stroke = resolve_key_spec(key)?;
                self.backend
                    .press_key(
                        &stroke,
                        serial_opt,
                        req.count.unwrap_or(1),
                        req.hold.unwrap_or(0.03),
                    )
                    .await
            }
            "press_button" => {
                let btn = req.button.as_deref().ok_or_else(|| {
                    CoreError::coded("INVALID_PARAMS", "press_button requires `button`.")
                })?;
                self.backend
                    .press_button(btn, serial_opt, req.hold.unwrap_or(0.04))
                    .await
            }
            "home" => self.backend.press_button("home", serial_opt, 0.04).await,
            "back" => self.backend.press_button("back", serial_opt, 0.04).await,
            "rotate" => {
                let dir = req.direction.as_deref().unwrap_or("portrait");
                self.backend.rotate_screen(dir, serial_opt).await
            }
            "launch_app" if req.intent_action.is_some() => {
                let a = req.intent_action.as_deref().unwrap_or_default().trim();
                let ok = a.starts_with("android.settings.") && a.len() > "android.settings.".len()
                    && a.chars().all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '_');
                if !ok {
                    return Err(CoreError::coded("INVALID_PARAMS",
                        format!("intent_action must be an android.settings.* action (got {a:?})")));
                }
                self.backend.start_intent_action(a, serial_opt).await
            }
            "launch_app" => {
                self.backend
                    .launch_app(
                        req.package.as_deref(),
                        req.component.as_deref(),
                        req.uri.as_deref(),
                        req.kill_existing,
                        serial_opt,
                    )
                    .await
            }
            "terminate_app" => {
                let pkg = req.package.as_deref().ok_or_else(|| {
                    CoreError::coded("INVALID_PARAMS", "terminate_app requires `package`.")
                })?;
                self.backend.terminate_app(pkg, serial_opt).await
            }
            "push_file" => {
                let lp = req.local_path.as_deref().ok_or_else(|| {
                    CoreError::coded("INVALID_PARAMS", "push_file requires `local_path`.")
                })?;
                let rp = req.remote_path.as_deref().ok_or_else(|| {
                    CoreError::coded("INVALID_PARAMS", "push_file requires `remote_path`.")
                })?;
                self.backend.push_file(Path::new(lp), rp, serial_opt).await
            }
            "dnd" => {
                let mode = req.direction.as_deref().unwrap_or("off");
                self.backend.set_dnd(mode, serial_opt).await
            }
            other => Err(CoreError::coded(
                "INVALID_PARAMS",
                format!("Unsupported action '{other}'."),
            )),
        };

        match exec_res {
            Ok(mut data) => {
                if let Some(map) = data.as_object_mut() {
                    map.entry("ok").or_insert(Value::Bool(true));
                    map.entry("outcome")
                        .or_insert(Value::String(Outcome::Done.as_str().into()));
                    map.entry("action")
                        .or_insert(Value::String(act_name.clone()));
                }
                self.policy.record_audit(
                    &act_name,
                    &serde_json::to_value(req).unwrap_or(Value::Null),
                    Outcome::Done.as_str(),
                    true,
                    None,
                );
                if let Some(before) = before_sig {
                    data["screen"] = self.wait_changed_screen(serial_opt, before).await;
                }
                if req.observe_after {
                    let delay = req.observe_delay.unwrap_or(0.5).clamp(0.0, 10.0);
                    if delay > 0.0 {
                        tokio::time::sleep(Duration::from_secs_f64(delay)).await;
                    }
                    if let Ok((obs, _)) = self
                        .observe(&ObserveOptions {
                            serial: req.serial.clone(),
                            som: req.som,
                            ..Default::default()
                        })
                        .await
                    {
                        data["observation"] = obs;
                    }
                }
                Ok(data)
            }
            Err(err) => {
                self.policy.record_audit(
                    &act_name,
                    &serde_json::to_value(req).unwrap_or(Value::Null),
                    err.outcome().as_str(),
                    false,
                    Some(err.code()),
                );
                Err(err)
            }
        }
    }

    /// Execute a batch of actions/sleeps/observes, expanding `{{arg}}` templates and
    /// **immediately halting on `Outcome::Unknown`** even if `stop_on_error == false`.
    #[allow(clippy::too_many_arguments)]
    pub async fn batch(
        &self,
        steps: &[Value],
        args: Option<&Map<String, Value>>,
        stop_on_error: bool,
        observe_after: bool,
        som: bool,
        serial: Option<&str>,
        session_key: Option<&str>,
    ) -> CoreResult<Value> {
        let mut results = Vec::with_capacity(steps.len());
        let mut halted_reason: Option<String> = None;
        let mut final_outcome = Outcome::Done;

        for (idx, raw_step) in steps.iter().enumerate() {
            let expanded = expand_templates(raw_step, args);
            let step_action = expanded
                .get("action")
                .and_then(Value::as_str)
                .unwrap_or("")
                .trim()
                .to_ascii_lowercase();

            if step_action == "sleep" {
                let dur = expanded
                    .get("duration")
                    .and_then(Value::as_f64)
                    .unwrap_or(0.3)
                    .clamp(0.0, 60.0);
                tokio::time::sleep(Duration::from_secs_f64(dur)).await;
                results.push(json!({ "step": idx, "action": "sleep", "ok": true, "outcome": "done", "duration": dur }));
                continue;
            }
            if step_action == "observe" {
                let mut opts: ObserveOptions = serde_json::from_value(expanded).unwrap_or_default();
                if opts.serial.is_none() {
                    opts.serial = serial.map(ToString::to_string);
                }
                match self.observe(&opts).await {
                    Ok((obs, _)) => results.push(json!({ "step": idx, "action": "observe", "ok": true, "outcome": "done", "observation": obs })),
                    Err(err) => {
                        results.push(json!({ "step": idx, "action": "observe", "ok": false, "error": err.code(), "message": err.to_string() }));
                        if stop_on_error {
                            halted_reason = Some(err.code().to_string());
                            break;
                        }
                    }
                }
                continue;
            }

            let mut act: AndroidAction = serde_json::from_value(expanded).map_err(|e| {
                CoreError::coded("INVALID_PARAMS", format!("Invalid batch step #{idx}: {e}"))
            })?;
            if act.serial.is_none() {
                act.serial = serial.map(ToString::to_string);
            }
            if act.session_key.is_none() {
                act.session_key = session_key.map(ToString::to_string);
            }
            match self.act(&act).await {
                Ok(mut res) => {
                    if let Some(m) = res.as_object_mut() {
                        m.insert("step".into(), Value::Number(idx.into()));
                    }
                    results.push(res);
                }
                Err(err) => {
                    let mut env = err.to_json_envelope();
                    if let Some(m) = env.as_object_mut() {
                        m.insert("step".into(), Value::Number(idx.into()));
                        m.insert("action".into(), Value::String(act.action.clone()));
                    }
                    results.push(env);
                    if err.outcome() == Outcome::Unknown {
                        final_outcome = Outcome::Unknown;
                        halted_reason = Some(err.code().to_string());
                        break;
                    }
                    if stop_on_error {
                        halted_reason = Some(err.code().to_string());
                        break;
                    }
                }
            }
        }

        let ok = halted_reason.is_none();
        let mut out = json!({
            "ok": ok,
            "outcome": final_outcome.as_str(),
            "steps_executed": results.len(),
            "steps_total": steps.len(),
            "results": results,
        });
        if let Some(reason) = halted_reason {
            out["halted_reason"] = Value::String(reason.clone());
            out["error"] = Value::String(reason);
        }
        if ok && observe_after {
            if let Ok((obs, _)) = self
                .observe(&ObserveOptions {
                    serial: serial.map(ToString::to_string),
                    som,
                    ..Default::default()
                })
                .await
            {
                out["observation"] = obs;
            }
        }
        Ok(out)
    }

    /// Poll until text appears/disappears, selector matches, or screen changes (`WAIT_TIMEOUT` -> exit 4).
    pub async fn wait(&self, opts: &WaitOptions) -> CoreResult<Value> {
        let timeout = Duration::from_secs_f64(opts.timeout.unwrap_or(15.0).clamp(0.1, 300.0));
        let interval = Duration::from_secs_f64(opts.interval.unwrap_or(0.4).clamp(0.05, 10.0));
        let start = Instant::now();
        let baseline_sha = self
            .last_obs
            .lock()
            .unwrap()
            .as_ref()
            .map(|o| o.sha256.clone());

        let mut polls = 0u32;
        loop {
            polls += 1;
            let mut matched = true;
            if opts.text.is_some() || opts.gone_text.is_some() || opts.selector.is_some() {
                let (obs, _) = self
                    .observe(&ObserveOptions {
                        serial: opts.serial.clone(),
                        elements_mode: Some("auto".into()),
                        ..Default::default()
                    })
                    .await?;
                let elems: Vec<UiElement> =
                    serde_json::from_value(obs["elements"].clone()).unwrap_or_default();
                let joined: String = elems
                    .iter()
                    .map(|e| e.label.as_str())
                    .collect::<Vec<_>>()
                    .join("\n")
                    .to_ascii_lowercase();

                if let Some(ref want) = opts.text {
                    if !joined.contains(&want.to_ascii_lowercase()) {
                        matched = false;
                    }
                }
                if let Some(ref gone) = opts.gone_text {
                    if joined.contains(&gone.to_ascii_lowercase()) {
                        matched = false;
                    }
                }
                if matched {
                    if let Some(ref sel) = opts.selector {
                        let found = self
                            .find(sel, opts.serial.as_deref(), false, Some(1), false)
                            .await;
                        if found
                            .map(|v| v["count"].as_u64().unwrap_or(0) == 0)
                            .unwrap_or(true)
                        {
                            matched = false;
                        }
                    }
                }
            }
            if matched && opts.screen_changed.unwrap_or(false) {
                let (obs, _) = self
                    .observe(&ObserveOptions {
                        serial: opts.serial.clone(),
                        elements_mode: Some("none".into()),
                        ..Default::default()
                    })
                    .await?;
                let cur_sha = obs["sha256"].as_str().map(ToString::to_string);
                if cur_sha == baseline_sha {
                    matched = false;
                }
            }

            if matched {
                return Ok(json!({
                    "ok": true,
                    "outcome": Outcome::Done.as_str(),
                    "matched": true,
                    "polls": polls,
                    "elapsed_s": (start.elapsed().as_secs_f64() * 1000.0).round() / 1000.0,
                }));
            }
            if start.elapsed() >= timeout {
                return Err(CoreError::coded(
                    "WAIT_TIMEOUT",
                    format!(
                        "Timed out after {:.1}s waiting for condition.",
                        timeout.as_secs_f64()
                    ),
                ));
            }
            tokio::time::sleep(interval).await;
        }
    }

    /// Hand off Keyguard/BiometricPrompt/`FLAG_SECURE` screen to human owner and wait for completion.
    pub async fn wait_auth(&self, opts: &WaitAuthOptions) -> CoreResult<Value> {
        let timeout = Duration::from_secs_f64(opts.timeout.unwrap_or(120.0).clamp(0.5, 600.0));
        let interval = Duration::from_secs_f64(opts.interval.unwrap_or(0.6).clamp(0.1, 10.0));
        let settle = Duration::from_secs_f64(opts.settle.unwrap_or(1.0).clamp(0.1, 10.0));
        let start = Instant::now();
        let mut clear_since: Option<Instant> = None;

        loop {
            let st = self
                .backend
                .get_status(self.eff_serial(opts.serial.as_deref()))
                .await?;
            let blocked = if opts.until_unlocked {
                st.locked || st.biometric_prompt
            } else {
                st.locked || st.biometric_prompt || st.flag_secure
            };
            if !blocked {
                let cs = clear_since.get_or_insert_with(Instant::now);
                if cs.elapsed() >= settle {
                    return Ok(json!({
                        "ok": true,
                        "outcome": Outcome::Done.as_str(),
                        "authenticated": true,
                        "elapsed_s": (start.elapsed().as_secs_f64() * 1000.0).round() / 1000.0,
                        "foreground_package": st.foreground_package,
                    }));
                }
            } else {
                clear_since = None;
            }
            if start.elapsed() >= timeout {
                return Err(CoreError::coded(
                    "WAIT_TIMEOUT",
                    format!(
                        "Timed out after {:.1}s waiting for human authentication.",
                        timeout.as_secs_f64()
                    ),
                ));
            }
            tokio::time::sleep(interval).await;
        }
    }

    /// Zero-screenshot readiness wait: waits until control_lock is free, device unlocked,
    /// not paused, and foreground app is neither sensitive nor in `gone_packages`.
    pub async fn wait_ready(&self, opts: &WaitReadyOptions) -> CoreResult<Value> {
        let timeout_s = opts.timeout.unwrap_or(300.0).clamp(0.1, 3600.0);
        let interval = Duration::from_secs_f64(opts.interval.unwrap_or(0.5).clamp(0.05, 10.0));
        let start = Instant::now();

        let mut gone: Vec<String> = opts.gone_packages.clone();
        if let Some(ref g) = opts.gone_package {
            if !g.trim().is_empty() {
                gone.push(g.trim().to_string());
            }
        }

        loop {
            let elapsed = start.elapsed().as_secs_f64();
            let remaining = timeout_s - elapsed;

            // 1. Event-driven control_lock wait (zero screenshots!)
            if opts.wait_lock {
                let lock_st = self.control_lock.status(opts.session_key.as_deref())?;
                if lock_st.as_ref().is_some_and(|l| !l.mine) {
                    let lr = self
                        .control_lock
                        .wait(&WaitLockOptions {
                            session_key: opts.session_key.clone(),
                            owner: opts.owner.clone(),
                            reason: opts.reason.clone(),
                            ttl: opts.ttl,
                            auto_acquire: false,
                            timeout: Some(remaining.max(0.1)),
                            interval: Some(interval.as_secs_f64()),
                        })
                        .await?;
                    if lr.timed_out {
                        return Err(CoreError::coded(
                            "WAIT_TIMEOUT",
                            lr.message.unwrap_or_default(),
                        ));
                    }
                }
            }

            let mut waiting_for: Vec<String> = Vec::new();
            if opts.wait_unpaused && self.policy.is_paused() {
                waiting_for.push("paused".into());
            }

            // Read-only dumpsys status (ZERO screenshots taken!)
            let st = self
                .backend
                .get_status(self.eff_serial(opts.serial.as_deref()))
                .await?;
            if opts.wait_unlocked && (st.locked || st.biometric_prompt) {
                waiting_for.push("locked".into());
            }
            if opts.avoid_sensitive_apps
                && st
                    .visible_packages
                    .iter()
                    .any(|p| self.policy.is_sensitive_package(p))
            {
                waiting_for.push("sensitive_app".into());
            }
            if !gone.is_empty()
                && st
                    .visible_packages
                    .iter()
                    .any(|p| gone.iter().any(|g| p.eq_ignore_ascii_case(g)))
            {
                waiting_for.push("gone_package".into());
            }

            if waiting_for.is_empty() {
                let mut acquired_lock = None;
                if opts.auto_acquire {
                    let resp = self
                        .control_lock_op(
                            "acquire",
                            opts.session_key.as_deref(),
                            opts.owner.as_deref(),
                            opts.reason.as_deref(),
                            opts.ttl,
                            false,
                        )
                        .await?;
                    acquired_lock = resp.control_lock;
                }
                return Ok(json!({
                    "ok": true,
                    "outcome": Outcome::Done.as_str(),
                    "ready": true,
                    "waited_s": (start.elapsed().as_secs_f64() * 1000.0).round() / 1000.0,
                    "screenshots_taken": 0,
                    "foreground_package": st.foreground_package,
                    "locked": st.locked,
                    "paused": self.policy.is_paused(),
                    "acquired": opts.auto_acquire,
                    "control_lock": acquired_lock,
                }));
            }

            if start.elapsed().as_secs_f64() >= timeout_s {
                return Err(CoreError::with_details(
                    "WAIT_TIMEOUT",
                    format!(
                        "Timed out after {timeout_s:.1}s waiting for Android device readiness ({}).",
                        waiting_for.join(", ")
                    ),
                    None,
                    json!({ "waiting_for": waiting_for, "foreground_package": st.foreground_package }),
                ));
            }
            tokio::time::sleep(interval).await;
        }
    }

    pub fn pause(&self, reason: Option<String>) -> Value {
        self.policy.pause(reason.clone());
        json!({
            "ok": true,
            "outcome": Outcome::Done.as_str(),
            "paused": true,
            "reason": self.policy.pause_reason(),
        })
    }

    /// Emergency stop: pause control, stop any screen recording, restore the stay-awake setting and require a
    /// fresh observation before the next action even after `resume` (lidge-jun/agent-iphone has one command that
    /// releases input and streams; ours had only `pause`, which blocks the next request but leaves the rest running).
    pub async fn emergency_stop(&self, reason: Option<String>) -> Value {
        let why = reason.unwrap_or_else(|| "emergency stop".into());
        self.policy.pause(Some(why.clone()));
        self.set_taint(Some(format!("emergency stop: {why}")));
        let rec = self.record("stop", None, None, 0.0, false).await.ok();
        let keep_awake_was_on = self.keep_awake.is_active();
        self.restore_keep_awake().await;
        json!({
            "ok": true,
            "outcome": Outcome::Done.as_str(),
            "paused": true,
            "emergency": true,
            "reason": self.policy.pause_reason(),
            "recording_stopped": rec.is_some(),
            "keep_awake_restored": keep_awake_was_on,
            "next": "resume from a local terminal (`agent-galaxy resume`), then read/observe before acting",
        })
    }

    pub fn resume(&self, operator_cli: bool) -> CoreResult<Value> {
        self.policy.resume(operator_cli)?;
        Ok(json!({
            "ok": true,
            "outcome": Outcome::Done.as_str(),
            "paused": false,
            "resumed": true,
        }))
    }

    pub async fn control_lock_op(
        &self,
        operation: &str,
        session_key: Option<&str>,
        owner: Option<&str>,
        reason: Option<&str>,
        ttl: Option<u64>,
        end_keep_awake: bool,
    ) -> CoreResult<ControlLockResponse> {
        let mut resp = self
            .control_lock
            .change(operation, session_key, owner, reason, ttl)?;
        let op = operation.trim().to_ascii_lowercase();
        if op == "acquire" && resp.ok {
            if let Ok(serial) = self.backend.resolve_serial(self.serial.as_deref()).await {
                let orig_stay = self
                    .backend
                    .get_setting("global", "stay_on_while_plugged_in", Some(&serial))
                    .await
                    .ok()
                    .flatten();
                let orig_to = self
                    .backend
                    .get_setting("system", "screen_off_timeout", Some(&serial))
                    .await
                    .ok()
                    .flatten();
                self.keep_awake.record_snapshot(&serial, orig_stay, orig_to);
                let _ = self
                    .backend
                    .put_setting("global", "stay_on_while_plugged_in", "3", Some(&serial))
                    .await;
            }
            resp.keep_awake_active = Some(self.keep_awake.is_active());
        } else if op == "release" && end_keep_awake {
            self.restore_keep_awake().await;
            resp.keep_awake_active = Some(false);
        }
        Ok(resp)
    }

    pub async fn wait_control_lock(
        &self,
        opts: &WaitLockOptions,
    ) -> CoreResult<ControlLockWaitResponse> {
        self.control_lock.wait(opts).await
    }

    async fn restore_keep_awake(&self) {
        for (serial, orig_stay, orig_to) in self.keep_awake.take_all() {
            if let Some(v) = orig_stay {
                let _ = self
                    .backend
                    .put_setting("global", "stay_on_while_plugged_in", &v, Some(&serial))
                    .await;
            } else {
                let _ = self
                    .backend
                    .delete_setting("global", "stay_on_while_plugged_in", Some(&serial))
                    .await;
            }
            if let Some(v) = orig_to {
                let _ = self
                    .backend
                    .put_setting("system", "screen_off_timeout", &v, Some(&serial))
                    .await;
            }
        }
    }

    pub async fn dnd(
        &self,
        action: &str,
        serial: Option<&str>,
        session_key: Option<&str>,
    ) -> CoreResult<Value> {
        let cleaned = action.trim().to_ascii_lowercase();
        let target_opt = self.eff_serial(serial);
        if cleaned == "status" || cleaned.is_empty() {
            let mut st = self.backend.get_dnd(target_opt).await?;
            st["ok"] = Value::Bool(true);
            st["outcome"] = Value::String(Outcome::Done.as_str().into());
            st["action"] = Value::String("status".into());
            return Ok(st);
        }

        let target = self.backend.resolve_serial(target_opt).await?;
        if matches!(cleaned.as_str(), "on" | "priority" | "alarms" | "none") {
            let cur = self.backend.get_dnd(Some(&target)).await?;
            let zen = cur
                .get("zen_mode")
                .and_then(Value::as_str)
                .unwrap_or("0")
                .to_string();
            self.prior_zen
                .lock()
                .unwrap()
                .entry(target.clone())
                .or_insert(zen);
        }

        let target_mode = if cleaned == "off" {
            let prior = self.prior_zen.lock().unwrap().remove(&target);
            match prior.as_deref() {
                Some("1") => "priority",
                Some("2") => "none",
                Some("3") => "alarms",
                _ => "off",
            }
            .to_string()
        } else {
            cleaned
        };

        self.act(&AndroidAction {
            action: "dnd".into(),
            serial: Some(target),
            direction: Some(target_mode),
            session_key: session_key.map(ToString::to_string),
            ..Default::default()
        })
        .await
    }

    pub async fn logcat(
        &self,
        action: &str,
        serial: Option<&str>,
        filter: &LogcatFilter,
        output_path: Option<&str>,
        restrict_output: bool,
    ) -> CoreResult<Value> {
        let act = action.trim().to_ascii_lowercase();
        match act.as_str() {
            "start" => {
                let target = self.backend.resolve_serial(self.eff_serial(serial)).await?;
                let out_path = match output_path {
                    Some(raw) => Some(if restrict_output {
                        validate_mcp_output_path(raw, &self.runtime_dir, ".jsonl")?
                    } else {
                        PathBuf::from(raw)
                    }),
                    None => None,
                };
                Ok(self
                    .logcat
                    .start(self.backend.adb_client(), &target, 5000, out_path)
                    .await?)
            }
            "read" => Ok(self.logcat.read(filter)?),
            "stop" => Ok(self.logcat.stop().await),
            "status" | "" => Ok(self.logcat.status()),
            other => Err(CoreError::coded(
                "INVALID_PARAMS",
                format!("Unsupported logcat action '{other}' (expected start|read|stop|status)."),
            )),
        }
    }

    pub async fn record(
        &self,
        action: &str,
        serial: Option<&str>,
        output_path: Option<&str>,
        max_seconds: f64,
        restrict_output: bool,
    ) -> CoreResult<Value> {
        let act = action.trim().to_ascii_lowercase();
        match act.as_str() {
            "start" => {
                let target = self.backend.resolve_serial(self.eff_serial(serial)).await?;
                let out_path = match output_path {
                    Some(raw) => Some(if restrict_output {
                        validate_mcp_output_path(raw, &self.runtime_dir, ".mp4")?
                    } else {
                        PathBuf::from(raw)
                    }),
                    None => None,
                };
                Ok(self
                    .recorder
                    .start(self.backend.adb_client(), &target, out_path, max_seconds)
                    .await?)
            }
            "stop" => Ok(self.recorder.stop(false).await?),
            "status" | "" => Ok(self.recorder.status().await),
            other => Err(CoreError::coded(
                "INVALID_PARAMS",
                format!("Unsupported record action '{other}' (expected start|stop|status)."),
            )),
        }
    }

    pub async fn pair_wifi(&self, host_port: &str, pairing_code: &str) -> CoreResult<Value> {
        if self.is_mock() {
            return Ok(
                json!({ "ok": true, "outcome": "done", "paired": true, "host_port": host_port, "mock": true }),
            );
        }
        let adb = self
            .backend
            .adb_client()
            .ok_or_else(|| CoreError::coded("ADB_NOT_FOUND", "ADB client unavailable."))?;
        let msg = adb.pair_wifi(host_port, pairing_code).await?;
        Ok(
            json!({ "ok": true, "outcome": "done", "paired": true, "host_port": host_port, "message": msg }),
        )
    }

    pub async fn connect_op(&self, action: &str, target: Option<&str>) -> CoreResult<Value> {
        let op = action.trim().to_ascii_lowercase();
        let saved_path = ensure_private_dir(&self.runtime_dir)?.join("wifi_devices.json");
        let mut saved: Vec<String> = std::fs::read_to_string(&saved_path)
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default();

        match op.as_str() {
            "list" | "" => Ok(json!({ "ok": true, "outcome": "done", "devices": saved })),
            "remove" => {
                let t = target
                    .ok_or_else(|| CoreError::coded("INVALID_PARAMS", "remove requires target"))?;
                saved.retain(|x| x != t);
                write_private_bytes(
                    &saved_path,
                    serde_json::to_string_pretty(&saved)?.as_bytes(),
                )?;
                Ok(json!({ "ok": true, "outcome": "done", "removed": t, "devices": saved }))
            }
            "connect" => {
                let t = target.ok_or_else(|| {
                    CoreError::coded("INVALID_PARAMS", "connect requires ip:port")
                })?;
                if !self.is_mock() {
                    let adb = self.backend.adb_client().ok_or_else(|| {
                        CoreError::coded("ADB_NOT_FOUND", "ADB client unavailable.")
                    })?;
                    adb.connect_wifi(t).await?;
                }
                if !saved.iter().any(|x| x == t) {
                    saved.push(t.to_string());
                    write_private_bytes(
                        &saved_path,
                        serde_json::to_string_pretty(&saved)?.as_bytes(),
                    )?;
                }
                Ok(json!({ "ok": true, "outcome": "done", "connected": t, "devices": saved }))
            }
            "keep" => {
                // Open the classic TCP port over the current link so the phone is reachable at a
                // fixed ip:port until reboot (wireless-debugging ports change on every toggle).
                let port: u16 = target.and_then(|t| t.trim().parse().ok()).unwrap_or(5555);
                let adb = self.backend.adb_client().ok_or_else(|| {
                    CoreError::coded("ADB_NOT_FOUND", "ADB client unavailable.")
                })?;
                let serial = adb.resolve_serial(None).await?;
                // Already on the fixed port: `adb tcpip` would restart adbd and drop the link for nothing.
                if serial.ends_with(&format!(":{port}")) && AdbClient::port_listening(&serial, std::time::Duration::from_millis(800)).await {
                    if !saved.iter().any(|x| x == &serial) {
                        saved.insert(0, serial.clone());
                        write_private_bytes(&saved_path, serde_json::to_string_pretty(&saved)?.as_bytes())?;
                    }
                    return Ok(json!({ "ok": true, "outcome": "done", "connected": serial, "already": true, "devices": saved }));
                }
                let ip = adb.wlan_ip(&serial).await.ok_or_else(|| {
                    CoreError::coded("NO_WIFI_IP", "The phone has no Wi-Fi IPv4 address (wlan0).")
                })?;
                adb.tcpip(&serial, port).await?;
                let ep = format!("{ip}:{port}");
                let mut listening = false;
                for _ in 0..20 {
                    tokio::time::sleep(std::time::Duration::from_millis(300)).await;
                    if AdbClient::port_listening(&ep, std::time::Duration::from_millis(500)).await {
                        listening = true;
                        break;
                    }
                }
                if !listening {
                    return Err(CoreError::coded("ADB_PORT_NOT_LISTENING", format!("adbd did not open {ep}.")));
                }
                adb.connect_wifi(&ep).await?;
                // adbd just restarted: wait until the new transport is `device` again before returning.
                for _ in 0..20 {
                    let online = adb.devices().await.map(|d| d.iter().any(|x| x.serial == ep && x.is_online())).unwrap_or(false);
                    if online {
                        break;
                    }
                    tokio::time::sleep(std::time::Duration::from_millis(250)).await;
                }
                saved.retain(|x| x != &ep);
                saved.insert(0, ep.clone());
                write_private_bytes(&saved_path, serde_json::to_string_pretty(&saved)?.as_bytes())?;
                Ok(json!({ "ok": true, "outcome": "done", "connected": ep, "from": serial,
                    "note": "Port stays open until reboot and is reachable from this Wi-Fi network. `adb -s <ep> usb` closes it.",
                    "devices": saved }))
            }
            "restore" => {
                let adb = self.backend.adb_client().ok_or_else(|| {
                    CoreError::coded("ADB_NOT_FOUND", "ADB client unavailable.")
                })?;
                let mut dead = Vec::new();
                for ep in &saved {
                    if !AdbClient::port_listening(ep, std::time::Duration::from_millis(800)).await {
                        dead.push(ep.clone());
                        continue;
                    }
                    if adb.connect_wifi(ep).await.is_ok() {
                        return Ok(json!({ "ok": true, "outcome": "done", "connected": ep, "not_listening": dead }));
                    }
                    dead.push(ep.clone());
                }
                Err(CoreError::coded("ADB_PORT_NOT_LISTENING", format!(
                    "No saved endpoint is listening ({}). Re-pair wireless debugging or use USB, then `connect keep`.",
                    dead.join(", "))))
            }
            "disconnect" => {
                let t = target.ok_or_else(|| {
                    CoreError::coded("INVALID_PARAMS", "disconnect requires ip:port")
                })?;
                if !self.is_mock() {
                    if let Some(adb) = self.backend.adb_client() {
                        let _ = adb.disconnect_wifi(t).await;
                    }
                }
                Ok(json!({ "ok": true, "outcome": "done", "disconnected": t }))
            }
            other => Err(CoreError::coded(
                "INVALID_PARAMS",
                format!(
                    "Unsupported connect action '{other}' (expected connect|keep|restore|disconnect|list|remove)."
                ),
            )),
        }
    }

    /// Generate a secret-redacted `0600` diagnostic JSON bundle inside runtime dir.
    pub async fn diagnose(
        &self,
        include_device: bool,
        output_path: Option<&str>,
        serial: Option<&str>,
        restrict_output: bool,
    ) -> CoreResult<Value> {
        let doc = self.doctor(include_device, serial).await?;
        let cap = self.capabilities().await;
        let report_raw = serde_json::to_string_pretty(&json!({
            "generated_at": Utc::now().to_rfc3339(),
            "doctor": doc,
            "capabilities": cap,
        }))?;
        let serial_to_redact = self
            .backend
            .resolve_serial(self.eff_serial(serial))
            .await
            .ok();
        let redacted = redact_diagnose_text(&report_raw, serial_to_redact.as_deref());

        let path = match output_path {
            Some(raw) => {
                if restrict_output {
                    validate_mcp_output_path(raw, &self.runtime_dir, ".json")?
                } else {
                    PathBuf::from(raw)
                }
            }
            None => ensure_private_dir(&self.runtime_dir)?
                .join(format!("diagnose_{}.json", Utc::now().timestamp())),
        };
        write_private_bytes(&path, redacted.as_bytes())?;
        Ok(json!({
            "ok": true,
            "outcome": Outcome::Done.as_str(),
            "report_path": path.display().to_string(),
            "mode": "0600",
            "redacted": true,
        }))
    }

    /// Cleanly release all resident captures, settings snapshots, and helper connections.
    pub async fn sleep_session(&self) -> Value {
        self.restore_keep_awake().await;
        let dnd_restored: Vec<String> = {
            let mut map = self.prior_zen.lock().unwrap();
            let items: Vec<_> = map.drain().collect();
            let mut done = Vec::new();
            for (ser, _) in items {
                done.push(ser);
            }
            done
        };
        let _ = self.logcat.stop().await;
        let _ = self.recorder.stop(true).await;
        self.backend.close().await;
        json!({
            "ok": true,
            "outcome": Outcome::Done.as_str(),
            "keep_awake_active": self.keep_awake.is_active(),
            "dnd_restored": dnd_restored,
        })
    }
}

#[async_trait::async_trait]
impl RpcDispatcher for AndroidClient {
    async fn holds_daemon(&self) -> bool {
        self.recorder.status().await.get("recording").and_then(Value::as_bool).unwrap_or(false)
            || self.keep_awake.is_active()
    }

    async fn dispatch(&self, method: &str, params: Value) -> CoreResult<Value> {
        let m = method.trim().to_ascii_lowercase();
        let sk = params.get("session_key").and_then(Value::as_str);
        match m.as_str() {
            "ping" | "daemon_status" => Ok(json!({
                "ok": true,
                "running": true,
                "implementation": "rust",
                "version": env!("CARGO_PKG_VERSION"),
                "control_enabled": self.policy.allow_control,
                "paused": self.policy.is_paused(),
                "keep_awake_active": self.keep_awake.is_active(),
            })),
            "sleep" | "daemon_sleep" => Ok(self.sleep_session().await),
            "shutdown" | "daemon_stop" => {
                let _ = self.sleep_session().await;
                Ok(json!({ "ok": true, "stopped": true }))
            }
            "devices" => {
                self.devices(
                    params
                        .get("include_mdns")
                        .and_then(Value::as_bool)
                        .unwrap_or(false),
                )
                .await
            }
            "capabilities" => Ok(self.capabilities().await),
            "doctor" => {
                self.doctor(
                    params
                        .get("device_checks")
                        .or_else(|| params.get("include_device"))
                        .and_then(Value::as_bool)
                        .unwrap_or(false),
                    params.get("serial").and_then(Value::as_str),
                )
                .await
            }
            "status" => {
                self.status(params.get("serial").and_then(Value::as_str), sk)
                    .await
            }
            "apps" => {
                self.apps(
                    params.get("serial").and_then(Value::as_str),
                    params.get("query").and_then(Value::as_str),
                    params
                        .get("include_system")
                        .and_then(Value::as_bool)
                        .unwrap_or(false),
                )
                .await
            }
            "icons" => {
                self.icons(params.get("serial").and_then(Value::as_str))
                    .await
            }
            "observe" => {
                let opts: ObserveOptions = serde_json::from_value(params).unwrap_or_default();
                let (val, _) = self.observe(&opts).await?;
                Ok(val)
            }
            "read" | "ax" => {
                self.read(
                    params.get("serial").and_then(Value::as_str),
                    params
                        .get("app_only")
                        .and_then(Value::as_bool)
                        .unwrap_or(false),
                    params
                        .get("interactive_only")
                        .and_then(Value::as_bool)
                        .unwrap_or(false),
                    params
                        .get("include_empty")
                        .and_then(Value::as_bool)
                        .unwrap_or(false),
                    params.get("raw").and_then(Value::as_bool).unwrap_or(false),
                    params
                        .get("max_elements")
                        .and_then(Value::as_u64)
                        .map(|n| n as usize),
                )
                .await
            }
            "find" => {
                let sel = params
                    .get("selector")
                    .cloned()
                    .unwrap_or(Value::String(String::new()));
                self.find(
                    &sel,
                    params.get("serial").and_then(Value::as_str),
                    params
                        .get("include_empty")
                        .and_then(Value::as_bool)
                        .unwrap_or(false),
                    params
                        .get("limit")
                        .and_then(Value::as_u64)
                        .map(|n| n as usize),
                    params
                        .get("unique")
                        .and_then(Value::as_bool)
                        .unwrap_or(false),
                )
                .await
            }
            "act" => {
                let act: AndroidAction = serde_json::from_value(params)?;
                self.act(&act).await
            }
            "batch" => {
                let steps = params
                    .get("steps")
                    .and_then(Value::as_array)
                    .cloned()
                    .unwrap_or_default();
                let args = params.get("args").and_then(Value::as_object);
                self.batch(
                    &steps,
                    args,
                    params
                        .get("stop_on_error")
                        .and_then(Value::as_bool)
                        .unwrap_or(true),
                    params
                        .get("observe_after")
                        .and_then(Value::as_bool)
                        .unwrap_or(false),
                    params.get("som").and_then(Value::as_bool).unwrap_or(false),
                    params.get("serial").and_then(Value::as_str),
                    sk,
                )
                .await
            }
            "wait" => {
                let opts: WaitOptions = serde_json::from_value(params).unwrap_or_default();
                self.wait(&opts).await
            }
            "wait_auth" => {
                let opts: WaitAuthOptions = serde_json::from_value(params).unwrap_or_default();
                self.wait_auth(&opts).await
            }
            "wait_ready" => {
                let opts: WaitReadyOptions = serde_json::from_value(params).unwrap_or_default();
                self.wait_ready(&opts).await
            }
            "pause" => {
                let reason = params.get("reason").and_then(Value::as_str).map(ToString::to_string);
                if params.get("emergency").and_then(Value::as_bool).unwrap_or(false) {
                    Ok(self.emergency_stop(reason).await)
                } else {
                    Ok(self.pause(reason))
                }
            }
            "resume" => {
                let is_cli = params
                    .get("operator_cli")
                    .and_then(Value::as_bool)
                    .unwrap_or(false);
                self.resume(is_cli)
            }
            "control_lock" => {
                let op = params
                    .get("operation")
                    .and_then(Value::as_str)
                    .unwrap_or("status");
                if op.eq_ignore_ascii_case("wait") {
                    let opts: WaitLockOptions = serde_json::from_value(params).unwrap_or_default();
                    Ok(serde_json::to_value(self.wait_control_lock(&opts).await?)?)
                } else {
                    let resp = self
                        .control_lock_op(
                            op,
                            sk,
                            params.get("owner").and_then(Value::as_str),
                            params.get("reason").and_then(Value::as_str),
                            params.get("ttl").and_then(Value::as_u64),
                            params
                                .get("end_keep_awake")
                                .and_then(Value::as_bool)
                                .unwrap_or(false),
                        )
                        .await?;
                    Ok(serde_json::to_value(resp)?)
                }
            }
            "dnd" => {
                self.dnd(
                    params
                        .get("action")
                        .and_then(Value::as_str)
                        .unwrap_or("status"),
                    params.get("serial").and_then(Value::as_str),
                    sk,
                )
                .await
            }
            "logcat" => {
                let filter = LogcatFilter {
                    pid: params.get("pid").and_then(Value::as_u64).map(|v| v as u32),
                    tags: params
                        .get("tags")
                        .and_then(Value::as_array)
                        .map(|a| {
                            a.iter()
                                .filter_map(Value::as_str)
                                .map(ToString::to_string)
                                .collect()
                        })
                        .unwrap_or_default(),
                    level: params
                        .get("level")
                        .and_then(Value::as_str)
                        .map(ToString::to_string),
                    grep: params
                        .get("grep")
                        .and_then(Value::as_str)
                        .map(ToString::to_string),
                    after: params.get("after").and_then(Value::as_u64).unwrap_or(0),
                    limit: params
                        .get("max")
                        .or_else(|| params.get("limit"))
                        .and_then(Value::as_u64)
                        .unwrap_or(200) as usize,
                };
                self.logcat(
                    params
                        .get("action")
                        .and_then(Value::as_str)
                        .unwrap_or("status"),
                    params.get("serial").and_then(Value::as_str),
                    &filter,
                    params.get("output_path").and_then(Value::as_str),
                    false,
                )
                .await
            }
            "record" => {
                self.record(
                    params
                        .get("action")
                        .and_then(Value::as_str)
                        .unwrap_or("status"),
                    params.get("serial").and_then(Value::as_str),
                    params.get("output_path").and_then(Value::as_str),
                    params
                        .get("max_seconds")
                        .and_then(Value::as_f64)
                        .unwrap_or(180.0),
                    false,
                )
                .await
            }
            "diagnose" => {
                self.diagnose(
                    params
                        .get("include_device")
                        .and_then(Value::as_bool)
                        .unwrap_or(false),
                    params.get("output_path").and_then(Value::as_str),
                    params.get("serial").and_then(Value::as_str),
                    false,
                )
                .await
            }
            other => Err(CoreError::coded(
                "UNKNOWN_RPC_METHOD",
                format!("Unsupported RPC method '{other}'"),
            )),
        }
    }
}

fn normalize_action_name(raw: &str) -> String {
    match raw.trim().to_ascii_lowercase().as_str() {
        "type" => "type_text".into(),
        "key" => "press_key".into(),
        "button" => "press_button".into(),
        "launch" | "open" => "launch_app".into(),
        "terminate" | "stop" | "close" => "terminate_app".into(),
        "push" => "push_file".into(),
        other => other.to_string(),
    }
}

fn expand_templates(val: &Value, args: Option<&Map<String, Value>>) -> Value {
    let Some(map) = args else {
        return val.clone();
    };
    match val {
        Value::String(s) => {
            let mut out = s.clone();
            for (k, v) in map {
                let placeholder = format!("{{{{{k}}}}}");
                if out == placeholder {
                    return v.clone();
                }
                if out.contains(&placeholder) {
                    let rep = v
                        .as_str()
                        .map(ToString::to_string)
                        .unwrap_or_else(|| v.to_string());
                    out = out.replace(&placeholder, &rep);
                }
            }
            Value::String(out)
        }
        Value::Array(arr) => Value::Array(arr.iter().map(|v| expand_templates(v, args)).collect()),
        Value::Object(obj) => {
            let mut out = Map::new();
            for (k, v) in obj {
                out.insert(k.clone(), expand_templates(v, args));
            }
            Value::Object(out)
        }
        other => other.clone(),
    }
}

fn redact_diagnose_text(raw: &str, serial: Option<&str>) -> String {
    let mut s = raw.to_string();
    if let Some(ser) = serial {
        if ser.len() >= 4 && !ser.starts_with("MOCK-") {
            s = s.replace(ser, "<REDACTED_SERIAL>");
        }
    }
    if let Some(home) = dirs::home_dir() {
        let h = home.display().to_string();
        if !h.is_empty() && h != "/" {
            s = s.replace(&h, "~");
        }
    }
    let ip_re =
        Regex::new(r"\b(?:192\.168|10\.\d{1,3}|172\.(?:1[6-9]|2\d|3[01]))\.\d{1,3}\.\d{1,3}\b")
            .unwrap();
    s = ip_re.replace_all(&s, "<REDACTED_IP>").into_owned();
    s
}

/// Concise human-readable output formatter (`--human --lang ko|en`).
pub fn format_human(command: &str, payload: &Value, lang: &str) -> String {
    let ko = lang.eq_ignore_ascii_case("ko");
    let ok = payload.get("ok").and_then(Value::as_bool).unwrap_or(false);
    let tag = if ok {
        if ko { "[성공]" } else { "[OK]" }
    } else if ko {
        "[실패]"
    } else {
        "[ERR]"
    };
    if !ok {
        let err = payload
            .get("error")
            .and_then(Value::as_str)
            .unwrap_or("ERROR");
        let msg = payload.get("message").and_then(Value::as_str).unwrap_or("");
        return format!("{tag} {err}: {msg}");
    }
    if command == "status" {
        let ser = payload.get("serial").and_then(Value::as_str).unwrap_or("-");
        let model = payload.get("model").and_then(Value::as_str).unwrap_or("-");
        let ver = payload
            .get("android_version")
            .and_then(Value::as_str)
            .unwrap_or("-");
        let api = payload
            .get("api_level")
            .and_then(Value::as_u64)
            .unwrap_or(0);
        let fg = payload
            .get("foreground_package")
            .and_then(Value::as_str)
            .unwrap_or("-");
        if ko {
            return format!(
                "{tag} {ser} | 모델: {model} | 안드로이드: {ver} (API {api}) | 포그라운드: {fg}"
            );
        }
        return format!(
            "{tag} {ser} | Model: {model} | Android: {ver} (API {api}) | Foreground: {fg}"
        );
    }
    format!(
        "{tag} {command}: {}",
        serde_json::to_string(payload).unwrap_or_default()
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn wait_ready_zero_screenshots_and_sensitive_app_departure() {
        let tmp = tempfile::tempdir().unwrap();
        let mock = Arc::new(MockAndroidBackend::new());
        mock.state.lock().unwrap().foreground_package = "viva.republica.toss".into();
        let client = Arc::new(AndroidClient::with_backend(
            mock.clone(),
            None,
            true,
            true,
            false,
            None,
            tmp.path().to_path_buf(),
        ));

        let m2 = mock.clone();
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(120)).await;
            m2.state.lock().unwrap().foreground_package = "com.android.settings".into();
        });

        let res = client
            .wait_ready(&WaitReadyOptions {
                session_key: Some("w1".into()),
                owner: Some("qa".into()),
                reason: Some("after banking".into()),
                auto_acquire: true,
                timeout: Some(3.0),
                interval: Some(0.05),
                ..Default::default()
            })
            .await
            .unwrap();
        assert_eq!(res["ok"], true);
        assert_eq!(res["ready"], true);
        assert_eq!(res["screenshots_taken"], 0);
        assert_eq!(res["acquired"], true);
        assert_eq!(res["foreground_package"], "com.android.settings");
    }

    #[tokio::test]
    async fn mock_observe_read_find_batch_and_korean_typing() {
        let tmp = tempfile::tempdir().unwrap();
        let client = AndroidClient::mock(true, false, false, None, Some(tmp.path()));

        let (obs, img) = client
            .observe(&ObserveOptions {
                som: true,
                grid: true,
                include_image: true,
                ..Default::default()
            })
            .await
            .unwrap();
        assert_eq!(obs["ok"], true);
        assert!(obs["element_count"].as_u64().unwrap() > 0);
        assert_eq!(img.unwrap().mime_type, "image/jpeg");

        let found = client
            .find(
                &Value::String(r#"role=toggle checked=true"#.into()),
                None,
                false,
                None,
                true,
            )
            .await
            .unwrap();
        assert_eq!(found["count"], 1);

        let typed = client
            .act(&AndroidAction {
                action: "type_text".into(),
                text: Some("안녕하세요 러스트 QA 🚀".into()),
                clear: true,
                verify: true,
                ..Default::default()
            })
            .await
            .unwrap();
        assert_eq!(typed["ok"], true);
        assert_eq!(typed["verified"], true);
    }

    #[tokio::test]
    async fn observe_capture_tree_parallel() {
        let tmp = tempfile::tempdir().unwrap();
        let mock = crate::backend::MockAndroidBackend::new();
        mock.state.lock().unwrap().latency_ms = 300;
        let client = AndroidClient::with_backend(Arc::new(mock), None, false, false, false, None, tmp.path().to_path_buf());
        let opts = ObserveOptions { elements_mode: Some("ax".into()), ..Default::default() };
        let t = Instant::now();
        let (v, _) = client.observe(&opts).await.unwrap();
        let ms = t.elapsed().as_millis();
        assert!(v["element_count"].as_u64().unwrap_or(0) > 0, "{v}");
        // capture 300 ms + tree 300 ms: sequential would take >= 600 ms
        assert!(ms < 550, "observe took {ms} ms — capture and tree did not overlap");
    }
}

/// Order-sensitive hash of what is on screen (labels + bounds of interactive nodes).
pub fn screen_signature(nodes: &[agent_galaxy_protocol::AxNode]) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    for n in nodes {
        n.label.hash(&mut h);
        (n.bounds.x, n.bounds.y, n.bounds.width, n.bounds.height).hash(&mut h);
    }
    h.finish()
}

#[derive(Debug, PartialEq, Eq)]
pub enum WatchStep {
    Continue,
    Unchanged,
    Settled,
    GaveUp,
}

/// Change-then-settle state machine for post-tap screens: 2.5 s to see a change, 5 s more to settle
/// (two equal signatures in a row).
pub struct ChangeWatcher {
    before: u64,
    last: Option<u64>,
    changed_at: Option<Duration>,
    pub changed: bool,
    pub settled: bool,
}

impl ChangeWatcher {
    pub fn new(before: u64) -> Self {
        Self { before, last: None, changed_at: None, changed: false, settled: false }
    }

    pub fn feed(&mut self, sig: u64, elapsed: Duration) -> WatchStep {
        if !self.changed {
            if sig != self.before {
                self.changed = true;
                self.changed_at = Some(elapsed);
                self.last = Some(sig);
                return WatchStep::Continue;
            }
            return if elapsed >= Duration::from_millis(2500) { WatchStep::Unchanged } else { WatchStep::Continue };
        }
        if self.last == Some(sig) {
            self.settled = true;
            return WatchStep::Settled;
        }
        self.last = Some(sig);
        if elapsed.saturating_sub(self.changed_at.unwrap_or_default()) >= Duration::from_secs(5) {
            WatchStep::GaveUp
        } else {
            WatchStep::Continue
        }
    }
}

#[cfg(test)]
mod safety_tests {
    use super::*;

    fn client(mock: Arc<MockAndroidBackend>, dir: &std::path::Path) -> AndroidClient {
        AndroidClient::with_backend(mock, None, true, false, false, None, dir.to_path_buf())
    }
    fn tap_at(x: f64, y: f64) -> AndroidAction {
        AndroidAction { action: "tap".into(), x: Some(x), y: Some(y), coord_space: Some("pixel".into()), no_wait: true, ..Default::default() }
    }

    #[tokio::test]
    async fn unknown_result_taints_until_fresh_read() {
        let tmp = tempfile::tempdir().unwrap();
        let c = client(Arc::new(MockAndroidBackend::new()), tmp.path());
        c.set_taint(Some("tap → ADB_TIMEOUT".into()));
        let e = c.act(&tap_at(10.0, 10.0)).await.unwrap_err();
        assert_eq!(e.code(), "SESSION_TAINTED");
        c.read(None, true, false, false, false, None).await.unwrap();
        assert!(c.taint().is_none(), "a fresh read clears the taint");
        tokio::time::sleep(Duration::from_millis(60)).await;
        c.act(&tap_at(10.0, 10.0)).await.unwrap();
    }

    #[tokio::test]
    async fn emergency_stop_pauses_and_needs_fresh_observation_after_resume() {
        let tmp = tempfile::tempdir().unwrap();
        let c = client(Arc::new(MockAndroidBackend::new()), tmp.path());
        let v = c.emergency_stop(Some("test".into())).await;
        assert_eq!((v["paused"].as_bool(), v["emergency"].as_bool()), (Some(true), Some(true)));
        assert!(c.act(&tap_at(10.0, 10.0)).await.is_err());
        c.resume(true).unwrap();
        assert_eq!(c.act(&tap_at(10.0, 10.0)).await.unwrap_err().code(), "SESSION_TAINTED");
        c.read(None, true, false, false, false, None).await.unwrap();
        tokio::time::sleep(Duration::from_millis(60)).await;
        c.act(&tap_at(10.0, 10.0)).await.unwrap();
    }

    #[tokio::test]
    async fn located_point_refused_after_foreground_change() {
        let tmp = tempfile::tempdir().unwrap();
        let mock = Arc::new(MockAndroidBackend::new());
        let c = client(mock.clone(), tmp.path());
        let (obs, _) = c.observe(&ObserveOptions { elements_mode: Some("none".into()), ..Default::default() }).await.unwrap();
        let id = obs["observation_id"].as_str().unwrap().to_string();
        mock.state.lock().unwrap().foreground_package = "com.kakao.talk".into();
        let pinned = AndroidAction { observation_id: Some(id), ..tap_at(100.0, 200.0) };
        assert_eq!(c.act(&pinned).await.unwrap_err().code(), "STALE_OBSERVATION");
    }
}

#[cfg(test)]
mod watch_tests {
    use super::*;

    #[test]
    fn tap_returns_changed_screen() {
        let ms = Duration::from_millis;
        // change at 250 ms, same twice -> settled
        let mut w = ChangeWatcher::new(1);
        assert_eq!(w.feed(2, ms(250)), WatchStep::Continue);
        assert_eq!(w.feed(3, ms(500)), WatchStep::Continue);
        assert_eq!(w.feed(3, ms(750)), WatchStep::Settled);
        assert!(w.changed && w.settled);
        // nothing changes for 2.5 s -> Unchanged
        let mut u = ChangeWatcher::new(7);
        assert_eq!(u.feed(7, ms(1000)), WatchStep::Continue);
        assert_eq!(u.feed(7, ms(2500)), WatchStep::Unchanged);
        // keeps changing -> gives up 5 s after the first change
        let mut g = ChangeWatcher::new(0);
        assert_eq!(g.feed(1, ms(300)), WatchStep::Continue);
        let mut k = 2u64;
        let mut t = 550u64;
        let mut last = WatchStep::Continue;
        while t < 6000 {
            last = g.feed(k, ms(t));
            if last != WatchStep::Continue { break; }
            k += 1;
            t += 250;
        }
        assert_eq!(last, WatchStep::GaveUp);
    }

    #[tokio::test]
    async fn tap_no_wait_skips_screen() {
        let tmp = tempfile::tempdir().unwrap();
        let c = AndroidClient::mock(true, false, false, None, Some(tmp.path()));
        let base = AndroidAction { action: "tap".into(), x: Some(10.0), y: Some(10.0), coord_space: Some("pixel".into()), ..Default::default() };
        let with = c.act(&base).await.unwrap();
        assert!(with.get("screen").is_some(), "{with}");
        let without = c.act(&AndroidAction { no_wait: true, ..base }).await.unwrap();
        assert!(without.get("screen").is_none(), "{without}");
    }
}

