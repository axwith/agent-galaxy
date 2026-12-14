//! Natural-language grounding with a local UI-Venus model server (no OCR).
//!
//! "파란색 확인 버튼" + screenshot -> pixel point. The model runs out of process behind an
//! OpenAI-compatible endpoint (default: `mlx_vlm.server --model mlx-community/UI-Venus-1.5-2B-6bit
//! --port 8391`), so this binary stays small. Only loopback/LAN `http://` endpoints are supported.
//! Measured 2026-12-07 on a Galaxy A53 (via the Python prototype): 16/17 targets, ~0.9 s warm.

use std::time::{Duration, Instant};

use base64::Engine as _;
use serde::Serialize;
use serde_json::{json, Value};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;

use crate::error::{CoreError, CoreResult};

pub const URL_ENV: &str = "AGENT_GALAXY_GROUNDING_URL";
pub const MODEL_ENV: &str = "AGENT_GALAXY_GROUNDING_MODEL";
pub const DEFAULT_URL: &str = "http://127.0.0.1:8391/v1/chat/completions";
pub const DEFAULT_MODEL: &str = "mlx-community/UI-Venus-1.5-2B-6bit";
/// Recommended preset `accurate`: Claude Haiku 5.5 pointing directly at the screenshot (via an OpenAI-compatible router).
pub const ACCURATE_MODEL: &str = "anthropic/claude-haiku-5-5";
/// OpenAI-compatible base URL (ending in `/api/v1` or `/v1`) and bearer key for cloud models.
pub const CLOUD_URL_ENV: &str = "AGENT_GALAXY_CLOUD_URL";
pub const CLOUD_KEY_ENV: &str = "AGENT_GALAXY_CLOUD_KEY";
/// tikeytaka vault entries used when the env vars above are unset.
const VAULT_URL: &str = "insane-router-url";
const VAULT_KEY: &str = "insane-router-key-agent-galaxy";

/// Cloud model namespaces; anything else (e.g. `mlx-community/...`) goes to the local server.
const CLOUD_PREFIXES: &[&str] = &["anthropic/", "openai/", "openai-direct/", "google/", "x-ai/"];

/// Grounding model choices shown to users. Only the first two are recommended; the rest are measured
/// alternatives (Korean mobile web, 132 targets, 2026-12-07) that can be passed by ID.
pub const MODEL_CHOICES: &[(&str, &str, &str)] = &[
    ("fast", DEFAULT_MODEL, "recommended default: local UI-Venus 2B, Korean 84.8%, 0.75 s, screen stays on this Mac"),
    ("accurate", ACCURATE_MODEL, "recommended when accuracy matters: Korean 93.9%, 1.83 s, screenshot sent to the router"),
    ("anthropic/claude-opus-5-5", "anthropic/claude-opus-5-5", "Korean 94.7%, 2.45 s (highest)"),
    ("anthropic/claude-sonnet-5-5", "anthropic/claude-sonnet-5-5", "Korean 94.7%, 2.59 s"),
    ("anthropic/claude-fable-5-2", "anthropic/claude-fable-5-2", "Korean 92.4%, 1.36 s (fastest cloud)"),
    ("mlx-community/UI-Venus-1.5-8B-4bit", "mlx-community/UI-Venus-1.5-8B-4bit", "local, Korean 91.7%, 2.06 s"),
    ("x-ai/*", "x-ai/*", "not recommended: Grok scored 41-53% on coordinates"),
];

static MODEL_OVERRIDE: std::sync::OnceLock<String> = std::sync::OnceLock::new();

/// Set the grounding model for this process (CLI `--grounding-model`); wins over the env var.
pub fn set_model_override(name: &str) {
    let _ = MODEL_OVERRIDE.set(name.to_string());
}

/// `fast`/empty -> local UI-Venus 2B, `accurate` -> Haiku 5.5, anything else is taken as a model ID.
pub fn resolve_model(name: &str) -> String {
    match name.trim() {
        "" | "fast" => DEFAULT_MODEL.into(),
        "accurate" => ACCURATE_MODEL.into(),
        other => other.into(),
    }
}

/// Model in effect: `--grounding-model`, else `AGENT_GALAXY_GROUNDING_MODEL`, else `fast`.
pub fn current_model() -> String {
    let name = MODEL_OVERRIDE.get().cloned().or_else(|| std::env::var(MODEL_ENV).ok()).unwrap_or_default();
    resolve_model(&name)
}

