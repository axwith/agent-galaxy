//! Battle-tested Android 9–16 `dumpsys` parsers for foreground apps, `FLAG_SECURE`,
//! Keyguard/BiometricPrompt, multi-SIM/VoIP calls, heads-up banners, display geometry,
//! and external `UiAutomation` conflict detection.

use std::collections::BTreeMap;
use std::sync::OnceLock;

use regex::Regex;

use crate::types::{
    AuthState, BannerState, CallState, DisplayState, FlagSecureState, ForegroundState,
    UiAutomationOwner,
};

fn push_unique(vec: &mut Vec<String>, item: String) {
    if !item.is_empty() && !vec.contains(&item) {
        vec.push(item);
    }
}

fn extract_package_from_component(comp: &str) -> Option<String> {
    let trimmed = comp.trim();
    if trimmed.is_empty() {
        return None;
    }
    let pkg = trimmed.split('/').next().unwrap_or("").trim();
    if pkg.contains('.')
        && pkg
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '_')
    {
        Some(pkg.to_string())
    } else {
        None
    }
}

fn iter_window_blocks(windows_out: &str) -> Vec<(String, Vec<&str>)> {
    static WIN_HEADER_RE: OnceLock<Regex> = OnceLock::new();
    let re = WIN_HEADER_RE.get_or_init(|| {
        Regex::new(r"Window\s+#\d+\s+Window\{[0-9a-fA-F]+\s+u\d+\s+([^}]+)\}").unwrap()
    });
    let mut blocks = Vec::new();
    let mut cur_title: Option<String> = None;
    let mut cur_lines: Vec<&str> = Vec::new();

    for line in windows_out.lines() {
        if let Some(caps) = re.captures(line) {
            if let Some(t) = cur_title.take() {
                blocks.push((t, std::mem::take(&mut cur_lines)));
            }
            cur_title = Some(caps[1].trim().to_string());
            cur_lines.push(line);
        } else if cur_title.is_some() {
            cur_lines.push(line);
        }
    }
    if let Some(t) = cur_title {
        blocks.push((t, cur_lines));
    }
    blocks
}

fn is_window_block_visible(block: &str) -> bool {
    if block.contains("mViewVisibility=0x8") || block.contains("mViewVisibility=0x4") {
        return false;
    }
    if block.contains("isOnScreen=false") || block.contains("isVisible=false") {
        return false;
    }
    if block.contains("mHasSurface=false") && !block.contains("mHasSurface=true") {
        return false;
    }
    block.contains("isOnScreen=true")
        || block.contains("isVisible=true")
        || block.contains("mHasSurface=true")
        || block.contains("mViewVisibility=0x0")
        || (!block.contains("mHasSurface=") && !block.contains("isOnScreen="))
}

