//! Embedded QuickJS (`rquickjs`) Code Mode runtime for `android_script`.
//!
//! Exposes both `android` and `phone` (cross-platform parity alias) global SDK objects:
//! `status()`, `observe()`, `read()`, `find()`, `tap()`, `type()`, `swipe()`, `scroll()`,
//! `key()`, `button()`, `home()`, `back()`, `launch()`, `sleep()`, `log()`.

use std::sync::Arc;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::error::{CoreError, CoreResult};
use crate::service::{AndroidAction, AndroidClient, ObserveOptions};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SavedScript {
    pub name: String,
    pub description: String,
    pub source: String,
    pub builtin: bool,
    /// Pass/fail record on this machine (`<vault>/<name>.stats.json`), absent until the workflow has run by name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stats: Option<ScriptStats>,
}

/// Workflows that were verified on a real phone and ship inside the binary, so every install can run them by
/// name and agents can read them (`script --show`) as references when writing a new flow.
/// Each one passed `verified:true` on a Galaxy A53 (Android 16 / One UI 8) on 2026-12-11.
const EMBEDDED_WORKFLOWS: &[(&str, &str)] = &[
    ("youtube-search", include_str!("../../../workflows/youtube-search.js")),
    ("chrome-search", include_str!("../../../workflows/chrome-search.js")),
    ("playstore-search", include_str!("../../../workflows/playstore-search.js")),
    ("open-app", include_str!("../../../workflows/open-app.js")),
    ("settings-battery", include_str!("../../../workflows/settings-battery.js")),
    ("settings-android-version", include_str!("../../../workflows/settings-android-version.js")),
    ("stopwatch", include_str!("../../../workflows/stopwatch.js")),
    ("clock-world-list", include_str!("../../../workflows/clock-world-list.js")),
];

/// Built-in saved scripts shipped inside the binary.
pub fn builtin_scripts() -> Vec<SavedScript> {
    let mut v = builtin_basics();
    for (name, src) in EMBEDDED_WORKFLOWS {
        v.push(SavedScript {
            name: (*name).into(),
            description: first_line_description(src, std::path::Path::new(&format!("workflows/{name}.js"))),
            source: (*src).into(),
            builtin: true,
            stats: None,
        });
    }
    v
}

fn builtin_basics() -> Vec<SavedScript> {
    vec![
        SavedScript {
            name: "device-info".into(),
            description: "Read the connected Android device version, API level, and screen geometry.".into(),
            source: r#"
const st = android.status();
({ serial: st.serial, model: st.model, android_version: st.android_version, api_level: st.api_level, locked: st.locked });
"#
            .trim()
            .into(),
            builtin: true,
            stats: None,
        },
        SavedScript {
            name: "screen-summary".into(),
            description: "Read the foreground Accessibility tree and return top labels.".into(),
            source: r#"
const r = android.read({ app_only: true });
const labels = (r.elements || [])
  .filter(e => e.label)
  .slice(0, args.limit || 20)
  .map(e => ({ ref: e.ref, role: e.role, label: e.label }));
({ foreground_package: r.foreground_package, count: r.count, labels });
"#
            .trim()
            .into(),
            builtin: true,
            stats: None,
        },
        SavedScript {
            name: "tap-label".into(),
            description: "Find and tap an element matching args.label.".into(),
            source: r#"
if (!args.label) { throw new Error("args.label is required"); }
android.tap({ selector: args.label, observe_after: !!args.observe_after });
"#
            .trim()
            .into(),
            builtin: true,
            stats: None,
        },
    ]
}

/// Workflow vault: `$AGENT_GALAXY_WORKFLOWS_DIR` or `~/.config/agent-galaxy/workflows` (all platforms).
pub const WORKFLOWS_DIR_ENV: &str = "AGENT_GALAXY_WORKFLOWS_DIR";

pub fn workflows_dir() -> std::path::PathBuf {
    if let Ok(d) = std::env::var(WORKFLOWS_DIR_ENV) {
        if !d.trim().is_empty() {
            return std::path::PathBuf::from(d);
        }
    }
    dirs::home_dir().unwrap_or_default().join(".config").join("agent-galaxy").join("workflows")
}

/// Pre-vault location (`dirs::config_dir()/agent-galaxy/scripts`, i.e. `~/Library/Application Support/…` on macOS). Read-only compat.
pub fn legacy_scripts_dir() -> Option<std::path::PathBuf> {
    dirs::config_dir().map(|c| c.join("agent-galaxy").join("scripts"))
}

/// Description from the first comment line (`// …`, `/* … */`, optional `@description`), like iphone-cli
/// (MIT, `src/script.rs:48-56`); falls back to the file path.
pub fn first_line_description(source: &str, path: &std::path::Path) -> String {
    let first = source.lines().map(str::trim).find(|l| !l.is_empty()).unwrap_or("");
    let body = first
        .strip_prefix("//")
        .or_else(|| first.strip_prefix("/*").map(|r| r.trim_end_matches("*/")))
        .map(|t| t.trim().trim_start_matches("@description").trim().to_string())
        .filter(|t| !t.is_empty());
    body.unwrap_or_else(|| format!("User script ({})", path.display()))
}

