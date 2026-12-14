//! Compile-time MCP tool catalog & parameter schemas for all 25 `android_*` tools.
//!
//! `resume` is intentionally omitted (strictly local terminal `OPERATOR_ONLY`).

use schemars::{JsonSchema, schema_for};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::schema_compat::{SchemaProfile, normalize_schema_for_profile};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct McpToolDefinition {
    pub name: String,
    pub description: String,
    #[serde(rename = "inputSchema")]
    pub input_schema: Value,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, JsonSchema)]
pub struct EmptySessionParams {
    /// Optional target Android device serial.
    pub serial: Option<String>,
    /// Private per-worker key for cooperative control_lock coordination.
    pub session_key: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, JsonSchema)]
pub struct DevicesParams {
    /// Include discovered Wireless Debugging mDNS services.
    pub include_mdns: Option<bool>,
    pub session_key: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, JsonSchema)]
pub struct DoctorParams {
    /// Run live device-side readiness checks (ADB, geometry, AX/helper DEX).
    pub device_checks: Option<bool>,
    pub serial: Option<String>,
    pub session_key: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, JsonSchema)]
pub struct ControlLockParams {
    /// Operation: status, acquire, release, or wait.
    pub operation: Option<String>,
    pub owner: Option<String>,
    pub reason: Option<String>,
    pub ttl: Option<u64>,
    pub auto_acquire: Option<bool>,
    pub end_keep_awake: Option<bool>,
    pub timeout: Option<f64>,
    pub interval: Option<f64>,
    pub session_key: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, JsonSchema)]
pub struct AppsParams {
    pub serial: Option<String>,
    pub query: Option<String>,
    pub include_system: Option<bool>,
    pub session_key: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, JsonSchema)]
pub struct RegionParam {
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, JsonSchema)]
pub struct ObserveParams {
    pub serial: Option<String>,
    /// Element extraction mode: auto, ax, vision, ocr, or none.
    pub elements_mode: Option<String>,
    /// OCR language code (e.g. eng, kor+eng).
    pub ocr_lang: Option<String>,
    pub som: Option<bool>,
    pub grid: Option<bool>,
    pub grid_step: Option<u32>,
    pub region: Option<RegionParam>,
    pub max_dim: Option<u32>,
    pub wait_stable: Option<bool>,
    pub stable_timeout: Option<f64>,
    pub stable_settle: Option<f64>,
    pub include_diff: Option<bool>,
    pub include_image: Option<bool>,
    pub image_format: Option<String>,
    pub image_quality: Option<u8>,
    pub point_coords: Option<bool>,
    /// Optional PNG path strictly confined inside private runtime dir.
    pub output_path: Option<String>,
    pub session_key: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, JsonSchema)]
pub struct ReadParams {
    pub serial: Option<String>,
    pub app_only: Option<bool>,
    pub interactive_only: Option<bool>,
    pub include_empty: Option<bool>,
    pub raw: Option<bool>,
    pub max_elements: Option<usize>,
    pub session_key: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, JsonSchema)]
pub struct ReadyParams {
    /// Also check the grounding model server (needed for locate / tapFind).
    pub grounding: Option<bool>,
    pub serial: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, JsonSchema)]
pub struct LocateParams {
    /// What to find, in plain words ("설정 검색 버튼", "blue OK button").
    pub instruction: String,
    pub serial: Option<String>,
    pub session_key: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, JsonSchema)]
pub struct FindParams {
    /// Cross-platform selector DSL (e.g. 'label~="Wi-Fi" role=toggle checked=true').
    pub selector: String,
    pub serial: Option<String>,
    pub include_empty: Option<bool>,
    pub limit: Option<usize>,
    pub unique: Option<bool>,
    pub session_key: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, JsonSchema)]
pub struct AxParams {
    pub serial: Option<String>,
    pub interactive_only: Option<bool>,
    pub max_elements: Option<usize>,
    pub session_key: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, JsonSchema)]
pub struct PushParams {
    pub local_path: String,
    pub remote_path: String,
    pub serial: Option<String>,
    pub session_key: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, JsonSchema)]
pub struct PullParams {
    pub remote_path: String,
    pub local_path: String,
    pub overwrite: Option<bool>,
    pub serial: Option<String>,
    pub session_key: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, JsonSchema)]