/// Parse foreground package, activity, and visible multi-window packages from `dumpsys`.
pub fn parse_foreground_state(activities_out: &str, windows_out: &str) -> ForegroundState {
    static RESUMED_RE: OnceLock<Regex> = OnceLock::new();
    static CURRENT_FOCUS_RE: OnceLock<Regex> = OnceLock::new();
    static FOCUSED_APP_RE: OnceLock<Regex> = OnceLock::new();

    let resumed_re = RESUMED_RE.get_or_init(|| {
        Regex::new(
            r"(?:topResumedActivity|mResumedActivity|ResumedActivity)\s*[:=]\s*ActivityRecord\{[^\n]*?\su\d+\s+([A-Za-z0-9_.$]+/[A-Za-z0-9_.$/]+)",
        )
        .unwrap()
    });
    let current_focus_re = CURRENT_FOCUS_RE.get_or_init(|| {
        Regex::new(r"mCurrentFocus=Window\{[0-9a-fA-F]+\s+u\d+\s+([^}\n]+)\}").unwrap()
    });
    let focused_app_re = FOCUSED_APP_RE.get_or_init(|| {
        Regex::new(r"mFocusedApp=(?:AppWindowToken|ActivityRecord)\{[^\n]*?\su\d+\s+([A-Za-z0-9_.$]+/[A-Za-z0-9_.$/]+)").unwrap()
    });

    let mut primary_activity: Option<String> = None;
    let mut primary_package: Option<String> = None;
    let mut visible_packages: Vec<String> = Vec::new();

    for caps in resumed_re.captures_iter(activities_out) {
        let comp = caps[1].trim().to_string();
        if let Some(pkg) = extract_package_from_component(&comp) {
            if primary_activity.is_none() {
                primary_activity = Some(comp);
                primary_package = Some(pkg.clone());
            }
            push_unique(&mut visible_packages, pkg);
        }
    }

    // Compute has_act BEFORE merging windows_out so source attribution is exact.
    let has_act = primary_package.is_some() || !visible_packages.is_empty();

    let mut focused_window: Option<String> = None;
    let mut focused_package: Option<String> = None;
    let mut has_win = false;

    for caps in current_focus_re.captures_iter(windows_out) {
        let title = caps[1].trim();
        if title.eq_ignore_ascii_case("null") {
            continue;
        }
        has_win = true;
        focused_window = Some(title.to_string());
        if let Some(pkg) = extract_package_from_component(title) {
            focused_package = Some(pkg.clone());
            push_unique(&mut visible_packages, pkg);
        }
    }

    for caps in focused_app_re.captures_iter(windows_out) {
        let comp = caps[1].trim();
        has_win = true;
        if let Some(pkg) = extract_package_from_component(comp) {
            if focused_package.is_none() {
                focused_package = Some(pkg.clone());
            }
            if primary_activity.is_none() {
                primary_activity = Some(comp.to_string());
            }
            push_unique(&mut visible_packages, pkg);
        }
    }

    if primary_package.is_none() {
        primary_package = focused_package.clone();
    }

    let source = match (has_act, has_win) {
        (true, true) => "activities+windows",
        (true, false) => "activities",
        (false, true) => "windows",
        (false, false) => "none",
    }
    .to_string();

    ForegroundState {
        primary_package,
        primary_activity,
        visible_packages,
        focused_window,
        focused_package,
        source,
    }
}

/// Detect `FLAG_SECURE` windows from `dumpsys window windows` and optional `SurfaceFlinger`.
pub fn parse_flag_secure(windows_out: &str, surfaceflinger_out: &str) -> FlagSecureState {
    let mut secure_windows = Vec::new();
    for (title, lines) in iter_window_blocks(windows_out) {
        let block = lines.join("\n");
        if !is_window_block_visible(&block) {
            continue;
        }
        if block.contains("mSecure=true") || block.contains("FLAG_SECURE") {
            push_unique(&mut secure_windows, title);
        }
    }

    let mut secure_layers = Vec::new();
    let mut current_layer: Option<String> = None;
    for line in surfaceflinger_out.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with("+ Layer") || trimmed.starts_with("Layer ") {
            if let Some(open) = trimmed.find('(') {
                if let Some(close) = trimmed.rfind(')') {
                    if close > open + 1 {
                        current_layer = Some(trimmed[open + 1..close].trim().to_string());
                    }
                }
            }
        }
        let is_flags_prop = trimmed.starts_with("layerFlags=") || trimmed.starts_with("flags=");
        if trimmed.contains("SECURE") {
            if is_flags_prop {
                if let Some(ref layer) = current_layer {
                    push_unique(&mut secure_layers, layer.clone());
                } else {
                    push_unique(&mut secure_layers, trimmed.to_string());
                }
            } else if trimmed.contains('|') {
                let first_col = trimmed.split('|').next().unwrap_or("").trim();
                if !first_col.is_empty() {
                    push_unique(&mut secure_layers, first_col.to_string());
                }
            } else if let Some(ref layer) = current_layer {
                push_unique(&mut secure_layers, layer.clone());
            }
        }
    }

    let sf_secure = !secure_layers.is_empty();
    let flag_secure = !secure_windows.is_empty() || sf_secure;
    FlagSecureState {
        flag_secure,
        capture_blocked: flag_secure,
        secure_windows,
        surfaceflinger_secure: sf_secure,
        secure_layers,
    }
}

