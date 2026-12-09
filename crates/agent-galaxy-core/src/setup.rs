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

// ---------------------------------------------------------------------------------------------
// Agent harness wiring: `agent-galaxy setup claude | codex | antigravity | all`.

/// Marketplace source (GitHub repo or local path) for the agent-galaxy plugin.
pub const MARKETPLACE_ENV: &str = "AGENT_GALAXY_MARKETPLACE";
pub const DEFAULT_MARKETPLACE: &str = "axwith/agent-galaxy";

/// Skill files embedded at build time so every harness gets the skill of this exact version.
pub const SKILL_FILES: &[(&str, &str)] = &[
    ("SKILL.md", include_str!("../../../plugin/agent-galaxy/skills/agent-galaxy/SKILL.md")),
    ("references/apps.md", include_str!("../../../plugin/agent-galaxy/skills/agent-galaxy/references/apps.md")),
    ("references/connect.md", include_str!("../../../plugin/agent-galaxy/skills/agent-galaxy/references/connect.md")),
    ("references/debug.md", include_str!("../../../plugin/agent-galaxy/skills/agent-galaxy/references/debug.md")),
    ("references/do.md", include_str!("../../../plugin/agent-galaxy/skills/agent-galaxy/references/do.md")),
    ("references/flow.md", include_str!("../../../plugin/agent-galaxy/skills/agent-galaxy/references/flow.md")),
    ("references/look.md", include_str!("../../../plugin/agent-galaxy/skills/agent-galaxy/references/look.md")),
    ("references/safety.md", include_str!("../../../plugin/agent-galaxy/skills/agent-galaxy/references/safety.md")),
];

#[derive(Debug, Clone, Serialize)]
pub struct SetupStep {
    pub harness: String,
    pub name: String,
    pub ok: bool,
    pub detail: String,
    /// What a human should run if this failed.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fix: Option<String>,
}

fn step(h: &str, name: &str, ok: bool, detail: impl Into<String>, fix: Option<String>) -> SetupStep {
    // keep the last three lines of tool output
    let d: String = detail.into();
    let tail = d.trim().lines().rev().take(3).collect::<Vec<_>>().into_iter().rev().collect::<Vec<_>>().join(" | ");
    SetupStep { harness: h.into(), name: name.into(), ok, detail: tail, fix }
}

fn which(bin: &str) -> Option<std::path::PathBuf> {
    let path = std::env::var_os("PATH")?;
    std::env::split_paths(&path).map(|d| d.join(bin)).find(|p| p.is_file())
}

/// Run a command (skipped in dry-run). Returns (ok, combined output tail).
fn run(dry: bool, prog: &str, args: &[&str]) -> (bool, String) {
    if dry {
        return (true, format!("(dry-run) {prog} {}", args.join(" ")));
    }
    match std::process::Command::new(prog).args(args).stdin(std::process::Stdio::null()).output() {
        Ok(o) => {
            let text = format!("{}{}", String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr));
            (o.status.success(), text.trim().to_string())
        }
        Err(e) => (false, e.to_string()),
    }
}

fn home() -> std::path::PathBuf {
    dirs::home_dir().unwrap_or_default()
}

fn stamp() -> String {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs().to_string()).unwrap_or_default()
}

/// Common prerequisites: binaries on PATH, adb.
pub fn check_common(dry: bool) -> Vec<SetupStep> {
    let _ = dry;
    let mut v = Vec::new();
    let cargo_bin = home().join(".cargo").join("bin");
    match which("agent-galaxy-mcp") {
        Some(p) => v.push(step("common", "path", true, format!("agent-galaxy-mcp at {}", p.display()), None)),
        None => {
            let installed = cargo_bin.join("agent-galaxy-mcp").is_file();
            v.push(step("common", "path", false,
                if installed { format!("agent-galaxy-mcp is in {} but that folder is not on PATH", cargo_bin.display()) } else { "agent-galaxy-mcp not found".into() },
                Some(if installed {
                    "echo 'export PATH=\"$HOME/.cargo/bin:$PATH\"' >> ~/.zshrc && exec zsh".into()
                } else {
                    "cargo install --git https://github.com/axwith/agent-galaxy agent-galaxy".into()
                })));
        }
    }
    v.push(match which("adb") {
        Some(p) => step("common", "adb", true, p.display().to_string(), None),
        None => step("common", "adb", false, "adb not found", Some("brew install --cask android-platform-tools".into())),
    });
    v
}