pub struct ActParams {
    /// Action: tap, double_tap, long_press, fill, swipe, drag, scroll, type_text, press_key, press_button, home, back, rotate, launch_app, terminate_app, push_file.
    pub action: String,
    /// Natural-language target ("파란색 확인 버튼") located with the local UI-Venus model; use when the element is not in the AX tree (canvas, games, WebView). Also checked by the risky-label gate.
    pub find: Option<String>,
    /// Idempotency key: if a previous call with this id succeeded, the action is not repeated (safe retries).
    pub request_id: Option<String>,
    pub serial: Option<String>,
    pub x: Option<f64>,
    pub y: Option<f64>,
    pub x2: Option<f64>,
    pub y2: Option<f64>,
    pub coord_space: Option<String>,
    #[serde(rename = "ref")]
    pub element_ref: Option<String>,
    pub selector: Option<String>,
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
    /// launch_app by intent action — only `android.settings.*` (e.g. android.settings.DEVICE_INFO_SETTINGS).
    pub intent_action: Option<String>,
    pub kill_existing: Option<bool>,
    pub type_method: Option<String>,
    pub clear: Option<bool>,
    pub submit: Option<bool>,
    pub verify: Option<bool>,
    pub until: Option<String>,
    pub max_steps: Option<usize>,
    pub observation_id: Option<String>,
    pub confirm_risky: Option<bool>,
    pub call_guard: Option<bool>,
    pub banner_guard: Option<bool>,
    /// Taps return the changed screen by default; true returns right after the tap.
    pub no_wait: Option<bool>,
    pub observe_after: Option<bool>,
    pub observe_delay: Option<f64>,
    pub som: Option<bool>,
    pub session_key: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, JsonSchema)]
pub struct BatchStepSchema {
    pub action: String,
    pub selector: Option<String>,
    pub text: Option<String>,
    pub direction: Option<String>,
    pub duration: Option<f64>,
    pub package: Option<String>,
    pub kill_existing: Option<bool>,
    pub key: Option<String>,
    pub clear: Option<bool>,
    pub submit: Option<bool>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, JsonSchema)]
pub struct BatchParams {
    pub steps: Vec<BatchStepSchema>,
    pub args: Option<Map<String, Value>>,
    pub stop_on_error: Option<bool>,
    pub observe_after: Option<bool>,
    pub som: Option<bool>,
    pub serial: Option<String>,
    pub session_key: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, JsonSchema)]
pub struct PauseParams {
    pub reason: Option<String>,
    /// Emergency stop: also stop screen recording, restore stay-awake, and require a fresh read/observe after resume.
    pub emergency: Option<bool>,
    pub session_key: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, JsonSchema)]
pub struct WaitParams {
    pub serial: Option<String>,
    pub text: Option<String>,
    pub gone_text: Option<String>,
    pub selector: Option<String>,
    pub screen_changed: Option<bool>,
    pub since_observation_id: Option<String>,
    pub timeout: Option<f64>,
    pub interval: Option<f64>,
    pub session_key: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, JsonSchema)]
pub struct WaitAuthParams {
    pub serial: Option<String>,
    pub until_unlocked: Option<bool>,
    pub timeout: Option<f64>,
    pub interval: Option<f64>,
    pub settle: Option<f64>,
    pub session_key: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, JsonSchema)]
pub struct WaitReadyParams {
    pub serial: Option<String>,
    pub wait_lock: Option<bool>,
    pub wait_unlocked: Option<bool>,
    pub wait_unpaused: Option<bool>,
    pub avoid_sensitive_apps: Option<bool>,
    pub gone_package: Option<String>,
    pub gone_packages: Option<Vec<String>>,
    pub auto_acquire: Option<bool>,
    pub owner: Option<String>,
    pub reason: Option<String>,
    pub ttl: Option<u64>,
    pub timeout: Option<f64>,
    pub interval: Option<f64>,
    pub session_key: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, JsonSchema)]
pub struct LogcatParams {
    /// Action: start, read, stop, or status.
    pub action: String,
    pub serial: Option<String>,
    pub pid: Option<u32>,
    pub tags: Option<Vec<String>>,
    pub level: Option<String>,
    pub grep: Option<String>,
    pub after: Option<u64>,
    pub max: Option<usize>,
    pub output_path: Option<String>,
    pub session_key: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, JsonSchema)]
pub struct RecordParams {
    /// Action: start, stop, or status.
    pub action: String,
    pub serial: Option<String>,
    pub output_path: Option<String>,
    pub max_seconds: Option<f64>,
    pub session_key: Option<String>,
}

