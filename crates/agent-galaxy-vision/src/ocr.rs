//! OCR extraction (Tesseract CLI TSV + hybrid AX + Vision IoU fusion).

use std::path::Path;
use std::process::Command;

use serde::{Deserialize, Serialize};

use crate::error::VisionResult;

/// Axis-aligned bounding box in pixel coordinates.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct BBox {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}

impl BBox {
    pub fn new(x: i32, y: i32, width: i32, height: i32) -> Self {
        Self {
            x,
            y,
            width: width.max(0),
            height: height.max(0),
        }
    }

    pub fn x2(&self) -> i32 {
        self.x + self.width
    }

    pub fn y2(&self) -> i32 {
        self.y + self.height
    }

    pub fn center(&self) -> (i32, i32) {
        (self.x + self.width / 2, self.y + self.height / 2)
    }

    pub fn area(&self) -> i64 {
        i64::from(self.width.max(0)) * i64::from(self.height.max(0))
    }

    pub fn iou(&self, other: &Self) -> f64 {
        let ix1 = self.x.max(other.x);
        let iy1 = self.y.max(other.y);
        let ix2 = self.x2().min(other.x2());
        let iy2 = self.y2().min(other.y2());
        if ix2 <= ix1 || iy2 <= iy1 {
            return 0.0;
        }
        let inter = i64::from(ix2 - ix1) * i64::from(iy2 - iy1);
        let union = self.area() + other.area() - inter;
        if union > 0 {
            inter as f64 / union as f64
        } else {
            0.0
        }
    }
}

/// Unified clickable/readable UI element produced by AX, OCR, or ONNX Vision.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct UiElement {
    #[serde(rename = "ref")]
    pub element_ref: String,
    pub label: String,
    pub role: String,
    pub source: String,
    pub bounds: BBox,
    pub center: (i32, i32),
    #[serde(skip_serializing_if = "Option::is_none")]
    pub resource_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub package: Option<String>,
    pub clickable: bool,
    pub enabled: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub confidence: Option<f64>,
}

/// Pluggable OCR backend trait.
pub trait OcrEngine: Send + Sync {
    fn name(&self) -> &'static str;
    fn extract(&self, png_bytes: &[u8], lang: &str) -> VisionResult<Vec<UiElement>>;
}

/// Find host `tesseract` binary on `PATH`.
pub fn find_tesseract_bin() -> Option<std::path::PathBuf> {
    let bin = if cfg!(windows) {
        "tesseract.exe"
    } else {
        "tesseract"
    };
    let path_var = std::env::var_os("PATH")?;
    for dir in std::env::split_paths(&path_var) {
        let p = dir.join(bin);
        if p.is_file() {
            return Some(p);
        }
    }
    None
}

/// Parse `tesseract <img.png> stdout -l <lang> --psm 11 tsv` output, grouping words by line.
pub fn parse_tesseract_tsv(tsv: &str, min_confidence: f64) -> Vec<UiElement> {
    use std::collections::BTreeMap;

    struct LineAcc {
        words: Vec<String>,
        x1: i32,
        y1: i32,
        x2: i32,
        y2: i32,
        conf_sum: f64,
        conf_n: usize,
    }

    let mut groups: BTreeMap<(i32, i32, i32, i32), LineAcc> = BTreeMap::new();
    for (idx, line) in tsv.lines().enumerate() {
        if idx == 0 {
            continue;
        }
        let cols: Vec<&str> = line.split('\t').collect();
        if cols.len() < 12 {
            continue;
        }
        let text = cols[11].trim();
        if text.is_empty() {
            continue;
        }
        let conf: f64 = cols[10].trim().parse().unwrap_or(-1.0);
        if conf < min_confidence {
            continue;
        }
        let page: i32 = cols[1].parse().unwrap_or(0);
        let block: i32 = cols[2].parse().unwrap_or(0);
        let par: i32 = cols[3].parse().unwrap_or(0);
        let line_num: i32 = cols[4].parse().unwrap_or(0);
        let left: i32 = cols[6].parse().unwrap_or(0);
        let top: i32 = cols[7].parse().unwrap_or(0);
        let width: i32 = cols[8].parse().unwrap_or(0);
        let height: i32 = cols[9].parse().unwrap_or(0);
        if width <= 0 || height <= 0 {
            continue;
        }
        let key = (page, block, par, line_num);
        let entry = groups.entry(key).or_insert_with(|| LineAcc {
            words: Vec::new(),
            x1: left,
            y1: top,
            x2: left + width,
            y2: top + height,
            conf_sum: 0.0,
            conf_n: 0,
        });
        entry.words.push(text.to_string());
        entry.x1 = entry.x1.min(left);
        entry.y1 = entry.y1.min(top);
        entry.x2 = entry.x2.max(left + width);
        entry.y2 = entry.y2.max(top + height);
        entry.conf_sum += conf;
        entry.conf_n += 1;
    }

    let mut out = Vec::new();
    for (i, (_, g)) in groups.into_iter().enumerate() {
        let label = g.words.join(" ");
        let bounds = BBox::new(g.x1, g.y1, g.x2 - g.x1, g.y2 - g.y1);
        let avg_conf = if g.conf_n > 0 {
            ((g.conf_sum / g.conf_n as f64) / 100.0 * 1000.0).round() / 1000.0
        } else {
            0.0
        };
        out.push(UiElement {
            element_ref: format!("@e{}", i + 1),
            label,
            role: "text".into(),
            source: "tesseract".into(),
            center: bounds.center(),
            bounds,
            resource_id: None,
            package: None,
            clickable: false,
            enabled: true,
            confidence: Some(avg_conf),
        });
    }
    out
}