pub fn is_cloud(model: &str) -> bool {
    CLOUD_PREFIXES.iter().any(|p| model.starts_with(p))
}

const CLOUD_PROMPT: &str = "You control an Android phone. Task: {}\nWhere should be tapped? Answer with only the point as [x,y], where x and y are normalized to 0-1000 of the image width and height.";

const VENUS_PROMPT: &str = "Output the center point of the position corresponding to the following instruction: \n{}. \n\nThe output should just be the coordinates of a point, in the format [x,y].";

#[derive(Debug, Clone, Serialize)]
pub struct GroundPoint {
    pub x: i32,
    pub y: i32,
    /// Model output in 0..1000 normalized space.
    pub norm: [f64; 2],
    pub raw: String,
    pub model: String,
    pub ms: u128,
}

/// Parse `[x,y]` (or `[x1,y1,x2,y2]` -> center) from model text, ignoring `<think>` blocks.
pub fn parse_point(text: &str) -> Option<(f64, f64)> {
    let cleaned = match (text.find("<think>"), text.find("</think>")) {
        (Some(a), Some(b)) if b > a => format!("{}{}", &text[..a], &text[b + 8..]),
        _ => text.to_string(),
    };
    let start = cleaned.find('[')?;
    let end = start + cleaned[start..].find(']')?;
    let nums: Vec<f64> = cleaned[start + 1..end]
        .split(',')
        .map(|s| s.trim().parse::<f64>())
        .collect::<Result<_, _>>()
        .ok()?;
    match nums.len() {
        2 => Some((nums[0], nums[1])),
        4 => Some(((nums[0] + nums[2]) / 2.0, (nums[1] + nums[3]) / 2.0)),
        _ => None,
    }
}

fn endpoint() -> (String, u16, String) {
    let url = std::env::var(URL_ENV).ok().filter(|s| !s.trim().is_empty()).unwrap_or_else(|| DEFAULT_URL.into());
    let rest = url.trim().strip_prefix("http://").unwrap_or(url.trim()).to_string();
    let (hostport, path) = match rest.find('/') {
        Some(i) => (rest[..i].to_string(), rest[i..].to_string()),
        None => (rest.clone(), "/v1/chat/completions".to_string()),
    };
    let (host, port) = match hostport.rsplit_once(':') {
        Some((h, p)) => (h.to_string(), p.parse().unwrap_or(80)),
        None => (hostport, 80),
    };
    (host, port, path)
}

/// One request at a time to the local model server: concurrent requests made the same screenshot+instruction
/// answer differently (9 of 18 changed on the A53 bench, 2026-12-08; sequential repeats 6/6 identical).
static LOCAL_GATE: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

async fn post_json(body: &Value, timeout: Duration) -> CoreResult<Value> {
    let _turn = LOCAL_GATE.lock().await;
    let (host, port, path) = endpoint();
    let payload = serde_json::to_vec(body).map_err(|e| CoreError::coded("GROUNDING_ERROR", e.to_string()))?;
    let fut = async {
        let mut stream = TcpStream::connect((host.as_str(), port)).await.map_err(|e| {
            CoreError::coded(
                "GROUNDING_UNAVAILABLE",
                format!(
                    "UI-Venus server not reachable at {host}:{port} ({e}). Start it with `agent-galaxy grounding serve` \
                     or set {URL_ENV}."
                ),
            )
        })?;
        let head = format!(
            "POST {path} HTTP/1.1\r\nHost: {host}:{port}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
            payload.len()
        );
        stream.write_all(head.as_bytes()).await.map_err(io_err)?;
        stream.write_all(&payload).await.map_err(io_err)?;
        let mut buf = Vec::new();
        stream.read_to_end(&mut buf).await.map_err(io_err)?;
        Ok::<Vec<u8>, CoreError>(buf)
    };
    let buf = tokio::time::timeout(timeout, fut)
        .await
        .map_err(|_| CoreError::coded("GROUNDING_TIMEOUT", "UI-Venus server did not answer in time."))??;
    let text = String::from_utf8_lossy(&buf);
    let split = text.find("\r\n\r\n").ok_or_else(|| CoreError::coded("GROUNDING_ERROR", "malformed HTTP response"))?;
    let status_line = text.lines().next().unwrap_or_default().to_string();
    if !status_line.contains(" 200") {
        return Err(CoreError::coded("GROUNDING_ERROR", format!("server answered {status_line}: {}", &text[split + 4..].chars().take(200).collect::<String>())));
    }
    let mut body_txt = text[split + 4..].to_string();
    if text[..split].to_ascii_lowercase().contains("transfer-encoding: chunked") {
        body_txt = dechunk(&body_txt);
    }
    serde_json::from_str(body_txt.trim()).map_err(|e| CoreError::coded("GROUNDING_ERROR", format!("bad JSON from server: {e}")))
}

