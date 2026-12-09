//! `agent-galaxy ready` / `android.ready()` — one call that says whether an agent may touch the phone
//! now, and if not, the one thing a human has to do. Item shape (`required`·`status`·`user_action`,
//! `ready` only when every required item is ok) follows iphone-cli's doctor (MIT, `src/doctor.rs:44-58`).

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

/// Battery / screen facts parsed from `dumpsys battery`, `dumpsys power`, and `stay_on_while_plugged_in`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PowerState {
    pub charging: Option<bool>,
    pub battery_level: Option<i64>,
    pub screen_on: Option<bool>,
    pub stay_awake: Option<bool>,
}

/// `dumpsys battery`: any of AC/USB/Wireless/Dock powered = charging.
pub fn parse_battery(out: &str) -> (Option<bool>, Option<i64>) {
    let mut seen = false;
    let mut charging = false;
    let mut level = None;
    for line in out.lines() {
        let t = line.trim();
        for key in ["AC powered:", "USB powered:", "Wireless powered:", "Dock powered:"] {
            if let Some(v) = t.strip_prefix(key) {
                seen = true;
                charging |= v.trim() == "true";
            }
        }
        if level.is_none() {
            if let Some(v) = t.strip_prefix("level:") {
                level = v.trim().parse().ok();
            }
        }
    }
    (seen.then_some(charging), level)
}

/// `dumpsys power`: `mWakefulness=Awake` (screen on) vs `Asleep`/`Dozing`.
pub fn parse_wakefulness(out: &str) -> Option<bool> {
    out.lines()
        .find_map(|l| l.trim().strip_prefix("mWakefulness=").map(|v| v.trim().eq_ignore_ascii_case("awake")))
}

/// Everything `evaluate` needs; gathered by `AndroidClient::ready` (real device) or built directly in tests.
#[derive(Debug, Clone, Default)]
pub struct ReadyInputs {
    pub serial: Option<String>,
    pub device_error: Option<String>,
    pub transport: Option<String>,
    pub locked: bool,
    pub biometric_prompt: bool,
    pub power: PowerState,
    pub paused: bool,
    pub pause_reason: Option<String>,
    /// A daemon or MCP server keeps the helper warm (observe ~2x faster than one-shot CLI).
    pub resident: bool,
    /// Connected over a fixed `adb tcpip` port (survives Wireless debugging port changes).
    pub fixed_port: bool,
    /// Some(up) only when the caller asked to check the grounding model server.
    pub grounding_up: Option<bool>,
}

fn item(name: &str, required: bool, status: &str, code: &str, user_action: &str) -> Value {
    json!({ "name": name, "required": required, "status": status, "code": code,
            "user_action": if status == "ok" || status == "skipped" { Value::Null } else { json!(user_action) } })
}

