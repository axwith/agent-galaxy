//! Visual heuristics complementing Android `dumpsys` for banner & call guards.

use image::GenericImageView;

use crate::error::VisionResult;

/// Detect a high-contrast floating banner card near the top notification band (`y in 4%..18%`).
pub fn visual_top_banner_hint(png_bytes: &[u8]) -> VisionResult<bool> {
    let img = image::load_from_memory(png_bytes)?;
    let (w, h) = img.dimensions();
    if w < 100 || h < 200 {
        return Ok(false);
    }
    let rgb = img.to_rgb8();
    // Compare edge contrast across top card border (y ~ 5%..15%) vs body
    let y_band_start = (h as f64 * 0.045) as u32;
    let y_band_end = (h as f64 * 0.16) as u32;
    let x_margin = (w as f64 * 0.08) as u32;
    let mut strong_edges = 0u32;
    let mut samples = 0u32;
    for y in (y_band_start..y_band_end).step_by(4) {
        let p_in = rgb.get_pixel(x_margin, y);
        let p_out = rgb.get_pixel(2, y);
        let d = p_in[0]
            .abs_diff(p_out[0])
            .max(p_in[1].abs_diff(p_out[1]))
            .max(p_in[2].abs_diff(p_out[2]));
        if d > 45 {
            strong_edges += 1;
        }
        samples += 1;
    }
    Ok(samples > 0 && (f64::from(strong_edges) / f64::from(samples)) > 0.72)
}