fn scripts_in(dir: &std::path::Path) -> Vec<SavedScript> {
    let mut out = Vec::new();
    if let Ok(rd) = std::fs::read_dir(dir) {
        let mut paths: Vec<_> = rd.flatten().map(|e| e.path()).filter(|p| p.extension().and_then(|s| s.to_str()) == Some("js")).collect();
        paths.sort();
        for p in paths {
            if let (Some(stem), Ok(source)) = (p.file_stem().and_then(|s| s.to_str()), std::fs::read_to_string(&p)) {
                out.push(SavedScript {
                    name: stem.to_string(),
                    description: first_line_description(&source, &p),
                    source,
                    builtin: false,
                    stats: read_stats_in(dir, stem),
                });
            }
        }
    }
    out
}

/// User scripts first (vault, then legacy), then built-ins not shadowed by a user script of the same name —
/// so `--name device-info` runs the user's file (iphone-cli does the same, `src/script.rs:57-79`).
pub fn list_scripts_in(dirs_in_order: &[std::path::PathBuf]) -> Vec<SavedScript> {
    let mut all: Vec<SavedScript> = Vec::new();
    for d in dirs_in_order {
        for s in scripts_in(d) {
            if !all.iter().any(|x| x.name.eq_ignore_ascii_case(&s.name)) {
                all.push(s);
            }
        }
    }
    for mut b in builtin_scripts() {
        if !all.iter().any(|x| x.name.eq_ignore_ascii_case(&b.name)) {
            b.stats = dirs_in_order.first().and_then(|d| read_stats_in(d, &b.name));
            all.push(b);
        }
    }
    all
}

fn default_dirs() -> Vec<std::path::PathBuf> {
    let mut v = vec![workflows_dir()];
    if let Some(l) = legacy_scripts_dir() {
        v.push(l);
    }
    v
}

/// List user (vault + legacy) and built-in scripts.
pub fn list_scripts() -> Vec<SavedScript> {
    list_scripts_in(&default_dirs())
}

pub fn find_script_in(dirs_in_order: &[std::path::PathBuf], name: &str) -> Option<SavedScript> {
    list_scripts_in(dirs_in_order)
        .into_iter()
        .find(|s| s.name.eq_ignore_ascii_case(name.trim()))
}

pub fn find_script(name: &str) -> Option<SavedScript> {
    find_script_in(&default_dirs(), name)
}

/// Read a workflow file for `script --file`.
pub fn load_script_file(path: &std::path::Path) -> CoreResult<String> {
    std::fs::read_to_string(path)
        .map_err(|e| CoreError::coded("SCRIPT_NOT_FOUND", format!("Cannot read {}: {e}", path.display())))
}

/// Save `source` as `<dir>/<name>.js` (name: letters, digits, `-`, `_`).
pub fn save_script_in(dir: &std::path::Path, name: &str, source: &str) -> CoreResult<std::path::PathBuf> {
    let n = name.trim();
    if n.is_empty() || !n.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_') {
        return Err(CoreError::coded("INVALID_PARAMS", format!("workflow name must be letters, digits, - or _ (got {name:?})")));
    }
    std::fs::create_dir_all(dir)?;
    let path = dir.join(format!("{n}.js"));
    std::fs::write(&path, source)?;
    Ok(path)
}

pub fn save_script(name: &str, source: &str) -> CoreResult<std::path::PathBuf> {
    save_script_in(&workflows_dir(), name, source)
}

/// How a workflow has done on this machine; kept next to the vault file as `<name>.stats.json`.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct ScriptStats {
    pub verified_runs: u64,
    pub failed_runs: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_verified_at: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_run_at: Option<String>,
}

fn stats_path(dir: &std::path::Path, name: &str) -> std::path::PathBuf {
    dir.join(format!("{}.stats.json", name.trim()))
}

pub fn read_stats_in(dir: &std::path::Path, name: &str) -> Option<ScriptStats> {
    serde_json::from_str(&std::fs::read_to_string(stats_path(dir, name)).ok()?).ok()
}

/// Count one run of a named workflow (verified or not).
pub fn record_run_in(dir: &std::path::Path, name: &str, verified: bool) -> CoreResult<ScriptStats> {
    let n = name.trim();
    if n.is_empty() || !n.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_') {
        return Err(CoreError::coded("INVALID_PARAMS", format!("workflow name must be letters, digits, - or _ (got {name:?})")));
    }
    let mut s = read_stats_in(dir, n).unwrap_or_default();
    let now = chrono::Local::now().format("%Y-%m-%d %H:%M").to_string();
    if verified {
        s.verified_runs += 1;
        s.last_verified_at = Some(now.clone());
    } else {
        s.failed_runs += 1;
    }
    s.last_run_at = Some(now);
    std::fs::create_dir_all(dir)?;
    std::fs::write(stats_path(dir, n), serde_json::to_string_pretty(&s)?)?;
    Ok(s)
}

/// The result object said `verified: true`.
pub fn result_verified(value: &Value) -> bool {
    value.get("verified") == Some(&Value::Bool(true))
}

