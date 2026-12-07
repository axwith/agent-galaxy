//! Frame pixel diffing (status-bar aware) and structured UI element diffs.

use std::collections::HashSet;

use image::imageops::FilterType;
use serde::{Deserialize, Serialize};

use crate::error::VisionResult;
use crate::ocr::UiElement;

/// Compute normalized pixel change ratio in `[0.0, 1.0]` between two PNG frames,
/// optionally ignoring the top status bar band (`ignore_top_ratio`, e.g. `0.06`).
pub fn frame_diff_ratio(
    png_a: &[u8],
    png_b: &[u8],
    ignore_top_ratio: f64,
    pixel_delta_threshold: u8,
) -> VisionResult<f64> {
    let a = image::load_from_memory(png_a)?
        .resize_exact(160, 320, FilterType::Nearest)
        .to_rgb8();
    let b = image::load_from_memory(png_b)?
        .resize_exact(160, 320, FilterType::Nearest)
        .to_rgb8();

    let start_y = ((320.0 * ignore_top_ratio.clamp(0.0, 0.5)).round() as u32).min(319);
    let mut changed = 0u64;
    let mut total = 0u64;
    for y in start_y..320 {
        for x in 0..160 {
            let pa = a.get_pixel(x, y);
            let pb = b.get_pixel(x, y);
            let diff = pa[0]
                .abs_diff(pb[0])
                .max(pa[1].abs_diff(pb[1]))
                .max(pa[2].abs_diff(pb[2]));
            if diff > pixel_delta_threshold {
                changed += 1;
            }
            total += 1;
        }
    }
    if total == 0 {
        Ok(0.0)
    } else {
        Ok(((changed as f64 / total as f64) * 10_000.0).round() / 10_000.0)
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ObservationDiff {
    pub screen_changed: bool,
    pub added_labels: Vec<String>,
    pub removed_labels: Vec<String>,
    pub previous_count: usize,
    pub current_count: usize,
}

/// Compute a concise label diff between two consecutive element snapshots.
pub fn diff_elements(prev: &[UiElement], curr: &[UiElement]) -> ObservationDiff {
    let prev_set: HashSet<&str> = prev
        .iter()
        .map(|e| e.label.trim())
        .filter(|s| !s.is_empty())
        .collect();
    let curr_set: HashSet<&str> = curr
        .iter()
        .map(|e| e.label.trim())
        .filter(|s| !s.is_empty())
        .collect();

    let mut added: Vec<String> = curr_set
        .difference(&prev_set)
        .map(|s| (*s).to_string())
        .collect();
    let mut removed: Vec<String> = prev_set
        .difference(&curr_set)
        .map(|s| (*s).to_string())
        .collect();
    added.sort();
    removed.sort();
    let screen_changed = !added.is_empty() || !removed.is_empty() || prev.len() != curr.len();
    ObservationDiff {
        screen_changed,
        added_labels: added,
        removed_labels: removed,
        previous_count: prev.len(),
        current_count: curr.len(),
    }
}
