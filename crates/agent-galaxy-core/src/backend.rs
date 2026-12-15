//! Android device backend trait, live `AdbBackend` (ADB + embedded MIT Helper DEX + scrcpy),
//! and deterministic stateful `MockAndroidBackend`.

use std::collections::HashMap;
use std::io::Cursor;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use agent_galaxy_protocol::{
    AdbClient, AdbDevice, AppInfo, AxDumpResult, AxNode, DeviceStatus, FlagSecureState,
    ForegroundState, HelperDexClient, KEYCODE_DEL, KEYCODE_ENTER, KEYCODE_PASTE, KeyStroke,
    MdnsService, PullResult, ScreenCapture, ScreenGeometry, UiAutomationOwner, classify_transport,
    escape_adb_input_text, find_scrcpy_server_jar, parse_active_uiautomation, parse_auth_state,
    parse_banner_state, parse_call_state, parse_display_state, parse_flag_secure,
    parse_foreground_state, parse_uiautomator_xml, resolve_button_keycode, resolve_key_spec,
};
use async_trait::async_trait;
use image::{DynamicImage, ImageFormat, Rgba, RgbaImage};
use serde_json::{Value, json};
use tokio::sync::Mutex as AsyncMutex;

use crate::error::{CoreError, CoreResult};

pub const MOCK_DEVICE_SERIAL: &str = "MOCK-ANDROID-0001";

const MOCK_SETTINGS_XML: &str = r#"<?xml version='1.0' encoding='UTF-8' standalone='yes'?>
<hierarchy rotation="0">
  <node index="0" text="" resource-id="" class="android.widget.FrameLayout" package="com.android.settings" content-desc="" clickable="false" enabled="true" bounds="[0,0][1080,2400]">
    <node index="0" text="Settings" resource-id="com.android.settings:id/toolbar_title" class="android.widget.TextView" package="com.android.settings" content-desc="" clickable="false" enabled="true" bounds="[48,120][400,200]" />
    <node index="1" text="Search settings" resource-id="com.android.settings:id/search_bar" class="android.widget.EditText" package="com.android.settings" content-desc="Search settings" hint="Search settings" clickable="true" enabled="true" focused="true" bounds="[48,240][1032,360]" />
    <node index="2" text="Network &amp; internet" resource-id="com.android.settings:id/network_row" class="android.widget.TextView" package="com.android.settings" content-desc="Network and internet" clickable="true" enabled="true" bounds="[48,420][800,520]" />
    <node index="3" text="Wi-Fi" resource-id="com.android.settings:id/wifi_switch" class="android.widget.Switch" package="com.android.settings" content-desc="Wi-Fi toggle" clickable="true" enabled="true" checked="true" bounds="[860,420][1020,520]" />
    <node index="4" text="Bluetooth" resource-id="com.android.settings:id/bluetooth_row" class="android.widget.TextView" package="com.android.settings" content-desc="Bluetooth" clickable="true" enabled="true" bounds="[48,580][800,680]" />
    <node index="5" text="System" resource-id="com.android.settings:id/system_row" class="android.widget.TextView" package="com.android.settings" content-desc="System" clickable="true" enabled="true" bounds="[48,740][800,840]" />
    <node index="6" text="HiddenSecretPin" resource-id="com.android.settings:id/pin_input" class="android.widget.EditText" package="com.android.settings" content-desc="PIN field" password="true" clickable="true" enabled="true" bounds="[48,900][800,1000]" />
  </node>
</hierarchy>"#;

#[async_trait]
pub trait AndroidBackend: Send + Sync {
    fn backend_name(&self) -> &'static str;
    fn is_mock(&self) -> bool {
        false
    }
    fn adb_client(&self) -> Option<&AdbClient> {
        None
    }

    async fn list_devices(&self) -> CoreResult<Vec<AdbDevice>>;
    async fn list_mdns_services(&self) -> CoreResult<Vec<MdnsService>>;
    async fn resolve_serial(&self, explicit: Option<&str>) -> CoreResult<String>;
    async fn get_geometry(&self, serial: Option<&str>) -> CoreResult<ScreenGeometry>;
    async fn get_foreground_state(&self, serial: Option<&str>) -> CoreResult<ForegroundState>;
    /// Cheap call probe used by every mutating action (one `dumpsys telephony.registry`). Default: no telephony.
    async fn in_call(&self, _serial: Option<&str>) -> bool {
        false
    }
    async fn get_flag_secure_state(&self, serial: Option<&str>) -> CoreResult<FlagSecureState>;
    /// Battery/screen/stay-awake facts for `ready`. Default (mock): all unknown.
    async fn power_state(&self, _serial: Option<&str>) -> CoreResult<crate::ready::PowerState> {
        Ok(crate::ready::PowerState::default())
    }
    async fn get_status(&self, serial: Option<&str>) -> CoreResult<DeviceStatus>;
    async fn list_apps(
        &self,
        serial: Option<&str>,
        query: Option<&str>,
        include_system: bool,
    ) -> CoreResult<Vec<AppInfo>>;
    async fn capture_screen(
        &self,
        serial: Option<&str>,
        prefer_raw: bool,
        timeout: Option<Duration>,
    ) -> CoreResult<ScreenCapture>;
    async fn dump_ax_tree(
        &self,
        serial: Option<&str>,
        interactive_only: bool,
        include_empty: bool,
        timeout: Option<Duration>,
    ) -> CoreResult<AxDumpResult>;
    async fn pull_file(
        &self,
        remote_path: &str,
        local_path: &Path,
        serial: Option<&str>,
        overwrite: bool,
    ) -> CoreResult<PullResult>;
    async fn push_file(
        &self,
        local_path: &Path,
        remote_path: &str,
        serial: Option<&str>,
    ) -> CoreResult<Value>;

    // Control primitives (called ONLY after ControlPolicy gate in AndroidClient)
    async fn tap(
        &self,
        x: i32,
        y: i32,
        serial: Option<&str>,
        double_tap: bool,
        hold_s: f64,
    ) -> CoreResult<Value>;
    async fn swipe(
        &self,
        x1: i32,
        y1: i32,
        x2: i32,
        y2: i32,
        serial: Option<&str>,
        duration_s: f64,
    ) -> CoreResult<Value>;
    async fn press_key(
        &self,
        stroke: &KeyStroke,
        serial: Option<&str>,
        count: u32,
        hold_s: f64,
    ) -> CoreResult<Value>;
    async fn press_button(
        &self,
        button: &str,
        serial: Option<&str>,
        hold_s: f64,
    ) -> CoreResult<Value>;
    async fn rotate_screen(&self, direction: &str, serial: Option<&str>) -> CoreResult<Value>;
    async fn type_text(
        &self,
        text: &str,
        serial: Option<&str>,
        type_method: &str,
        clear: bool,
        submit: bool,
        verify: bool,
    ) -> CoreResult<Value>;
    async fn launch_app(
        &self,
        package: Option<&str>,
        component: Option<&str>,
        uri: Option<&str>,
        kill_existing: bool,
        serial: Option<&str>,
    ) -> CoreResult<Value>;
    async fn terminate_app(&self, package: &str, serial: Option<&str>) -> CoreResult<Value>;
    /// `am start -W -a <action>` (caller restricts which actions are allowed).
    async fn start_intent_action(&self, action: &str, serial: Option<&str>) -> CoreResult<Value> {
        let _ = (action, serial);
        Err(CoreError::coded("UNSUPPORTED", "intent actions are not supported by this backend"))
    }
    async fn get_dnd(&self, serial: Option<&str>) -> CoreResult<Value>;
    async fn set_dnd(&self, mode: &str, serial: Option<&str>) -> CoreResult<Value>;
    async fn get_setting(
        &self,
        namespace: &str,
        key: &str,
        serial: Option<&str>,
    ) -> CoreResult<Option<String>>;
    async fn put_setting(
        &self,
        namespace: &str,
        key: &str,
        value: &str,
        serial: Option<&str>,
    ) -> CoreResult<()>;
    async fn delete_setting(
        &self,
        namespace: &str,
        key: &str,
        serial: Option<&str>,
    ) -> CoreResult<()>;
    async fn doctor_device(&self, serial: Option<&str>) -> CoreResult<Value>;
    fn capabilities(&self) -> Value;
    async fn close(&self);
}

type RotationSnapshots = AsyncMutex<HashMap<String, (Option<String>, Option<String>)>>;

/// Live Android backend using `AdbClient` + embedded MIT `HelperDexClient` + optional `scrcpy`.
pub struct AdbBackend {
    pub adb: AdbClient,
    runtime_dir: PathBuf,
    enable_helper_dex: bool,
    helpers: AsyncMutex<HashMap<String, HelperDexClient>>,
    rotation_snapshots: RotationSnapshots,
    /// Screen geometry per serial for a few seconds: every swipe/scroll/tap-by-coordinate re-read it with three
    /// sequential adb calls (~0.5 s, A53 2026-12-15). Rotation still shows up within the TTL.
    geometry_cache: Mutex<HashMap<String, (std::time::Instant, ScreenGeometry)>>,
}