/// Vault bookkeeping after a run (owner decision 2026-12-11: save on the first verified run).
/// - `save`: store the source under that name only if this run is verified, and count the run.
/// - otherwise a run by `name` counts as a pass or a fail for that workflow.
/// Returns what happened, for the caller to attach to the result as `vault`.
pub fn vault_after_run_in(
    dir: &std::path::Path,
    save: Option<&str>,
    ran_name: Option<&str>,
    source: &str,
    res: &ScriptRunResult,
) -> Option<Value> {
    let verified = res.ok && result_verified(&res.value);
    if let Some(name) = save {
        if !verified {
            return Some(serde_json::json!({ "saved": false, "name": name,
                "reason": "NOT_VERIFIED: only a run that returns verified:true is saved; fix the flow and run again" }));
        }
        return Some(match save_script_in(dir, name, source).and_then(|p| Ok((p, record_run_in(dir, name, true)?))) {
            Ok((path, stats)) => serde_json::json!({ "saved": true, "name": name, "path": path.display().to_string(), "stats": stats }),
            Err(e) => serde_json::json!({ "saved": false, "name": name, "reason": e.to_string() }),
        });
    }
    let name = ran_name?;
    record_run_in(dir, name, verified).ok().map(|stats| serde_json::json!({ "name": name, "stats": stats }))
}

/// Cache key for `tapFind`: instruction + foreground package + screen layout. Digits are dropped from labels so
/// changing numbers (a running stopwatch, a clock) do not break the match; any other label or bound change does.
pub fn layout_key(instruction: &str, read: &Value) -> String {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    read.get("foreground_package").and_then(Value::as_str).unwrap_or("").hash(&mut h);
    for e in read.get("elements").and_then(Value::as_array).into_iter().flatten() {
        let label: String = e.get("label").and_then(Value::as_str).unwrap_or("").chars().filter(|c| !c.is_ascii_digit()).collect();
        label.hash(&mut h);
        if let Some(b) = e.get("bounds") {
            for k in ["x", "y", "width", "height"] {
                b.get(k).and_then(Value::as_i64).unwrap_or(-1).hash(&mut h);
            }
        }
    }
    format!("{}|{:016x}", instruction.trim(), h.finish())
}

fn tapfind_cache_path(rt: &std::path::Path) -> std::path::PathBuf {
    rt.join("tapfind-cache.json")
}

pub fn tapfind_cache_get(rt: &std::path::Path, key: &str) -> Option<Value> {
    let m: Map<String, Value> = serde_json::from_str(&std::fs::read_to_string(tapfind_cache_path(rt)).ok()?).ok()?;
    let v = m.get(key)?;
    (v.get("x")?.is_number() && v.get("y")?.is_number()).then(|| v.clone())
}

pub fn tapfind_cache_remove(rt: &std::path::Path, key: &str) {
    let p = tapfind_cache_path(rt);
    let mut m: Map<String, Value> = std::fs::read_to_string(&p).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default();
    if m.remove(key).is_some() {
        let _ = std::fs::write(&p, serde_json::to_string(&m).unwrap_or_default());
    }
}

pub fn tapfind_cache_put(rt: &std::path::Path, key: &str, loc: &Value) {
    let p = tapfind_cache_path(rt);
    let mut m: Map<String, Value> = std::fs::read_to_string(&p).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default();
    if m.len() > 500 {
        m.clear(); // keep the file small; entries are cheap to rebuild
    }
    let mut v = loc.clone();
    if let Value::Object(o) = &mut v {
        o.remove("ms");
    }
    m.insert(key.to_string(), v);
    let _ = std::fs::write(&p, serde_json::to_string(&m).unwrap_or_default());
}

