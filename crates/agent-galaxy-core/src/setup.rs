//! `agent-galaxy setup …` — phone onboarding (developer options → USB / Wireless debugging → pairing →
//! fixed port → stay awake) and agent harness wiring. The interactive "check → tell the human the one
//! thing to do → Enter → check again" loop follows iphone-cli (MIT, `src/setup.rs:25-53`); the steps and
//! wording are ours (Samsung One UI Korean menu names, generic Android names in parentheses).

use serde::Serialize;

/// How a step is verified after the human says it's done.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum StepCheck {
    /// Nothing to probe from the Mac (e.g. turning on developer options) — the next step's check covers it.
    None,
    /// `adb devices` lists a device in `device` state.
    DeviceOnline,
    /// `adb pair <ip:port> <code>` succeeded.
    Paired,
    /// A wireless endpoint is connected.
    WifiConnected,
    /// `agent-galaxy connect keep` opened the fixed port.
    FixedPort,
    /// `stay_on_while_plugged_in` != 0.
    StayAwake,
    /// `agent-galaxy ready` reports ready.
    Ready,
}

#[derive(Debug, Clone, Serialize)]
pub struct GuideStep {
    pub n: u8,
    pub id: &'static str,
    /// "usb", "wifi" or "both".
    pub path: &'static str,
    pub title: &'static str,
    pub on_phone: &'static [&'static str],
    pub check: StepCheck,
}

/// Ordered onboarding steps. Wording is plain and screen-literal so the human can follow it on the phone.
pub fn phone_guide() -> Vec<GuideStep> {
    vec![
        GuideStep { n: 1, id: "developer_options", path: "both", title: "개발자 옵션 켜기",
            on_phone: &["설정 → 휴대전화 정보 → 소프트웨어 정보", "\"빌드 번호\"를 7번 연속 누르기 (PIN을 물으면 입력)",
                        "\"개발자 모드를 켰습니다\"가 뜨면 완료 (다른 폰: 설정 → 휴대전화 정보 → 빌드 번호)"],
            check: StepCheck::None },
        GuideStep { n: 2, id: "usb_debugging", path: "usb", title: "USB 디버깅 켜고 케이블 연결",
            on_phone: &["설정 → 개발자 옵션 → \"USB 디버깅\" 켜기", "맥과 USB 케이블로 연결",
                        "폰에 \"USB 디버깅을 허용하시겠습니까?\"가 뜨면 \"이 컴퓨터에서 항상 허용\" 체크 후 허용"],
            check: StepCheck::DeviceOnline },
        GuideStep { n: 3, id: "wireless_debugging", path: "wifi", title: "무선 디버깅 켜기",
            on_phone: &["폰과 맥이 같은 와이파이에 있는지 확인", "설정 → 개발자 옵션 → \"무선 디버깅\" 켜기",
                        "\"이 네트워크에서 무선 디버깅을 허용할까요?\"에서 허용"],
            check: StepCheck::None },
        GuideStep { n: 4, id: "pair", path: "wifi", title: "페어링 코드로 연결 허락받기 (처음 한 번)",
            on_phone: &["무선 디버깅 화면 → \"페어링 코드로 기기 페어링\" 누르기",
                        "뜬 창의 \"IP 주소 및 포트\"(예: 192.168.0.12:37123)와 \"Wi-Fi 페어링 코드\" 6자리를 확인",
                        "창을 닫지 말고 아래 질문에 차례로 입력"],
            check: StepCheck::Paired },
        GuideStep { n: 5, id: "connect", path: "wifi", title: "무선으로 연결",
            on_phone: &["무선 디버깅 화면 맨 위의 \"IP 주소 및 포트\"를 확인 (페어링 창의 포트와 다름)"],
            check: StepCheck::WifiConnected },
        GuideStep { n: 6, id: "fixed_port", path: "wifi", title: "고정 포트 열기 (끊겨도 바로 다시 붙게)",
            on_phone: &["폰에서 할 일 없음 — 맥이 `agent-galaxy connect keep`을 실행 (재부팅 전까지 5555 포트 유지, 같은 와이파이에 열림)"],
            check: StepCheck::FixedPort },
        GuideStep { n: 7, id: "stay_awake", path: "both", title: "충전 중 화면 켜짐 유지",
            on_phone: &["충전기를 연결 (충전 중이 아니면 1~2분 뒤 화면이 꺼지고 잠겨 에이전트가 멈춤)",
                        "맥이 `agent-galaxy --allow-control stay-awake on`을 실행"],
            check: StepCheck::StayAwake },
        GuideStep { n: 8, id: "ready", path: "both", title: "마지막 점검",
            on_phone: &["폰 잠금을 풀고 화면을 켜 둔 채로 두기"],
            check: StepCheck::Ready },
    ]
}

