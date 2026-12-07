//! Clean-room MIT `Genymobile/scrcpy` v5.0.1 wire protocol encoders & optional host `ffmpeg` pipe.
//!
//! Zero GPL/LGPL Python/C libraries: video decoding uses the host `ffmpeg` binary over stdio
//! with FFmpeg 8-safe low-delay probing flags (`-probesize 32768 -analyzeduration 0 -flags low_delay`).

use std::path::PathBuf;

use crate::adb::find_in_path;

pub const SCRCPY_SERVER_VERSION: &str = "3.3.1";
pub const SCRCPY_SERVER_ENV: &str = "AGENT_GALAXY_SCRCPY_SERVER";

// Control message types (scrcpy protocol)
pub const TYPE_INJECT_KEYCODE: u8 = 0;
pub const TYPE_INJECT_TEXT: u8 = 1;
pub const TYPE_INJECT_TOUCH_EVENT: u8 = 2;
pub const TYPE_INJECT_SCROLL_EVENT: u8 = 3;
pub const TYPE_BACK_OR_SCREEN_ON: u8 = 4;
pub const TYPE_GET_CLIPBOARD: u8 = 8;
pub const TYPE_SET_CLIPBOARD: u8 = 9;
pub const TYPE_SET_DISPLAY_POWER: u8 = 10;

pub const ACTION_DOWN: u8 = 0;
pub const ACTION_UP: u8 = 1;
pub const ACTION_MOVE: u8 = 2;

/// Locate an optional `scrcpy-server` jar on the host.
pub fn find_scrcpy_server_jar() -> Option<PathBuf> {
    if let Ok(raw) = std::env::var(SCRCPY_SERVER_ENV) {
        let p = PathBuf::from(raw.trim());
        if p.is_file() {
            return Some(p);
        }
    }
    for candidate in [
        "/usr/share/scrcpy/scrcpy-server",
        "/usr/local/share/scrcpy/scrcpy-server",
        "/opt/homebrew/share/scrcpy/scrcpy-server",
    ] {
        let p = PathBuf::from(candidate);
        if p.is_file() {
            return Some(p);
        }
    }
    None
}

/// Locate an optional host `ffmpeg` binary on `PATH`.
pub fn find_ffmpeg_bin() -> Option<PathBuf> {
    find_in_path(if cfg!(windows) {
        "ffmpeg.exe"
    } else {
        "ffmpeg"
    })
}

/// Encode a scrcpy `INJECT_KEYCODE` wire packet (14 bytes).
pub fn encode_inject_keycode(action: u8, keycode: i32, repeat: i32, metastate: i32) -> [u8; 14] {
    let mut buf = [0u8; 14];
    buf[0] = TYPE_INJECT_KEYCODE;
    buf[1] = action;
    buf[2..6].copy_from_slice(&keycode.to_be_bytes());
    buf[6..10].copy_from_slice(&repeat.to_be_bytes());
    buf[10..14].copy_from_slice(&metastate.to_be_bytes());
    buf
}

/// Encode a scrcpy `INJECT_TOUCH_EVENT` wire packet (32 bytes, supports multi-touch pointer IDs).
#[allow(clippy::too_many_arguments)]
pub fn encode_inject_touch(
    action: u8,
    pointer_id: i64,
    x: i32,
    y: i32,
    screen_width: u16,
    screen_height: u16,
    pressure: f32,
    action_button: i32,
    buttons: i32,
) -> [u8; 32] {
    let pressure_u16 = (pressure.clamp(0.0, 1.0) * 65535.0).round() as u16;
    let mut buf = [0u8; 32];
    buf[0] = TYPE_INJECT_TOUCH_EVENT;
    buf[1] = action;
    buf[2..10].copy_from_slice(&pointer_id.to_be_bytes());
    buf[10..14].copy_from_slice(&x.to_be_bytes());
    buf[14..18].copy_from_slice(&y.to_be_bytes());
    buf[18..20].copy_from_slice(&screen_width.to_be_bytes());
    buf[20..22].copy_from_slice(&screen_height.to_be_bytes());
    buf[22..24].copy_from_slice(&pressure_u16.to_be_bytes());
    buf[24..28].copy_from_slice(&action_button.to_be_bytes());
    buf[28..32].copy_from_slice(&buttons.to_be_bytes());
    buf
}

/// Encode a scrcpy `SET_CLIPBOARD` packet (`sequence`, `paste`, UTF-8 text).
pub fn encode_set_clipboard(sequence: u64, paste: bool, text: &str) -> Vec<u8> {
    let raw = text.as_bytes();
    let mut buf = Vec::with_capacity(14 + raw.len());
    buf.push(TYPE_SET_CLIPBOARD);
    buf.extend_from_slice(&sequence.to_be_bytes());
    buf.push(u8::from(paste));
    buf.extend_from_slice(&(raw.len() as u32).to_be_bytes());
    buf.extend_from_slice(raw);
    buf
}

/// Encode a scrcpy `GET_CLIPBOARD` packet (2 bytes; copy_key: 0=none, 1=copy, 2=cut).
pub fn encode_get_clipboard(copy_key: u8) -> [u8; 2] {
    [TYPE_GET_CLIPBOARD, copy_key]
}

/// Recommended host `ffmpeg` args for low-delay Annex-B H.264/HEVC decoding (FFmpeg 6/7/8 safe).
pub fn ffmpeg_low_delay_decode_args(codec: &str) -> Vec<String> {
    let fmt = match codec.to_ascii_lowercase().as_str() {
        "h265" | "hevc" => "hevc",
        _ => "h264",
    };
    vec![
        "-loglevel".into(),
        "error".into(),
        "-probesize".into(),
        "32768".into(),
        "-analyzeduration".into(),
        "0".into(),
        "-flags".into(),
        "low_delay".into(),
        "-f".into(),
        fmt.into(),
        "-i".into(),
        "pipe:0".into(),
        "-fps_mode".into(),
        "passthrough".into(),
        "-f".into(),
        "image2pipe".into(),
        "-vcodec".into(),
        "png".into(),
        "pipe:1".into(),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encodes_scrcpy_control_packets_with_exact_wire_lengths() {
        let key = encode_inject_keycode(ACTION_DOWN, 66, 0, 0);
        assert_eq!(key.len(), 14);
        assert_eq!(key[0], TYPE_INJECT_KEYCODE);
        assert_eq!(i32::from_be_bytes([key[2], key[3], key[4], key[5]]), 66);

        let touch = encode_inject_touch(ACTION_DOWN, 1, 540, 1200, 1080, 2400, 1.0, 0, 0);
        assert_eq!(touch.len(), 32);
        assert_eq!(touch[0], TYPE_INJECT_TOUCH_EVENT);

        let clip = encode_set_clipboard(42, true, "안녕하세요");
        assert_eq!(clip[0], TYPE_SET_CLIPBOARD);
        assert_eq!(clip[9], 1);
        assert_eq!(clip.len(), 14 + "안녕하세요".len());
    }
}