pub const CODE_MODE_INSTRUCTIONS: &str = "agent-galaxy controls a real Android phone. CODE MODE FIRST: for any task with 2 or more steps (open app, wait, scroll, tap, verify...), do NOT drive it step by step with act/observe (each round trip adds model latency). Instead: (1) optionally observe once to design, (2) check saved workflows with script{list_only:true} - run a matching one by name, or open the closest one with script{show} and adapt it as the reference, (3) write the whole flow as one QuickJS script using the android.* SDK (status, read, find, locate, tapFind, tap, type, swipe, openUri, sleep), polling read() for readiness and recording per-step timings, (4) run it with the script tool and read only the returned JSON, (5) on failure fix the failing step and rerun the script; pass save:<name> so the first verified:true run is stored in the vault for reuse. Use single act/observe calls only for one-off actions or inspection. Never set confirm_risky without explicit owner approval.";

#[derive(Debug, Clone, Default, Serialize, Deserialize, JsonSchema)]
pub struct ScriptParams {
    /// Inline QuickJS automation script (`android.*` / `phone.*` global SDK).
    pub code: Option<String>,
    /// Named built-in or user saved script to run (vault ~/.config/agent-galaxy/workflows wins over built-ins).
    pub name: Option<String>,
    /// Path to a workflow .js file to run.
    pub file: Option<String>,
    /// Run `code` (or `file`) and save it into the vault under this name if the result is verified:true.
    pub save: Option<String>,
    /// List available scripts only.
    pub list_only: Option<bool>,
    /// Show source of a named script.
    pub show: Option<String>,
    pub args: Option<Map<String, Value>>,
    pub timeout_s: Option<f64>,
    pub memory_mb: Option<usize>,
    pub session_key: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, JsonSchema)]
pub struct DndParams {
    /// Action: status, on, off, priority, alarms, or none.
    pub action: String,
    pub serial: Option<String>,
    pub session_key: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, JsonSchema)]
pub struct ConnectParams {
    /// Action: list, connect, disconnect, remove, or pair.
    pub action: Option<String>,
    pub target: Option<String>,
    pub pairing_code: Option<String>,
    pub session_key: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, JsonSchema)]
pub struct DiagnoseParams {
    pub device_checks: Option<bool>,
    pub output_path: Option<String>,
    pub serial: Option<String>,
    pub session_key: Option<String>,
}

fn schema_of<T: JsonSchema>(profile: SchemaProfile) -> Value {
    let raw = serde_json::to_value(schema_for!(T))
        .unwrap_or_else(|_| serde_json::json!({ "type": "object" }));
    normalize_schema_for_profile(&raw, profile)
}