#[derive(Debug, Clone, Default)]
pub struct ScriptRunOptions {
    pub args: Map<String, Value>,
    pub timeout_s: Option<f64>,
    pub memory_mb: Option<usize>,
    pub session_key: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ScriptRunResult {
    pub ok: bool,
    pub value: Value,
    pub logs: Vec<String>,
    pub elapsed_ms: u64,
    /// `UNVERIFIED_RESULT` when the workflow's result object has no `verified` field — the agent must not
    /// report success without checking the success signal itself.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub warnings: Vec<String>,
    /// Vault bookkeeping for this run (saved on first verified run, pass/fail counts) — see `vault_after_run_in`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub vault: Option<Value>,
}

/// Workflows should return `{ ok, verified, evidence, steps }`; flag results that never said whether they checked.
pub fn result_warnings(value: &Value) -> Vec<String> {
    match value {
        Value::Object(m) if m.contains_key("verified") => Vec::new(),
        Value::Object(_) => vec!["UNVERIFIED_RESULT".into()],
        _ => Vec::new(),
    }
}

#[cfg(feature = "scripting")]
pub async fn run_script(
    client: Arc<AndroidClient>,
    code: String,
    opts: ScriptRunOptions,
) -> CoreResult<ScriptRunResult> {
    let handle = tokio::runtime::Handle::current();
    tokio::task::spawn_blocking(move || run_script_blocking(client, &code, opts, handle))
        .await
        .map_err(|e| CoreError::coded("SCRIPT_PANIC", format!("script task failed: {e}")))?
}

#[cfg(feature = "scripting")]
fn run_script_blocking(
    client: Arc<AndroidClient>,
    code: &str,
    opts: ScriptRunOptions,
    handle: tokio::runtime::Handle,
) -> CoreResult<ScriptRunResult> {
    use rquickjs::{Context, Function, Object, Runtime};
    use std::sync::Mutex;

    let started = Instant::now();
    let timeout = Duration::from_secs_f64(opts.timeout_s.unwrap_or(30.0).clamp(0.1, 300.0));
    let mem_bytes = opts.memory_mb.unwrap_or(64).clamp(4, 512) * 1024 * 1024;

    let rt = Runtime::new().map_err(|e| {
        CoreError::coded("SCRIPT_INIT", format!("QuickJS runtime init failed: {e}"))
    })?;
    rt.set_memory_limit(mem_bytes);
    let deadline = Instant::now() + timeout;
    rt.set_interrupt_handler(Some(Box::new(move || Instant::now() > deadline)));

    let ctx = Context::full(&rt).map_err(|e| {
        CoreError::coded("SCRIPT_INIT", format!("QuickJS context init failed: {e}"))
    })?;

    let logs: Arc<Mutex<Vec<String>>> = Arc::new(Mutex::new(Vec::new()));
    let session_key = opts.session_key.clone();

    let eval_result: CoreResult<Value> = ctx.with(|ctx| {
        let globals = ctx.globals();
        let args_json =
            serde_json::to_string(&Value::Object(opts.args)).unwrap_or_else(|_| "{}".to_string());
        let args_val: rquickjs::Value<'_> = ctx
            .json_parse(args_json.as_bytes())
            .map_err(|e| CoreError::coded("SCRIPT_ARGS", e.to_string()))?;
        globals
            .set("args", args_val)
            .map_err(|e| CoreError::coded("SCRIPT_INIT", e.to_string()))?;

        let client_cb = Arc::clone(&client);
        let logs_cb = Arc::clone(&logs);
        let handle_cb = handle.clone();
        let sk_cb = session_key.clone();

        let host_call = Function::new(ctx.clone(), move |method: String, raw_json: String| -> String {
            let parsed: Value = serde_json::from_str(&raw_json).unwrap_or(Value::Null);
            let res: CoreResult<Value> = match method.as_str() {
                "log" => {
                    let msg = parsed
                        .as_str()
                        .map(ToString::to_string)
                        .unwrap_or_else(|| parsed.to_string());
                    logs_cb.lock().unwrap().push(msg);
                    Ok(Value::Null)
                }
                "sleep" => {
                    let ms = parsed.as_u64().unwrap_or(100).min(30_000);
                    std::thread::sleep(Duration::from_millis(ms));
                    Ok(Value::Bool(true))
                }
                "status" => handle_cb.block_on(client_cb.status(None, sk_cb.as_deref())),
                "ready" => {
                    let g = parsed.get("grounding").and_then(Value::as_bool).unwrap_or(false);
                    handle_cb.block_on(client_cb.ready(None, g))
                }
                "observe" => {
                    let mut o: ObserveOptions = serde_json::from_value(parsed).unwrap_or_default();
                    o.include_image = false;
                    handle_cb
                        .block_on(client_cb.observe(&o))
                        .map(|(obs, _)| obs)
                }
                "read" => {
                    let app_only = parsed.get("app_only").and_then(Value::as_bool).unwrap_or(false);
                    let inter = parsed.get("interactive_only").and_then(Value::as_bool).unwrap_or(false);
                    handle_cb.block_on(client_cb.read(None, app_only, inter, false, false, Some(1500)))
                }
                "find" => {
                    let sel = parsed.get("selector").unwrap_or(&parsed);
                    handle_cb.block_on(client_cb.find(sel, None, false, None, false))
                }
                "locate" => {
                    let instr = parsed.get("instruction").and_then(Value::as_str).unwrap_or_default().to_string();
                    let rt = client_cb.runtime_dir().to_path_buf();
                    handle_cb.block_on(crate::grounding::locate_on_device(&client_cb, None, &rt, &instr))
                }
                "locate_many" => {
                    let list: Vec<String> = parsed
                        .get("instructions")
                        .and_then(Value::as_array)
                        .map(|a| a.iter().filter_map(|v| v.as_str().map(str::to_string)).collect())
                        .unwrap_or_default();
                    let rt = client_cb.runtime_dir().to_path_buf();
                    handle_cb.block_on(crate::grounding::locate_many_on_device(&client_cb, None, &rt, &list))
                }
                "tap_find" => {
                    let instr = parsed.get("instruction").and_then(Value::as_str).unwrap_or_default().to_string();
                    let rt = client_cb.runtime_dir().to_path_buf();
                    handle_cb.block_on(async {
                        // Coordinate cache: the same instruction on the same screen layout (package + labels with
                        // digits stripped + bounds) reuses the point instead of asking the grounding model again.
                        let use_cache = parsed.get("cache").and_then(Value::as_bool).unwrap_or(true);
                        let key = if use_cache {
                            client_cb.read(None, true, false, false, false, Some(1500)).await.ok()
                                .map(|r| layout_key(&instr, &r))
                        } else { None };
                        let cached = key.as_deref().and_then(|k| tapfind_cache_get(&rt, k));
                        let from_cache = cached.is_some();
                        let loc = match cached {
                            Some(v) => v,
                            None => crate::grounding::locate_on_device(&client_cb, None, &rt, &instr).await?,
                        };
                        let act = AndroidAction {
                            action: "tap".into(),
                            x: loc["x"].as_f64(),
                            y: loc["y"].as_f64(),
                            coord_space: Some("pixel".into()),
                            label: Some(crate::grounding::gate_label(&instr, &loc)),
                            confirm_risky: parsed.get("confirm_risky").and_then(Value::as_bool).unwrap_or(false),
                            no_wait: parsed.get("no_wait").and_then(Value::as_bool).unwrap_or(true),
                            session_key: sk_cb.clone(),
                            ..Default::default()
                        };
                        let mut res = client_cb.act(&act).await?;
                        let mut loc = loc;
                        let mut from_cache = from_cache;
                        // A remembered point must still work: if the screen layout did not change after the tap,
                        // forget it, ask the model again and tap the fresh point (2026-12-14: a point found while a
                        // YouTube PiP window covered the button kept missing).
                        if let (Some(k), true) = (key.as_deref(), from_cache) {
                            tokio::time::sleep(std::time::Duration::from_millis(350)).await;
                            let after = client_cb.read(None, true, false, false, false, Some(1500)).await.ok().map(|r| layout_key(&instr, &r));
                            if after.as_deref() == Some(k) {
                                tapfind_cache_remove(&rt, k);
                                loc = crate::grounding::locate_on_device(&client_cb, None, &rt, &instr).await?;
                                let retry = AndroidAction {
                                    x: loc["x"].as_f64(),
                                    y: loc["y"].as_f64(),
                                    label: Some(crate::grounding::gate_label(&instr, &loc)),
                                    ..act.clone()
                                };
                                res = client_cb.act(&retry).await?;
                                from_cache = false;
                            }
                        }
                        if let (Some(k), false) = (key.as_deref(), from_cache) {
                            tapfind_cache_put(&rt, k, &loc);
                        }
                        if let Value::Object(m) = &mut res {
                            m.insert("grounding".into(), loc);
                            m.insert("cached".into(), Value::Bool(from_cache));
                        }
                        Ok::<Value, CoreError>(res)
                    })
                }
                "act" => {
                    // Scripts poll for their own next screen, so the post-tap change wait (~2.5 s per tap on
                    // an A53, 2026-12-09) is pure overhead here; a script can still ask with `no_wait: false`.
                    let mut parsed = parsed;
                    if let Value::Object(m) = &mut parsed {
                        m.entry("no_wait").or_insert(Value::Bool(true));
                    }
                    let mut act: AndroidAction = match serde_json::from_value(parsed) {
                        Ok(a) => a,
                        Err(e) => return serde_json::json!({ "__err": e.to_string() }).to_string(),
                    };
                    if act.session_key.is_none() {
                        act.session_key = sk_cb.clone();
                    }
                    handle_cb.block_on(client_cb.act(&act))
                }
                other => Err(CoreError::coded(
                    "UNKNOWN_HOST_CALL",
                    format!("unknown host call {other}"),
                )),
            };
            match res {
                Ok(val) => serde_json::json!({ "__ok": val }).to_string(),
                Err(err) => serde_json::json!({ "__err": err.to_string() }).to_string(),
            }
        })
        .map_err(|e| CoreError::coded("SCRIPT_INIT", e.to_string()))?;

        globals
            .set("__host_call", host_call)
            .map_err(|e| CoreError::coded("SCRIPT_INIT", e.to_string()))?;

        let shim = r#"
        function __unwrap(raw) {
            const parsed = JSON.parse(raw);
            if (Object.prototype.hasOwnProperty.call(parsed, "__err")) {
                throw new Error(parsed.__err);
            }
            return parsed.__ok;
        }
        const __sdk = {
            status() { return __unwrap(__host_call("status", "{}")); },
            // Readiness: { ready, blockers[{code,human_action}], warnings, items }. {throw:true} raises on blockers.
            ready(opts) {
                const o = opts || {};
                const r = __unwrap(__host_call("ready", JSON.stringify({ grounding: !!o.grounding })));
                if (o.throw && !r.ready) { throw new Error("NOT_READY: " + r.blockers.map(b => b.code + " — " + b.human_action).join("; ")); }
                return r;
            },
            observe(opts) { return __unwrap(__host_call("observe", JSON.stringify(opts || {}))); },
            read(opts) { return __unwrap(__host_call("read", JSON.stringify(opts || {}))); },
            find(selector) { return __unwrap(__host_call("find", JSON.stringify({ selector }))); },
            // UI-Venus grounding: { x, y, element, ms }. tapFind() also runs the risky-label gate.
            locate(instruction) { return __unwrap(__host_call("locate", JSON.stringify({ instruction }))); },
            // Several targets on ONE screenshot: { results: [{ instruction, x, y, element }] } (cloud: one batched question).
            locateMany(instructions) { return __unwrap(__host_call("locate_many", JSON.stringify({ instructions: instructions || [] }))); },
            // Wait until an element whose label matches (exact string or RegExp) shows up; returns it or null.
            waitFor(pattern, opts) {
              const o = opts || {}, end = Date.now() + (o.timeout_ms || 6000);
              const m = typeof pattern === "string" ? (l => l === pattern) : (l => pattern.test(l));
              for (;;) {
                const r = this.read({ app_only: o.app_only !== false });
                const el = (r.elements || []).find(e => m(e.label || ""));
                if (el || Date.now() > end) return el || null;
                this.sleep(o.interval_ms || 100);
              }
            },
            // Scroll until a matching element is visible; returns it or null.
            scrollTo(pattern, opts) {
              const o = opts || {};
              const m = typeof pattern === "string" ? (l => l === pattern) : (l => pattern.test(l));
              for (let i = 0; i <= (o.max || 8); i++) {
                const el = (this.read({ app_only: true }).elements || []).find(e => m(e.label || ""));
                if (el) return el;
                if (i < (o.max || 8)) { this.scroll(o.direction || "down"); this.sleep(150); }
              }
              return null;
            },
            // Tap an element you already read (no second tree read): its bounds centre, label kept for the risky-word gate.
            tapEl(el, opts) {
              if (!el || !el.bounds) throw new Error("tapEl needs an element with bounds");
              const b = el.bounds;
              return this.act(Object.assign({ action: "tap", x: b.x + b.width / 2, y: b.y + b.height / 2, coord_space: "pixel", label: el.label || "" }, opts || {}));
            },
            tapFind(instruction, opts) { return __unwrap(__host_call("tap_find", JSON.stringify(Object.assign({ instruction }, opts || {})))); },
            screenshot(path) { return __unwrap(__host_call("observe", JSON.stringify({ elements_mode: "none", output_path: path, prefer_png: true }))); },
            openUri(uri) { return this.act({ action: "launch_app", uri }); },
            act(req) { return __unwrap(__host_call("act", JSON.stringify(req || {}))); },
            tap(target) {
                const req = typeof target === "string" ? { action: "tap", selector: target } : Object.assign({ action: "tap" }, target || {});
                return this.act(req);
            },
            type(text, opts) { return this.act(Object.assign({ action: "type_text", text }, opts || {})); },
            swipe(direction, opts) { return this.act(Object.assign({ action: "swipe", direction }, opts || {})); },
            scroll(direction, opts) { return this.act(Object.assign({ action: "scroll", direction }, opts || {})); },
            key(key, count) { return this.act({ action: "press_key", key, count: count || 1 }); },
            button(button) { return this.act({ action: "press_button", button }); },
            home() { return this.act({ action: "home" }); },
            back() { return this.act({ action: "back" }); },
            launch(pkg) { return this.act({ action: "launch_app", package: pkg }); },
            // Open a Settings sub-screen directly by intent: openSettings("DEVICE_INFO_SETTINGS") (android.settings.* only).
            openSettings(action) { return this.act({ action: "launch_app", intent_action: String(action || "SETTINGS").indexOf(".") >= 0 ? action : "android.settings." + (action || "SETTINGS") }); },
            sleep(ms) { return __unwrap(__host_call("sleep", JSON.stringify(ms || 100))); },
            log(...parts) { return __unwrap(__host_call("log", JSON.stringify(parts.map(String).join(" ")))); },
        };
        globalThis.android = __sdk;
        globalThis.phone = __sdk;
        globalThis.console = { log: (...a) => android.log(...a) };
        "#;
        let _: rquickjs::Value<'_> = ctx
            .eval(shim)
            .map_err(|e| CoreError::coded("SCRIPT_SHIM", format!("QuickJS shim error: {e}")))?;

        let val: rquickjs::Value<'_> = ctx.eval(code).map_err(|e| {
            let detail = ctx
                .catch()
                .as_exception()
                .and_then(|ex| ex.message())
                .unwrap_or_else(|| e.to_string());
            CoreError::coded("SCRIPT_ERROR", detail)
        })?;

        let _ = Object::new(ctx.clone());
        let json_str = ctx
            .json_stringify(val)
            .map_err(|e| CoreError::coded("SCRIPT_RESULT", e.to_string()))?
            .and_then(|s| s.to_string().ok())
            .unwrap_or_else(|| "null".to_string());
        let out_val: Value = serde_json::from_str(&json_str).unwrap_or(Value::Null);
        Ok(out_val)
    });

    let value = eval_result?;
    let collected_logs = logs.lock().unwrap().clone();
    let warnings = result_warnings(&value);
    Ok(ScriptRunResult {
        ok: true,
        value,
        logs: collected_logs,
        elapsed_ms: started.elapsed().as_millis() as u64,
        warnings,
        vault: None,
    })
}