const BIOMETRIC_MARKERS: &[&str] = &[
    "biometricprompt",
    "authcontainerview",
    "confirmdevicecredential",
    "com.samsung.android.biometrics",
    "samsungpass",
    "com.samsung.android.authfw",
    "keyguardbouncer",
];

/// Detect lockscreen / Keyguard and AOSP or Samsung One UI BiometricPrompt overlays.
pub fn parse_auth_state(
    policy_out: &str,
    trust_out: &str,
    windows_out: &str,
    biometric_out: &str,
    activities_out: &str,
) -> AuthState {
    let mut lock_reasons = Vec::new();
    let mut biometric_reasons = Vec::new();

    for (needle, reason) in [
        ("isStatusBarKeyguard=true", "policy:isStatusBarKeyguard"),
        ("mShowingLockscreen=true", "policy:mShowingLockscreen"),
        ("mDreamingLockscreen=true", "policy:mDreamingLockscreen"),
        ("isKeyguardLocked=true", "policy:isKeyguardLocked"),
    ] {
        if policy_out.contains(needle) {
            push_unique(&mut lock_reasons, reason.into());
        }
    }

    // One UI 8.5 / Android 16: the legacy flags can be absent; `dumpsys window policy` still reports
    // `KeyguardStateMonitor ... mIsShowing=true` (contributed in PR #1 by Bongrak).
    if let Some(i) = policy_out.find("KeyguardStateMonitor") {
        let section: String = policy_out[i..].lines().take(12).collect::<Vec<_>>().join("\n");
        if section.contains("mIsShowing=true") {
            push_unique(&mut lock_reasons, "policy:KeyguardStateMonitor.mIsShowing".into());
        }
    }

    if trust_out.contains("isDeviceLocked=true")
        || trust_out.contains("deviceLocked=true")
        || trust_out.contains("deviceLocked=1")
    {
        push_unique(&mut lock_reasons, "trust:deviceLocked".into());
    }

    if activities_out.contains("mKeyguardShowing=true")
        || activities_out.contains("mShowingLockscreen=true")
    {
        push_unique(&mut lock_reasons, "activities:KeyguardController".into());
    }

    let fg = parse_foreground_state(activities_out, windows_out);
    for candidate in fg
        .primary_activity
        .iter()
        .chain(fg.primary_package.iter())
        .chain(fg.visible_packages.iter())
    {
        let lowered = candidate.to_ascii_lowercase();
        if BIOMETRIC_MARKERS.iter().any(|m| lowered.contains(m)) {
            push_unique(&mut biometric_reasons, format!("activity:{candidate}"));
        }
    }

    if windows_out.contains("mShowingLockscreen=true") {
        push_unique(&mut lock_reasons, "windows:mShowingLockscreen".into());
    }
    if windows_out.contains("isStatusBarKeyguard=true") {
        push_unique(&mut lock_reasons, "windows:isStatusBarKeyguard".into());
    }
    for (title, lines) in iter_window_blocks(windows_out) {
        let block = lines.join("\n");
        if !is_window_block_visible(&block) {
            continue;
        }
        let lowered = title.to_ascii_lowercase();
        if BIOMETRIC_MARKERS.iter().any(|m| lowered.contains(m)) {
            push_unique(&mut biometric_reasons, format!("window:{title}"));
        }
    }

    if biometric_out.contains("isAuthenticating=true")
        || biometric_out
            .to_ascii_lowercase()
            .contains("state=authenticating")
    {
        push_unique(&mut biometric_reasons, "biometric:authenticating".into());
    }

    let locked = !lock_reasons.is_empty();
    let biometric_prompt = !biometric_reasons.is_empty();
    AuthState {
        locked,
        biometric_prompt,
        auth_required: locked || biometric_prompt,
        lock_reasons,
        biometric_reasons,
    }
}