/// The installed MCP binary, as an absolute path when possible (GUI apps may not inherit the shell PATH).
fn mcp_bin() -> String {
    which("agent-galaxy-mcp")
        .or_else(|| Some(home().join(".cargo/bin/agent-galaxy-mcp")).filter(|p| p.is_file()))
        .map(|p| p.display().to_string())
        .unwrap_or_else(|| "agent-galaxy-mcp".into())
}

pub fn setup_claude(dry: bool, source: &str) -> Vec<SetupStep> {
    let h = "claude";
    let mut v = Vec::new();
    if which("claude").is_none() {
        v.push(step(h, "plugin_cli", false, "claude CLI not found",
            Some(format!("in Claude Code: /plugin marketplace add {source}  then  /plugin install agent-galaxy@agent-galaxy"))));
        return v;
    }
    let (listed, out) = run(false, "claude", &["plugin", "marketplace", "list"]);
    let have = listed && out.contains("agent-galaxy");
    let (ok, d) = if have {
        run(dry, "claude", &["plugin", "marketplace", "update", "agent-galaxy"])
    } else {
        run(dry, "claude", &["plugin", "marketplace", "add", source])
    };
    v.push(step(h, "plugin_marketplace", ok, d, (!ok).then(|| format!("claude plugin marketplace add {source}"))));
    let (_, plist) = run(false, "claude", &["plugin", "list"]);
    let (ok, d) = if plist.contains("agent-galaxy@agent-galaxy") {
        run(dry, "claude", &["plugin", "update", "agent-galaxy@agent-galaxy"])
    } else {
        run(dry, "claude", &["plugin", "install", "agent-galaxy@agent-galaxy"])
    };
    v.push(step(h, "plugin_install", ok, d, (!ok).then(|| "claude plugin install agent-galaxy@agent-galaxy".into())));
    // The plugin brings its own skill + MCP server: retire an older hand-made user-level copy so the router
    // and the server are not registered twice.
    let (got, info) = run(false, "claude", &["mcp", "get", "agent-galaxy"]);
    if got && info.to_ascii_lowercase().contains("user config") || run(false, "claude", &["mcp", "list"]).1.lines().any(|l| l.starts_with("agent-galaxy:")) {
        let (ok, d) = run(dry, "claude", &["mcp", "remove", "agent-galaxy", "-s", "user"]);
        v.push(step(h, "dedupe_user_mcp", ok, format!("removed user-scope MCP 'agent-galaxy' (plugin provides it): {d}"), None));
    }
    let user_skill = home().join(".claude/skills/agent-galaxy");
    if user_skill.is_dir() && !user_skill.is_symlink() {
        let dest = home().join(".Trash").join(format!("agent-galaxy-skill-{}", stamp()));
        let ok = dry || std::fs::rename(&user_skill, &dest).is_ok();
        v.push(step(h, "dedupe_user_skill", ok, format!("moved old user skill to {} (plugin provides it)", dest.display()), None));
    }
    v
}