fn dechunk(s: &str) -> String {
    let mut out = String::new();
    let mut rest = s;
    while let Some(i) = rest.find("\r\n") {
        let size = usize::from_str_radix(rest[..i].trim(), 16).unwrap_or(0);
        if size == 0 {
            break;
        }
        let start = i + 2;
        out.push_str(&rest[start..(start + size).min(rest.len())]);
        rest = rest.get(start + size + 2..).unwrap_or("");
    }
    out
}

fn io_err(e: std::io::Error) -> CoreError {
    CoreError::coded("GROUNDING_ERROR", e.to_string())
}

/// Longest side <= 1024 px, JPEG q82 — the input size the cloud models were measured with.
fn small_jpeg_b64(png: &[u8]) -> CoreResult<String> {
    let img = image::load_from_memory_with_format(png, image::ImageFormat::Png)
        .map_err(|e| CoreError::coded("GROUNDING_ERROR", format!("decode screenshot: {e}")))?;
    let longest = img.width().max(img.height());
    let img = if longest > 1024 { img.resize(1024, 1024, image::imageops::FilterType::Lanczos3) } else { img };
    let mut out = Vec::new();
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 82)
        .encode_image(&img.to_rgb8())
        .map_err(|e| CoreError::coded("GROUNDING_ERROR", format!("encode JPEG: {e}")))?;
    Ok(base64::engine::general_purpose::STANDARD.encode(out))
}

fn vault_get(name: &str) -> Option<String> {
    let tkt = dirs::home_dir()?.join(".claude/plugins/marketplaces/gptaku-plugins/plugins/tikeytaka/bin/tkt");
    if !tkt.exists() {
        return None;
    }
    let out = std::process::Command::new("bash").arg(tkt).args(["get", name]).output().ok()?;
    let v = String::from_utf8_lossy(&out.stdout).trim().to_string();
    (out.status.success() && !v.is_empty()).then_some(v)
}

/// Router base URL and key: env vars first, else the tikeytaka vault. The key never goes on a command line.
fn cloud_credentials() -> CoreResult<(String, String)> {
    // A vault read costs ~0.6 s; the MCP server and repeated calls reuse the first successful lookup.
    static CACHE: std::sync::OnceLock<(String, String)> = std::sync::OnceLock::new();
    if let Some(c) = CACHE.get() {
        return Ok(c.clone());
    }
    let c = read_cloud_credentials()?;
    Ok(CACHE.get_or_init(|| c).clone())
}

fn read_cloud_credentials() -> CoreResult<(String, String)> {
    let env = |k: &str| std::env::var(k).ok().map(|s| s.trim().to_string()).filter(|s| !s.is_empty());
    let url = env(CLOUD_URL_ENV).or_else(|| vault_get(VAULT_URL));
    let key = env(CLOUD_KEY_ENV).or_else(|| vault_get(VAULT_KEY));
    match (url, key) {
        (Some(u), Some(k)) if u.starts_with("https://") || u.starts_with("http://127.0.0.1") => Ok((u, k)),
        (Some(_), Some(_)) => Err(CoreError::coded("GROUNDING_UNAVAILABLE", format!("{CLOUD_URL_ENV} must be https://"))),
        _ => Err(CoreError::coded(
            "GROUNDING_UNAVAILABLE",
            format!("cloud grounding needs {CLOUD_URL_ENV} and {CLOUD_KEY_ENV} (or vault entries {VAULT_URL} / {VAULT_KEY}); use --grounding-model fast for the local model"),
        )),
    }
}