#[cfg(not(feature = "scripting"))]
pub async fn run_script(
    _client: Arc<AndroidClient>,
    _code: String,
    _opts: ScriptRunOptions,
) -> CoreResult<ScriptRunResult> {
    Err(CoreError::coded(
        "SCRIPTING_DISABLED",
        "Built without the `scripting` (QuickJS) feature.",
    ))
}

#[cfg(all(test, feature = "scripting"))]
mod tests {
    use super::*;

    #[tokio::test]
    async fn executes_quickjs_code_mode_script_against_mock_android() {
        let tmp = tempfile::tempdir().unwrap();
        let client = Arc::new(AndroidClient::mock(
            true,
            false,
            false,
            None,
            Some(tmp.path()),
        ));
        let mut args = Map::new();
        args.insert("target".into(), Value::String("Wi-Fi".into()));

        let res = run_script(
            client,
            r#"
            android.log("checking android status");
            const st = android.status();
            const found = android.find(args.target);
            const tapRes = android.tap({ selector: args.target });
            ({ serial: st.serial, found_count: found.count, tap_ok: tapRes.ok });
            "#
            .to_string(),
            ScriptRunOptions {
                args,
                timeout_s: Some(10.0),
                memory_mb: Some(32),
                session_key: None,
            },
        )
        .await
        .unwrap();

        assert!(res.ok);
        assert_eq!(res.logs, vec!["checking android status"]);
        assert_eq!(res.value["found_count"], 1);
        assert_eq!(res.value["tap_ok"], true);
    }

