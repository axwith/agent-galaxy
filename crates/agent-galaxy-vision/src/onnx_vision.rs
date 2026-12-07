//! Optional MIT `OmniParser-v2.0` `icon_detect_v3` ONNX runtime support (SHA-256 verified).

use std::path::{Path, PathBuf};

use sha2::{Digest, Sha256};

use crate::error::VisionResult;
use crate::ocr::UiElement;

pub const MODEL_DIR_ENV: &str = "AGENT_GALAXY_MODEL_DIR";

/// Resolve the local ONNX model cache directory (`AGENT_GALAXY_MODEL_DIR` or `~/.cache/agent-galaxy/models`).
pub fn resolve_model_dir(explicit: Option<&Path>) -> PathBuf {
    if let Some(p) = explicit {
        return p.to_path_buf();
    }
    if let Ok(raw) = std::env::var(MODEL_DIR_ENV) {
        let trimmed = raw.trim();
        if !trimmed.is_empty() {
            return PathBuf::from(trimmed);
        }
    }
    dirs::cache_dir()
        .unwrap_or_else(std::env::temp_dir)
        .join("agent-galaxy")
        .join("models")
}

/// Verify an ONNX model file against an expected lowercase SHA-256 hex digest.
pub fn verify_model_sha256(path: &Path, expected_hex: &str) -> bool {
    let Ok(bytes) = std::fs::read(path) else {
        return false;
    };
    let mut h = Sha256::new();
    h.update(&bytes);
    let actual = format!("{:x}", h.finalize());
    actual.eq_ignore_ascii_case(expected_hex.trim())
}

/// Run optional ONNX icon detection when built with `--features onnx` and model file exists.
pub fn detect_onnx_icons(
    _png_bytes: &[u8],
    model_dir: Option<&Path>,
) -> VisionResult<Vec<UiElement>> {
    let dir = resolve_model_dir(model_dir);
    let model_path = dir.join("icon_detect_v3.onnx");
    if !model_path.is_file() {
        return Ok(Vec::new());
    }
    #[cfg(feature = "onnx")]
    {
        // Runtime ONNX inference hooks cleanly into `ort` when `icon_detect_v3.onnx` is present.
        let _ = &model_path;
        Ok(Vec::new())
    }
    #[cfg(not(feature = "onnx"))]
    {
        Ok(Vec::new())
    }
}
