//! Shared protocol data types for Android ADB, dumpsys, Accessibility trees, and input.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

/// Transport classification for an Android ADB serial.
pub fn classify_transport(serial: &str) -> String {
    let trimmed = serial.trim();
    if trimmed.starts_with("emulator-") {
        return "emulator".into();
    }
    if trimmed.contains("_adb-tls-") || trimmed.contains("._tcp") {
        return "mdns_wifi".into();
    }
    if trimmed.contains(':') {
        return "wifi".into();
    }
    "usb".into()
}

/// Discovered Android ADB device entry from `adb devices -l`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AdbDevice {
    pub serial: String,
    pub state: String,
    pub transport: String,
    pub model: Option<String>,
    pub product: Option<String>,
    pub device: Option<String>,
    pub transport_id: Option<String>,
    pub usb: Option<String>,
}

impl AdbDevice {
    pub fn is_online(&self) -> bool {
        self.state == "device"
    }
}

/// Discovered Wireless Debugging mDNS service entry from `adb mdns services`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MdnsService {
    pub instance: String,
    pub service_type: String,
    pub endpoint: String,
}

/// Physical screen geometry and density scale.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct ScreenGeometry {
    pub width: u32,
    pub height: u32,
    pub density_dpi: u32,
    pub point_width: u32,
    pub point_height: u32,
    pub scale: f64,
    pub orientation: Orientation,
    pub rotation: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Orientation {
    Portrait,
    Landscape,
}

impl ScreenGeometry {
    pub fn new(width: u32, height: u32, density_dpi: u32, rotation: u32) -> Self {
        let dpi = density_dpi.max(1);
        let scale = f64::from(dpi) / 160.0;
        let point_width = (f64::from(width) / scale).round().max(1.0) as u32;
        let point_height = (f64::from(height) / scale).round().max(1.0) as u32;
        let orientation = if width > height {
            Orientation::Landscape
        } else {
            Orientation::Portrait
        };
        Self {
            width,
            height,
            density_dpi: dpi,
            point_width,
            point_height,
            scale: (scale * 1000.0).round() / 1000.0,
            orientation,
            rotation,
        }
    }
}

/// Installed Android application entry.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AppInfo {
    pub package: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub apk_path: Option<String>,
    pub is_system: bool,
}

/// Axis-aligned pixel bounding box for an Accessibility node.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct AxBounds {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}

impl AxBounds {
    pub fn new(x: i32, y: i32, width: i32, height: i32) -> Self {
        Self {
            x,
            y,
            width: width.max(0),
            height: height.max(0),
        }
    }

    pub fn x2(&self) -> i32 {
        self.x.saturating_add(self.width)
    }

    pub fn y2(&self) -> i32 {
        self.y.saturating_add(self.height)
    }

    pub fn center(&self) -> (i32, i32) {
        (self.x + self.width / 2, self.y + self.height / 2)
    }

    pub fn area(&self) -> i64 {
        i64::from(self.width.max(0)) * i64::from(self.height.max(0))
    }

    pub fn contains(&self, other: &Self, tolerance: i32) -> bool {
        other.x >= self.x - tolerance
            && other.y >= self.y - tolerance
            && other.x2() <= self.x2() + tolerance
            && other.y2() <= self.y2() + tolerance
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

/// Normalized Android UIAutomator / Helper DEX accessibility node.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AxNode {
    #[serde(rename = "ref")]
    pub element_ref: Option<String>,
    pub index: i32,
    pub package: String,
    pub class_name: String,
    pub role: String,
    pub text: String,
    pub content_desc: String,
    pub label: String,
    pub resource_id: String,
    pub hint: String,
    pub bounds: AxBounds,
    pub clickable: bool,
    pub long_clickable: bool,
    pub enabled: bool,
    pub focused: bool,
    pub selected: bool,
    pub checked: bool,
    pub scrollable: bool,
    pub password: bool,
    pub depth: usize,
    pub child_count: usize,
}

impl AxNode {
    pub fn is_interactive(&self) -> bool {
        self.clickable
            || self.long_clickable
            || self.scrollable
            || self.focused
            || self.checked
            || matches!(
                self.role.as_str(),
                "button" | "input" | "checkbox" | "radio" | "toggle" | "tab" | "slider" | "spinner"
            )
    }

