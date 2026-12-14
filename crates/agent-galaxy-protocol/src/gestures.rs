//! Android keycode tables, modifier combos, directional swipes, decelerating drags, and pinch plans.

use crate::error::{ProtocolError, ProtocolResult};
use crate::types::{KeyStroke, ScreenGeometry};

// Core Android KeyEvent constants
pub const KEYCODE_HOME: i32 = 3;
pub const KEYCODE_BACK: i32 = 4;
pub const KEYCODE_VOLUME_UP: i32 = 24;
pub const KEYCODE_VOLUME_DOWN: i32 = 25;
pub const KEYCODE_POWER: i32 = 26;
pub const KEYCODE_TAB: i32 = 61;
pub const KEYCODE_SPACE: i32 = 62;
pub const KEYCODE_ENTER: i32 = 66;
pub const KEYCODE_DEL: i32 = 67;
pub const KEYCODE_FORWARD_DEL: i32 = 112;
pub const KEYCODE_ESCAPE: i32 = 111;
pub const KEYCODE_CTRL_LEFT: i32 = 113;
pub const KEYCODE_SHIFT_LEFT: i32 = 59;
pub const KEYCODE_ALT_LEFT: i32 = 57;
pub const KEYCODE_META_LEFT: i32 = 117;
pub const KEYCODE_VOLUME_MUTE: i32 = 164;
pub const KEYCODE_APP_SWITCH: i32 = 187;
pub const KEYCODE_ASSIST: i32 = 219;
pub const KEYCODE_WAKEUP: i32 = 224;
pub const KEYCODE_SLEEP: i32 = 223;
pub const KEYCODE_PASTE: i32 = 279;

pub const META_ALT_ON: i32 = 0x02;
pub const META_ALT_LEFT_ON: i32 = 0x10;
pub const META_SHIFT_ON: i32 = 0x01;
pub const META_SHIFT_LEFT_ON: i32 = 0x40;
pub const META_CTRL_ON: i32 = 0x1000;
pub const META_CTRL_LEFT_ON: i32 = 0x2000;
pub const META_META_ON: i32 = 0x10000;
pub const META_META_LEFT_ON: i32 = 0x20000;

/// Resolve a hardware/navigation button name into an Android `KEYCODE_*`.
pub fn resolve_button_keycode(button: &str) -> ProtocolResult<i32> {
    match button.trim().to_ascii_lowercase().as_str() {
        "home" => Ok(KEYCODE_HOME),
        "back" => Ok(KEYCODE_BACK),
        "recents" | "app_switch" | "overview" => Ok(KEYCODE_APP_SWITCH),
        "power" | "lock" => Ok(KEYCODE_POWER),
        "sleep" => Ok(KEYCODE_SLEEP),
        "wakeup" | "wake" => Ok(KEYCODE_WAKEUP),
        "volume_up" | "vol_up" => Ok(KEYCODE_VOLUME_UP),
        "volume_down" | "vol_down" => Ok(KEYCODE_VOLUME_DOWN),
        "mute" | "volume_mute" => Ok(KEYCODE_VOLUME_MUTE),
        "assistant" | "assist" => Ok(KEYCODE_ASSIST),
        other => Err(ProtocolError::coded(
            "INVALID_PARAMS",
            format!("Unsupported button '{other}'"),
        )),
    }
}

