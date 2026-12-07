//! Fail-closed real-device safety policy:
//! - Read-only by default (`CONTROL_DISABLED`, exit 3)
//! - Human takeover `pause` / terminal-only `resume` (`OPERATOR_ONLY` over MCP)
//! - Korean + global financial/banking/wallet/crypto hard gate (`BLOCKED_SENSITIVE_APP`)
//! - Optional `--lock-package <pkg>` fail-closed scope (`OUT_OF_SCOPE_APP`)
//! - URI / deep-link scheme gate (`BLOCKED_URI_SCHEME`)
//! - Risky UI label confirmation (`APPROVAL_REQUIRED`)
//! - Rate limiter (`RATE_LIMITED`)
//! - Secret-redacted `0600` `audit.jsonl` (never writes raw typed text or secure labels)

use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Instant;

use chrono::Utc;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

use crate::error::{CoreError, CoreResult};
use crate::runtime_paths::ensure_private_dir;

pub const CONTROL_ENV_VAR: &str = "AGENT_GALAXY_ALLOW_CONTROL";
pub const STRICT_BLOCK_ENV_VAR: &str = "AGENT_GALAXY_STRICT_BLOCK";
pub const DEFAULT_MIN_ACTION_INTERVAL_MS: f64 = 50.0;

/// Korean & global banking, payment, wallet, crypto, and identity/auth package prefixes.
pub const DEFAULT_BLOCKED_PACKAGE_PREFIXES: &[&str] = &[
    // Korean fintech / banking / payment / identity
    "viva.republica.toss",
    "com.kakaobank.",
    "com.kakaopay.",
    "com.nhn.android.naverpay",
    "com.naverfin.",
    "com.kbstar.",
    "com.kbcard.",
    "com.shinhan.",
    "com.shcard.",
    "com.wooribank.",
    "com.wooricard.",
    "com.hanabank.",
    "com.hanaskcard.",
    "nh.smart.",
    "com.nonghyup.",
    "com.ibk.",
    "com.kbankwith.",
    "com.samsung.android.spay",
    "com.samsung.android.samsungpass",
    "com.samsung.android.authfw",
    "com.sktelecom.tauth",
    "com.kt.ktauth",
    "com.lguplus.smartotp",
    "com.vguard.",
    "kvp.jjy.mispandroid",
    "com.inicis.",
    // Global wallets, payments, crypto, password managers
    "com.google.android.apps.walletnfcrel",
    "com.google.android.apps.nbu.paisa",
    "com.paypal.",
    "com.squareup.cash",
    "com.venmo",
    "com.coinbase.",
    "com.binance.",
    "com.dunamu.exchange",
    "com.btckorea.bithumb",
    "com.onepassword.",
    "com.x8bit.bitwarden",
    "com.google.android.apps.authenticator2",
    "com.azure.authenticator",
    // Cards, brokerages, payment & certification apps (PR #1 by Bongrak)
    "com.kftc.",
    "com.citibank.",
    "com.nhnent.payapp",
    "com.shcard.",
    "com.hyundaicard.",
    "kr.co.samsungcard.",
    "com.lcacapp",
    "com.bccard.",
    "com.kiwoom.",
    "com.miraeasset.",
    "com.truefriend.",
    "com.kbsec.",
    "com.nhqv.",
    "com.samsungpop.",
    "com.daishin.",
    "com.ebest.",
    "com.meritz.",
    "com.kyobo.",
    "com.hanaw.",
];

/// Messengers where Enter means "send" (PR #1 by Bongrak): `key enter` needs explicit approval there.
pub const MESSENGER_PACKAGE_PREFIXES: &[&str] = &[
    "com.kakao.talk",
    "com.towneers.www",
    "org.telegram.",
    "com.whatsapp",
    "com.samsung.android.messaging",
    "com.google.android.apps.messaging",
    "com.android.mms",
    "jp.naver.line.",
    "com.discord",
    "com.slack",
    "com.facebook.orca",
    "com.instagram.android",
    "com.nhn.android.band",
];

pub fn is_messenger_package(pkg: &str) -> bool {
    let low = pkg.trim().to_ascii_lowercase();
    MESSENGER_PACKAGE_PREFIXES.iter().any(|p| low.starts_with(p))
}

/// URI schemes blocked by default to prevent prompt-injection payment/call/intent pivots.
pub const DEFAULT_BLOCKED_URI_SCHEMES: &[&str] = &[
    "tel",
    "sms",
    "smsto",
    "mms",
    "intent",
    "supertoss",
    "kakaopay",
    "kakaotalk",
    "ispmobile",
    "shinhan-sr-ansimclick",
    "kb-acp",
    "liivbank",
    "mpocket.online.ansimclick",
    "wooripay",
    "nhallonepayansimclick",
    "samsungpay",
    "bitcoin",
    "ethereum",
];