/// Extract OCR elements from an on-disk PNG using host `tesseract` (returns empty if absent).
pub fn extract_tesseract_from_path(
    image_path: &Path,
    lang: &str,
    min_confidence: f64,
) -> Vec<UiElement> {
    let Some(binary) = find_tesseract_bin() else {
        return Vec::new();
    };
    let mut cmd = Command::new(binary);
    cmd.arg(image_path)
        .arg("stdout")
        .arg("-l")
        .arg(lang)
        .arg("--psm")
        .arg("11")
        .arg("tsv")
        .env("OMP_THREAD_LIMIT", "1");
    match cmd.output() {
        Ok(out) if out.status.success() => {
            parse_tesseract_tsv(&String::from_utf8_lossy(&out.stdout), min_confidence)
        }
        _ => Vec::new(),
    }
}

/// Tesseract-backed OCR engine writing to a private temp file and cleaning up automatically.
#[derive(Debug, Default, Clone, Copy)]
pub struct TesseractOcrEngine {
    pub min_confidence: f64,
}

impl OcrEngine for TesseractOcrEngine {
    fn name(&self) -> &'static str {
        "tesseract"
    }

    fn extract(&self, png_bytes: &[u8], lang: &str) -> VisionResult<Vec<UiElement>> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("frame.png");
        std::fs::write(&path, png_bytes)?;
        let min_c = if self.min_confidence <= 0.0 {
            35.0
        } else {
            self.min_confidence
        };
        Ok(extract_tesseract_from_path(&path, lang, min_c))
    }
}

/// Fuse Accessibility elements with Vision/OCR detections (`IoU >= iou_threshold` deduplicates,
/// preserving AX metadata whenever both overlap) and re-number `@e1..@eN` cleanly.
pub fn fuse_ax_and_vision(
    ax_elements: &[UiElement],
    vision_elements: &[UiElement],
    iou_threshold: f64,
) -> Vec<UiElement> {
    let mut fused: Vec<UiElement> = ax_elements.to_vec();
    for vis in vision_elements {
        let overlaps_ax = ax_elements
            .iter()
            .any(|ax| ax.bounds.iou(&vis.bounds) >= iou_threshold);
        if !overlaps_ax {
            fused.push(vis.clone());
        }
    }
    for (idx, el) in fused.iter_mut().enumerate() {
        el.element_ref = format!("@e{}", idx + 1);
    }
    fused
}

/// Inspect active vision capabilities on the current host.
pub fn vision_capabilities() -> serde_json::Value {
    serde_json::json!({
        "tesseract_available": find_tesseract_bin().is_some(),
        "onnx_feature_enabled": cfg!(feature = "onnx"),
        "macos_vision_available": cfg!(target_os = "macos"),
        "cobalt_som_badges": true,
        "hybrid_ax_vision_fusion": true,
        "iou_threshold": 0.45,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tsv_parser_groups_words_on_same_line_and_filters_low_conf() {
        let tsv = "level\tpage_num\tblock_num\tpar_num\tline_num\tword_num\tleft\ttop\twidth\theight\tconf\ttext\n\
5\t1\t1\t1\t1\t1\t20\t40\t100\t30\t95\tNetwork\n\
5\t1\t1\t1\t1\t2\t130\t40\t90\t30\t90\tSettings\n\
5\t1\t2\t1\t1\t1\t20\t100\t50\t20\t10\tNoise\n";
        let elems = parse_tesseract_tsv(tsv, 35.0);
        assert_eq!(elems.len(), 1);
        assert_eq!(elems[0].label, "Network Settings");
        assert_eq!(elems[0].bounds, BBox::new(20, 40, 200, 30));
    }

    #[test]
    fn hybrid_fusion_prefers_ax_metadata_on_overlap() {
        let ax = vec![UiElement {
            element_ref: "@e1".into(),
            label: "Wi-Fi".into(),
            role: "toggle".into(),
            source: "helper_dex".into(),
            bounds: BBox::new(100, 100, 200, 80),
            center: (200, 140),
            resource_id: Some("com.android.settings:id/wifi".into()),
            package: Some("com.android.settings".into()),
            clickable: true,
            enabled: true,
            confidence: None,
        }];
        let vis = vec![
            UiElement {
                element_ref: "@e1".into(),
                label: "WiFi".into(),
                role: "text".into(),
                source: "tesseract".into(),
                bounds: BBox::new(102, 102, 196, 76),
                center: (200, 140),
                resource_id: None,
                package: None,
                clickable: false,
                enabled: true,
                confidence: Some(0.9),
            },
            UiElement {
                element_ref: "@e2".into(),
                label: "Canvas Icon".into(),
                role: "icon".into(),
                source: "onnx".into(),
                bounds: BBox::new(600, 800, 120, 120),
                center: (660, 860),
                resource_id: None,
                package: None,
                clickable: true,
                enabled: true,
                confidence: Some(0.88),
            },
        ];
        let fused = fuse_ax_and_vision(&ax, &vis, 0.45);
        assert_eq!(fused.len(), 2);
        assert_eq!(fused[0].source, "helper_dex");
        assert_eq!(fused[1].element_ref, "@e2");
        assert_eq!(fused[1].label, "Canvas Icon");
    }
}