fn named_keycode(token: &str) -> Option<i32> {
    if let Ok(num) = token.parse::<i32>() {
        if num > 0 {
            return Some(num);
        }
    }
    let lower = token.to_ascii_lowercase();
    let stripped = lower.strip_prefix("keycode_").unwrap_or(&lower);
    if stripped.len() == 1 {
        let ch = stripped.chars().next()?;
        if ch.is_ascii_lowercase() {
            return Some(29 + (ch as i32 - 'a' as i32));
        }
        if ch.is_ascii_digit() {
            return Some(7 + (ch as i32 - '0' as i32));
        }
    }
    match stripped {
        "enter" | "return" => Some(KEYCODE_ENTER),
        "tab" => Some(KEYCODE_TAB),
        "space" => Some(KEYCODE_SPACE),
        "backspace" | "del" | "delete" => Some(KEYCODE_DEL),
        "forward_del" | "forward_delete" => Some(KEYCODE_FORWARD_DEL),
        "esc" | "escape" => Some(KEYCODE_ESCAPE),
        "up" | "dpad_up" => Some(19),
        "down" | "dpad_down" => Some(20),
        "left" | "dpad_left" => Some(21),
        "right" | "dpad_right" => Some(22),
        "center" | "dpad_center" => Some(23),
        "home" => Some(KEYCODE_HOME),
        "back" => Some(KEYCODE_BACK),
        "recents" | "app_switch" => Some(KEYCODE_APP_SWITCH),
        "power" | "lock" => Some(KEYCODE_POWER),
        "volume_up" => Some(KEYCODE_VOLUME_UP),
        "volume_down" => Some(KEYCODE_VOLUME_DOWN),
        "mute" | "volume_mute" => Some(KEYCODE_VOLUME_MUTE),
        "media_play_pause" => Some(85),
        "media_play" => Some(126),
        "media_pause" => Some(127),
        "paste" => Some(KEYCODE_PASTE),
        "copy" => Some(278),
        "cut" => Some(277),
        "page_up" => Some(92),
        "page_down" => Some(93),
        "move_home" => Some(122),
        "move_end" => Some(123),
        "search" => Some(84),
        "menu" => Some(82),
        _ => None,
    }
}

/// Resolve a key name or modifier combo (e.g. `"enter"`, `"ctrl+a"`, `"cmd+v"`, `"shift+tab"`).
pub fn resolve_key_spec(spec: &str) -> ProtocolResult<KeyStroke> {
    let raw = spec.trim();
    if raw.is_empty() {
        return Err(ProtocolError::coded(
            "INVALID_PARAMS",
            "Key spec cannot be empty.",
        ));
    }
    let parts: Vec<String> = raw
        .split('+')
        .map(|p| p.trim().to_ascii_lowercase())
        .filter(|p| !p.is_empty())
        .collect();
    if parts.is_empty() {
        return Err(ProtocolError::coded(
            "INVALID_PARAMS",
            "Key spec cannot be empty.",
        ));
    }

    let mut metastate = 0i32;
    let mut mod_keycodes = Vec::new();
    let mut mod_names = Vec::new();

    for mod_part in &parts[..parts.len() - 1] {
        match mod_part.as_str() {
            // Map `cmd`/`command` -> CTRL for ergonomic cross-platform parity with agent-iphone
            "ctrl" | "control" | "cmd" | "command" => {
                metastate |= META_CTRL_ON | META_CTRL_LEFT_ON;
                if !mod_keycodes.contains(&KEYCODE_CTRL_LEFT) {
                    mod_keycodes.push(KEYCODE_CTRL_LEFT);
                    mod_names.push("ctrl");
                }
            }
            "shift" => {
                metastate |= META_SHIFT_ON | META_SHIFT_LEFT_ON;
                if !mod_keycodes.contains(&KEYCODE_SHIFT_LEFT) {
                    mod_keycodes.push(KEYCODE_SHIFT_LEFT);
                    mod_names.push("shift");
                }
            }
            "alt" | "option" => {
                metastate |= META_ALT_ON | META_ALT_LEFT_ON;
                if !mod_keycodes.contains(&KEYCODE_ALT_LEFT) {
                    mod_keycodes.push(KEYCODE_ALT_LEFT);
                    mod_names.push("alt");
                }
            }
            "meta" | "super" | "win" => {
                metastate |= META_META_ON | META_META_LEFT_ON;
                if !mod_keycodes.contains(&KEYCODE_META_LEFT) {
                    mod_keycodes.push(KEYCODE_META_LEFT);
                    mod_names.push("meta");
                }
            }
            other => {
                return Err(ProtocolError::coded(
                    "INVALID_PARAMS",
                    format!("Unknown key modifier '{other}' in '{spec}'"),
                ));
            }
        }
    }

    let key_token = parts.last().expect("non-empty parts");
    let keycode = named_keycode(key_token).ok_or_else(|| {
        ProtocolError::coded(
            "INVALID_PARAMS",
            format!("Unsupported key '{key_token}' in '{spec}'"),
        )
    })?;

    let canonical = if mod_names.is_empty() {
        key_token.clone()
    } else {
        format!("{}+{key_token}", mod_names.join("+"))
    };

    Ok(KeyStroke {
        keycode,
        metastate,
        modifier_keycodes: mod_keycodes,
        canonical,
    })
}