/// POST to `<base>/chat/completions` through the system `curl` (TLS without a new dependency).
/// The body goes in a 0600 temp file and the Authorization header through `--config -` on stdin.
async fn post_cloud(body: &Value, timeout: Duration) -> CoreResult<Value> {
    let (base, key) = cloud_credentials()?;
    let url = format!("{}/chat/completions", base.trim_end_matches('/'));
    let mut file = tempfile::NamedTempFile::new().map_err(io_err)?;
    std::io::Write::write_all(&mut file, &serde_json::to_vec(body).unwrap_or_default()).map_err(io_err)?;
    let mut child = tokio::process::Command::new("curl")
        .args(["-sS", "--max-time", &timeout.as_secs().to_string(), "-X", "POST", &url])
        .args(["-H", "Content-Type: application/json", "-A", concat!("agent-galaxy/", env!("CARGO_PKG_VERSION"))])
        .arg("--data-binary")
        .arg(format!("@{}", file.path().display()))
        .args(["-w", "\n%{http_code}", "--config", "-"])
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .kill_on_drop(true)
        .spawn()
        .map_err(|e| CoreError::coded("GROUNDING_UNAVAILABLE", format!("cannot run curl: {e}")))?;
    if let Some(mut stdin) = child.stdin.take() {
        stdin.write_all(format!("header = \"Authorization: Bearer {key}\"\n").as_bytes()).await.map_err(io_err)?;
    }
    let out = tokio::time::timeout(timeout + Duration::from_secs(5), child.wait_with_output())
        .await
        .map_err(|_| CoreError::coded("GROUNDING_TIMEOUT", "cloud grounding did not answer in time."))?
        .map_err(io_err)?;
    drop(file);
    let text = String::from_utf8_lossy(&out.stdout).to_string();
    let (json_txt, code) = text.rsplit_once('\n').unwrap_or(("", text.as_str()));
    if code.trim() != "200" {
        let err = String::from_utf8_lossy(&out.stderr);
        let detail: String = format!("{} {}", json_txt.trim(), err.trim()).chars().take(300).collect();
        return Err(CoreError::coded("GROUNDING_ERROR", format!("cloud grounding answered HTTP {}: {detail}", code.trim())));
    }
    serde_json::from_str(json_txt.trim()).map_err(|e| CoreError::coded("GROUNDING_ERROR", format!("bad JSON from router: {e}")))
}

/// Ask the model where `instruction` is on `png` (raw PNG bytes); returns device pixel coordinates.
pub async fn locate(png: &[u8], instruction: &str) -> CoreResult<GroundPoint> {
    locate_with(png, instruction, &current_model()).await
}

/// Same as [`locate`] with an explicit model (preset name or model ID).
pub async fn locate_with(png: &[u8], instruction: &str, model: &str) -> CoreResult<GroundPoint> {
    let (w, h) = png_size(png)?;
    let model = resolve_model(model);
    let t = Instant::now();
    let resp = if is_cloud(&model) {
        let body = json!({
            "model": model,
            "max_tokens": 2000,
            "messages": [{"role": "user", "content": [
                {"type": "image_url", "image_url": {"url": format!("data:image/jpeg;base64,{}", small_jpeg_b64(png)?)}},
                {"type": "text", "text": CLOUD_PROMPT.replace("{}", instruction)}
            ]}],
            "provider": {"allow_fallbacks": false}
        });
        post_cloud(&body, Duration::from_secs(60)).await?
    } else {
        let b64 = base64::engine::general_purpose::STANDARD.encode(png);
        let body = json!({
            "model": model,
            "max_tokens": 48,
            "temperature": 0,
            "messages": [{"role": "user", "content": [
                {"type": "image_url", "image_url": {"url": format!("data:image/png;base64,{b64}")}},
                {"type": "text", "text": VENUS_PROMPT.replace("{}", instruction)}
            ]}]
        });
        post_json(&body, Duration::from_secs(90)).await?
    };
    let ms = t.elapsed().as_millis();
    let raw = resp["choices"][0]["message"]["content"].as_str().unwrap_or_default().to_string();
    let (nx, ny) = parse_point(&raw).ok_or_else(|| {
        CoreError::coded("NOT_FOUND", format!("{model} gave no point for {instruction:?} (raw: {raw:?})"))
    })?;
    let cx = nx.clamp(0.0, 1000.0) / 1000.0 * w as f64;
    let cy = ny.clamp(0.0, 1000.0) / 1000.0 * h as f64;
    Ok(GroundPoint { x: cx.round() as i32, y: cy.round() as i32, norm: [nx, ny], raw, model, ms })
}

const CLOUD_MANY_PROMPT: &str = "You control an Android phone. For each numbered target below, where should be tapped? Answer with only a JSON array of points in the same order, like [[x,y],[x,y]], where x and y are normalized to 0-1000 of the image width and height.\n{}";

