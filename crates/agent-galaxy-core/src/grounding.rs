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

async fn post_json(body: &Value, timeout: Duration) -> CoreResult<Value> {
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

/// Ask the model where `instruction` is on `png` (raw PNG bytes); returns device pixel coordinates.
pub async fn locate(png: &[u8], instruction: &str) -> CoreResult<GroundPoint> {
    let (w, h) = png_size(png)?;
    let model = std::env::var(MODEL_ENV).ok().filter(|s| !s.trim().is_empty()).unwrap_or_else(|| DEFAULT_MODEL.into());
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
    let t = Instant::now();
    let resp = post_json(&body, Duration::from_secs(90)).await?;
    let ms = t.elapsed().as_millis();
    let raw = resp["choices"][0]["message"]["content"].as_str().unwrap_or_default().to_string();
    let (nx, ny) = parse_point(&raw).ok_or_else(|| {
        CoreError::coded("NOT_FOUND", format!("UI-Venus gave no point for {instruction:?} (raw: {raw:?})"))
    })?;
    let cx = nx.clamp(0.0, 1000.0) / 1000.0 * w as f64;
    let cy = ny.clamp(0.0, 1000.0) / 1000.0 * h as f64;
    Ok(GroundPoint { x: cx.round() as i32, y: cy.round() as i32, norm: [nx, ny], raw, model, ms })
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