    #[tokio::test]
    async fn sdk_ready() {
        let tmp = tempfile::tempdir().unwrap();
        let client = Arc::new(AndroidClient::mock(true, false, false, None, Some(tmp.path())));
        let ok = run_script(
            client.clone(),
            "const r = android.ready(); ({ ready: r.ready, n: r.items.length, blockers: r.blockers.length });".to_string(),
            ScriptRunOptions { args: Map::new(), timeout_s: Some(10.0), memory_mb: Some(32), session_key: None },
        )
        .await
        .unwrap();
        assert!(ok.ok, "{:?}", ok);
        assert_eq!(ok.value["ready"], true);
        assert!(ok.value["n"].as_u64().unwrap() >= 7);

        client.pause(Some("test".into()));
        let plain = run_script(
            client.clone(),
            "const r = android.ready(); ({ ready: r.ready, code: r.blockers[0].code });".to_string(),
            ScriptRunOptions { args: Map::new(), timeout_s: Some(10.0), memory_mb: Some(32), session_key: None },
        )
        .await
        .unwrap();
        assert_eq!(plain.value["ready"], false);
        assert_eq!(plain.value["code"], "PAUSED");
        let thrown = run_script(
            client,
            "android.ready({ throw: true }); 'unreachable';".to_string(),
            ScriptRunOptions { args: Map::new(), timeout_s: Some(10.0), memory_mb: Some(32), session_key: None },
        )
        .await;
        let msg = format!("{:?}", thrown);
        assert!(msg.contains("NOT_READY") && msg.contains("PAUSED"), "{msg}");
    }