/// All `[x,y]` pairs in order (batched cloud answer).
pub fn parse_points_list(text: &str) -> Vec<(f64, f64)> {
    let mut out = Vec::new();
    let mut rest = text;
    while let Some(i) = rest.find('[') {
        let tail = &rest[i + 1..];
        if tail.trim_start().starts_with('[') {
            rest = tail;
            continue;
        }
        let Some(j) = tail.find(']') else { break };
        if let Some(pt) = parse_point(&format!("[{}]", &tail[..j])) {
            out.push(pt);
        }
        rest = &tail[j + 1..];
    }
    out
}

/// Ground several targets on ONE screenshot. Cloud models get one batched question (3 targets: 95.8% / 5.94 s
/// batched vs 87.5% / 27.79 s one by one, A53 offline set 2026-12-08); the local model is asked one at a time.
pub async fn locate_many_with(png: &[u8], instructions: &[String], model: &str) -> CoreResult<Vec<GroundPoint>> {
    let model = resolve_model(model);
    if !is_cloud(&model) || instructions.len() < 2 {
        let mut out = Vec::new();
        for ins in instructions {
            out.push(locate_with(png, ins, &model).await?);
        }
        return Ok(out);
    }
    let (w, h) = png_size(png)?;
    let numbered: String = instructions.iter().enumerate().map(|(i, s)| format!("{}. {s}\n", i + 1)).collect();
    let body = json!({
        "model": model,
        "max_tokens": 2000,
        "messages": [{"role": "user", "content": [
            {"type": "image_url", "image_url": {"url": format!("data:image/jpeg;base64,{}", small_jpeg_b64(png)?)}},
            {"type": "text", "text": CLOUD_MANY_PROMPT.replace("{}", &numbered)}
        ]}],
        "provider": {"allow_fallbacks": false}
    });
    let t = Instant::now();
    let resp = post_cloud(&body, Duration::from_secs(90)).await?;
    let ms = t.elapsed().as_millis();
    let raw = resp["choices"][0]["message"]["content"].as_str().unwrap_or_default().to_string();
    let pts = parse_points_list(&raw);
    if pts.len() != instructions.len() {
        return Err(CoreError::coded("NOT_FOUND", format!("{model} returned {} points for {} targets (raw: {raw:?})", pts.len(), instructions.len())));
    }
    Ok(pts
        .into_iter()
        .map(|(nx, ny)| GroundPoint {
            x: (nx.clamp(0.0, 1000.0) / 1000.0 * w as f64).round() as i32,
            y: (ny.clamp(0.0, 1000.0) / 1000.0 * h as f64).round() as i32,
            norm: [nx, ny],
            raw: raw.clone(),
            model: model.clone(),
            ms,
        })
        .collect())
}

/// One capture + one AX read, then every target grounded on that same screen; each result carries `element`.
pub async fn locate_many_on_device(
    client: &crate::service::AndroidClient,
    serial: Option<&str>,
    runtime_dir: &std::path::Path,
    instructions: &[String],
) -> CoreResult<Value> {
    let shot = runtime_dir.join("locate-last.png");
    let (obs, _) = client
        .observe(&crate::service::ObserveOptions {
            serial: serial.map(ToString::to_string),
            output_path: Some(shot.display().to_string()),
            elements_mode: Some("none".into()),
            prefer_png: true,
            ..Default::default()
        })
        .await?;
    let path = obs["image_path"].as_str().map(std::path::PathBuf::from).unwrap_or(shot);
    let png = std::fs::read(&path)
        .map_err(|e| CoreError::coded("GROUNDING_ERROR", format!("read {}: {e}", path.display())))?;
    let model = current_model();
    let (pts, ax) = tokio::join!(
        locate_many_with(&png, instructions, &model),
        client.read(serial, false, false, false, false, None)
    );
    let pts = pts?;
    let ax = ax.ok();
    let results: Vec<Value> = instructions
        .iter()
        .zip(pts.iter())
        .map(|(ins, pt)| {
            json!({ "instruction": ins, "x": pt.x, "y": pt.y, "norm": pt.norm, "ms": pt.ms,
                    "element": ax.as_ref().and_then(|a| element_at(a, pt.x, pt.y)) })
        })
        .collect();
    Ok(json!({ "ok": true, "outcome": "done", "model": pts.first().map(|p| p.model.clone()),
               "results": results, "image_path": path.display().to_string() }))
}