/// Compute `(x1, y1, x2, y2)` pixel endpoints for a named swipe direction.
pub fn directional_swipe_coords(
    direction: &str,
    geometry: ScreenGeometry,
) -> ProtocolResult<(i32, i32, i32, i32)> {
    let w = geometry.width as f64;
    let h = geometry.height as f64;
    let cx = (w * 0.50).round() as i32;
    let cy = (h * 0.50).round() as i32;
    match direction.trim().to_ascii_lowercase().as_str() {
        // Scroll / swipe semantics aligned with natural touchscreen motion:
        // "up" moves finger up (scrolls content down)
        "up" => Ok((cx, (h * 0.72).round() as i32, cx, (h * 0.28).round() as i32)),
        "down" => Ok((cx, (h * 0.28).round() as i32, cx, (h * 0.72).round() as i32)),
        "left" => Ok(((w * 0.80).round() as i32, cy, (w * 0.20).round() as i32, cy)),
        "right" => Ok(((w * 0.20).round() as i32, cy, (w * 0.80).round() as i32, cy)),
        "back" => Ok(((w * 0.02).round() as i32, cy, (w * 0.45).round() as i32, cy)),
        "home_bar" => Ok((
            cx,
            (h * 0.985).round() as i32,
            cx,
            (h * 0.65).round() as i32,
        )),
        other => Err(ProtocolError::coded(
            "INVALID_PARAMS",
            format!(
                "Unsupported swipe direction '{other}' (expected up|down|left|right|back|home_bar)"
            ),
        )),
    }
}

/// Compute `(x1, y1, x2, y2)` for natural `scroll <direction>` (e.g. `scroll down` swipes finger up).
pub fn scroll_swipe_coords(
    direction: &str,
    geometry: ScreenGeometry,
) -> ProtocolResult<(i32, i32, i32, i32)> {
    match direction.trim().to_ascii_lowercase().as_str() {
        "down" => directional_swipe_coords("up", geometry),
        "up" => directional_swipe_coords("down", geometry),
        "right" => directional_swipe_coords("left", geometry),
        "left" => directional_swipe_coords("right", geometry),
        other => Err(ProtocolError::coded(
            "INVALID_PARAMS",
            format!("Unsupported scroll direction '{other}' (expected up|down|left|right)"),
        )),
    }
}

/// Generate cubic-eased decelerating drag points `(x, y, progress_t)` preventing accidental fling.
pub fn drag_samples(x1: i32, y1: i32, x2: i32, y2: i32, steps: usize) -> Vec<(i32, i32, f64)> {
    let n = steps.clamp(2, 120);
    let mut out = Vec::with_capacity(n + 1);
    for i in 0..=n {
        let t = i as f64 / n as f64;
        // Cubic ease-out: 1 - (1 - t)^3
        let eased = 1.0 - (1.0 - t).powi(3);
        let x = (f64::from(x1) + f64::from(x2 - x1) * eased).round() as i32;
        let y = (f64::from(y1) + f64::from(y2 - y1) * eased).round() as i32;
        out.push((x, y, t));
    }
    out
}