pub const RISKY_LABEL_KEYWORDS: &[&str] = &[
    "송금",
    "이체",
    "결제",
    "구매",
    "삭제",
    "초기화",
    "탈퇴",
    "factory reset",
    "erase all data",
    "delete account",
    "transfer",
    "wire money",
    "pay now",
    "place order",
    "confirm payment",
    // Messaging / outward actions (PR #1 by Bongrak): a tap here talks to the outside world.
    "전송",
    "보내기",
    "전화 걸기",
    "게시",
    "등록",
    "공유",
    "허용",
    "참여하기",
    "신청하기",
    "음성 검색",
    "음성 입력",
    "마이크",
    "send",
    "call",
    "publish",
    "share",
    "allow",
    "voice search",
    "microphone",
    "delete",
];

/// Labels that contain a risky word but are themselves harmless (exact match, case-insensitive).
pub const SAFE_EXACT_LABELS: &[&str] = &[
    "검색창 지우기", "입력 지우기", "허용 안 함", "허용 안함", "거부", "취소", "게시판", "게시글",
    "don't allow", "do not allow", "deny", "cancel",
];

/// Place-like compounds stripped before matching ("자유 게시판" is a board, not "post").
const SAFE_COMPOUNDS: &[&str] = &["게시판", "게시글", "등록된 기기", "공유 폴더", "공유된 항목"];

/// Risky keyword in `label`, honoring safe exact labels, safe compounds, and English word boundaries
/// ("Calendar" must not match "call", "Shared albums" must not match "share" unless it is a whole word).
pub fn risky_keyword(label: &str) -> Option<&'static str> {
    let low = label.trim().to_lowercase();
    if low.is_empty() || SAFE_EXACT_LABELS.iter().any(|s| low == s.to_lowercase()) {
        return None;
    }
    let mut text = low.clone();
    for c in SAFE_COMPOUNDS {
        text = text.replace(c, " ");
    }
    RISKY_LABEL_KEYWORDS.iter().copied().find(|kw| {
        let k = kw.to_lowercase();
        if k.is_ascii() {
            text.match_indices(&k).any(|(i, _)| {
                let before = text[..i].chars().next_back();
                let after = text[i + k.len()..].chars().next();
                !before.is_some_and(|c| c.is_ascii_alphanumeric()) && !after.is_some_and(|c| c.is_ascii_alphanumeric())
            })
        } else {
            text.contains(&k)
        }
    })
}

const READ_ONLY_ACTIONS: &[&str] = &[
    "devices",
    "capabilities",
    "doctor",
    "status",
    "apps",
    "icons",
    "observe",
    "snapshot",
    "screenshot",
    "read",
    "find",
    "ax",
    "pull",
    "wait",
    "wait_auth",
    "wait_ready",
    "logcat",
    "diagnose",
    "pause",
    "schema",
    "connect_list",
    "dnd_status",
];

#[derive(Debug, Clone, Serialize, Deserialize)]
struct PolicyMutableState {
    paused: bool,
    pause_reason: Option<String>,
    #[serde(skip)]
    last_action_at: Option<Instant>,
}

/// Fail-closed control policy shared across CLI, daemon, QuickJS scripts, and MCP server.
#[derive(Debug, Clone)]
pub struct ControlPolicy {
    pub allow_control: bool,
    pub strict_block: bool,
    pub dry_run: bool,
    pub lock_package: Option<String>,
    pub min_action_interval_ms: f64,
    pub blocked_prefixes: Vec<String>,
    audit_path: Option<PathBuf>,
    state: Arc<Mutex<PolicyMutableState>>,
}