/// Capture the screen, ground `instruction`, and attach the smallest labeled AX element at the point.
pub async fn locate_on_device(
    client: &crate::service::AndroidClient,
    serial: Option<&str>,
    runtime_dir: &std::path::Path,
    instruction: &str,
) -> CoreResult<Value> {
    let shot = runtime_dir.join("locate-last.png");
    let (obs, _) = client
        .observe(&crate::service::ObserveOptions {
            serial: serial.map(ToString::to_string),
            output_path: Some(shot.display().to_string()),
            elements_mode: Some("none".into()),
            prefer_png: true,
            ..Default::default()
        })
        .await?;
    let path = obs["image_path"].as_str().map(std::path::PathBuf::from).unwrap_or(shot);
    let png = std::fs::read(&path)
        .map_err(|e| CoreError::coded("GROUNDING_ERROR", format!("read {}: {e}", path.display())))?;
    // Model inference (~1 s) and the AX read (~0.8-2 s) are independent: overlap them.
    let (pt, ax) = tokio::join!(locate(&png, instruction), client.read(serial, false, false, false, false, None));
    let pt = pt?;
    let element = ax.ok().and_then(|ax| element_at(&ax, pt.x, pt.y));
    Ok(json!({
        "ok": true,
        "outcome": "done",
        "instruction": instruction,
        "x": pt.x,
        "y": pt.y,
        "norm": pt.norm,
        "raw": pt.raw,
        "model": pt.model,
        "ms": pt.ms,
        "element": element,
        "image_path": path.display().to_string(),
        // Pass this as `observation_id` when tapping the point later: the tap is refused if the screen was
        // observed again or another app came to the front in between.
        "observation_id": obs.get("observation_id").cloned().unwrap_or(Value::Null),
        "foreground_package": obs.get("foreground_package").cloned().unwrap_or(Value::Null),
        "note": "UI-Venus always returns a point; if `element` is null or unrelated, the target may not be on screen.",
    }))
}

/// Label to send through the risky-label gate for a grounded tap (PR #1 by Bongrak): the model may land on a
/// different control than the description says ("파란 버튼" on "결제하기"), so the element under the point wins
/// when it is risky; otherwise the description itself is checked.
pub fn gate_label(description: &str, located: &Value) -> String {
    let under = located["element"]["label"].as_str().unwrap_or("").trim();
    // Text inside an input is the user's own query ("초기화" typed into search), not a control to press.
    let is_input = located["element"]["role"].as_str().is_some_and(|r| r == "input");
    if !under.is_empty() && !is_input && crate::policy::risky_keyword(under).is_some() {
        under.to_string()
    } else {
        description.to_string()
    }
}

/// Smallest AX element containing (x, y); labeled nodes win over unlabeled containers.
pub fn element_at(ax: &Value, x: i32, y: i32) -> Option<Value> {
    let mut best: Option<(i64, &Value)> = None;
    for el in ax["elements"].as_array()? {
        let b = &el["bounds"];
        let (Some(bx), Some(by), Some(bw), Some(bh)) =
            (b["x"].as_i64(), b["y"].as_i64(), b["width"].as_i64(), b["height"].as_i64())
        else {
            continue;
        };
        let (x, y) = (x as i64, y as i64);
        if bw <= 0 || bh <= 0 || x < bx || x > bx + bw || y < by || y > by + bh {
            continue;
        }
        let labeled = el["label"].as_str().is_some_and(|s| !s.trim().is_empty());
        let area = bw * bh + if labeled { 0 } else { 1 << 40 };
        if best.is_none_or(|(a, _)| area < a) {
            best = Some((area, el));
        }
    }
    let (_, el) = best?;
    let mut label = el["label"].as_str().unwrap_or_default().trim().to_string();
    if label.is_empty() {
        // Rows like One UI settings keep their text in children beside the tapped center: borrow it.
        let b = &el["bounds"];
        let (bx, by) = (b["x"].as_i64().unwrap_or(0), b["y"].as_i64().unwrap_or(0));
        let (bx2, by2) = (bx + b["width"].as_i64().unwrap_or(0), by + b["height"].as_i64().unwrap_or(0));
        let inner: Vec<&str> = ax["elements"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|c| {
                let cb = &c["bounds"];
                let (cx, cy) = (cb["x"].as_i64().unwrap_or(-1), cb["y"].as_i64().unwrap_or(-1));
                cx >= bx && cy >= by
                    && cx + cb["width"].as_i64().unwrap_or(0) <= bx2
                    && cy + cb["height"].as_i64().unwrap_or(0) <= by2
            })
            .filter_map(|c| c["label"].as_str().map(str::trim).filter(|s| !s.is_empty()))
            .take(3)
            .collect();
        label = inner.join(" ");
    }
    Some(json!({"ref": el["ref"], "label": label, "role": el["role"], "resource_id": el["resource_id"]}))
}