/// Detect active or ringing cellular / VoIP calls across multi-SIM telephony & telecom.
pub fn parse_call_state(telephony_out: &str, telecom_out: &str) -> CallState {
    static PHONE_ID_RE: OnceLock<Regex> = OnceLock::new();
    static CALL_STATE_RE: OnceLock<Regex> = OnceLock::new();
    static TELECOM_STATE_RE: OnceLock<Regex> = OnceLock::new();

    let phone_re = PHONE_ID_RE.get_or_init(|| Regex::new(r"Phone Id\s*=\s*(\d+)").unwrap());
    let state_re = CALL_STATE_RE.get_or_init(|| Regex::new(r"\bmCallState\s*=\s*(\d+)").unwrap());
    let tc_re = TELECOM_STATE_RE
        .get_or_init(|| Regex::new(r"\b(RINGING|ACTIVE|DIALING|CONNECTING)\b").unwrap());

    let mut phone_states = BTreeMap::new();
    let mut cur_phone = "0".to_string();
    let mut ringing = false;
    let mut offhook = false;

    for line in telephony_out.lines() {
        if let Some(c) = phone_re.captures(line) {
            cur_phone = c[1].to_string();
        }
        if let Some(c) = state_re.captures(line) {
            let val: i32 = c[1].parse().unwrap_or(0);
            phone_states.insert(cur_phone.clone(), val);
            if val == 1 {
                ringing = true;
            } else if val == 2 {
                offhook = true;
            }
        }
    }

    let mut telecom_calls = Vec::new();
    let mut is_voip = false;
    let mut in_calls_section = false;
    let mut calls_indent = 0usize;
    let indent_of = |l: &str| l.len() - l.trim_start().len();
    for line in telecom_out.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with("mCalls:") {
            in_calls_section = true;
            calls_indent = indent_of(line);
            continue;
        }
        if in_calls_section {
            // `  mCalls:` is followed by sibling sections at the same indent (`  mCallAudioManager:`)
            // whose history lines mention ACTIVE/RINGING — those are not live calls (issue #3).
            if trimmed.is_empty() || indent_of(line) <= calls_indent {
                in_calls_section = false;
                continue;
            }
            if let Some(c) = tc_re.captures(trimmed) {
                let st = c[1].to_string();
                if st == "RINGING" {
                    ringing = true;
                } else {
                    offhook = true;
                }
                if trimmed.to_ascii_lowercase().contains("voip")
                    || trimmed.to_ascii_lowercase().contains("self_managed")
                {
                    is_voip = true;
                }
                push_unique(&mut telecom_calls, format!("{st}: {trimmed}"));
            }
        }
    }

    let in_call = ringing || offhook;
    let state = if ringing {
        "ringing"
    } else if offhook {
        "offhook"
    } else {
        "idle"
    }
    .to_string();

    CallState {
        in_call,
        state,
        ringing,
        offhook,
        phone_states,
        telecom_calls,
        is_voip,
    }
}

/// Detect floating heads-up notifications & notification shade from `dumpsys`.
pub fn parse_banner_state(notification_out: &str, windows_out: &str) -> BannerState {
    let mut reasons = Vec::new();
    let mut banner_windows = Vec::new();

    let has_pinned_heads_up = notification_out.contains("hasPinnedHeadsUp=true")
        || notification_out.contains("mHasPinnedNotification=true");
    if has_pinned_heads_up {
        push_unique(&mut reasons, "notification:hasPinnedHeadsUp".into());
    }

    let mut shade_expanded = false;
    for (title, lines) in iter_window_blocks(windows_out) {
        let block = lines.join("\n");
        if !is_window_block_visible(&block) {
            continue;
        }
        let lowered = title.to_ascii_lowercase();
        if lowered.contains("headsup") || lowered.contains("briefpopup") {
            push_unique(&mut banner_windows, title.clone());
            push_unique(&mut reasons, format!("window:{title}"));
        } else if lowered.contains("notificationshade")
            && (block.contains("mViewVisibility=0x0") && block.contains("isFocused=true"))
        {
            shade_expanded = true;
            push_unique(&mut banner_windows, title.clone());
            push_unique(&mut reasons, format!("shade:{title}"));
        }
    }

    let has_banner = has_pinned_heads_up || !banner_windows.is_empty();
    BannerState {
        has_banner,
        has_pinned_heads_up,
        shade_expanded,
        banner_windows,
        reasons,
    }
}