pub fn setup_codex(dry: bool, source: &str) -> Vec<SetupStep> {
    let h = "codex";
    let mut v = Vec::new();
    if which("codex").is_none() {
        v.push(step(h, "plugin_cli", false, "codex CLI not found", Some(format!("codex plugin marketplace add {source} && codex plugin add agent-galaxy@agent-galaxy"))));
        return v;
    }
    let (_, out) = run(false, "codex", &["plugin", "marketplace", "list"]);
    let (ok, d) = if out.contains("agent-galaxy") {
        match run(dry, "codex", &["plugin", "marketplace", "upgrade", "agent-galaxy"]) {
            // a local-path marketplace is read live; only Git marketplaces can be upgraded
            (false, d) if d.contains("not configured as a Git marketplace") => (true, "local marketplace (read live)".to_string()),
            other => other,
        }
    } else {
        run(dry, "codex", &["plugin", "marketplace", "add", source])
    };
    v.push(step(h, "plugin_marketplace", ok, d, (!ok).then(|| format!("codex plugin marketplace add {source}"))));
    let (ok, d) = run(dry, "codex", &["plugin", "add", "agent-galaxy@agent-galaxy"]);
    v.push(step(h, "plugin_install", ok, d, (!ok).then(|| "codex plugin add agent-galaxy@agent-galaxy".into())));
    // Make sure the MCP server is visible to `codex mcp list` even if the plugin's server is not listed there.
    let (_, mcps) = run(false, "codex", &["mcp", "list"]);
    if !mcps.contains("agent-galaxy") {
        let bin = mcp_bin();
        let (ok, d) = run(dry, "codex", &["mcp", "add", "agent-galaxy", "--", &bin, "--allow-control"]);
        v.push(step(h, "mcp", ok, d, (!ok).then(|| "codex mcp add agent-galaxy -- agent-galaxy-mcp --allow-control".into())));
    } else {
        v.push(step(h, "mcp", true, "agent-galaxy listed in `codex mcp list`", None));
    }
    v
}

/// Write the embedded skill to `~/.config/agent-galaxy/skill/agent-galaxy` (shared copy for non-plugin harnesses).
pub fn write_shared_skill(dry: bool) -> std::io::Result<std::path::PathBuf> {
    let dir = home().join(".config/agent-galaxy/skill/agent-galaxy");
    if !dry {
        for (rel, body) in SKILL_FILES {
            let p = dir.join(rel);
            if let Some(parent) = p.parent() {
                std::fs::create_dir_all(parent)?;
            }
            std::fs::write(p, body)?;
        }
    }
    Ok(dir)
}

/// Merge `agent-galaxy` into an Antigravity `mcp_config.json` (keeps every other server; backup first).
pub fn merge_mcp_config(existing: &str, bin: &str) -> Result<String, String> {
    let mut v: serde_json::Value = if existing.trim().is_empty() {
        serde_json::json!({})
    } else {
        serde_json::from_str(existing).map_err(|e| format!("mcp_config.json is not JSON: {e}"))?
    };
    let obj = v.as_object_mut().ok_or("mcp_config.json is not an object")?;
    let servers = obj.entry("mcpServers").or_insert_with(|| serde_json::json!({}));
    let s = servers.as_object_mut().ok_or("mcpServers is not an object")?;
    s.insert("agent-galaxy".into(), serde_json::json!({ "command": bin, "args": ["--allow-control"] }));
    serde_json::to_string_pretty(&v).map_err(|e| e.to_string())
}