fn png_size(png: &[u8]) -> CoreResult<(u32, u32)> {
    if png.len() < 24 || &png[..8] != b"\x89PNG\r\n\x1a\n" {
        return Err(CoreError::coded("GROUNDING_ERROR", "screenshot is not a PNG"));
    }
    let w = u32::from_be_bytes([png[16], png[17], png[18], png[19]]);
    let h = u32::from_be_bytes([png[20], png[21], png[22], png[23]]);
    Ok((w, h))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_point_box_and_think() {
        assert_eq!(parse_point("[512,300]"), Some((512.0, 300.0)));
        assert_eq!(parse_point("<think>a [1,1]</think> [100, 200]"), Some((100.0, 200.0)));
        assert_eq!(parse_point("[100,200,300,400]"), Some((200.0, 300.0)));
        assert_eq!(parse_point("nothing"), None);
    }

    #[test]
    fn gate_label_prefers_risky_control_under_point() {
        let loc = json!({"element": {"label": "결제하기"}});
        assert_eq!(gate_label("파란 버튼", &loc), "결제하기");
        let safe = json!({"element": {"label": "설정 검색"}});
        assert_eq!(gate_label("검색 버튼", &safe), "검색 버튼");
        assert_eq!(gate_label("송금 버튼", &json!({})), "송금 버튼");
    }

    #[test]
    fn resolves_presets_and_backends() {
        assert_eq!(resolve_model(""), DEFAULT_MODEL);
        assert_eq!(resolve_model("fast"), DEFAULT_MODEL);
        assert_eq!(resolve_model(" accurate "), ACCURATE_MODEL);
        assert_eq!(resolve_model("anthropic/claude-opus-5-5"), "anthropic/claude-opus-5-5");
        assert!(!is_cloud(DEFAULT_MODEL));
        assert!(is_cloud(ACCURATE_MODEL));
        assert!(!is_cloud("mlx-community/UI-Venus-1.5-8B-4bit"));
    }

    #[test]
    fn shrinks_to_jpeg() {
        let img = image::RgbImage::new(1080, 2400);
        let mut png = Vec::new();
        image::DynamicImage::ImageRgb8(img)
            .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
            .unwrap();
        let jpg = base64::engine::general_purpose::STANDARD.decode(small_jpeg_b64(&png).unwrap()).unwrap();
        let out = image::load_from_memory(&jpg).unwrap();
        assert_eq!((out.width().max(out.height()), &jpg[..2]), (1024, &b"\xff\xd8"[..]));
    }

    #[test]
    fn dechunks() {
        assert_eq!(dechunk("4\r\nabcd\r\n2\r\nef\r\n0\r\n\r\n"), "abcdef");
    }

    #[test]
    fn reads_png_size() {
        let mut png = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR".to_vec();
        png.extend_from_slice(&1080u32.to_be_bytes());
        png.extend_from_slice(&2400u32.to_be_bytes());
        assert_eq!(png_size(&png).unwrap(), (1080, 2400));
    }
}