impl ControlPolicy {
    pub fn from_flags(
        allow_control: bool,
        strict_block: bool,
        dry_run: bool,
        lock_package: Option<String>,
        runtime_dir: Option<&Path>,
    ) -> Self {
        let env_ctrl = std::env::var(CONTROL_ENV_VAR)
            .map(|v| matches!(v.trim().to_ascii_lowercase().as_str(), "1" | "true" | "yes"))
            .unwrap_or(false);
        let env_strict = std::env::var(STRICT_BLOCK_ENV_VAR)
            .map(|v| matches!(v.trim().to_ascii_lowercase().as_str(), "1" | "true" | "yes"))
            .unwrap_or(false);
        Self {
            allow_control: allow_control || env_ctrl,
            strict_block: strict_block || env_strict,
            dry_run,
            lock_package: lock_package
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty()),
            min_action_interval_ms: DEFAULT_MIN_ACTION_INTERVAL_MS,
            blocked_prefixes: DEFAULT_BLOCKED_PACKAGE_PREFIXES
                .iter()
                .map(|s| (*s).to_string())
                .collect(),
            audit_path: runtime_dir.map(|d| d.join("audit.jsonl")),
            state: Arc::new(Mutex::new(PolicyMutableState {
                paused: false,
                pause_reason: None,
                last_action_at: None,
            })),
        }
    }

    /// Pause state lives in `<runtime_dir>/paused.json` as well as memory: without a daemon every CLI call is a
    /// new process, and an in-memory pause let the next `tap` through (Galaxy A53 run, 2026-12-07).
    fn pause_file(&self) -> Option<PathBuf> {
        self.audit_path.as_ref().and_then(|p| p.parent()).map(|d| d.join("paused.json"))
    }

    fn file_pause(&self) -> Option<Option<String>> {
        let text = std::fs::read_to_string(self.pause_file()?).ok()?;
        let v: serde_json::Value = serde_json::from_str(&text).unwrap_or(serde_json::Value::Null);
        Some(v.get("reason").and_then(|r| r.as_str()).map(ToString::to_string))
    }

    pub fn is_paused(&self) -> bool {
        self.state.lock().unwrap().paused || self.file_pause().is_some()
    }

    pub fn pause_reason(&self) -> Option<String> {
        let mem = self.state.lock().unwrap().pause_reason.clone();
        mem.or_else(|| self.file_pause().flatten())
    }

    pub fn pause(&self, reason: Option<String>) {
        let reason = reason.or_else(|| Some("Paused for human takeover.".into()));
        if let Some(pf) = self.pause_file() {
            if let Some(dir) = pf.parent() {
                let _ = std::fs::create_dir_all(dir);
            }
            let _ = std::fs::write(&pf, serde_json::json!({ "paused": true, "reason": reason }).to_string());
        }
        let mut st = self.state.lock().unwrap();
        st.paused = true;
        st.pause_reason = reason;
    }

    /// Operator-only resume (`source == "cli"` / `operator_cli == true`). Rejects MCP with `OPERATOR_ONLY`.
    pub fn resume(&self, operator_cli: bool) -> CoreResult<()> {
        if !operator_cli {
            return Err(CoreError::policy(
                "OPERATOR_ONLY",
                "`resume` is restricted to a local human operator running `agent-galaxy resume` and is never exposed over MCP.",
            ));
        }
        if let Some(pf) = self.pause_file() {
            let _ = std::fs::remove_file(pf);
        }
        let mut st = self.state.lock().unwrap();
        st.paused = false;
        st.pause_reason = None;
        Ok(())
    }

    pub fn is_sensitive_package(&self, pkg: &str) -> bool {
        let lowered = pkg.trim().to_ascii_lowercase();
        if lowered.is_empty() {
            return false;
        }
        self.blocked_prefixes
            .iter()
            .any(|p| lowered == *p || lowered.starts_with(p))
    }

    pub fn check_uri_scheme(&self, uri: &str, confirm_risky: bool) -> CoreResult<()> {
        let trimmed = uri.trim();
        let Some((scheme, _)) = trimmed.split_once(':') else {
            return Err(CoreError::coded(
                "INVALID_PARAMS",
                format!("Invalid URI (missing scheme): {uri:?}"),
            ));
        };
        let lower = scheme.trim().to_ascii_lowercase();
        if DEFAULT_BLOCKED_URI_SCHEMES.contains(&lower.as_str()) {
            return Err(CoreError::policy_with_details(
                "BLOCKED_URI_SCHEME",
                format!("URI scheme '{lower}:' is blocked by safety policy."),
                json!({ "scheme": lower }),
            ));
        }
        if lower != "http" && lower != "https" && !confirm_risky {
            return Err(CoreError::policy_with_details(
                "BLOCKED_URI_SCHEME",
                format!("Custom URI scheme '{lower}:' requires explicit --confirm-risky approval."),
                json!({ "scheme": lower }),
            ));
        }
        Ok(())
    }

    /// Evaluate all fail-closed safety gates before executing an action.
    #[allow(clippy::too_many_arguments)]
    pub fn check_action(
        &self,
        action: &str,
        target_package: Option<&str>,
        foreground_packages: &[String],
        target_label: Option<&str>,
        uri: Option<&str>,
        confirm_risky: bool,
    ) -> CoreResult<()> {
        let act = action.trim().to_ascii_lowercase();
        if READ_ONLY_ACTIONS.contains(&act.as_str()) {
            return Ok(());
        }

        if !self.allow_control {
            return Err(CoreError::policy(
                "CONTROL_DISABLED",
                format!(
                    "Mutating action '{act}' refused in read-only mode. Pass --allow-control or set {CONTROL_ENV_VAR}=1."
                ),
            ));
        }

        if self.is_paused() {
            return Err(CoreError::policy_with_details(
                "PAUSED_BY_HUMAN",
                "AI control is paused for human takeover. Run `agent-galaxy resume` in a local terminal when ready.",
                json!({ "reason": self.pause_reason() }),
            ));
        }

        // Sensitive financial/banking/wallet/auth package gate
        if let Some(pkg) = target_package {
            if self.is_sensitive_package(pkg) && (self.strict_block || !confirm_risky) {
                return Err(CoreError::policy_with_details(
                    "BLOCKED_SENSITIVE_APP",
                    format!(
                        "Target package '{pkg}' is blocked by the financial/auth safety policy."
                    ),
                    json!({ "package": pkg, "strict_block": self.strict_block }),
                ));
            }
        }
        for fg in foreground_packages {
            if self.is_sensitive_package(fg) && (self.strict_block || !confirm_risky) {
                return Err(CoreError::policy_with_details(
                    "BLOCKED_SENSITIVE_APP",
                    format!(
                        "Foreground package '{fg}' is blocked by the financial/auth safety policy."
                    ),
                    json!({ "package": fg, "strict_block": self.strict_block }),
                ));
            }
        }

        // Optional `--lock-package <pkg>` fail-closed scope gate
        if let Some(ref locked) = self.lock_package {
            if let Some(pkg) = target_package {
                if !pkg.eq_ignore_ascii_case(locked) {
                    return Err(CoreError::policy_with_details(
                        "OUT_OF_SCOPE_APP",
                        format!("Target package '{pkg}' is outside --lock-package '{locked}'."),
                        json!({ "lock_package": locked, "actual": pkg }),
                    ));
                }
            } else if !foreground_packages.is_empty()
                && !foreground_packages
                    .iter()
                    .any(|p| p.eq_ignore_ascii_case(locked))
            {
                return Err(CoreError::policy_with_details(
                    "OUT_OF_SCOPE_APP",
                    format!(
                        "Foreground packages {foreground_packages:?} are outside --lock-package '{locked}'."
                    ),
                    json!({ "lock_package": locked, "foreground_packages": foreground_packages }),
                ));
            }
        }

        // URI scheme gate
        if let Some(u) = uri {
            self.check_uri_scheme(u, confirm_risky)?;
        }

        // Risky UI label gate
        if !confirm_risky {
            if let Some(lbl) = target_label {
                if let Some(kw) = risky_keyword(lbl) {
                    return Err(CoreError::policy_with_details(
                        "APPROVAL_REQUIRED",
                        format!(
                            "Action '{act}' targets risky control ({lbl:?}, matched '{kw}'); pass --confirm-risky to proceed."
                        ),
                        json!({ "keyword": kw }),
                    ));
                }
            }
        }

        // Rate limiter
        if self.min_action_interval_ms > 0.0 {
            let mut st = self.state.lock().unwrap();
            let now = Instant::now();
            if let Some(prev) = st.last_action_at {
                let elapsed_ms = prev.elapsed().as_secs_f64() * 1000.0;
                if elapsed_ms < self.min_action_interval_ms {
                    return Err(CoreError::policy_with_details(
                        "RATE_LIMITED",
                        format!(
                            "Actions too fast ({elapsed_ms:.1}ms < {:.1}ms minimum interval).",
                            self.min_action_interval_ms
                        ),
                        json!({
                            "elapsed_ms": (elapsed_ms * 10.0).round() / 10.0,
                            "min_action_interval_ms": self.min_action_interval_ms,
                        }),
                    ));
                }
            }
            st.last_action_at = Some(now);
        }

        Ok(())
    }

    /// Record an audit entry to `0600` `audit.jsonl`, strictly redacting raw `text`/`labels`/`pairing_code`.
    pub fn record_audit(
        &self,
        action: &str,
        params: &Value,
        outcome: &str,
        ok: bool,
        error: Option<&str>,
    ) {
        let Some(ref path) = self.audit_path else {
            return;
        };
        if let Some(parent) = path.parent() {
            let _ = ensure_private_dir(parent);
        }
        let redacted = redact_audit_value(params);
        let entry = json!({
            "ts": Utc::now().to_rfc3339(),
            "action": action,
            "ok": ok,
            "outcome": outcome,
            "error": error,
            "params": redacted,
        });
        if let Ok(mut line) = serde_json::to_string(&entry) {
            line.push('\n');
            if let Ok(mut f) = std::fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(path)
            {
                let _ = f.write_all(line.as_bytes());
                #[cfg(unix)]
                {
                    use std::os::unix::fs::PermissionsExt;
                    let _ = std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600));
                }
            }
        }
    }
}

