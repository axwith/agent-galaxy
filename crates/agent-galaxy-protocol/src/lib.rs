//! Pure-Rust Android protocol layer for `agent-galaxy`.

pub mod adb;
pub mod ax;
pub mod dumpsys;
pub mod error;
pub mod gestures;
pub mod helper_dex;
pub mod logcat;
pub mod recording;
pub mod scrcpy;
pub mod types;

pub use adb::{
    ADB_PATH_ENV, AdbClient, AdbServerRpc, MAX_PUSH_BYTES, SERIAL_ENV, decode_raw_screencap_to_png,
    find_in_path, parse_adb_devices, parse_mdns_services, validate_remote_pull_path,
    validate_remote_push_path,
};
pub use ax::{parse_bounds, parse_helper_ax_json, parse_uiautomator_xml};
pub use dumpsys::{
    parse_active_uiautomation, parse_auth_state, parse_banner_state, parse_call_state,
    parse_display_state, parse_flag_secure, parse_foreground_state,
};
pub use error::{ProtocolError, ProtocolResult};
pub use gestures::{
    KEYCODE_APP_SWITCH, KEYCODE_ASSIST, KEYCODE_BACK, KEYCODE_DEL, KEYCODE_ENTER, KEYCODE_HOME,
    KEYCODE_PASTE, KEYCODE_POWER, KEYCODE_SLEEP, KEYCODE_VOLUME_DOWN, KEYCODE_VOLUME_MUTE,
    KEYCODE_VOLUME_UP, KEYCODE_WAKEUP, directional_swipe_coords, drag_samples,
    escape_adb_input_text, pinch_plan, resolve_button_keycode, resolve_key_spec,
    scroll_swipe_coords,
};
pub use helper_dex::{
    EMBEDDED_HELPER_DEX, HELPER_DEX_ENV, HELPER_MAIN_CLASS, HELPER_REMOTE_DEX, HelperDexClient,
    embedded_helper_dex_sha256, materialize_helper_dex,
};
pub use logcat::{LogcatCapture, LogcatEntry, LogcatFilter, parse_logcat_line};
pub use recording::ScreenRecorder;
pub use scrcpy::{
    ACTION_DOWN, ACTION_MOVE, ACTION_UP, SCRCPY_SERVER_ENV, SCRCPY_SERVER_VERSION,
    encode_get_clipboard, encode_inject_keycode, encode_inject_touch, encode_set_clipboard,
    ffmpeg_low_delay_decode_args, find_ffmpeg_bin, find_scrcpy_server_jar,
};
pub use types::{
    AdbDevice, AppInfo, AuthState, AxBounds, AxDumpResult, AxNode, BannerState, CallState,
    DeviceStatus, DisplayState, FlagSecureState, ForegroundState, KeyStroke, MdnsService,
    Orientation, PullResult, ScreenCapture, ScreenGeometry, UiAutomationOwner, classify_transport,
    normalize_role,
};