/// Parse physical/override resolution, density, and rotation from `wm` & `dumpsys display`.
pub fn parse_display_state(wm_size: &str, wm_density: &str, display_out: &str) -> DisplayState {
    static PHYS_SIZE_RE: OnceLock<Regex> = OnceLock::new();
    static OVR_SIZE_RE: OnceLock<Regex> = OnceLock::new();
    static PHYS_DEN_RE: OnceLock<Regex> = OnceLock::new();
    static OVR_DEN_RE: OnceLock<Regex> = OnceLock::new();
    static SURF_ROT_RE: OnceLock<Regex> = OnceLock::new();
    static ROT_NAMED_RE: OnceLock<Regex> = OnceLock::new();

    let phys_size_re =
        PHYS_SIZE_RE.get_or_init(|| Regex::new(r"Physical size:\s*(\d+)x(\d+)").unwrap());
    let ovr_size_re =
        OVR_SIZE_RE.get_or_init(|| Regex::new(r"Override size:\s*(\d+)x(\d+)").unwrap());
    let phys_den_re = PHYS_DEN_RE.get_or_init(|| Regex::new(r"Physical density:\s*(\d+)").unwrap());
    let ovr_den_re = OVR_DEN_RE.get_or_init(|| Regex::new(r"Override density:\s*(\d+)").unwrap());
    let surf_rot_re = SURF_ROT_RE.get_or_init(|| {
        Regex::new(r"(?:SurfaceOrientation|mCurrentOrientation|orientation)\s*[:=]\s*([0-3])\b")
            .unwrap()
    });
    let rot_named_re = ROT_NAMED_RE.get_or_init(|| Regex::new(r"ROTATION_(0|90|180|270)").unwrap());

    let physical = phys_size_re.captures(wm_size).map(|c| {
        (
            c[1].parse::<u32>().unwrap_or(0),
            c[2].parse::<u32>().unwrap_or(0),
        )
    });
    let ovr = ovr_size_re.captures(wm_size).map(|c| {
        (
            c[1].parse::<u32>().unwrap_or(0),
            c[2].parse::<u32>().unwrap_or(0),
        )
    });
    let physical_density = phys_den_re
        .captures(wm_density)
        .and_then(|c| c[1].parse::<u32>().ok());
    let override_density = ovr_den_re
        .captures(wm_density)
        .and_then(|c| c[1].parse::<u32>().ok());

    let rotation = if let Some(c) = rot_named_re.captures(display_out) {
        match &c[1] {
            "90" => 1,
            "180" => 2,
            "270" => 3,
            _ => 0,
        }
    } else if let Some(c) = surf_rot_re.captures(display_out) {
        c[1].parse::<u32>().unwrap_or(0)
    } else {
        0
    };
    let rotation_degrees = match rotation {
        1 => 90,
        2 => 180,
        3 => 270,
        _ => 0,
    };

    let base = ovr.or(physical);
    let (width, height) = match base {
        Some((bw, bh)) if rotation == 1 || rotation == 3 => (Some(bh), Some(bw)),
        Some((bw, bh)) => (Some(bw), Some(bh)),
        None => (None, None),
    };
    let orientation = match (width, height) {
        (Some(w), Some(h)) if w > h => "landscape",
        (Some(_), Some(_)) => "portrait",
        _ if rotation == 1 || rotation == 3 => "landscape",
        _ => "portrait",
    }
    .to_string();

    DisplayState {
        physical_width: physical.map(|p| p.0),
        physical_height: physical.map(|p| p.1),
        override_width: ovr.map(|p| p.0),
        override_height: ovr.map(|p| p.1),
        width,
        height,
        physical_density,
        override_density,
        density: override_density.or(physical_density),
        rotation,
        rotation_degrees,
        orientation,
    }
}