fn redact_audit_value(val: &Value) -> Value {
    match val {
        Value::Object(map) => {
            let mut out = Map::new();
            for (k, v) in map {
                let lower = k.to_ascii_lowercase();
                if matches!(
                    lower.as_str(),
                    "text" | "password" | "pin" | "otp" | "pairing_code" | "token" | "session_key"
                ) {
                    let len = v.as_str().map(|s| s.chars().count()).unwrap_or(0);
                    out.insert(format!("{k}_len"), Value::Number(len.into()));
                    out.insert(k.clone(), Value::String("<REDACTED>".into()));
                } else if lower == "labels" {
                    let count = v.as_array().map(|a| a.len()).unwrap_or(0);
                    out.insert("labels_count".into(), Value::Number(count.into()));
                } else {
                    out.insert(k.clone(), redact_audit_value(v));
                }
            }
            Value::Object(out)
        }
        Value::Array(arr) => Value::Array(arr.iter().map(redact_audit_value).collect()),
        other => other.clone(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn messenger_and_new_finance_packages() {
        assert!(is_messenger_package("com.kakao.talk"));
        assert!(is_messenger_package("com.Samsung.Android.Messaging"));
        assert!(!is_messenger_package("com.android.chrome"));
        let p = ControlPolicy::from_flags(true, false, false, None, None);
        for pkg in ["com.kiwoom.heromts", "com.lcacApp", "kr.co.samsungcard.mpocket", "com.kftc.bankpay.android"] {
            assert!(p.is_sensitive_package(pkg), "{pkg}");
        }
        assert!(!p.is_sensitive_package("com.android.settings"));
    }

    #[test]
    fn risky_keywords_with_false_positive_guards() {
        assert_eq!(risky_keyword("결제하기 버튼"), Some("결제"));
        assert_eq!(risky_keyword("메시지 보내기"), Some("보내기"));
        assert_eq!(risky_keyword("Send"), Some("send"));
        assert_eq!(risky_keyword("Allow"), Some("allow"));
        assert_eq!(risky_keyword("허용 안 함"), None);
        assert_eq!(risky_keyword("Don't allow"), None);
        assert_eq!(risky_keyword("취소"), None);
        assert_eq!(risky_keyword("자유 게시판"), None);
        assert_eq!(risky_keyword("등록된 기기"), None);
        assert_eq!(risky_keyword("Calendar"), None);
        assert_eq!(risky_keyword("Resend code"), None);
        assert_eq!(risky_keyword("설정 검색"), None);
    }

    #[test]
    fn enforces_read_only_financial_scope_uri_and_audit_redaction() {
        let tmp = tempfile::tempdir().unwrap();
        let ro = ControlPolicy::from_flags(false, false, false, None, Some(tmp.path()));
        assert_eq!(
            ro.check_action("tap", None, &[], None, None, false)
                .unwrap_err()
                .code(),
            "CONTROL_DISABLED"
        );

        let rw = ControlPolicy::from_flags(
            true,
            true,
            false,
            Some("com.android.settings".into()),
            Some(tmp.path()),
        );
        assert_eq!(
            rw.check_action(
                "launch_app",
                Some("viva.republica.toss"),
                &[],
                None,
                None,
                true
            )
            .unwrap_err()
            .code(),
            "BLOCKED_SENSITIVE_APP"
        );
        assert_eq!(
            rw.check_action(
                "tap",
                None,
                &["com.android.chrome".into()],
                None,
                None,
                false
            )
            .unwrap_err()
            .code(),
            "OUT_OF_SCOPE_APP"
        );
        assert_eq!(
            rw.check_action(
                "launch_app",
                Some("com.android.settings"),
                &[],
                None,
                Some("supertoss://send"),
                false
            )
            .unwrap_err()
            .code(),
            "BLOCKED_URI_SCHEME"
        );
        assert_eq!(rw.resume(false).unwrap_err().code(), "OPERATOR_ONLY");

        rw.record_audit(
            "type_text",
            &json!({"text": "비밀번호1234"}),
            "done",
            true,
            None,
        );
        let audit = std::fs::read_to_string(tmp.path().join("audit.jsonl")).unwrap();
        assert!(!audit.contains("비밀번호1234"));
        assert!(audit.contains("<REDACTED>"));
    }
}