impl AdbBackend {
    pub fn new(adb: AdbClient, runtime_dir: PathBuf, enable_helper_dex: bool) -> Self {
        Self {
            adb,
            runtime_dir,
            enable_helper_dex,
            helpers: AsyncMutex::new(HashMap::new()),
            rotation_snapshots: AsyncMutex::new(HashMap::new()),
            geometry_cache: Mutex::new(HashMap::new()),
        }
    }

    async fn helper_for(&self, serial: &str) -> Option<HelperDexClient> {
        if !self.enable_helper_dex {
            return None;
        }
        let mut map = self.helpers.lock().await;
        Some(
            map.entry(serial.to_string())
                .or_insert_with(|| {
                    HelperDexClient::new(self.adb.clone(), serial, self.runtime_dir.clone())
                })
                .clone(),
        )
    }

    async fn shell_optional(&self, serial: &str, args: &[&str], timeout_secs: u64) -> String {
        self.adb
            .shell(serial, args, Duration::from_secs(timeout_secs))
            .await
            .unwrap_or_default()
    }

    /// Fetch `dumpsys window windows` + Android 14–16 `dumpsys window displays` when `mCurrentFocus=` is absent.
    async fn windows_and_displays_dumpsys(&self, serial: &str) -> String {
        let windows_out = self
            .shell_optional(serial, &["dumpsys", "window", "windows"], 6)
            .await;
        if !windows_out.contains("mCurrentFocus=") {
            let displays_out = self
                .shell_optional(serial, &["dumpsys", "window", "displays"], 6)
                .await;
            if !displays_out.is_empty() {
                return format!("{windows_out}\n{displays_out}");
            }
        }
        windows_out
    }

    async fn detect_uiautomation_conflict(&self, serial: &str) -> UiAutomationOwner {
        let proc_out = self
            .shell_optional(serial, &["dumpsys", "activity", "processes"], 4)
            .await;
        let acc_out = self
            .shell_optional(serial, &["dumpsys", "accessibility"], 4)
            .await;
        parse_active_uiautomation(&proc_out, &acc_out)
    }

    async fn poll_verify_focused_text(
        &self,
        serial: &str,
        expected: &str,
        attempts: usize,
    ) -> bool {
        for i in 0..attempts {
            if let Ok(dump) = self
                .dump_ax_tree(Some(serial), false, false, Some(Duration::from_secs(5)))
                .await
            {
                // Prefer focused `role == "input"` over focused container nodes in multi-window trees
                let focused_input = dump
                    .nodes
                    .iter()
                    .find(|n| n.focused && n.role == "input" && !n.password)
                    .or_else(|| dump.nodes.iter().find(|n| n.focused && !n.password));
                if let Some(node) = focused_input {
                    if node.text.contains(expected) || node.label.contains(expected) {
                        return true;
                    }
                }
            }
            if i + 1 < attempts {
                tokio::time::sleep(Duration::from_millis(220)).await;
            }
        }
        false
    }

    /// Text of the focused input (None if no focused input or it is a password field).
    async fn focused_input_text(&self, serial: &str) -> Option<String> {
        let dump = self.dump_ax_tree(Some(serial), false, false, Some(Duration::from_secs(5))).await.ok()?;
        let n = dump.nodes.iter().find(|n| n.focused && n.role == "input")?;
        if n.password {
            return None;
        }
        Some(if n.text.is_empty() { n.label.clone() } else { n.text.clone() })
    }
}

#[async_trait]
impl AndroidBackend for AdbBackend {
    async fn power_state(&self, serial: Option<&str>) -> CoreResult<crate::ready::PowerState> {
        let target = self.resolve_serial(serial).await?;
        let (bat, pow, stay) = tokio::join!(
            self.shell_optional(&target, &["dumpsys", "battery"], 5),
            self.shell_optional(&target, &["dumpsys", "power"], 5),
            self.shell_optional(&target, &["settings", "get", "global", "stay_on_while_plugged_in"], 4),
        );
        let (charging, battery_level) = crate::ready::parse_battery(&bat);
        let stay = stay.trim();
        Ok(crate::ready::PowerState {
            charging,
            battery_level,
            screen_on: crate::ready::parse_wakefulness(&pow),
            stay_awake: if stay.is_empty() || stay == "null" { None } else { Some(stay != "0") },
        })
    }