    pub fn center(&self) -> (i32, i32) {
        self.bounds.center()
    }
}

/// Normalize an Android View/Widget class name to a cross-platform role string.
pub fn normalize_role(class_name: &str) -> String {
    let cleaned = class_name.trim();
    if cleaned.is_empty() {
        return "unknown".into();
    }
    let short = cleaned.rsplit('.').next().unwrap_or(cleaned);
    let inner = short.rsplit('$').next().unwrap_or(short);
    match inner {
        "Button"
        | "ImageButton"
        | "AppCompatButton"
        | "AppCompatImageButton"
        | "MaterialButton"
        | "FloatingActionButton"
        | "ExtendedFloatingActionButton" => {
            return "button".into();
        }
        "EditText"
        | "AppCompatEditText"
        | "TextInputEditText"
        | "AutoCompleteTextView"
        | "MultiAutoCompleteTextView" => return "input".into(),
        "CheckBox" | "AppCompatCheckBox" | "MaterialCheckBox" | "CheckedTextView" => {
            return "checkbox".into();
        }
        "RadioButton" | "AppCompatRadioButton" | "MaterialRadioButton" => return "radio".into(),
        "Switch" | "SwitchCompat" | "MaterialSwitch" | "ToggleButton" => return "toggle".into(),
        "TextView" | "AppCompatTextView" | "MaterialTextView" => return "text".into(),
        "ImageView" | "AppCompatImageView" => return "image".into(),
        "WebView" => return "webview".into(),
        "RecyclerView"
        | "ListView"
        | "ScrollView"
        | "HorizontalScrollView"
        | "NestedScrollView"
        | "GridView"
        | "ViewPager"
        | "ViewPager2" => return "list".into(),
        "SeekBar" | "AppCompatSeekBar" | "Slider" | "RangeSlider" => return "slider".into(),
        "Spinner" | "AppCompatSpinner" => return "spinner".into(),
        "TabWidget" | "TabLayout" | "TabView" => return "tab".into(),
        "ProgressBar" => return "progress".into(),
        "FrameLayout" | "LinearLayout" | "RelativeLayout" | "ConstraintLayout"
        | "CoordinatorLayout" | "ViewGroup" | "View" => return "container".into(),
        _ => {}
    }

    if inner.ends_with("EditText") || inner.ends_with("AutoCompleteTextView") {
        "input".into()
    } else if inner.ends_with("CheckBox") {
        "checkbox".into()
    } else if inner.ends_with("RadioButton") {
        "radio".into()
    } else if inner.ends_with("Switch")
        || inner.ends_with("SwitchCompat")
        || inner.ends_with("ToggleButton")
    {
        "toggle".into()
    } else if inner.ends_with("ImageButton") || inner.ends_with("Button") {
        "button".into()
    } else if inner.ends_with("WebView") {
        "webview".into()
    } else if inner.ends_with("RecyclerView")
        || inner.ends_with("ListView")
        || inner.ends_with("ScrollView")
        || inner.ends_with("GridView")
        || inner.ends_with("ViewPager")
        || inner.ends_with("ViewPager2")
    {
        "list".into()
    } else if inner.ends_with("TabWidget") || inner.ends_with("TabView") {
        "tab".into()
    } else if inner.ends_with("ImageView") {
        "image".into()
    } else if inner.ends_with("TextView") {
        "text".into()
    } else if inner.ends_with("SeekBar") || inner.ends_with("Slider") {
        "slider".into()
    } else if inner.ends_with("Spinner") {
        "spinner".into()
    } else {
        inner.to_ascii_lowercase()
    }
}

/// Foreground activity & window state parsed from `dumpsys`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ForegroundState {
    pub primary_package: Option<String>,
    pub primary_activity: Option<String>,
    pub visible_packages: Vec<String>,
    pub focused_window: Option<String>,
    pub focused_package: Option<String>,
    pub source: String,
}