/// Pure decision: items, blockers (required & failed), warnings (optional & failed), `ready`.
pub fn evaluate(i: &ReadyInputs) -> Value {
    let has_device = i.serial.is_some() && i.device_error.is_none();
    let on = |b: bool| if b { "ok" } else { "fail" };
    let tri = |o: Option<bool>, warn: bool| match o {
        None => "skipped",
        Some(true) => "ok",
        Some(false) => if warn { "warn" } else { "fail" },
    };
    let dev_only = |s: &'static str| if has_device { s } else { "skipped" };
    let mut items = vec![
        item("device", true, on(has_device), "NO_DEVICE",
             "폰을 USB로 연결하거나 `agent-galaxy setup phone`으로 무선 디버깅을 연결해 주세요."),
        item("unlocked", true, dev_only(on(!i.locked && !i.biometric_prompt)), "LOCKED",
             "폰 잠금을 풀어 주세요. 에이전트는 PIN·지문을 대신 넣지 않습니다."),
        item("screen_on", true, if has_device { tri(i.power.screen_on, false) } else { "skipped" }, "SCREEN_OFF",
             "폰 화면을 켜 주세요."),
        item("not_paused", true, on(!i.paused), "PAUSED",
             "사람이 넘겨받은 상태입니다. 끝났으면 터미널에서 `agent-galaxy resume`을 실행해 주세요."),
    ];
    if let Some(up) = i.grounding_up {
        items.push(item("grounding", true, on(up), "GROUNDING_DOWN",
                        "말로 찾기 모델 서버가 꺼져 있습니다. `agent-galaxy grounding serve`를 실행해 주세요."));
    }
    items.push(item("charging", false, if has_device { tri(i.power.charging, true) } else { "skipped" }, "NOT_CHARGING",
                    "충전기를 연결해 주세요. 충전 중이 아니면 1~2분 뒤 화면이 꺼지고 잠길 수 있습니다."));
    items.push(item("stay_awake", false, if has_device { tri(i.power.stay_awake, true) } else { "skipped" }, "STAY_AWAKE_OFF",
                    "`agent-galaxy --allow-control stay-awake on`으로 충전 중 화면 켜짐을 유지하세요."));
    let wifi = i.transport.as_deref() == Some("wifi");
    items.push(item("fixed_port", false, if wifi { if i.fixed_port { "ok" } else { "warn" } } else { "skipped" }, "PORT_NOT_FIXED",
                    "`agent-galaxy connect keep`으로 고정 포트를 열어 두면 끊겨도 `connect restore`로 바로 다시 붙습니다."));
    items.push(item("resident", false, if i.resident { "ok" } else { "warn" }, "NO_RESIDENT",
                    "`agent-galaxy --allow-control daemon start`를 백그라운드로 띄우거나 MCP로 쓰면 관찰이 약 2배 빠릅니다."));

    let mut blockers = Vec::new();
    let mut warnings = Vec::new();
    for it in &items {
        let st = it["status"].as_str().unwrap_or("");
        let entry = json!({ "code": it["code"], "human_action": it["user_action"] });
        if it["required"] == true && st == "fail" {
            blockers.push(entry);
        } else if st == "warn" {
            warnings.push(json!({ "code": it["code"], "note": it["user_action"] }));
        }
    }
    let ready = blockers.is_empty();
    json!({
        "ok": true,
        "ready": ready,
        "blockers": blockers,
        "warnings": warnings,
        "items": items,
        "device": {
            "serial": i.serial, "transport": i.transport, "error": i.device_error,
            "battery_level": i.power.battery_level, "charging": i.power.charging,
        },
        "pause_reason": i.pause_reason,
        "next": if ready { Value::Null } else { blockers[0]["human_action"].clone() },
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn base() -> ReadyInputs {
        ReadyInputs {
            serial: Some("R5CT".into()),
            transport: Some("usb".into()),
            power: PowerState { charging: Some(true), battery_level: Some(90), screen_on: Some(true), stay_awake: Some(true) },
            resident: true,
            ..Default::default()
        }
    }

    fn codes(v: &Value, key: &str) -> Vec<String> {
        v[key].as_array().unwrap().iter().map(|x| x["code"].as_str().unwrap().to_string()).collect()
    }

    #[test]
    fn ready_locked_blocker() {
        let mut i = base();
        i.locked = true;
        let v = evaluate(&i);
        assert_eq!(v["ready"], false);
        assert_eq!(codes(&v, "blockers"), vec!["LOCKED"]);
        assert!(v["next"].as_str().unwrap().contains("잠금을 풀어"));
    }

    #[test]
    fn ready_not_charging_warning() {
        let mut i = base();
        i.power.charging = Some(false);
        let v = evaluate(&i);
        assert_eq!(v["ready"], true);
        assert!(codes(&v, "warnings").contains(&"NOT_CHARGING".to_string()));
    }

    #[test]
    fn ready_no_resident_warning() {
        let mut i = base();
        i.resident = false;
        let v = evaluate(&i);
        assert_eq!(v["ready"], true);
        let w = v["warnings"].as_array().unwrap().iter().find(|w| w["code"] == "NO_RESIDENT").unwrap().clone();
        assert!(w["note"].as_str().unwrap().contains("daemon start"));
    }

    #[test]
    fn ready_items_have_user_action() {
        let mut i = base();
        i.paused = true;
        i.power.charging = Some(false);
        let v = evaluate(&i);
        for it in v["items"].as_array().unwrap() {
            assert!(it.get("required").is_some() && it.get("status").is_some() && it.get("user_action").is_some(), "{it}");
            let st = it["status"].as_str().unwrap();
            assert!(["ok", "fail", "warn", "skipped"].contains(&st));
            assert_eq!(it["user_action"].is_null(), st == "ok" || st == "skipped", "{it}");
        }
        // ready only when every required item is ok/skipped
        assert_eq!(v["ready"], false);
        let mut j = base();
        j.power.charging = Some(false);
        assert_eq!(evaluate(&j)["ready"], true);
    }

    #[test]
    fn no_device_blocks_and_skips_device_items() {
        let i = ReadyInputs { device_error: Some("DEVICE_NOT_FOUND".into()), ..Default::default() };
        let v = evaluate(&i);
        assert_eq!(codes(&v, "blockers"), vec!["NO_DEVICE"]);
        let unlocked = v["items"].as_array().unwrap().iter().find(|x| x["name"] == "unlocked").unwrap();
        assert_eq!(unlocked["status"], "skipped");
    }

    #[test]
    fn parses_battery_and_power() {
        let b = "Current Battery Service state:\n  AC powered: false\n  USB powered: true\n  Wireless powered: false\n  level: 87\n";
        assert_eq!(parse_battery(b), (Some(true), Some(87)));
        assert_eq!(parse_battery("  AC powered: false\n  USB powered: false\n  level: 5"), (Some(false), Some(5)));
        assert_eq!(parse_battery(""), (None, None));
        assert_eq!(parse_wakefulness("  mWakefulness=Asleep\n"), Some(false));
        assert_eq!(parse_wakefulness("mWakefulness=Awake"), Some(true));
    }
}