/// Detect whether another Android `UiAutomation` client is already registered on the device.
pub fn parse_active_uiautomation(
    processes_out: &str,
    accessibility_out: &str,
) -> UiAutomationOwner {
    static ACTIVE_INSTR_RE: OnceLock<Regex> = OnceLock::new();
    static COMP_RE: OnceLock<Regex> = OnceLock::new();

    let active_re = ACTIVE_INSTR_RE.get_or_init(|| {
        Regex::new(r"ActiveInstrumentation\{[^}]*\{([A-Za-z0-9_.]+)/([A-Za-z0-9_.$]+)\}").unwrap()
    });
    let comp_re = COMP_RE.get_or_init(|| {
        Regex::new(r"mClass=ComponentInfo\{([A-Za-z0-9_.]+)/([A-Za-z0-9_.$]+)\}").unwrap()
    });

    let mut pkg = None;
    let mut comp = None;
    if let Some(caps) = active_re
        .captures(processes_out)
        .or_else(|| comp_re.captures(processes_out))
    {
        pkg = Some(caps[1].to_string());
        comp = Some(format!("{}/{}", &caps[1], &caps[2]));
    }
    let has_conn = processes_out.contains("mUiAutomationConnection=")
        && !processes_out.contains("mUiAutomationConnection=null");
    if comp.is_some() && has_conn {
        return UiAutomationOwner {
            active: true,
            package: pkg,
            component: comp,
            source: "activity_processes".into(),
        };
    }

    if accessibility_out.contains("Ui Automation[") {
        let source = if comp.is_some() {
            "accessibility+processes"
        } else {
            "accessibility"
        }
        .to_string();
        return UiAutomationOwner {
            active: true,
            package: pkg,
            component: comp,
            source,
        };
    }

    UiAutomationOwner {
        active: false,
        package: pkg,
        component: comp,
        source: "none".into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn android15_displays_merge_and_has_act_attribution() {
        let act = "  topResumedActivity=ActivityRecord{1 u0 com.android.settings/.Settings t1}\n";
        let win = "  mCurrentFocus=Window{def u0 com.google.android.settings.intelligence/com.google.android.settings.intelligence.SearchActivity}\n";
        let fg = parse_foreground_state(act, win);
        assert_eq!(fg.primary_package.as_deref(), Some("com.android.settings"));
        assert_eq!(
            fg.focused_package.as_deref(),
            Some("com.google.android.settings.intelligence")
        );
        assert_eq!(fg.source, "activities+windows");
    }

    #[test]
    fn surfaceflinger_layer_flags_secure_extracts_layer_name() {
        let sf = "+ Layer (com.toss.bank/AuthActivity#0)\n  layerFlags=OPAQUE | SECURE\n";
        let st = parse_flag_secure("", sf);
        assert!(st.flag_secure);
        assert!(st.surfaceflinger_secure);
        assert_eq!(st.secure_layers, vec!["com.toss.bank/AuthActivity#0"]);
    }

    #[test]
    fn detects_external_uiautomation_conflict_owner() {
        let proc_out = "ActiveInstrumentation{6ee {com.example.helper/com.example.helper.Inst} 1 procs}\nmUiAutomationConnection=Proxy@123\n";
        let owner = parse_active_uiautomation(proc_out, "");
        assert!(owner.active);
        assert_eq!(owner.package.as_deref(), Some("com.example.helper"));
    }
}

#[cfg(test)]
mod call_state_issue3_tests {
    use super::parse_call_state;

    #[test]
    fn empty_mcalls_with_sibling_history_is_idle() {
        let telecom = "CallsManager: \n  mCalls: \n  mCallAudioManager:\n    Ringing calls:\n    Call Route History\n      2026-12-07 - RINGING ACTIVE route\n";
        let st = parse_call_state("Phone Id=0\n  mCallState=0\n", telecom);
        assert!(!st.in_call, "{st:?}");
        assert_eq!(st.state, "idle");
    }

    #[test]
    fn real_call_inside_mcalls_is_detected() {
        let telecom = "CallsManager: \n  mCalls: \n    [TC@1, RINGING, null]\n  mCallAudioManager:\n";
        let st = parse_call_state("", telecom);
        assert!(st.in_call && st.ringing, "{st:?}");
    }
}