pub fn setup_antigravity(dry: bool) -> Vec<SetupStep> {
    let h = "antigravity";
    let mut v = Vec::new();
    let roots: Vec<_> = ["antigravity", "antigravity-ide", "antigravity-cli"]
        .iter()
        .map(|n| home().join(".gemini").join(n))
        .filter(|p| p.is_dir())
        .collect();
    if roots.is_empty() {
        v.push(step(h, "detect", false, "no ~/.gemini/antigravity* folder", Some("install Antigravity, open it once, then run `agent-galaxy setup antigravity`".into())));
        return v;
    }
    let skill = match write_shared_skill(dry) {
        Ok(p) => p,
        Err(e) => {
            v.push(step(h, "skill_copy", false, e.to_string(), None));
            return v;
        }
    };
    let bin = mcp_bin();
    for root in roots {
        let name = root.file_name().and_then(|s| s.to_str()).unwrap_or("antigravity").to_string();
        let cfg = root.join("mcp_config.json");
        let existing = std::fs::read_to_string(&cfg).unwrap_or_default();
        match merge_mcp_config(&existing, &bin) {
            Ok(merged) => {
                let ok = dry || {
                    let backup = root.join(format!("mcp_config.json.bak-agent-galaxy-{}", stamp()));
                    (existing.is_empty() || std::fs::write(&backup, &existing).is_ok()) && std::fs::write(&cfg, merged).is_ok()
                };
                v.push(step(h, &format!("mcp:{name}"), ok, format!("{} (backup kept next to it)", cfg.display()), None));
            }
            Err(e) => v.push(step(h, &format!("mcp:{name}"), false, e, Some(format!("fix {} by hand, then rerun", cfg.display())))),
        }
        let link = root.join("skills").join("agent-galaxy");
        let ok = dry || {
            let _ = std::fs::create_dir_all(root.join("skills"));
            if link.is_symlink() || link.is_file() {
                let _ = std::fs::remove_file(&link);
            } else if link.is_dir() {
                let _ = std::fs::rename(&link, home().join(".Trash").join(format!("{name}-agent-galaxy-skill-{}", stamp())));
            }
            #[cfg(unix)]
            {
                std::os::unix::fs::symlink(&skill, &link).is_ok()
            }
            #[cfg(not(unix))]
            {
                false
            }
        };
        v.push(step(h, &format!("skill:{name}"), ok, format!("{} -> {}", link.display(), skill.display()), None));
    }
    v
}

/// Run the harness setups for `target` (claude | codex | antigravity | all).
pub fn setup_harness(target: &str, dry: bool) -> Result<Vec<SetupStep>, String> {
    let source = std::env::var(MARKETPLACE_ENV).unwrap_or_else(|_| DEFAULT_MARKETPLACE.to_string());
    let mut steps = check_common(dry);
    match target {
        "claude" => steps.extend(setup_claude(dry, &source)),
        "codex" => steps.extend(setup_codex(dry, &source)),
        "antigravity" => steps.extend(setup_antigravity(dry)),
        "all" => {
            steps.extend(setup_claude(dry, &source));
            steps.extend(setup_codex(dry, &source));
            steps.extend(setup_antigravity(dry));
        }
        other => return Err(format!("unknown setup target {other:?} (phone | claude | codex | antigravity | all)")),
    }
    Ok(steps)
}

#[cfg(test)]
mod harness_tests {
    use super::*;

    #[test]
    fn merge_keeps_other_servers() {
        let merged = merge_mcp_config(r#"{"mcpServers":{"mcp-search":{"command":"node"}}}"#, "/x/agent-galaxy-mcp").unwrap();
        let v: serde_json::Value = serde_json::from_str(&merged).unwrap();
        assert_eq!(v["mcpServers"]["mcp-search"]["command"], "node");
        assert_eq!(v["mcpServers"]["agent-galaxy"]["args"][0], "--allow-control");
        assert!(merge_mcp_config("", "b").unwrap().contains("agent-galaxy"));
        assert!(merge_mcp_config("not json", "b").is_err());
    }

    #[test]
    fn embedded_skill_is_complete() {
        assert!(SKILL_FILES.iter().any(|(p, b)| *p == "SKILL.md" && b.contains("name: agent-galaxy")));
        assert!(SKILL_FILES.iter().any(|(p, _)| *p == "references/apps.md"));
    }

    #[test]
    fn setup_phone_skip() {
        // `setup <harness> --no-phone` never touches the phone: the dry-run plan has no phone step.
        let steps = setup_harness("antigravity", true).unwrap();
        assert!(steps.iter().all(|s| s.harness != "phone"));
        assert!(setup_harness("nope", true).is_err());
    }
}
