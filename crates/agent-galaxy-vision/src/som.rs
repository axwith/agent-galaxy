//! Pure-Rust `#3A5CFF` Electric Cobalt Set-of-Mark (`0001..00NN`) renderer,
//! translucent pixel coordinate grid overlay, region crop, and MCP inline JPEG/PNG encoder.

use std::io::Cursor;

use ab_glyph::{Font, FontVec, PxScale, ScaleFont};
use base64::Engine;
use base64::engine::general_purpose::STANDARD as B64;
use image::codecs::jpeg::JpegEncoder;
use image::imageops::FilterType;
use image::{DynamicImage, GenericImageView, ImageFormat, Rgba, RgbaImage};
use serde::{Deserialize, Serialize};

use crate::error::{VisionError, VisionResult};
use crate::ocr::UiElement;

/// Editorial Electric Cobalt Set-of-Mark palette (`#3A5CFF`).
pub const SOM_COBALT: Rgba<u8> = Rgba([58, 92, 255, 255]);
pub const SOM_COBALT_LINE: Rgba<u8> = Rgba([58, 92, 255, 238]);
pub const SOM_WHITE: Rgba<u8> = Rgba([255, 255, 255, 255]);

pub const DEFAULT_INLINE_IMAGE_FORMAT: &str = "jpeg";
pub const DEFAULT_INLINE_IMAGE_MAX_DIM: u32 = 1024;
pub const DEFAULT_INLINE_IMAGE_QUALITY: u8 = 82;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct RegionCrop {
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InlineImageBlock {
    #[serde(rename = "type")]
    pub block_type: String,
    pub data: String,
    #[serde(rename = "mimeType")]
    pub mime_type: String,
}

fn alpha_blend(img: &mut RgbaImage, x: i32, y: i32, color: Rgba<u8>) {
    if x < 0 || y < 0 {
        return;
    }
    let (ux, uy) = (x as u32, y as u32);
    if ux >= img.width() || uy >= img.height() {
        return;
    }
    let a = f32::from(color[3]) / 255.0;
    if a <= 0.0 {
        return;
    }
    let dst = img.get_pixel_mut(ux, uy);
    if a >= 0.999 {
        *dst = Rgba([color[0], color[1], color[2], 255]);
        return;
    }
    let inv = 1.0 - a;
    dst[0] = (f32::from(color[0]) * a + f32::from(dst[0]) * inv).round() as u8;
    dst[1] = (f32::from(color[1]) * a + f32::from(dst[1]) * inv).round() as u8;
    dst[2] = (f32::from(color[2]) * a + f32::from(dst[2]) * inv).round() as u8;
    dst[3] = 255;
}

fn fill_rect(img: &mut RgbaImage, x0: i32, y0: i32, x1: i32, y1: i32, color: Rgba<u8>) {
    let min_x = x0.max(0);
    let min_y = y0.max(0);
    let max_x = x1.min(img.width() as i32 - 1);
    let max_y = y1.min(img.height() as i32 - 1);
    for y in min_y..=max_y {
        for x in min_x..=max_x {
            alpha_blend(img, x, y, color);
        }
    }
}

fn stroke_rect(
    img: &mut RgbaImage,
    x0: i32,
    y0: i32,
    x1: i32,
    y1: i32,
    width: i32,
    color: Rgba<u8>,
) {
    let w = width.max(1);
    fill_rect(img, x0, y0, x1, y0 + w - 1, color);
    fill_rect(img, x0, y1 - w + 1, x1, y1, color);
    fill_rect(img, x0, y0, x0 + w - 1, y1, color);
    fill_rect(img, x1 - w + 1, y0, x1, y1, color);
}

fn load_mono_font() -> Option<FontVec> {
    for path in [
        "/usr/share/fonts/TTF/JetBrainsMono-Medium.ttf",
        "/usr/share/fonts/TTF/DejaVuSansMono.ttf",
        "/usr/share/fonts/truetype/dejavu/DejaVuSansMono.ttf",
        "/usr/share/fonts/truetype/dejavu/DejaVuSans-Bold.ttf",
        "/usr/share/fonts/truetype/liberation/LiberationMono-Regular.ttf",
        "/System/Library/Fonts/SFNSMono.ttf",
        "/System/Library/Fonts/Monaco.ttf",
        "C:/Windows/Fonts/consola.ttf",
    ] {
        if let Ok(bytes) = std::fs::read(path) {
            if let Ok(font) = FontVec::try_from_vec(bytes) {
                return Some(font);
            }
        }
    }
    None
}

fn glyph_5x7(ch: char) -> [u8; 7] {
    match ch.to_ascii_uppercase() {
        '0' => [0x0E, 0x11, 0x13, 0x15, 0x19, 0x11, 0x0E],
        '1' => [0x04, 0x0C, 0x04, 0x04, 0x04, 0x04, 0x0E],
        '2' => [0x0E, 0x11, 0x01, 0x02, 0x04, 0x08, 0x1F],
        '3' => [0x1E, 0x01, 0x01, 0x0E, 0x01, 0x01, 0x1E],
        '4' => [0x02, 0x06, 0x0A, 0x12, 0x1F, 0x02, 0x02],
        '5' => [0x1F, 0x10, 0x1E, 0x01, 0x01, 0x11, 0x0E],
        '6' => [0x06, 0x08, 0x10, 0x1E, 0x11, 0x11, 0x0E],
        '7' => [0x1F, 0x01, 0x02, 0x04, 0x08, 0x08, 0x08],
        '8' => [0x0E, 0x11, 0x11, 0x0E, 0x11, 0x11, 0x0E],
        '9' => [0x0E, 0x11, 0x11, 0x0F, 0x01, 0x02, 0x0C],
        'X' => [0x11, 0x11, 0x0A, 0x04, 0x0A, 0x11, 0x11],
        'Y' => [0x11, 0x11, 0x0A, 0x04, 0x04, 0x04, 0x04],
        _ => [0x00; 7],
    }
}

fn draw_ascii_text(
    img: &mut RgbaImage,
    font: Option<&FontVec>,
    text: &str,
    x: i32,
    y: i32,
    px: f32,
    color: Rgba<u8>,
) {
    if let Some(f) = font {
        let scale = PxScale::from(px);
        let scaled = f.as_scaled(scale);
        let ascent = scaled.ascent();
        let mut cursor_x = x as f32;
        for ch in text.chars() {
            let gid = f.glyph_id(ch);
            let glyph =
                gid.with_scale_and_position(scale, ab_glyph::point(cursor_x, y as f32 + ascent));
            if let Some(outlined) = f.outline_glyph(glyph) {
                let bb = outlined.px_bounds();
                outlined.draw(|gx, gy, cov| {
                    let alpha = (cov * f32::from(color[3])).round().clamp(0.0, 255.0) as u8;
                    if alpha > 0 {
                        alpha_blend(
                            img,
                            bb.min.x as i32 + gx as i32,
                            bb.min.y as i32 + gy as i32,
                            Rgba([color[0], color[1], color[2], alpha]),
                        );
                    }
                });
            }
            cursor_x += scaled.h_advance(gid);
        }
        return;
    }

    let step = (px / 7.0).round().max(1.0) as i32;
    let mut cx = x;
    for ch in text.chars() {
        let rows = glyph_5x7(ch);
        for (ry, bits) in rows.iter().enumerate() {
            for rx in 0..5 {
                if (bits >> (4 - rx)) & 1 == 1 {
                    fill_rect(
                        img,
                        cx + rx * step,
                        y + ry as i32 * step,
                        cx + (rx + 1) * step - 1,
                        y + (ry as i32 + 1) * step - 1,
                        color,
                    );
                }
            }
        }
        cx += 6 * step;
    }
}

fn rects_overlap(a: (i32, i32, i32, i32), b: (i32, i32, i32, i32)) -> bool {
    a.0 < b.2 && a.2 > b.0 && a.1 < b.3 && a.3 > b.1
}

/// Overlay `#3A5CFF` Electric Cobalt Set-of-Mark badges (`0001..00NN`) aligned 1:1 with `@e1..@eN`.
pub fn draw_som_markup(png_bytes: &[u8], elements: &[UiElement]) -> VisionResult<Vec<u8>> {
    let mut img = image::load_from_memory(png_bytes)?.to_rgba8();
    let font = load_mono_font();
    let badge_font_px = ((img.width() as f32 / 1080.0) * 18.0).clamp(13.0, 24.0);
    let badge_w = (badge_font_px * 3.1).round() as i32;
    let badge_h = (badge_font_px * 1.45).round() as i32;
    let mut placed: Vec<(i32, i32, i32, i32)> = Vec::with_capacity(elements.len());

    for (idx, el) in elements.iter().enumerate() {
        let num = el
            .element_ref
            .strip_prefix("@e")
            .and_then(|s| s.parse::<usize>().ok())
            .unwrap_or(idx + 1);
        let tag = format!("{num:04}");
        let b = el.bounds;
        stroke_rect(&mut img, b.x, b.y, b.x2(), b.y2(), 2, SOM_COBALT_LINE);

        let candidates = [
            (b.x, (b.y - badge_h).max(0)),
            (b.x, b.y),
            ((b.x2() - badge_w).max(0), b.y),
            (b.x, (b.y2() - badge_h).max(0)),
        ];
        let mut chosen = candidates[0];
        for cand in candidates {
            let rect = (cand.0, cand.1, cand.0 + badge_w, cand.1 + badge_h);
            if !placed.iter().any(|p| rects_overlap(*p, rect)) {
                chosen = cand;
                break;
            }
        }
        let rect = (
            chosen.0.clamp(0, (img.width() as i32 - badge_w).max(0)),
            chosen.1.clamp(0, (img.height() as i32 - badge_h).max(0)),
            (chosen.0 + badge_w).min(img.width() as i32 - 1),
            (chosen.1 + badge_h).min(img.height() as i32 - 1),
        );
        placed.push(rect);
        fill_rect(&mut img, rect.0, rect.1, rect.2, rect.3, SOM_COBALT);
        draw_ascii_text(
            &mut img,
            font.as_ref(),
            &tag,
            rect.0 + 4,
            rect.1 + 2,
            badge_font_px,
            SOM_WHITE,
        );
    }

    let mut out = Vec::new();
    DynamicImage::ImageRgba8(img).write_to(&mut Cursor::new(&mut out), ImageFormat::Png)?;
    Ok(out)
}

/// Overlay a translucent pixel coordinate grid (`grid_step` px spacing).
pub fn draw_coordinate_grid(png_bytes: &[u8], grid_step: u32) -> VisionResult<Vec<u8>> {
    let step = grid_step.max(40);
    let mut img = image::load_from_memory(png_bytes)?.to_rgba8();
    let font = load_mono_font();
    let line_color = Rgba([0, 212, 255, 110]);
    let label_bg = Rgba([0, 0, 0, 150]);
    let (w, h) = (img.width(), img.height());

    let mut x = step;
    while x < w {
        fill_rect(&mut img, x as i32, 0, x as i32, h as i32 - 1, line_color);
        fill_rect(&mut img, x as i32 + 2, 4, x as i32 + 52, 24, label_bg);
        draw_ascii_text(
            &mut img,
            font.as_ref(),
            &x.to_string(),
            x as i32 + 4,
            6,
            14.0,
            SOM_WHITE,
        );
        x += step;
    }
    let mut y = step;
    while y < h {
        fill_rect(&mut img, 0, y as i32, w as i32 - 1, y as i32, line_color);
        fill_rect(&mut img, 4, y as i32 + 2, 54, y as i32 + 22, label_bg);
        draw_ascii_text(
            &mut img,
            font.as_ref(),
            &y.to_string(),
            6,
            y as i32 + 4,
            14.0,
            SOM_WHITE,
        );
        y += step;
    }

    let mut out = Vec::new();
    DynamicImage::ImageRgba8(img).write_to(&mut Cursor::new(&mut out), ImageFormat::Png)?;
    Ok(out)
}

/// Crop `region` and optionally scale longest edge to `max_dim`, returning PNG bytes.
pub fn transform_png(
    png_bytes: &[u8],
    region: Option<RegionCrop>,
    max_dim: Option<u32>,
) -> VisionResult<(Vec<u8>, u32, u32)> {
    let mut img = image::load_from_memory(png_bytes)?;
    if let Some(r) = region {
        let (w, h) = img.dimensions();
        if r.x >= w || r.y >= h || r.width == 0 || r.height == 0 {
            return Err(VisionError::InvalidArgs(format!(
                "Crop region {r:?} out of image bounds {w}x{h}."
            )));
        }
        let cw = r.width.min(w - r.x);
        let ch = r.height.min(h - r.y);
        img = img.crop_imm(r.x, r.y, cw, ch);
    }
    if let Some(limit) = max_dim {
        let (w, h) = img.dimensions();
        let longest = w.max(h);
        if limit > 0 && longest > limit {
            let scale = f64::from(limit) / f64::from(longest);
            let nw = (f64::from(w) * scale).round().max(1.0) as u32;
            let nh = (f64::from(h) * scale).round().max(1.0) as u32;
            img = img.resize_exact(nw, nh, FilterType::Triangle);
        }
    }
    let (fw, fh) = img.dimensions();
    let mut out = Vec::new();
    img.write_to(&mut Cursor::new(&mut out), ImageFormat::Png)?;
    Ok((out, fw, fh))
}

/// Encode PNG bytes into a compact MCP inline image block (default JPEG `max_dim=1024, q=82`).
pub fn encode_inline_image(
    png_bytes: &[u8],
    format: Option<&str>,
    max_dim: Option<u32>,
    quality: Option<u8>,
) -> VisionResult<InlineImageBlock> {
    let fmt = format
        .unwrap_or(DEFAULT_INLINE_IMAGE_FORMAT)
        .trim()
        .to_ascii_lowercase();
    let limit = max_dim.unwrap_or(DEFAULT_INLINE_IMAGE_MAX_DIM);
    let q = quality
        .unwrap_or(DEFAULT_INLINE_IMAGE_QUALITY)
        .clamp(10, 100);

    let (scaled_png, _, _) = transform_png(png_bytes, None, Some(limit))?;
    if fmt == "png" {
        return Ok(InlineImageBlock {
            block_type: "image".into(),
            data: B64.encode(&scaled_png),
            mime_type: "image/png".into(),
        });
    }

    let rgb = image::load_from_memory(&scaled_png)?.to_rgb8();
    let mut jpg = Vec::new();
    let mut enc = JpegEncoder::new_with_quality(&mut jpg, q);
    enc.encode_image(&DynamicImage::ImageRgb8(rgb))?;
    Ok(InlineImageBlock {
        block_type: "image".into(),
        data: B64.encode(&jpg),
        mime_type: "image/jpeg".into(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ocr::BBox;

    #[test]
    fn draws_som_badges_grid_and_encodes_inline_jpeg() {
        let img = RgbaImage::from_pixel(400, 800, Rgba([245, 245, 245, 255]));
        let mut raw_png = Vec::new();
        DynamicImage::ImageRgba8(img)
            .write_to(&mut Cursor::new(&mut raw_png), ImageFormat::Png)
            .unwrap();

        let elems = vec![UiElement {
            element_ref: "@e1".into(),
            label: "Settings".into(),
            role: "button".into(),
            source: "helper_dex".into(),
            bounds: BBox::new(40, 100, 200, 60),
            center: (140, 130),
            resource_id: None,
            package: None,
            clickable: true,
            enabled: true,
            confidence: None,
        }];
        let som_png = draw_som_markup(&raw_png, &elems).unwrap();
        assert_eq!(&som_png[..8], b"\x89PNG\r\n\x1a\n");
        let grid_png = draw_coordinate_grid(&som_png, 200).unwrap();
        assert_eq!(&grid_png[..8], b"\x89PNG\r\n\x1a\n");

        let block = encode_inline_image(&grid_png, Some("jpeg"), Some(512), Some(80)).unwrap();
        assert_eq!(block.mime_type, "image/jpeg");
        assert!(!block.data.is_empty());
    }
}