    fn opts() -> ScriptRunOptions {
        ScriptRunOptions { args: Map::new(), timeout_s: Some(10.0), memory_mb: Some(32), session_key: None }
    }

    #[tokio::test]
    async fn script_file_equals_code() {
        let tmp = tempfile::tempdir().unwrap();
        let code = "const st = android.status(); ({ serial: st.serial, n: 1 + 2 });";
        let f = tmp.path().join("wf.js");
        std::fs::write(&f, code).unwrap();
        let client = Arc::new(AndroidClient::mock(true, false, false, None, Some(tmp.path())));
        let a = run_script(client.clone(), code.to_string(), opts()).await.unwrap();
        let b = run_script(client, load_script_file(&f).unwrap(), opts()).await.unwrap();
        assert!(a.ok && b.ok);
        assert_eq!(a.value, b.value);
        assert!(load_script_file(&tmp.path().join("missing.js")).is_err());
    }

    #[tokio::test]
    async fn script_save_list_run() {
        let tmp = tempfile::tempdir().unwrap();
        let vault = tmp.path().join("workflows");
        let path = save_script_in(&vault, "x-search", "// X 검색\n({ saved: true });").unwrap();
        assert!(path.ends_with("workflows/x-search.js"));
        assert!(save_script_in(&vault, "../evil", "1").is_err());
        let listed = list_scripts_in(&[vault.clone()]);
        let me = listed.iter().find(|s| s.name == "x-search").unwrap();
        assert!(!me.builtin);
        let src = find_script_in(&[vault], "x-search").unwrap().source;
        let client = Arc::new(AndroidClient::mock(true, false, false, None, Some(tmp.path())));
        let r = run_script(client, src, opts()).await.unwrap();
        assert_eq!(r.value["saved"], true);
    }

    #[test]
    fn workflows_legacy_dir_compat() {
        let tmp = tempfile::tempdir().unwrap();
        let (vault, legacy) = (tmp.path().join("v"), tmp.path().join("legacy"));
        save_script_in(&legacy, "old-one", "1").unwrap();
        save_script_in(&vault, "new-one", "2").unwrap();
        let names: Vec<_> = list_scripts_in(&[vault, legacy]).into_iter().map(|s| s.name).collect();
        assert!(names.contains(&"old-one".to_string()) && names.contains(&"new-one".to_string()));
        assert!(workflows_dir().ends_with(".config/agent-galaxy/workflows") || std::env::var(WORKFLOWS_DIR_ENV).is_ok());
    }

    #[test]
    fn script_user_overrides_builtin() {
        let tmp = tempfile::tempdir().unwrap();
        save_script_in(tmp.path(), "device-info", "({ mine: true });").unwrap();
        let s = find_script_in(&[tmp.path().to_path_buf()], "device-info").unwrap();
        assert!(!s.builtin && s.source.contains("mine"));
        let all = list_scripts_in(&[tmp.path().to_path_buf()]);
        assert_eq!(all.iter().filter(|s| s.name == "device-info").count(), 1);
        // without a user file the built-in is still there
        assert!(find_script_in(&[], "device-info").unwrap().builtin);
    }

    #[test]
    fn script_first_line_description() {
        let p = std::path::Path::new("/x/y.js");
        assert_eq!(first_line_description("// 유튜브 검색 → 재생\nconst a=1;", p), "유튜브 검색 → 재생");
        assert_eq!(first_line_description("\n/* @description X 수집 */\n1", p), "X 수집");
        assert_eq!(first_line_description("const a = 1;", p), "User script (/x/y.js)");
    }

    #[tokio::test]
    async fn unverified_result_warning() {
        let tmp = tempfile::tempdir().unwrap();
        let client = Arc::new(AndroidClient::mock(true, false, false, None, Some(tmp.path())));
        let un = run_script(client.clone(), "({ ok: true, n: 1 });".into(), opts()).await.unwrap();
        assert_eq!(un.warnings, vec!["UNVERIFIED_RESULT".to_string()]);
        let json = serde_json::to_value(&un).unwrap();
        assert_eq!(json["warnings"][0], "UNVERIFIED_RESULT");
        let ver = run_script(client, "({ ok: true, verified: false, evidence: {} });".into(), opts()).await.unwrap();
        assert!(ver.warnings.is_empty());
        assert!(serde_json::to_value(&ver).unwrap().get("warnings").is_none());
    }