/// `FLAG_SECURE` window/layer state parsed from `dumpsys window windows` + `SurfaceFlinger`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct FlagSecureState {
    pub flag_secure: bool,
    pub capture_blocked: bool,
    pub secure_windows: Vec<String>,
    pub surfaceflinger_secure: bool,
    pub secure_layers: Vec<String>,
}

/// Keyguard / BiometricPrompt authentication state.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AuthState {
    pub locked: bool,
    pub biometric_prompt: bool,
    pub auth_required: bool,
    pub lock_reasons: Vec<String>,
    pub biometric_reasons: Vec<String>,
}

/// Cellular / VoIP call state across multi-SIM telephony & telecom.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CallState {
    pub in_call: bool,
    pub state: String,
    pub ringing: bool,
    pub offhook: bool,
    pub phone_states: BTreeMap<String, i32>,
    pub telecom_calls: Vec<String>,
    pub is_voip: bool,
}

/// Heads-up notification banner & shade state.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct BannerState {
    pub has_banner: bool,
    pub has_pinned_heads_up: bool,
    pub shade_expanded: bool,
    pub banner_windows: Vec<String>,
    pub reasons: Vec<String>,
}

/// Display resolution, override size, density, and rotation parsed from `wm` & `dumpsys display`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct DisplayState {
    pub physical_width: Option<u32>,
    pub physical_height: Option<u32>,
    pub override_width: Option<u32>,
    pub override_height: Option<u32>,
    pub width: Option<u32>,
    pub height: Option<u32>,
    pub physical_density: Option<u32>,
    pub override_density: Option<u32>,
    pub density: Option<u32>,
    pub rotation: u32,
    pub rotation_degrees: u32,
    pub orientation: String,
}

/// Active external Android `UiAutomation` holder (if any).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct UiAutomationOwner {
    pub active: bool,
    pub package: Option<String>,
    pub component: Option<String>,
    pub source: String,
}

impl UiAutomationOwner {
    pub fn label(&self) -> &str {
        self.component
            .as_deref()
            .or(self.package.as_deref())
            .unwrap_or("another UiAutomation process")
    }
}

/// Captured screen PNG payload + geometry + `FLAG_SECURE` metadata.
#[derive(Debug, Clone)]
pub struct ScreenCapture {
    pub png_bytes: Vec<u8>,
    pub width: u32,
    pub height: u32,
    pub capture_format: String,
    pub geometry: ScreenGeometry,
    pub flag_secure: bool,
    pub capture_blocked: bool,
    pub foreground_package: Option<String>,
    pub secure_windows: Vec<String>,
}

/// Parsed Accessibility tree dump snapshot.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AxDumpResult {
    pub nodes: Vec<AxNode>,
    pub source: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub raw_xml: Option<String>,
    pub foreground_package: Option<String>,
    pub flag_secure: bool,
}

/// Result of pulling a remote file to a local `0600` path.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PullResult {
    pub remote_path: String,
    pub local_path: String,
    pub size_bytes: u64,
    pub mode: String,
}

/// Complete live Android device status snapshot.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DeviceStatus {
    pub serial: String,
    pub physical_serial: Option<String>,
    pub transport: String,
    pub state: String,
    pub model: Option<String>,
    pub manufacturer: Option<String>,
    pub android_version: Option<String>,
    pub api_level: Option<u32>,
    pub locked: bool,
    pub biometric_prompt: bool,
    pub auth_required: bool,
    pub flag_secure: bool,
    pub capture_blocked: bool,
    pub foreground_package: Option<String>,
    pub visible_packages: Vec<String>,
    pub in_call: bool,
    pub has_banner: bool,
    pub geometry: ScreenGeometry,
    pub foreground: ForegroundState,
    pub flag_secure_details: FlagSecureState,
    pub auth: AuthState,
    pub call: CallState,
    pub banner: BannerState,
}

/// Parsed Android keystroke / modifier combination.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KeyStroke {
    pub keycode: i32,
    pub metastate: i32,
    pub modifier_keycodes: Vec<i32>,
    pub canonical: String,
}