#[cfg(test)]
mod local_gate_tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Arc;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    static ENV_LOCK: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

    fn tiny_png() -> Vec<u8> {
        let img = image::RgbImage::from_pixel(100, 200, image::Rgb([10, 20, 30]));
        let mut out = std::io::Cursor::new(Vec::new());
        image::DynamicImage::ImageRgb8(img).write_to(&mut out, image::ImageFormat::Png).unwrap();
        out.into_inner()
    }

    #[tokio::test]
    async fn grounding_local_serialized() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let (live, peak) = (Arc::new(AtomicUsize::new(0)), Arc::new(AtomicUsize::new(0)));
        let (l2, p2) = (live.clone(), peak.clone());
        tokio::spawn(async move {
            loop {
                let (mut sock, _) = listener.accept().await.unwrap();
                let (l3, p3) = (l2.clone(), p2.clone());
                tokio::spawn(async move {
                    let now = l3.fetch_add(1, Ordering::SeqCst) + 1;
                    p3.fetch_max(now, Ordering::SeqCst);
                    let mut buf = vec![0u8; 1 << 20];
                    let mut got = 0;
                    // read headers + body (Content-Length)
                    loop {
                        let n = sock.read(&mut buf[got..]).await.unwrap_or(0);
                        if n == 0 { break; }
                        got += n;
                        let t = String::from_utf8_lossy(&buf[..got]);
                        if let Some(h) = t.find("\r\n\r\n") {
                            let cl = t[..h].lines().find_map(|l| l.to_ascii_lowercase().strip_prefix("content-length:").map(|v| v.trim().parse::<usize>().unwrap_or(0))).unwrap_or(0);
                            if got >= h + 4 + cl { break; }
                        }
                    }
                    tokio::time::sleep(std::time::Duration::from_millis(120)).await;
                    let body = r#"{"choices":[{"message":{"content":"[500,250]"}}]}"#;
                    let resp = format!("HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len());
                    let _ = sock.write_all(resp.as_bytes()).await;
                    l3.fetch_sub(1, Ordering::SeqCst);
                });
            }
        });
        let _g = ENV_LOCK.lock().await;
        unsafe { std::env::set_var(URL_ENV, format!("http://{addr}/v1/chat/completions")); }
        let png = tiny_png();
        let seq = locate_with(&png, "버튼", DEFAULT_MODEL).await.unwrap();
        let (a, b, c) = tokio::join!(
            locate_with(&png, "버튼", DEFAULT_MODEL),
            locate_with(&png, "버튼", DEFAULT_MODEL),
            locate_with(&png, "버튼", DEFAULT_MODEL)
        );
        unsafe { std::env::remove_var(URL_ENV); }
        for r in [a, b, c] {
            let r = r.unwrap();
            assert_eq!((r.x, r.y), (seq.x, seq.y));
        }
        assert_eq!((seq.x, seq.y), (50, 50));
        assert_eq!(peak.load(Ordering::SeqCst), 1, "local model server saw concurrent requests");
    }

    #[tokio::test]
    async fn sdk_locate_many() {
        assert_eq!(parse_points_list("[[100,200],[300,400]]"), vec![(100.0, 200.0), (300.0, 400.0)]);
        assert_eq!(parse_points_list("1. [10, 20]\n2. [30,40]"), vec![(10.0, 20.0), (30.0, 40.0)]);
        assert!(parse_points_list("no points").is_empty());
        // local model: one question per target, same screenshot
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let hits = Arc::new(AtomicUsize::new(0));
        let h2 = hits.clone();
        tokio::spawn(async move {
            loop {
                let (mut sock, _) = listener.accept().await.unwrap();
                let h3 = h2.clone();
                tokio::spawn(async move {
                    let mut buf = vec![0u8; 1 << 20];
                    let mut got = 0;
                    loop {
                        let n = sock.read(&mut buf[got..]).await.unwrap_or(0);
                        if n == 0 { break; }
                        got += n;
                        let t = String::from_utf8_lossy(&buf[..got]);
                        if let Some(h) = t.find("\r\n\r\n") {
                            let cl = t[..h].lines().find_map(|l| l.to_ascii_lowercase().strip_prefix("content-length:").map(|v| v.trim().parse::<usize>().unwrap_or(0))).unwrap_or(0);
                            if got >= h + 4 + cl { break; }
                        }
                    }
                    let k = h3.fetch_add(1, Ordering::SeqCst);
                    let body = format!(r#"{{"choices":[{{"message":{{"content":"[{},500]"}}}}]}}"#, 100 + 100 * k);
                    let resp = format!("HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len());
                    let _ = sock.write_all(resp.as_bytes()).await;
                });
            }
        });
        let png = tiny_png();
        let ins: Vec<String> = ["검색", "설정", "뒤로"].iter().map(|s| s.to_string()).collect();
        // URL_ENV is process-global; take the gate so the other local-server test cannot interleave.
        let _g = ENV_LOCK.lock().await;
        unsafe { std::env::set_var(URL_ENV, format!("http://{addr}/v1/chat/completions")); }
        let pts = locate_many_with(&png, &ins, DEFAULT_MODEL).await.unwrap();
        unsafe { std::env::remove_var(URL_ENV); }
        assert_eq!(pts.len(), 3);
        assert_eq!(hits.load(Ordering::SeqCst), 3);
        assert_eq!(pts.iter().map(|p| p.x).collect::<Vec<_>>(), vec![10, 20, 30]);
    }
}