    fn backend_name(&self) -> &'static str {
        "adb"
    }

    fn adb_client(&self) -> Option<&AdbClient> {
        Some(&self.adb)
    }

    async fn list_devices(&self) -> CoreResult<Vec<AdbDevice>> {
        Ok(self.adb.devices().await?)
    }

    async fn list_mdns_services(&self) -> CoreResult<Vec<MdnsService>> {
        Ok(self.adb.mdns_services().await.unwrap_or_default())
    }

    async fn resolve_serial(&self, explicit: Option<&str>) -> CoreResult<String> {
        Ok(self.adb.resolve_serial(explicit).await?)
    }

    async fn get_geometry(&self, serial: Option<&str>) -> CoreResult<ScreenGeometry> {
        let target = self.resolve_serial(serial).await?;
        if let Some((at, g)) = self.geometry_cache.lock().unwrap().get(&target).cloned() {
            if at.elapsed() < Duration::from_secs(3) {
                return Ok(g);
            }
        }
        let (wm_size, wm_density, display_out) = tokio::join!(
            self.shell_optional(&target, &["wm", "size"], 5),
            self.shell_optional(&target, &["wm", "density"], 5),
            self.shell_optional(&target, &["dumpsys", "display"], 6),
        );
        let ds = parse_display_state(&wm_size, &wm_density, &display_out);
        let g = ScreenGeometry::new(
            ds.width.or(ds.physical_width).unwrap_or(1080),
            ds.height.or(ds.physical_height).unwrap_or(2400),
            ds.density.or(ds.physical_density).unwrap_or(420),
            ds.rotation_degrees,
        );
        self.geometry_cache.lock().unwrap().insert(target, (std::time::Instant::now(), g.clone()));
        Ok(g)
    }

    async fn in_call(&self, serial: Option<&str>) -> bool {
        let Ok(target) = self.resolve_serial(serial).await else {
            return false;
        };
        let tel = self.shell_optional(&target, &["dumpsys", "telephony.registry"], 4).await;
        // Any SIM with mCallState != 0 (1 ringing, 2 off-hook); devices without telephony report nothing.
        parse_call_state(&tel, "").in_call
    }

    async fn get_foreground_state(&self, serial: Option<&str>) -> CoreResult<ForegroundState> {
        let target = self.resolve_serial(serial).await?;
        let (activities_out, windows_out) = tokio::join!(
            self.shell_optional(&target, &["dumpsys", "activity", "activities"], 6),
            self.windows_and_displays_dumpsys(&target),
        );
        Ok(parse_foreground_state(&activities_out, &windows_out))
    }

    async fn get_flag_secure_state(&self, serial: Option<&str>) -> CoreResult<FlagSecureState> {
        let target = self.resolve_serial(serial).await?;
        let windows_out = self
            .shell_optional(&target, &["dumpsys", "window", "windows"], 6)
            .await;
        Ok(parse_flag_secure(&windows_out, ""))
    }

    async fn get_status(&self, serial: Option<&str>) -> CoreResult<DeviceStatus> {
        let target = self.resolve_serial(serial).await?;
        let (model, manufacturer, android_version, raw_sdk, physical_serial) = tokio::join!(
            self.shell_optional(&target, &["getprop", "ro.product.model"], 4),
            self.shell_optional(&target, &["getprop", "ro.product.manufacturer"], 4),
            self.shell_optional(&target, &["getprop", "ro.build.version.release"], 4),
            self.shell_optional(&target, &["getprop", "ro.build.version.sdk"], 4),
            self.shell_optional(&target, &["getprop", "ro.serialno"], 4),
        );
        let (
            geometry,
            windows_out,
            activities_out,
            policy_out,
            trust_out,
            bio_out,
            tel_out,
            telecom_out,
            notif_out,
        ) = tokio::join!(
            self.get_geometry(Some(&target)),
            self.windows_and_displays_dumpsys(&target),
            self.shell_optional(&target, &["dumpsys", "activity", "activities"], 6),
            self.shell_optional(&target, &["dumpsys", "window", "policy"], 5),
            self.shell_optional(&target, &["dumpsys", "trust"], 5),
            self.shell_optional(&target, &["dumpsys", "biometric"], 5),
            self.shell_optional(&target, &["dumpsys", "telephony.registry"], 5),
            self.shell_optional(&target, &["dumpsys", "telecom"], 5),
            self.shell_optional(&target, &["dumpsys", "notification", "--noredact"], 5),
        );

        let geometry = geometry?;
        let foreground = parse_foreground_state(&activities_out, &windows_out);
        let flag_secure_details = parse_flag_secure(&windows_out, "");
        let auth = parse_auth_state(
            &policy_out,
            &trust_out,
            &windows_out,
            &bio_out,
            &activities_out,
        );
        let call = parse_call_state(&tel_out, &telecom_out);
        let banner = parse_banner_state(&notif_out, &windows_out);

        let trim_opt = |s: String| {
            let t = s.trim();
            if t.is_empty() {
                None
            } else {
                Some(t.to_string())
            }
        };

        Ok(DeviceStatus {
            transport: classify_transport(&target),
            serial: target,
            physical_serial: trim_opt(physical_serial),
            state: "device".into(),
            model: trim_opt(model),
            manufacturer: trim_opt(manufacturer),
            android_version: trim_opt(android_version),
            api_level: raw_sdk.trim().parse::<u32>().ok(),
            locked: auth.locked,
            biometric_prompt: auth.biometric_prompt,
            auth_required: auth.auth_required,
            flag_secure: flag_secure_details.flag_secure,
            capture_blocked: flag_secure_details.capture_blocked,
            foreground_package: foreground.primary_package.clone(),
            visible_packages: foreground.visible_packages.clone(),
            in_call: call.in_call,
            has_banner: banner.has_banner,
            geometry,
            foreground,
            flag_secure_details,
            auth,
            call,
            banner,
        })
    }

    async fn list_apps(
        &self,
        serial: Option<&str>,
        query: Option<&str>,
        include_system: bool,
    ) -> CoreResult<Vec<AppInfo>> {
        let target = self.resolve_serial(serial).await?;
        Ok(self.adb.list_apps(&target, query, include_system).await?)
    }

    async fn capture_screen(
        &self,
        serial: Option<&str>,
        prefer_raw: bool,
        timeout: Option<Duration>,
    ) -> CoreResult<ScreenCapture> {
        let target = self.resolve_serial(serial).await?;
        let cap_timeout = timeout.unwrap_or(Duration::from_secs(10));
        // Independent device round-trips: run them concurrently (each dumpsys is ~0.2-0.3 s over Wi-Fi).
        let (geometry, foreground, secure_state, shot) = tokio::join!(
            self.get_geometry(Some(&target)),
            self.get_foreground_state(Some(&target)),
            self.get_flag_secure_state(Some(&target)),
            self.adb.screencap_png(&target, prefer_raw, cap_timeout),
        );
        let (geometry, foreground, secure_state) = (geometry?, foreground?, secure_state?);
        // Post-capture fence (idea from lidge-jun/agent-iphone, MIT OR Apache-2.0): a secure window or a PIN /
        // biometric prompt can appear while screencap runs, after the pre-capture check said the screen was safe.
        // Re-read the window list once more and drop the pixels if one showed up during the capture.
        if shot.is_ok() {
            let post = self.shell_optional(&target, &["dumpsys", "window", "windows"], 6).await;
            let post_secure = parse_flag_secure(&post, "");
            let post_auth = parse_auth_state("", "", &post, "", "");
            if (post_secure.flag_secure && !secure_state.flag_secure) || post_auth.biometric_prompt {
                return Ok(ScreenCapture {
                    png_bytes: Vec::new(),
                    width: geometry.width,
                    height: geometry.height,
                    capture_format: "blocked_post_capture".into(),
                    geometry,
                    flag_secure: true,
                    capture_blocked: true,
                    foreground_package: foreground.primary_package,
                    secure_windows: post_secure.secure_windows,
                });
            }
        }
        match shot {
            Ok((png_bytes, w, h, fmt)) => {
                let eff_geom = if w != geometry.width || h != geometry.height {
                    ScreenGeometry::new(w, h, geometry.density_dpi, geometry.rotation)
                } else {
                    geometry
                };
                Ok(ScreenCapture {
                    png_bytes,
                    width: w,
                    height: h,
                    capture_format: fmt,
                    geometry: eff_geom,
                    flag_secure: secure_state.flag_secure,
                    capture_blocked: secure_state.capture_blocked,
                    foreground_package: foreground.primary_package,
                    secure_windows: secure_state.secure_windows,
                })
            }
            Err(_) if secure_state.flag_secure => Ok(ScreenCapture {
                png_bytes: Vec::new(),
                width: geometry.width,
                height: geometry.height,
                capture_format: "blocked".into(),
                geometry,
                flag_secure: true,
                capture_blocked: true,
                foreground_package: foreground.primary_package,
                secure_windows: secure_state.secure_windows,
            }),
            Err(err) => Err(CoreError::Protocol(err)),
        }
    }

    async fn dump_ax_tree(
        &self,
        serial: Option<&str>,
        interactive_only: bool,
        include_empty: bool,
        timeout: Option<Duration>,
    ) -> CoreResult<AxDumpResult> {
        let target = self.resolve_serial(serial).await?;
        let windows_out = self.windows_and_displays_dumpsys(&target).await;
        let activities_out = self
            .shell_optional(&target, &["dumpsys", "activity", "activities"], 6)
            .await;
        let foreground = parse_foreground_state(&activities_out, &windows_out);
        let secure_state = parse_flag_secure(&windows_out, "");
        let dur = timeout.unwrap_or(Duration::from_secs(10));

        // 1. Prefer zero-APK Helper DEX (`waitForIdle=0`, multi-window, Compose testTag)
        if let Some(helper) = self.helper_for(&target).await {
            match helper.dump_ax(interactive_only, include_empty, dur).await {
                Ok(nodes) if !nodes.is_empty() => {
                    return Ok(AxDumpResult {
                        nodes,
                        source: "helper_dex".into(),
                        raw_xml: None,
                        foreground_package: foreground.primary_package,
                        flag_secure: secure_state.flag_secure,
                    });
                }
                Err(err) if err.code() == "UIAUTOMATION_CONFLICT" => {
                    helper.close().await;
                    // An orphaned helper of ours may hold UiAutomation: reap it and retry once.
                    let reaped = agent_galaxy_protocol::helper_dex::reap_orphan_helpers(&self.adb, &target).await;
                    if !reaped.is_empty() {
                        if let Ok(nodes) = helper.dump_ax(interactive_only, include_empty, dur).await {
                            if !nodes.is_empty() {
                                return Ok(AxDumpResult {
                                    nodes,
                                    source: "helper_dex".into(),
                                    raw_xml: None,
                                    foreground_package: foreground.primary_package,
                                    flag_secure: secure_state.flag_secure,
                                });
                            }
                        }
                        helper.close().await;
                    }
                    let owner = self.detect_uiautomation_conflict(&target).await;
                    let label = if owner.active {
                        owner.label().to_string()
                    } else {
                        "another UiAutomation client".to_string()
                    };
                    return Err(CoreError::with_hint(
                        "UIAUTOMATION_CONFLICT",
                        format!(
                            "Another UiAutomation client is already active on this device ({label})."
                        ),
                        "Stop the conflicting instrumentation or use `observe --elements ocr` / `vision`.",
                    ));
                }
                _ => {
                    // Disconnect helper's UiAutomation BEFORE falling back to uiautomator so they never collide!
                    helper.close().await;
                }
            }
        }

        // 2. Fallback to `uiautomator dump /dev/tty`, with Android 14-16 non-PTY `/data/local/tmp` fallback
        let mut raw_xml = String::new();
        let mut tty_err = None;
        match self
            .adb
            .shell(&target, &["uiautomator", "dump", "/dev/tty"], dur)
            .await
        {
            Ok(out) => raw_xml = out,
            Err(e) => tty_err = Some(e),
        }

        if !raw_xml.contains("<hierarchy")
            && !raw_xml
                .to_ascii_lowercase()
                .contains("could not get idle state")
        {
            let tmp_xml = format!(
                "/data/local/tmp/agent-galaxy-ax-{}.xml",
                std::process::id()
            );
            let fallback_res: Result<String, agent_galaxy_protocol::ProtocolError> = async {
                let dump_out = self
                    .adb
                    .shell(&target, &["uiautomator", "dump", &tmp_xml], dur)
                    .await?;
                if dump_out
                    .to_ascii_lowercase()
                    .contains("could not get idle state")
                {
                    return Ok(dump_out);
                }
                self.adb.shell(&target, &["cat", &tmp_xml], dur).await
            }
            .await;
            let _ = self
                .shell_optional(&target, &["rm", "-f", &tmp_xml], 4)
                .await;

            match fallback_res {
                Ok(xml)
                    if xml.contains("<hierarchy")
                        || xml
                            .to_ascii_lowercase()
                            .contains("could not get idle state") =>
                {
                    raw_xml = xml;
                }
                Err(err) => {
                    let owner = self.detect_uiautomation_conflict(&target).await;
                    if owner.active {
                        return Err(CoreError::with_hint(
                            "UIAUTOMATION_CONFLICT",
                            format!(
                                "Another UiAutomation client is already active on this device ({}).",
                                owner.label()
                            ),
                            "Stop the conflicting instrumentation or use `observe --elements ocr` / `vision`.",
                        ));
                    }
                    return Err(CoreError::Protocol(tty_err.unwrap_or(err)));
                }
                _ => {
                    if let Some(err) = tty_err {
                        return Err(CoreError::Protocol(err));
                    }
                }
            }
        }

        let nodes = parse_uiautomator_xml(&raw_xml, interactive_only, include_empty)?;
        Ok(AxDumpResult {
            nodes,
            source: "uiautomator".into(),
            raw_xml: Some(raw_xml),
            foreground_package: foreground.primary_package,
            flag_secure: secure_state.flag_secure,
        })
    }

    async fn pull_file(
        &self,
        remote_path: &str,
        local_path: &Path,
        serial: Option<&str>,
        overwrite: bool,
    ) -> CoreResult<PullResult> {
        let target = self.resolve_serial(serial).await?;
        let size = self
            .adb
            .pull_file(
                &target,
                remote_path,
                local_path,
                overwrite,
                Duration::from_secs(30),
            )
            .await?;
        Ok(PullResult {
            remote_path: remote_path.to_string(),
            local_path: local_path.display().to_string(),
            size_bytes: size,
            mode: "0600".into(),
        })
    }

    async fn push_file(
        &self,
        local_path: &Path,
        remote_path: &str,
        serial: Option<&str>,
    ) -> CoreResult<Value> {
        let target = self.resolve_serial(serial).await?;
        let size = self
            .adb
            .push_file(&target, local_path, remote_path, Duration::from_secs(60))
            .await?;
        Ok(json!({
            "action": "push_file",
            "local_path": local_path.display().to_string(),
            "remote_path": remote_path,
            "size_bytes": size,
        }))
    }

    async fn tap(
        &self,
        x: i32,
        y: i32,
        serial: Option<&str>,
        double_tap: bool,
        hold_s: f64,
    ) -> CoreResult<Value> {
        let target = self.resolve_serial(serial).await?;
        let xs = x.to_string();
        let ys = y.to_string();
        let res = if hold_s >= 0.25 {
            let ms = (hold_s * 1000.0).round() as u64;
            let ms_s = ms.to_string();
            self.adb
                .shell(
                    &target,
                    &["input", "swipe", &xs, &ys, &xs, &ys, &ms_s],
                    Duration::from_secs(10),
                )
                .await
        } else if double_tap {
            let r1 = self
                .adb
                .shell(&target, &["input", "tap", &xs, &ys], Duration::from_secs(8))
                .await;
            tokio::time::sleep(Duration::from_millis(80)).await;
            r1.and(
                self.adb
                    .shell(&target, &["input", "tap", &xs, &ys], Duration::from_secs(8))
                    .await,
            )
        } else {
            self.adb
                .shell(&target, &["input", "tap", &xs, &ys], Duration::from_secs(8))
                .await
        };
        if let Err(err) = res {
            return Err(CoreError::unknown(
                "INPUT_TRANSPORT_ERROR",
                format!("Tap failed mid-flight: {err}"),
            ));
        }
        Ok(json!({
            "transport": "adb_input",
            "x": x,
            "y": y,
            "double_tap": double_tap,
            "hold_s": hold_s,
        }))
    }

    async fn swipe(
        &self,
        x1: i32,
        y1: i32,
        x2: i32,
        y2: i32,
        serial: Option<&str>,
        duration_s: f64,
    ) -> CoreResult<Value> {
        let target = self.resolve_serial(serial).await?;
        // A swipe across an open soft keyboard becomes gesture typing (Samsung Keyboard filled a
        // search box with "⁵⁶⅚ㅆ…", 2026-12-07). Hide the keyboard first.
        if let Ok(ime) = self
            .adb
            .shell(&target, &["dumpsys", "input_method"], Duration::from_secs(5))
            .await
        {
            if ime.contains("mInputShown=true") || ime.contains("isInputShown=true") {
                let _ = self
                    .adb
                    .shell(&target, &["input", "keyevent", "KEYCODE_BACK"], Duration::from_secs(5))
                    .await;
                tokio::time::sleep(Duration::from_millis(350)).await;
            }
        }
        let ms = (duration_s.clamp(0.05, 5.0) * 1000.0).round() as u64;
        let (a, b, c, d, m) = (
            x1.to_string(),
            y1.to_string(),
            x2.to_string(),
            y2.to_string(),
            ms.to_string(),
        );
        if let Err(err) = self
            .adb
            .shell(
                &target,
                &["input", "swipe", &a, &b, &c, &d, &m],
                Duration::from_secs(12),
            )
            .await
        {
            return Err(CoreError::unknown(
                "INPUT_TRANSPORT_ERROR",
                format!("Swipe failed mid-flight: {err}"),
            ));
        }
        Ok(json!({
            "transport": "adb_input",
            "x1": x1,
            "y1": y1,
            "x2": x2,
            "y2": y2,
            "duration_ms": ms,
        }))
    }

    async fn press_key(
        &self,
        stroke: &KeyStroke,
        serial: Option<&str>,
        count: u32,
        hold_s: f64,
    ) -> CoreResult<Value> {
        let target = self.resolve_serial(serial).await?;
        let n = count.clamp(1, 50);

        // Prefer Helper DEX `InputManager.injectInputEvent` for modifier combos (`ctrl+a`, `ctrl+v`)
        // so Android 8-11 devices (lacking `adb shell input keycombination`) work seamlessly!
        if !stroke.modifier_keycodes.is_empty() {
            if let Some(helper) = self.helper_for(&target).await {
                let hold_ms = ((hold_s * 1000.0).round() as u32).max(15);
                let mut ok_all = true;
                for _ in 0..n {
                    if helper
                        .inject_key(
                            stroke.keycode,
                            stroke.metastate,
                            hold_ms,
                            Duration::from_secs(5),
                        )
                        .await
                        .is_err()
                    {
                        ok_all = false;
                        break;
                    }
                }
                if ok_all {
                    return Ok(json!({
                        "transport": "helper_input",
                        "key": stroke.canonical,
                        "keycode": stroke.keycode,
                        "count": n,
                    }));
                }
            }
        }

        let kc = stroke.keycode.to_string();
        for _ in 0..n {
            let res = if !stroke.modifier_keycodes.is_empty() {
                let mut combo: Vec<String> = stroke
                    .modifier_keycodes
                    .iter()
                    .map(|m| m.to_string())
                    .collect();
                combo.push(kc.clone());
                let mut refs: Vec<&str> = vec!["input", "keycombination"];
                for item in &combo {
                    refs.push(item.as_str());
                }
                self.adb.shell(&target, &refs, Duration::from_secs(8)).await
            } else if hold_s >= 0.35 {
                self.adb
                    .shell(
                        &target,
                        &["input", "keyevent", "--longpress", &kc],
                        Duration::from_secs(8),
                    )
                    .await
            } else {
                self.adb
                    .shell(&target, &["input", "keyevent", &kc], Duration::from_secs(8))
                    .await
            };
            if let Err(err) = res {
                return Err(CoreError::unknown(
                    "INPUT_TRANSPORT_ERROR",
                    format!("Key event failed mid-flight: {err}"),
                ));
            }
        }
        Ok(json!({
            "transport": "adb_input",
            "key": stroke.canonical,
            "keycode": stroke.keycode,
            "count": n,
        }))
    }

    async fn press_button(
        &self,
        button: &str,
        serial: Option<&str>,
        hold_s: f64,
    ) -> CoreResult<Value> {
        let kc = resolve_button_keycode(button)?;
        let stroke = KeyStroke {
            keycode: kc,
            metastate: 0,
            modifier_keycodes: Vec::new(),
            canonical: button.trim().to_ascii_lowercase(),
        };
        let mut res = self.press_key(&stroke, serial, 1, hold_s).await?;
        if let Some(obj) = res.as_object_mut() {
            obj.insert("button".into(), Value::String(stroke.canonical));
        }
        Ok(res)
    }

    async fn rotate_screen(&self, direction: &str, serial: Option<&str>) -> CoreResult<Value> {
        let target = self.resolve_serial(serial).await?;
        let d = direction.trim().to_ascii_lowercase();
        let rot_val = match d.as_str() {
            "portrait" => "0",
            "landscape" | "left" => "1",
            "right" => "3",
            other => {
                return Err(CoreError::coded(
                    "INVALID_PARAMS",
                    format!(
                        "Unsupported rotate direction '{other}' (expected portrait|landscape|left|right)"
                    ),
                ));
            }
        };

        {
            let mut snaps = self.rotation_snapshots.lock().await;
            if !snaps.contains_key(&target) {
                let orig_accel = self
                    .adb
                    .get_setting(&target, "system", "accelerometer_rotation")
                    .await
                    .ok()
                    .flatten();
                let orig_rot = self
                    .adb
                    .get_setting(&target, "system", "user_rotation")
                    .await
                    .ok()
                    .flatten();
                snaps.insert(target.clone(), (orig_accel, orig_rot));
            }
        }
        self.adb
            .put_setting(&target, "system", "accelerometer_rotation", "0")
            .await?;
        self.adb
            .put_setting(&target, "system", "user_rotation", rot_val)
            .await?;
        Ok(json!({
            "direction": d,
            "user_rotation": rot_val,
        }))
    }

    async fn type_text(
        &self,
        text: &str,
        serial: Option<&str>,
        type_method: &str,
        clear: bool,
        submit: bool,
        verify: bool,
    ) -> CoreResult<Value> {
        let target = self.resolve_serial(serial).await?;
        let method = type_method.trim().to_ascii_lowercase();
        let mut value_before: Option<String> = None;
        // Fail closed when nothing is focused: a clipboard paste into no field still "succeeds" at the
        // key-event level, which reported ok=true while no text landed (Galaxy A53, 2026-12-07).
        // Explicit methods (pasteboard/set_text/hid) skip this for custom-drawn inputs.
        if method == "auto" {
            // Focus lands a few hundred ms after the tap that opened the field (Chrome omnibox), so
            // re-check briefly before failing closed.
            let mut seen_tree = false;
            let mut focused = false;
            for attempt in 0..4 {
                if let Ok(dump) = self
                    .dump_ax_tree(Some(&target), false, false, Some(Duration::from_secs(5)))
                    .await
                {
                    seen_tree |= !dump.nodes.is_empty();
                    if let Some(n) = dump.nodes.iter().find(|n| n.focused && n.role == "input") {
                        focused = true;
                        if !n.password {
                            value_before = Some(if n.text.is_empty() { n.label.clone() } else { n.text.clone() });
                        }
                        break;
                    }
                }
                if attempt < 3 {
                    tokio::time::sleep(Duration::from_millis(350)).await;
                }
            }
            if seen_tree && !focused {
                return Err(CoreError::coded(
                    "NO_FOCUSED_FIELD",
                    "No focused text field: tap the input first (or pass an explicit --method to force).",
                ));
            }
        }
        if value_before.is_none() && method != "auto" && (verify || submit) {
            value_before = self.focused_input_text(&target).await;
        }
        if clear {
            let ctrl_a = resolve_key_spec("ctrl+a")?;
            let _ = self.press_key(&ctrl_a, Some(&target), 1, 0.03).await;
            let del = KeyStroke {
                keycode: KEYCODE_DEL,
                metastate: 0,
                modifier_keycodes: Vec::new(),
                canonical: "backspace".into(),
            };
            let _ = self.press_key(&del, Some(&target), 1, 0.03).await;
            tokio::time::sleep(Duration::from_millis(80)).await;
        }

        let mut used_method: Option<&'static str> = None;
        let mut verified: Option<bool> = None;
        let mut clipboard_restored = false;

        // Tier 1: Zero-APK Helper DEX IClipboard (+ Samsung semclipboard) save -> paste -> verify -> restore
        if matches!(method.as_str(), "auto" | "pasteboard") {
            if let Some(helper) = self.helper_for(&target).await {
                let prev_clip = helper.get_clipboard(Duration::from_secs(4)).await.ok();
                if helper
                    .set_clipboard(text, Duration::from_secs(4))
                    .await
                    .is_ok()
                {
                    let paste = KeyStroke {
                        keycode: KEYCODE_PASTE,
                        metastate: 0,
                        modifier_keycodes: Vec::new(),
                        canonical: "paste".into(),
                    };
                    if self.press_key(&paste, Some(&target), 1, 0.03).await.is_ok() {
                        used_method = Some("helper_clipboard_paste");
                        tokio::time::sleep(Duration::from_millis(250)).await;
                        if verify {
                            verified = Some(self.poll_verify_focused_text(&target, text, 4).await);
                        }
                    }
                }
                if used_method.is_some() {
                    if let Some(ref prev) = prev_clip {
                        clipboard_restored = helper
                            .set_clipboard(prev, Duration::from_secs(4))
                            .await
                            .is_ok();
                    }
                }
            }
        }

        // Tier 2: Zero-APK Accessibility ACTION_SET_TEXT (for paste-blocked native fields)
        if (used_method.is_none() && matches!(method.as_str(), "auto" | "set_text"))
            || (method == "auto" && verified == Some(false))
        {
            if let Some(helper) = self.helper_for(&target).await {
                if let Ok(resp) = helper.set_text(text, Duration::from_secs(5)).await {
                    if resp.get("applied").and_then(Value::as_bool) == Some(true) {
                        used_method = Some("helper_action_set_text");
                        if resp.get("password").and_then(Value::as_bool) == Some(true) {
                            verified = None;
                        } else {
                            let rb = resp
                                .get("readback_text")
                                .and_then(Value::as_str)
                                .unwrap_or("");
                            verified = Some(
                                rb.contains(text)
                                    || self.poll_verify_focused_text(&target, text, 2).await,
                            );
                        }
                    }
                }
            }
        }

        // Tier 3: Printable ASCII-only fallback (`adb shell input text`), fail-closed on non-ASCII
        if used_method.is_none() && matches!(method.as_str(), "auto" | "hid") {
            let escaped = escape_adb_input_text(text)?;
            self.adb
                .shell(
                    &target,
                    &["input", "text", &escaped],
                    Duration::from_secs(10),
                )
                .await?;
            used_method = Some("adb_input_ascii");
            if verify {
                verified = Some(self.poll_verify_focused_text(&target, text, 3).await);
            }
        }

        let Some(final_method) = used_method else {
            return Err(CoreError::coded(
                "UNICODE_INPUT_UNAVAILABLE",
                "Failed to inject Unicode/Korean text via helper clipboard or ACTION_SET_TEXT.",
            ));
        };

        // Before/after value report (iphone-cli MIT `src/actions.rs:235-238` idea): an unchanged value or a
        // failed read-back holds back Enter so a half-typed message is never sent.
        let value_after = if verify || submit { self.focused_input_text(&target).await } else { None };
        let (value_changed, warning) = type_report(value_before.as_deref(), value_after.as_deref(), verified);
        let mut submitted = false;
        let submit_withheld = submit && !should_submit(submit, verified, warning.as_deref());
        if should_submit(submit, verified, warning.as_deref()) {
            let enter = KeyStroke {
                keycode: KEYCODE_ENTER,
                metastate: 0,
                modifier_keycodes: Vec::new(),
                canonical: "enter".into(),
            };
            self.press_key(&enter, Some(&target), 1, 0.03).await?;
            submitted = true;
        }

        Ok(json!({
            "action": "type_text",
            "method": final_method,
            "length": text.chars().count(),
            "cleared": clear,
            "submitted": submitted,
            "verified": verified,
            "clipboard_restored": clipboard_restored,
            "value_before": value_before.as_deref().map(clip_value),
            "value": value_after.as_deref().map(clip_value),
            "value_changed": value_changed,
            "warning": warning,
            "submit_withheld": submit_withheld,
        }))
    }

    async fn launch_app(
        &self,
        package: Option<&str>,
        component: Option<&str>,
        uri: Option<&str>,
        kill_existing: bool,
        serial: Option<&str>,
    ) -> CoreResult<Value> {
        let target = self.resolve_serial(serial).await?;
        if let Some(u) = uri {
            // `adb shell` joins its arguments into one device-shell command line, so an unquoted `&` in the
            // URI backgrounds `am start` and the shell can exit before it runs: the link is ignored at random
            // (YouTube `...?search_query=x&sp=...`, A53 2026-12-15). Single-quote it for the device shell.
            let quoted = format!("'{}'", u.replace('\'', "'\\''"));
            self.adb
                .shell(
                    &target,
                    &[
                        "am",
                        "start",
                        "-W",
                        "-a",
                        "android.intent.action.VIEW",
                        "-d",
                        &quoted,
                    ],
                    Duration::from_secs(12),
                )
                .await?;
            return Ok(json!({ "action": "launch_app", "launched": "uri", "uri": u }));
        }

        if let Some(pkg) = package {
            if kill_existing {
                let _ = self
                    .adb
                    .shell(&target, &["am", "force-stop", pkg], Duration::from_secs(6))
                    .await;
            }
        }

        let resolved_comp = if let Some(c) = component {
            Some(c.to_string())
        } else if let Some(pkg) = package {
            let out = self
                .shell_optional(
                    &target,
                    &["cmd", "package", "resolve-activity", "--brief", pkg],
                    6,
                )
                .await;
            out.lines()
                .rev()
                .map(str::trim)
                .find(|l| {
                    l.contains('/') && !l.starts_with("priority=") && !l.starts_with("No activity")
                })
                .map(ToString::to_string)
        } else {
            None
        };

        if let Some(comp) = resolved_comp {
            // `adb shell` joins args into one device-shell command line: inner-class activities such as
            // YouTube's `.app.honeycomb.Shell$HomeActivity` lose `$HomeActivity` to expansion unless quoted.
            let comp = format!("'{}'", comp.replace('\'', ""));
            let args: Vec<&str> = if kill_existing {
                vec!["am", "start", "-W", "-S", "-f", "0x10008000", "-n", &comp]
            } else {
                vec!["am", "start", "-W", "-n", &comp]
            };
            self.adb
                .shell(&target, &args, Duration::from_secs(12))
                .await?;
            return Ok(json!({
                "action": "launch_app",
                "launched": "activity",
                "package": package,
                "component": comp,
            }));
        }

        if let Some(pkg) = package {
            self.adb
                .shell(
                    &target,
                    &[
                        "monkey",
                        "-p",
                        pkg,
                        "-c",
                        "android.intent.category.LAUNCHER",
                        "1",
                    ],
                    Duration::from_secs(12),
                )
                .await?;
            return Ok(json!({
                "action": "launch_app",
                "launched": "monkey",
                "package": pkg,
            }));
        }

        Err(CoreError::coded(
            "INVALID_PARAMS",
            "launch_app requires package, component, or uri.",
        ))
    }

    async fn terminate_app(&self, package: &str, serial: Option<&str>) -> CoreResult<Value> {
        let target = self.resolve_serial(serial).await?;
        self.adb
            .shell(
                &target,
                &["am", "force-stop", package],
                Duration::from_secs(8),
            )
            .await?;
        Ok(json!({ "action": "terminate_app", "package": package, "stopped": true }))
    }

    async fn start_intent_action(&self, action: &str, serial: Option<&str>) -> CoreResult<Value> {
        let target = self.resolve_serial(serial).await?;
        let out = self.adb.shell(&target, &["am", "start", "-W", "-a", action], Duration::from_secs(12)).await?;
        if out.contains("Error:") || out.contains("unable to resolve") {
            return Err(CoreError::coded("INTENT_NOT_RESOLVED", format!("{action}: {}", out.trim())));
        }
        Ok(json!({ "action": "launch_app", "launched": "intent", "intent_action": action }))
    }

    async fn get_dnd(&self, serial: Option<&str>) -> CoreResult<Value> {
        let target = self.resolve_serial(serial).await?;
        let zen = self
            .adb
            .get_setting(&target, "global", "zen_mode")
            .await?
            .unwrap_or_else(|| "0".into());
        let mode = match zen.as_str() {
            "0" => "off",
            "1" => "priority",
            "2" => "none",
            "3" => "alarms",
            _ => "on",
        };
        Ok(json!({
            "enabled": zen != "0",
            "zen_mode": zen,
            "mode": mode,
        }))
    }

    async fn set_dnd(&self, mode: &str, serial: Option<&str>) -> CoreResult<Value> {
        let target = self.resolve_serial(serial).await?;
        let cleaned = mode.trim().to_ascii_lowercase();
        let expected_zen = match cleaned.as_str() {
            "off" => "0",
            "on" | "priority" => "1",
            "none" => "2",
            "alarms" => "3",
            other => {
                return Err(CoreError::coded(
                    "INVALID_PARAMS",
                    format!("Invalid DND mode '{other}'; expected on|off|priority|alarms|none."),
                ));
            }
        };

        let mut method = "cmd_notification";
        if self
            .adb
            .shell(
                &target,
                &["cmd", "notification", "set_dnd", &cleaned],
                Duration::from_secs(8),
            )
            .await
            .is_err()
        {
            self.adb
                .put_setting(&target, "global", "zen_mode", expected_zen)
                .await?;
            method = "settings_zen_mode";
        }
        let mut state = self.get_dnd(Some(&target)).await?;
        if method == "settings_zen_mode"
            && state.get("zen_mode").and_then(Value::as_str) != Some(expected_zen)
        {
            return Err(CoreError::with_hint(
                "DND_UNSUPPORTED",
                "Device does not support shell DND switching (`cmd notification set_dnd` requires Android 10+ / API 29, and `settings put global zen_mode` was reverted by NotificationManagerService).",
                "Switch Do Not Disturb via Quick Settings on Android 8-9 devices.",
            ));
        }
        if let Some(obj) = state.as_object_mut() {
            obj.insert("method".into(), Value::String(method.into()));
        }
        Ok(state)
    }

    async fn get_setting(
        &self,
        namespace: &str,
        key: &str,
        serial: Option<&str>,
    ) -> CoreResult<Option<String>> {
        let target = self.resolve_serial(serial).await?;
        Ok(self.adb.get_setting(&target, namespace, key).await?)
    }

    async fn put_setting(
        &self,
        namespace: &str,
        key: &str,
        value: &str,
        serial: Option<&str>,
    ) -> CoreResult<()> {
        let target = self.resolve_serial(serial).await?;
        Ok(self.adb.put_setting(&target, namespace, key, value).await?)
    }

    async fn delete_setting(
        &self,
        namespace: &str,
        key: &str,
        serial: Option<&str>,
    ) -> CoreResult<()> {
        let target = self.resolve_serial(serial).await?;
        Ok(self.adb.delete_setting(&target, namespace, key).await?)
    }

    async fn doctor_device(&self, serial: Option<&str>) -> CoreResult<Value> {
        let mut checks = serde_json::Map::new();
        let mut hints: Vec<String> = Vec::new();
        match self.adb.resolve_adb_path() {
            Ok(bin) => {
                checks.insert("adb_found".into(), Value::Bool(true));
                checks.insert("adb_path".into(), Value::String(bin.display().to_string()));
                if let Ok(v) = self.adb.adb_version().await {
                    checks.insert("adb_version".into(), Value::String(v));
                }
            }
            Err(err) => {
                checks.insert("adb_found".into(), Value::Bool(false));
                hints.push(err.hint().unwrap_or(&err.to_string()).to_string());
                return Ok(json!({ "ok": false, "checks": checks, "hints": hints }));
            }
        }

        let devices = match self.list_devices().await {
            Ok(d) => d,
            Err(err) => {
                checks.insert("adb_devices_ok".into(), Value::Bool(false));
                hints.push(err.to_string());
                return Ok(json!({ "ok": false, "checks": checks, "hints": hints }));
            }
        };
        checks.insert("adb_devices_ok".into(), Value::Bool(true));
        checks.insert("device_count".into(), Value::Number(devices.len().into()));

        let target = match self.resolve_serial(serial).await {
            Ok(t) => t,
            Err(err) => {
                checks.insert("device_resolved".into(), Value::Bool(false));
                hints.push(err.to_string());
                return Ok(
                    json!({ "ok": false, "checks": checks, "devices": devices, "hints": hints }),
                );
            }
        };

        checks.insert("device_resolved".into(), Value::Bool(true));
        checks.insert("serial".into(), Value::String(target.clone()));
        checks.insert("helper_dex_bundled".into(), Value::Bool(true));
        checks.insert(
            "scrcpy_server_found".into(),
            Value::Bool(find_scrcpy_server_jar().is_some()),
        );

        let status = self.get_status(Some(&target)).await?;
        checks.insert("model".into(), json!(status.model));
        checks.insert("manufacturer".into(), json!(status.manufacturer));
        checks.insert("android_version".into(), json!(status.android_version));
        checks.insert("api_level".into(), json!(status.api_level));
        checks.insert("unlocked".into(), Value::Bool(!status.locked));
        checks.insert("flag_secure".into(), Value::Bool(status.flag_secure));
        checks.insert("geometry".into(), serde_json::to_value(status.geometry)?);

        match self
            .dump_ax_tree(Some(&target), false, false, Some(Duration::from_secs(8)))
            .await
        {
            Ok(ax_res) => {
                checks.insert("uiautomator_ax_ok".into(), Value::Bool(true));
                checks.insert("ax_source".into(), Value::String(ax_res.source));
                checks.insert(
                    "ax_node_count".into(),
                    Value::Number(ax_res.nodes.len().into()),
                );
            }
            Err(err) => {
                checks.insert("uiautomator_ax_ok".into(), Value::Bool(false));
                checks.insert(
                    "uiautomator_error".into(),
                    Value::String(err.code().to_string()),
                );
                if err.code() == "UIAUTOMATION_CONFLICT" {
                    let owner = self.detect_uiautomation_conflict(&target).await;
                    if owner.active {
                        checks.insert(
                            "uiautomation_conflict_owner".into(),
                            serde_json::to_value(owner)?,
                        );
                    }
                }
                hints.push(err.to_string());
            }
        }

        Ok(json!({
            "ok": true,
            "checks": checks,
            "status": status,
            "hints": hints,
        }))
    }

    fn capabilities(&self) -> Value {
        let has_adb = self.adb.resolve_adb_path().is_ok();
        let has_scrcpy = find_scrcpy_server_jar().is_some();
        json!({
            "backend": self.backend_name(),
            "usb_adb": if has_adb { "available" } else { "missing_adb" },
            "wireless_adb": if has_adb { "available" } else { "missing_adb" },
            "scrcpy_stream": if has_adb && has_scrcpy { "available" } else { "adb_fallback" },
            "helper_dex": if has_adb { "embedded" } else { "missing_adb" },
            "uiautomator_ax": if has_adb { "available" } else { "missing_adb" },
        })
    }

    async fn close(&self) {
        let snaps: Vec<_> = self.rotation_snapshots.lock().await.drain().collect();
        for (serial, (accel, rot)) in snaps {
            if let Some(a) = accel {
                let _ = self
                    .adb
                    .put_setting(&serial, "system", "accelerometer_rotation", &a)
                    .await;
            } else {
                let _ = self
                    .adb
                    .delete_setting(&serial, "system", "accelerometer_rotation")
                    .await;
            }
            if let Some(r) = rot {
                let _ = self
                    .adb
                    .put_setting(&serial, "system", "user_rotation", &r)
                    .await;
            } else {
                let _ = self
                    .adb
                    .delete_setting(&serial, "system", "user_rotation")
                    .await;
            }
        }

        let helpers: Vec<_> = self.helpers.lock().await.drain().collect();
        for (_, helper) in helpers {
            helper.close().await;
        }
    }
}