    #[tokio::test]
    async fn vault_saves_on_first_verified_run() {
        let tmp = tempfile::tempdir().unwrap();
        let vault = tmp.path().join("workflows");
        let client = Arc::new(AndroidClient::mock(true, false, false, None, Some(tmp.path())));
        let bad = "// 실패하는 흐름\n({ ok: true, verified: false, evidence: {} });";
        let r = run_script(client.clone(), bad.into(), opts()).await.unwrap();
        let v = vault_after_run_in(&vault, Some("flow-a"), None, bad, &r).unwrap();
        assert_eq!(v["saved"], false, "{v}");
        assert!(find_script_in(&[vault.clone()], "flow-a").is_none(), "unverified run must not be saved");

        let good = "// 성공하는 흐름\n({ ok: true, verified: true, evidence: { x: 1 } });";
        let r = run_script(client.clone(), good.into(), opts()).await.unwrap();
        let v = vault_after_run_in(&vault, Some("flow-a"), None, good, &r).unwrap();
        assert_eq!(v["saved"], true, "{v}");
        assert_eq!(v["stats"]["verified_runs"], 1);

        // later runs by name count passes and failures; the list shows them
        vault_after_run_in(&vault, None, Some("flow-a"), good, &r).unwrap();
        let fail = run_script(client, bad.into(), opts()).await.unwrap();
        vault_after_run_in(&vault, None, Some("flow-a"), good, &fail).unwrap();
        let s = find_script_in(&[vault.clone()], "flow-a").unwrap();
        assert_eq!(s.description, "성공하는 흐름");
        let st = s.stats.unwrap();
        assert_eq!((st.verified_runs, st.failed_runs), (2, 1));
        assert!(st.last_verified_at.is_some());
        // shipped reference workflows are listed as built-ins
        assert!(list_scripts_in(&[vault]).iter().any(|s| s.name == "youtube-search" && s.builtin));
    }

    #[tokio::test]
    async fn sdk_speed_helpers_and_intent_gate() {
        let tmp = tempfile::tempdir().unwrap();
        let client = Arc::new(AndroidClient::mock(true, false, false, None, Some(tmp.path())));
        let code = "const s = android.openSettings('DEVICE_INFO_SETTINGS'); android.sleep(80); \
                    let bad = null; try { android.act({ action: 'launch_app', intent_action: 'android.intent.action.CALL' }); } catch (e) { bad = String(e); } \
                    const w = android.waitFor(/.^/, { timeout_ms: 200 }); \
                    ({ intent: s.intent_action, bad, missing: w });";
        let r = run_script(client, code.into(), opts()).await.unwrap();
        assert_eq!(r.value["intent"], "android.settings.DEVICE_INFO_SETTINGS", "{:?}", r.value);
        assert!(r.value["bad"].as_str().unwrap_or("").contains("android.settings"), "non-settings intents are refused: {:?}", r.value);
        assert!(r.value["missing"].is_null());
    }

    #[test]
    fn tapfind_cache_keys_ignore_digits_only() {
        let tmp = tempfile::tempdir().unwrap();
        let el = |l: &str| serde_json::json!({ "label": l, "bounds": { "x": 10, "y": 20, "width": 30, "height": 40 } });
        let a = serde_json::json!({ "foreground_package": "p", "elements": [el("7.56초"), el("시작")] });
        let b = serde_json::json!({ "foreground_package": "p", "elements": [el("12.01초"), el("시작")] });
        let c = serde_json::json!({ "foreground_package": "p", "elements": [el("7.56초"), el("다른 버튼")] });
        assert_eq!(layout_key("시작 버튼", &a), layout_key("시작 버튼", &b), "changing numbers keep the key");
        assert_ne!(layout_key("시작 버튼", &a), layout_key("시작 버튼", &c), "a different layout misses");
        assert_ne!(layout_key("시작 버튼", &a), layout_key("중지 버튼", &a), "a different instruction misses");
        let k = layout_key("시작 버튼", &a);
        assert!(tapfind_cache_get(tmp.path(), &k).is_none());
        tapfind_cache_put(tmp.path(), &k, &serde_json::json!({ "x": 5, "y": 6, "ms": 900 }));
        let v = tapfind_cache_get(tmp.path(), &k).unwrap();
        assert_eq!((v["x"].as_i64(), v["y"].as_i64(), v.get("ms").is_none()), (Some(5), Some(6), true));
        tapfind_cache_remove(tmp.path(), &k);
        assert!(tapfind_cache_get(tmp.path(), &k).is_none(), "a point that stopped working is forgotten");
    }

    #[tokio::test]
    async fn script_tap_skips_change_wait() {
        let tmp = tempfile::tempdir().unwrap();
        let client = Arc::new(AndroidClient::mock(true, false, false, None, Some(tmp.path())));
        let code = "const a = android.tap({ x: 10, y: 10, coord_space: 'pixel' }); android.sleep(80); \
                    const b = android.tap({ x: 10, y: 10, coord_space: 'pixel', no_wait: false }); \
                    ({ a: 'screen' in a, b: 'screen' in b });";
        let r = run_script(client, code.into(), opts()).await.unwrap();
        assert!(r.ok, "{:?}", r);
        assert_eq!(r.value["a"], false, "script taps skip the change wait by default");
        assert_eq!(r.value["b"], true, "no_wait:false still returns the changed screen");
    }
}