/// Build all 25 MCP tool definitions with `prefix` (`"android_"` default or `"phone_"`).
pub fn build_tool_definitions_for_profile(
    prefix: &str,
    control_enabled: bool,
    profile: SchemaProfile,
) -> Vec<McpToolDefinition> {
    let ctrl_note = if control_enabled {
        "Control is ENABLED for this session."
    } else {
        "READ-ONLY session: mutating calls fail closed with CONTROL_DISABLED."
    };

    let t = |suffix: &str, desc: String, schema: Value| McpToolDefinition {
        name: format!("{prefix}{suffix}"),
        description: desc,
        input_schema: schema,
    };

    vec![
        t("devices", "List connected USB / Wireless ADB Android devices and optional mDNS services.".into(), schema_of::<DevicesParams>(profile)),
        t("capabilities", "Inspect active Rust Android bridge capabilities (embedded MIT helper DEX, scrcpy, OCR/Vision, safety gates).".into(), schema_of::<EmptySessionParams>(profile)),
        t("status", "Inspect Android device status, display geometry, foreground app, auth/call/banner, and FLAG_SECURE state.".into(), schema_of::<EmptySessionParams>(profile)),
        t("control_lock", "Inspect, acquire, release, or event-driven FIFO wait for exclusive device control lock.".into(), schema_of::<ControlLockParams>(profile)),
        t("apps", "List installed Android packages (read-only).".into(), schema_of::<AppsParams>(profile)),
        t("icons", "Read foreground launcher/app icon layout from Accessibility tree.".into(), schema_of::<EmptySessionParams>(profile)),
        t("ax", "Read Accessibility tree elements of the foreground Android app.".into(), schema_of::<AxParams>(profile)),
        t("push", format!("Push a local file onto Android under /data/local/tmp/ or /sdcard/Download/. ({ctrl_note})"), schema_of::<PushParams>(profile)),
        t("pull", "Pull a remote Android file to a local 0600 file (read-only).".into(), schema_of::<PullParams>(profile)),
        t("observe", "Capture Android screen PNG + @e1..@eN elements (Helper DEX AX / Vision / OCR fallback) with optional Cobalt #3A5CFF SoM badges and inline JPEG.".into(), schema_of::<ObserveParams>(profile)),
        t("act", format!("Single step only (for 2+ steps use `script`). Perform an Android input or app action (tap, swipe, scroll, IME-safe Korean type_text, fill, press_key, launch_app, terminate_app). ({ctrl_note})"), schema_of::<ActParams>(profile)),
        t("batch", format!("Fixed unconditional sequence only (prefer `script` when steps need waits or checks). Execute a sequence of Android actions/sleeps/observes with {{{{arg}}}} expansion (halts immediately on outcome=unknown). ({ctrl_note})"), schema_of::<BatchParams>(profile)),
        t("pause", "Pause AI mutations for human takeover (reads remain live; resume is local operator terminal ONLY).".into(), schema_of::<PauseParams>(profile)),
        t("wait", "Poll until text/selector/screen-change postcondition matches or timeout expires.".into(), schema_of::<WaitParams>(profile)),
        t("wait_auth", "Hand off Keyguard, BiometricPrompt, or FLAG_SECURE screen to human owner and wait for completion.".into(), schema_of::<WaitAuthParams>(profile)),
        t("wait_ready", "Zero-screenshot readiness wait: waits until control_lock is free, unlocked, unpaused, and outside sensitive/financial apps.".into(), schema_of::<WaitReadyParams>(profile)),
        t("doctor", "Run host prerequisites and optional Android device readiness diagnostics (including UIAUTOMATION_CONFLICT detection).".into(), schema_of::<DoctorParams>(profile)),
        t("read", "Read normalized Android Accessibility tree (embedded MIT helper DEX -> uiautomator fallback; passwords redacted).".into(), schema_of::<ReadParams>(profile)),
        t("find", "Find Android Accessibility elements matching a cross-platform selector DSL query.".into(), schema_of::<FindParams>(profile)),
        t("ready", "Call first: may the agent act on the phone now? Returns ready, blockers[{code, human_action}] (LOCKED, SCREEN_OFF, NO_DEVICE, PAUSED, GROUNDING_DOWN) and warnings (NOT_CHARGING, STAY_AWAKE_OFF, PORT_NOT_FIXED). If not ready, tell the human the one human_action and stop.".into(), schema_of::<ReadyParams>(profile)),
        t("locate", "Read-only: locate a described element on the current screen with the local UI-Venus model (no OCR). Returns pixel x,y and the AX element there. Needs `agent-galaxy grounding serve`.".into(), schema_of::<LocateParams>(profile)),
        t("logcat", "Start, cursor-read, inspect, or stop the resident Android logcat ring buffer.".into(), schema_of::<LogcatParams>(profile)),
        t("record", "Record the Android screen to an owner-only 0600 MP4 file (start, stop, status).".into(), schema_of::<RecordParams>(profile)),
        t("script", format!("PREFERRED for any task with 2+ steps: write the whole flow as one QuickJS script and run it in one call instead of calling act/observe step by step. SDK `android.*`: status, read({{app_only}}), find(sel), observe, screenshot(path), locate(desc), tapFind(desc,{{confirm_risky}}), tap(sel|{{ref|x,y}}), type, swipe(dir), scroll, key, back, home, launch(pkg), openUri(uri), sleep(ms), log; `args` = args JSON; poll read() for readiness instead of fixed sleeps; return a JSON result with per-step timings. List saved workflows with list_only. ({ctrl_note})"), schema_of::<ScriptParams>(profile)),
        t("dnd", format!("Inspect or switch Android Do Not Disturb (restores prior zen_mode; reports DND_UNSUPPORTED honestly on Android 8-9). ({ctrl_note})"), schema_of::<DndParams>(profile)),
        t("connect", "List, connect, disconnect, remove, or pair Wireless Debugging Android endpoints.".into(), schema_of::<ConnectParams>(profile)),
        t("diagnose", "Collect a secret-redacted 0600 diagnostic JSON bundle inside the private runtime directory.".into(), schema_of::<DiagnoseParams>(profile)),
    ]
}

pub fn filter_tools(
    all: Vec<McpToolDefinition>,
    allowlist: Option<&[String]>,
) -> Vec<McpToolDefinition> {
    let Some(list) = allowlist else {
        return all;
    };
    if list.is_empty() {
        return all;
    }
    all.into_iter()
        .filter(|tool| {
            list.iter().any(|allowed| {
                let a = allowed.trim();
                tool.name.eq_ignore_ascii_case(a)
                    || tool
                        .name
                        .strip_prefix("android_")
                        .or_else(|| tool.name.strip_prefix("phone_"))
                        .is_some_and(|s| s.eq_ignore_ascii_case(a))
            })
        })
        .collect()
}