/// Steps for one connection path, renumbered 1..N in order.
pub fn guide_for(path: &str) -> Vec<GuideStep> {
    let mut steps: Vec<GuideStep> = phone_guide().into_iter().filter(|s| s.path == "both" || s.path == path).collect();
    for (i, s) in steps.iter_mut().enumerate() {
        s.n = (i + 1) as u8;
    }
    steps
}

/// Remove a pairing code from any text before it is printed, logged or audited.
pub fn redact_pairing(text: &str, code: &str) -> String {
    let c = code.trim();
    if c.is_empty() {
        return text.to_string();
    }
    text.replace(c, "<REDACTED>")
}

/// Is `s` a plausible `ip:port`?
pub fn valid_host_port(s: &str) -> bool {
    let Some((host, port)) = s.trim().rsplit_once(':') else { return false };
    let octets: Vec<&str> = host.split('.').collect();
    octets.len() == 4 && octets.iter().all(|o| o.parse::<u8>().is_ok()) && port.parse::<u16>().map(|p| p > 0).unwrap_or(false)
}

/// Six-digit Wireless debugging pairing code.
pub fn valid_pairing_code(s: &str) -> bool {
    let t = s.trim();
    t.len() == 6 && t.chars().all(|c| c.is_ascii_digit())
}

/// Closing advice after a successful connection: what was applied and what the human should keep doing.
pub fn final_advice(transport: &str, fixed_port: bool, stay_awake: bool, charging: Option<bool>) -> Vec<String> {
    let mut out = Vec::new();
    if transport == "wifi" {
        out.push(if fixed_port {
            "고정 포트 적용됨 — 연결이 끊기면 `agent-galaxy connect restore`로 바로 다시 붙습니다(재부팅하면 다시 `connect keep`).".into()
        } else {
            "고정 포트 미적용 — `agent-galaxy connect keep`을 실행해 두면 무선 디버깅 포트가 바뀌어도 다시 붙기 쉽습니다.".into()
        });
    }
    out.push(if stay_awake {
        "충전 중 화면 켜짐 유지 켜짐.".into()
    } else {
        "충전 중 화면 켜짐 유지 꺼짐 — `agent-galaxy --allow-control stay-awake on`.".into()
    });
    if charging != Some(true) {
        out.push("충전기를 연결해 두세요. 충전 중이 아니면 1~2분 뒤 화면이 꺼지고 잠겨 에이전트가 멈춥니다.".into());
    }
    out.push("작업 전에는 `agent-galaxy ready`로 잠금·화면·연결을 한 번에 확인합니다.".into());
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn setup_phone_guide_steps() {
        let all = phone_guide();
        assert_eq!(all.first().unwrap().id, "developer_options");
        assert!(all[0].on_phone.iter().any(|l| l.contains("빌드 번호") && l.contains("7번")));
        assert!(all.windows(2).all(|w| w[0].n < w[1].n));
        for path in ["usb", "wifi"] {
            let g = guide_for(path);
            assert!(g.iter().enumerate().all(|(i, s)| s.n as usize == i + 1), "{path} renumbered");
            assert_eq!(g.last().unwrap().check, StepCheck::Ready);
            // every path has at least one adb-verified step besides the final ready check
            assert!(g.iter().any(|s| matches!(s.check, StepCheck::DeviceOnline | StepCheck::Paired | StepCheck::WifiConnected)));
        }
        let usb: Vec<_> = guide_for("usb").iter().map(|s| s.id).collect();
        assert!(usb.contains(&"usb_debugging") && !usb.contains(&"pair"));
        let wifi: Vec<_> = guide_for("wifi").iter().map(|s| s.id).collect();
        assert!(wifi.contains(&"pair") && wifi.contains(&"fixed_port") && !wifi.contains(&"usb_debugging"));
    }

    #[test]
    fn setup_phone_pair_redacts_code() {
        let msg = "Successfully paired to 192.168.0.12:37123 [guid=adb-XYZ] with code 482913";
        let red = redact_pairing(msg, "482913");
        assert!(!red.contains("482913") && red.contains("<REDACTED>"));
        assert!(valid_pairing_code("482913") && !valid_pairing_code("48291") && !valid_pairing_code("48a913"));
        assert!(valid_host_port("192.168.0.12:37123") && !valid_host_port("192.168.0:37123") && !valid_host_port("192.168.0.12"));
    }

    #[test]
    fn setup_phone_final_advice() {
        let a = final_advice("wifi", true, false, Some(false)).join("\n");
        assert!(a.contains("connect restore") && a.contains("stay-awake on") && a.contains("충전기"));
        let b = final_advice("usb", false, true, Some(true)).join("\n");
        assert!(!b.contains("connect keep") && !b.contains("충전기를 연결") && b.contains("ready"));
    }
}