/// Deterministic offline mock Android backend for fast zero-device testing.
#[derive(Debug, Clone)]
pub struct MockState {
    pub foreground_package: String,
    pub locked: bool,
    pub flag_secure: bool,
    pub in_call: bool,
    pub has_banner: bool,
    pub geometry: ScreenGeometry,
    pub settings: HashMap<(String, String), String>,
    pub typed_text: String,
    pub action_log: Vec<Value>,
    /// Simulated device round-trip for capture/tree (tests of parallel paths). Default 0.
    pub latency_ms: u64,
}

impl Default for MockState {
    fn default() -> Self {
        let mut settings = HashMap::new();
        settings.insert(("global".into(), "zen_mode".into()), "0".into());
        settings.insert(
            ("global".into(), "stay_on_while_plugged_in".into()),
            "0".into(),
        );
        settings.insert(
            ("system".into(), "screen_off_timeout".into()),
            "60000".into(),
        );
        Self {
            foreground_package: "com.android.settings".into(),
            locked: false,
            flag_secure: false,
            in_call: false,
            has_banner: false,
            geometry: ScreenGeometry::new(1080, 2400, 420, 0),
            settings,
            typed_text: String::new(),
            action_log: Vec::new(),
            latency_ms: 0,
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct MockAndroidBackend {
    pub state: Arc<Mutex<MockState>>,
}

impl MockAndroidBackend {
    pub fn new() -> Self {
        Self::default()
    }

    fn render_mock_png(&self) -> Vec<u8> {
        let st = self.state.lock().unwrap();
        let img = RgbaImage::from_pixel(
            st.geometry.width.min(540),
            st.geometry.height.min(1200),
            Rgba([248, 249, 252, 255]),
        );
        let mut out = Vec::new();
        let _ =
            DynamicImage::ImageRgba8(img).write_to(&mut Cursor::new(&mut out), ImageFormat::Png);
        out
    }
}

#[async_trait]
impl AndroidBackend for MockAndroidBackend {
    fn backend_name(&self) -> &'static str {
        "mock"
    }

    fn is_mock(&self) -> bool {
        true
    }

    async fn list_devices(&self) -> CoreResult<Vec<AdbDevice>> {
        Ok(vec![AdbDevice {
            serial: MOCK_DEVICE_SERIAL.into(),
            state: "device".into(),
            transport: "mock".into(),
            model: Some("Mock_Pixel_9".into()),
            product: Some("mock_android".into()),
            device: Some("mock".into()),
            transport_id: Some("1".into()),
            usb: None,
        }])
    }

    async fn list_mdns_services(&self) -> CoreResult<Vec<MdnsService>> {
        Ok(Vec::new())
    }

    async fn resolve_serial(&self, explicit: Option<&str>) -> CoreResult<String> {
        Ok(explicit
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or(MOCK_DEVICE_SERIAL)
            .to_string())
    }

    async fn get_geometry(&self, _serial: Option<&str>) -> CoreResult<ScreenGeometry> {
        Ok(self.state.lock().unwrap().geometry)
    }

    async fn get_foreground_state(&self, _serial: Option<&str>) -> CoreResult<ForegroundState> {
        let fg = self.state.lock().unwrap().foreground_package.clone();
        Ok(ForegroundState {
            primary_package: Some(fg.clone()),
            primary_activity: Some(format!("{fg}/.MainActivity")),
            visible_packages: vec![fg.clone()],
            focused_window: Some(format!("{fg}/.MainActivity")),
            focused_package: Some(fg),
            source: "mock".into(),
        })
    }

    async fn get_flag_secure_state(&self, _serial: Option<&str>) -> CoreResult<FlagSecureState> {
        let sec = self.state.lock().unwrap().flag_secure;
        Ok(FlagSecureState {
            flag_secure: sec,
            capture_blocked: sec,
            secure_windows: if sec {
                vec!["SecureWindow".into()]
            } else {
                vec![]
            },
            surfaceflinger_secure: false,
            secure_layers: vec![],
        })
    }

    async fn get_status(&self, serial: Option<&str>) -> CoreResult<DeviceStatus> {
        let target = self.resolve_serial(serial).await?;
        let st = self.state.lock().unwrap().clone();
        let fg = self.get_foreground_state(Some(&target)).await?;
        let fs = self.get_flag_secure_state(Some(&target)).await?;
        Ok(DeviceStatus {
            serial: target,
            physical_serial: Some(MOCK_DEVICE_SERIAL.into()),
            transport: "mock".into(),
            state: "device".into(),
            model: Some("Mock_Pixel_9".into()),
            manufacturer: Some("Google".into()),
            android_version: Some("15".into()),
            api_level: Some(35),
            locked: st.locked,
            biometric_prompt: false,
            auth_required: st.locked,
            flag_secure: st.flag_secure,
            capture_blocked: st.flag_secure,
            foreground_package: Some(st.foreground_package.clone()),
            visible_packages: vec![st.foreground_package],
            in_call: st.in_call,
            has_banner: st.has_banner,
            geometry: st.geometry,
            foreground: fg,
            flag_secure_details: fs,
            auth: agent_galaxy_protocol::AuthState {
                locked: st.locked,
                biometric_prompt: false,
                auth_required: st.locked,
                lock_reasons: if st.locked {
                    vec!["mock:locked".into()]
                } else {
                    vec![]
                },
                biometric_reasons: vec![],
            },
            call: agent_galaxy_protocol::CallState {
                in_call: st.in_call,
                state: if st.in_call { "ringing" } else { "idle" }.into(),
                ringing: st.in_call,
                offhook: false,
                phone_states: Default::default(),
                telecom_calls: vec![],
                is_voip: false,
            },
            banner: agent_galaxy_protocol::BannerState {
                has_banner: st.has_banner,
                has_pinned_heads_up: st.has_banner,
                shade_expanded: false,
                banner_windows: vec![],
                reasons: vec![],
            },
        })
    }

    async fn list_apps(
        &self,
        _serial: Option<&str>,
        query: Option<&str>,
        include_system: bool,
    ) -> CoreResult<Vec<AppInfo>> {
        let all = vec![
            AppInfo {
                package: "com.android.settings".into(),
                apk_path: Some("/system/priv-app/Settings.apk".into()),
                is_system: true,
            },
            AppInfo {
                package: "com.android.chrome".into(),
                apk_path: Some("/data/app/chrome.apk".into()),
                is_system: false,
            },
            AppInfo {
                package: "com.kakao.talk".into(),
                apk_path: Some("/data/app/kakaotalk.apk".into()),
                is_system: false,
            },
            AppInfo {
                package: "com.google.android.youtube".into(),
                apk_path: Some("/data/app/youtube.apk".into()),
                is_system: false,
            },
        ];
        let q = query.map(|s| s.trim().to_ascii_lowercase());
        Ok(all
            .into_iter()
            .filter(|a| include_system || !a.is_system)
            .filter(|a| {
                q.as_deref()
                    .map(|needle| {
                        needle.is_empty() || a.package.to_ascii_lowercase().contains(needle)
                    })
                    .unwrap_or(true)
            })
            .collect())
    }

    async fn capture_screen(
        &self,
        _serial: Option<&str>,
        _prefer_raw: bool,
        _timeout: Option<Duration>,
    ) -> CoreResult<ScreenCapture> {
        let st = self.state.lock().unwrap().clone();
        if st.latency_ms > 0 {
            tokio::time::sleep(Duration::from_millis(st.latency_ms)).await;
        }
        if st.flag_secure {
            return Ok(ScreenCapture {
                png_bytes: Vec::new(),
                width: st.geometry.width,
                height: st.geometry.height,
                capture_format: "blocked".into(),
                geometry: st.geometry,
                flag_secure: true,
                capture_blocked: true,
                foreground_package: Some(st.foreground_package),
                secure_windows: vec!["SecureWindow".into()],
            });
        }
        let png = self.render_mock_png();
        Ok(ScreenCapture {
            png_bytes: png,
            width: st.geometry.width,
            height: st.geometry.height,
            capture_format: "mock_png".into(),
            geometry: st.geometry,
            flag_secure: false,
            capture_blocked: false,
            foreground_package: Some(st.foreground_package),
            secure_windows: vec![],
        })
    }

    async fn dump_ax_tree(
        &self,
        _serial: Option<&str>,
        interactive_only: bool,
        include_empty: bool,
        _timeout: Option<Duration>,
    ) -> CoreResult<AxDumpResult> {
        let lat = self.state.lock().unwrap().latency_ms;
        if lat > 0 {
            tokio::time::sleep(Duration::from_millis(lat)).await;
        }
        let st = self.state.lock().unwrap().clone();
        let mut nodes: Vec<AxNode> =
            parse_uiautomator_xml(MOCK_SETTINGS_XML, interactive_only, include_empty)?;
        if !st.typed_text.is_empty() {
            for n in &mut nodes {
                if n.role == "input" && !n.password {
                    n.text = st.typed_text.clone();
                    n.label = st.typed_text.clone();
                }
            }
        }
        Ok(AxDumpResult {
            nodes,
            source: "mock".into(),
            raw_xml: Some(MOCK_SETTINGS_XML.into()),
            foreground_package: Some(st.foreground_package),
            flag_secure: st.flag_secure,
        })
    }

    async fn pull_file(
        &self,
        remote_path: &str,
        local_path: &Path,
        _serial: Option<&str>,
        overwrite: bool,
    ) -> CoreResult<PullResult> {
        if local_path.exists() && !overwrite {
            return Err(CoreError::coded("FILE_EXISTS", "Destination exists."));
        }
        if let Some(p) = local_path.parent() {
            std::fs::create_dir_all(p)?;
        }
        let bytes = format!("mock-pulled:{remote_path}\n");
        std::fs::write(local_path, bytes.as_bytes())?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(local_path, std::fs::Permissions::from_mode(0o600));
        }
        Ok(PullResult {
            remote_path: remote_path.into(),
            local_path: local_path.display().to_string(),
            size_bytes: bytes.len() as u64,
            mode: "0600".into(),
        })
    }

    async fn push_file(
        &self,
        local_path: &Path,
        remote_path: &str,
        _serial: Option<&str>,
    ) -> CoreResult<Value> {
        agent_galaxy_protocol::validate_remote_push_path(remote_path)?;
        let size = std::fs::metadata(local_path)?.len();
        Ok(json!({
            "action": "push_file",
            "local_path": local_path.display().to_string(),
            "remote_path": remote_path,
            "size_bytes": size,
            "mock": true,
        }))
    }

    async fn tap(
        &self,
        x: i32,
        y: i32,
        _serial: Option<&str>,
        double_tap: bool,
        hold_s: f64,
    ) -> CoreResult<Value> {
        let ev = json!({ "transport": "mock", "x": x, "y": y, "double_tap": double_tap, "hold_s": hold_s });
        self.state.lock().unwrap().action_log.push(ev.clone());
        Ok(ev)
    }

    async fn swipe(
        &self,
        x1: i32,
        y1: i32,
        x2: i32,
        y2: i32,
        _serial: Option<&str>,
        duration_s: f64,
    ) -> CoreResult<Value> {
        let ev = json!({ "transport": "mock", "x1": x1, "y1": y1, "x2": x2, "y2": y2, "duration_s": duration_s });
        self.state.lock().unwrap().action_log.push(ev.clone());
        Ok(ev)
    }

    async fn press_key(
        &self,
        stroke: &KeyStroke,
        _serial: Option<&str>,
        count: u32,
        _hold_s: f64,
    ) -> CoreResult<Value> {
        let ev = json!({ "transport": "mock", "key": stroke.canonical, "keycode": stroke.keycode, "count": count });
        self.state.lock().unwrap().action_log.push(ev.clone());
        Ok(ev)
    }

    async fn press_button(
        &self,
        button: &str,
        _serial: Option<&str>,
        _hold_s: f64,
    ) -> CoreResult<Value> {
        let kc = resolve_button_keycode(button)?;
        let norm = button.trim().to_ascii_lowercase();
        if norm == "lock" || norm == "power" {
            self.state.lock().unwrap().locked = true;
        }
        let ev = json!({ "transport": "mock", "button": norm, "keycode": kc });
        self.state.lock().unwrap().action_log.push(ev.clone());
        Ok(ev)
    }

    async fn rotate_screen(&self, direction: &str, _serial: Option<&str>) -> CoreResult<Value> {
        let d = direction.trim().to_ascii_lowercase();
        let mut st = self.state.lock().unwrap();
        if matches!(d.as_str(), "landscape" | "left" | "right")
            && st.geometry.width < st.geometry.height
        {
            st.geometry = ScreenGeometry::new(
                st.geometry.height,
                st.geometry.width,
                st.geometry.density_dpi,
                90,
            );
        } else if d == "portrait" && st.geometry.width > st.geometry.height {
            st.geometry = ScreenGeometry::new(
                st.geometry.height,
                st.geometry.width,
                st.geometry.density_dpi,
                0,
            );
        }
        Ok(
            json!({ "direction": d, "orientation": st.geometry.orientation, "rotation": st.geometry.rotation }),
        )
    }

    async fn type_text(
        &self,
        text: &str,
        _serial: Option<&str>,
        _type_method: &str,
        clear: bool,
        submit: bool,
        verify: bool,
    ) -> CoreResult<Value> {
        let mut st = self.state.lock().unwrap();
        if clear {
            st.typed_text = text.to_string();
        } else {
            st.typed_text.push_str(text);
        }
        Ok(json!({
            "action": "type_text",
            "method": "mock_pasteboard",
            "length": text.chars().count(),
            "cleared": clear,
            "submitted": submit,
            "verified": if verify { Some(true) } else { None },
            "clipboard_restored": true,
        }))
    }

    async fn launch_app(
        &self,
        package: Option<&str>,
        component: Option<&str>,
        uri: Option<&str>,
        _kill_existing: bool,
        _serial: Option<&str>,
    ) -> CoreResult<Value> {
        if let Some(pkg) = package {
            self.state.lock().unwrap().foreground_package = pkg.to_string();
        }
        Ok(json!({
            "action": "launch_app",
            "package": package,
            "component": component,
            "uri": uri,
            "mock": true,
        }))
    }

    async fn terminate_app(&self, package: &str, _serial: Option<&str>) -> CoreResult<Value> {
        Ok(json!({ "action": "terminate_app", "package": package, "stopped": true, "mock": true }))
    }

    async fn start_intent_action(&self, action: &str, _serial: Option<&str>) -> CoreResult<Value> {
        Ok(json!({ "action": "launch_app", "launched": "intent", "intent_action": action, "mock": true }))
    }

    async fn get_dnd(&self, _serial: Option<&str>) -> CoreResult<Value> {
        let zen = self
            .state
            .lock()
            .unwrap()
            .settings
            .get(&("global".into(), "zen_mode".into()))
            .cloned()
            .unwrap_or_else(|| "0".into());
        let mode = match zen.as_str() {
            "0" => "off",
            "1" => "priority",
            "2" => "none",
            "3" => "alarms",
            _ => "on",
        };
        Ok(json!({ "enabled": zen != "0", "zen_mode": zen, "mode": mode }))
    }

    async fn set_dnd(&self, mode: &str, serial: Option<&str>) -> CoreResult<Value> {
        let code = match mode.trim().to_ascii_lowercase().as_str() {
            "off" => "0",
            "on" | "priority" => "1",
            "none" => "2",
            "alarms" => "3",
            other => {
                return Err(CoreError::coded(
                    "INVALID_PARAMS",
                    format!("Invalid DND mode '{other}'"),
                ));
            }
        };
        self.state
            .lock()
            .unwrap()
            .settings
            .insert(("global".into(), "zen_mode".into()), code.into());
        self.get_dnd(serial).await
    }

    async fn get_setting(
        &self,
        namespace: &str,
        key: &str,
        _serial: Option<&str>,
    ) -> CoreResult<Option<String>> {
        Ok(self
            .state
            .lock()
            .unwrap()
            .settings
            .get(&(namespace.into(), key.into()))
            .cloned())
    }

    async fn put_setting(
        &self,
        namespace: &str,
        key: &str,
        value: &str,
        _serial: Option<&str>,
    ) -> CoreResult<()> {
        self.state
            .lock()
            .unwrap()
            .settings
            .insert((namespace.into(), key.into()), value.into());
        Ok(())
    }

    async fn delete_setting(
        &self,
        namespace: &str,
        key: &str,
        _serial: Option<&str>,
    ) -> CoreResult<()> {
        self.state
            .lock()
            .unwrap()
            .settings
            .remove(&(namespace.into(), key.into()));
        Ok(())
    }

    async fn doctor_device(&self, serial: Option<&str>) -> CoreResult<Value> {
        let st = self.get_status(serial).await?;
        Ok(json!({
            "ok": true,
            "checks": {
                "adb_found": true,
                "adb_devices_ok": true,
                "device_count": 1,
                "device_resolved": true,
                "serial": st.serial,
                "helper_dex_bundled": true,
                "uiautomator_ax_ok": true,
                "ax_source": "mock",
                "unlocked": !st.locked,
                "flag_secure": st.flag_secure,
            },
            "status": st,
            "hints": [],
        }))
    }

    fn capabilities(&self) -> Value {
        json!({
            "backend": "mock",
            "usb_adb": "mock",
            "wireless_adb": "mock",
            "scrcpy_stream": "mock",
            "helper_dex": "mock",
            "uiautomator_ax": "mock",
        })
    }

    async fn close(&self) {}
}

/// Long field contents are cut in results (they go back to the model).
fn clip_value(v: &str) -> String {
    let mut out: String = v.chars().take(200).collect();
    if v.chars().count() > 200 {
        out.push('…');
    }
    out
}

/// `value_changed` (None when a side is unknown) and a warning when the field did not take the text.
pub fn type_report(before: Option<&str>, after: Option<&str>, verified: Option<bool>) -> (Option<bool>, Option<String>) {
    let changed = match (before, after) {
        (Some(b), Some(a)) => Some(a != b),
        _ => None,
    };
    let warning = if verified == Some(false) {
        Some("TEXT_NOT_FOUND_IN_FIELD".to_string())
    } else if changed == Some(false) {
        Some("VALUE_UNCHANGED".to_string())
    } else {
        None
    };
    (changed, warning)
}

/// Press Enter only when asked and nothing looked wrong.
pub fn should_submit(submit: bool, verified: Option<bool>, warning: Option<&str>) -> bool {
    submit && verified != Some(false) && warning.is_none()
}

#[cfg(test)]
mod type_report_tests {
    use super::*;

    #[test]
    fn type_reports_value_change() {
        assert_eq!(type_report(Some(""), Some("안녕"), Some(true)), (Some(true), None));
        assert_eq!(type_report(Some("안녕"), Some("안녕"), None), (Some(false), Some("VALUE_UNCHANGED".into())));
        assert_eq!(type_report(None, Some("x"), None), (None, None));
        assert_eq!(type_report(Some(""), Some(""), Some(false)).1.as_deref(), Some("TEXT_NOT_FOUND_IN_FIELD"));
        assert!(should_submit(true, Some(true), None));
        assert!(!should_submit(true, None, Some("VALUE_UNCHANGED")));
        assert!(!should_submit(true, Some(false), None));
        assert!(!should_submit(false, Some(true), None));
        assert_eq!(clip_value(&"가".repeat(250)).chars().count(), 201);
    }
}