/// A two-finger pinch/rotate waypoint pair: `(finger1_x, finger1_y, finger2_x, finger2_y, t)`.
pub fn pinch_plan(
    cx: i32,
    cy: i32,
    scale: f64,
    rotate_deg: f64,
    geometry: ScreenGeometry,
    steps: usize,
) -> Vec<(i32, i32, i32, i32, f64)> {
    let min_dim = geometry.width.min(geometry.height) as f64;
    let base_r = (min_dim * 0.16).max(40.0);
    let clamped_scale = scale.clamp(0.25, 3.5);
    let start_r = if clamped_scale >= 1.0 {
        base_r * 0.55
    } else {
        base_r
    };
    let end_r = (start_r * clamped_scale).clamp(24.0, min_dim * 0.44);
    let rad_total = rotate_deg.to_radians();
    let n = steps.clamp(4, 90);
    let mut out = Vec::with_capacity(n + 1);
    for i in 0..=n {
        let t = i as f64 / n as f64;
        let r = start_r + (end_r - start_r) * t;
        let angle = rad_total * t;
        let dx = (r * angle.cos()).round() as i32;
        let dy = (r * angle.sin()).round() as i32;
        out.push((
            (cx - dx).clamp(1, geometry.width as i32 - 2),
            (cy - dy).clamp(1, geometry.height as i32 - 2),
            (cx + dx).clamp(1, geometry.width as i32 - 2),
            (cy + dy).clamp(1, geometry.height as i32 - 2),
            t,
        ));
    }
    out
}

/// Escape printable ASCII text for `adb shell input text`.
pub fn escape_adb_input_text(text: &str) -> ProtocolResult<String> {
    if !text.chars().all(|c| (' '..='~').contains(&c)) {
        return Err(ProtocolError::coded(
            "UNICODE_INPUT_UNAVAILABLE",
            "adb shell input text supports printable ASCII only; use clipboard paste or ACTION_SET_TEXT for Korean/Unicode.",
        ));
    }
    let mut out = String::with_capacity(text.len() * 2);
    for ch in text.chars() {
        match ch {
            ' ' => out.push_str("%s"),
            '\\' | '"' | '\'' | '&' | '|' | ';' | '(' | ')' | '<' | '>' | '$' | '`' | '!' | '*'
            | '?' | '[' | ']' | '{' | '}' | '~' | '#' => {
                out.push('\\');
                out.push(ch);
            }
            _ => out.push(ch),
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolves_cmd_as_ctrl_modifier_combo() {
        let k = resolve_key_spec("cmd+a").unwrap();
        assert_eq!(k.canonical, "ctrl+a");
        assert_eq!(k.keycode, 29);
        assert_eq!(k.metastate, META_CTRL_ON | META_CTRL_LEFT_ON);
        assert_eq!(k.modifier_keycodes, vec![KEYCODE_CTRL_LEFT]);
    }

    #[test]
    fn ascii_escape_rejects_korean_fail_closed() {
        assert_eq!(
            escape_adb_input_text("hello world!").unwrap(),
            "hello%sworld\\!"
        );
        let err = escape_adb_input_text("안녕하세요").unwrap_err();
        assert_eq!(err.code(), "UNICODE_INPUT_UNAVAILABLE");
    }

    #[test]
    fn drag_and_pinch_generate_monotonic_paths() {
        let pts = drag_samples(100, 800, 100, 200, 10);
        assert_eq!(pts.first().unwrap().1, 800);
        assert_eq!(pts.last().unwrap().1, 200);
        let geom = ScreenGeometry::new(1080, 2400, 420, 0);
        let pinch = pinch_plan(540, 1200, 1.8, 15.0, geom, 8);
        assert_eq!(pinch.len(), 9);
    }
}
