//! Honest outcome contract, CLI exit codes (`0/1/2/3/4`), and structured `CoreError`.

use agent_galaxy_protocol::ProtocolError;
use agent_galaxy_vision::VisionError;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use thiserror::Error;

pub const EXIT_OK: i32 = 0;
pub const EXIT_FAILED: i32 = 1;
pub const EXIT_UNKNOWN: i32 = 2;
pub const EXIT_POLICY: i32 = 3;
pub const EXIT_WAIT_TIMEOUT: i32 = 4;

/// Honest delivery outcome contract for every device-facing operation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Outcome {
    Done,
    NotSent,
    Unknown,
}

impl Outcome {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Done => "done",
            Self::NotSent => "not_sent",
            Self::Unknown => "unknown",
        }
    }
}

pub type CoreResult<T> = Result<T, CoreError>;

#[derive(Debug, Error)]
pub enum CoreError {
    #[error("{message}")]
    Coded {
        code: String,
        message: String,
        outcome: Outcome,
        hint: Option<String>,
        details: Option<Value>,
        is_policy: bool,
    },

    #[error("protocol error: {0}")]
    Protocol(#[from] ProtocolError),

    #[error("vision error: {0}")]
    Vision(#[from] VisionError),

    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),

    #[error("JSON error: {0}")]
    Json(#[from] serde_json::Error),
}

impl CoreError {
    pub fn coded(code: impl Into<String>, message: impl Into<String>) -> Self {
        Self::Coded {
            code: code.into(),
            message: message.into(),
            outcome: Outcome::NotSent,
            hint: None,
            details: None,
            is_policy: false,
        }
    }

    pub fn policy(code: impl Into<String>, message: impl Into<String>) -> Self {
        Self::Coded {
            code: code.into(),
            message: message.into(),
            outcome: Outcome::NotSent,
            hint: None,
            details: None,
            is_policy: true,
        }
    }

    pub fn policy_with_details(
        code: impl Into<String>,
        message: impl Into<String>,
        details: Value,
    ) -> Self {
        Self::Coded {
            code: code.into(),
            message: message.into(),
            outcome: Outcome::NotSent,
            hint: None,
            details: Some(details),
            is_policy: true,
        }
    }

    pub fn unknown(code: impl Into<String>, message: impl Into<String>) -> Self {
        Self::Coded {
            code: code.into(),
            message: message.into(),
            outcome: Outcome::Unknown,
            hint: Some("Action may have reached the device; observe before retrying.".into()),
            details: None,
            is_policy: false,
        }
    }

    pub fn with_details(
        code: impl Into<String>,
        message: impl Into<String>,
        hint: Option<String>,
        details: Value,
    ) -> Self {
        Self::Coded {
            code: code.into(),
            message: message.into(),
            outcome: Outcome::NotSent,
            hint,
            details: Some(details),
            is_policy: false,
        }
    }

    pub fn with_hint(
        code: impl Into<String>,
        message: impl Into<String>,
        hint: impl Into<String>,
    ) -> Self {
        Self::Coded {
            code: code.into(),
            message: message.into(),
            outcome: Outcome::NotSent,
            hint: Some(hint.into()),
            details: None,
            is_policy: false,
        }
    }

    pub fn code(&self) -> &str {
        match self {
            Self::Coded { code, .. } => code.as_str(),
            Self::Protocol(p) => p.code(),
            Self::Vision(_) => "VISION_ERROR",
            Self::Io(_) => "IO_ERROR",
            Self::Json(_) => "JSON_ERROR",
        }
    }

    pub fn outcome(&self) -> Outcome {
        match self {
            Self::Coded { outcome, .. } => *outcome,
            _ => Outcome::NotSent,
        }
    }

    pub fn exit_code(&self) -> i32 {
        match self {
            Self::Coded {
                code,
                outcome,
                is_policy,
                ..
            } => {
                if *is_policy
                    || matches!(
                        code.as_str(),
                        "CONTROL_DISABLED"
                            | "PAUSED_BY_HUMAN"
                            | "BLOCKED_SENSITIVE_APP"
                            | "OUT_OF_SCOPE_APP"
                            | "BLOCKED_URI_SCHEME"
                            | "APPROVAL_REQUIRED"
                            | "OPERATOR_ONLY"
                            | "RATE_LIMITED"
                    )
                {
                    EXIT_POLICY
                } else if code == "WAIT_TIMEOUT" || code == "LOCK_WAIT_TIMEOUT" {
                    EXIT_WAIT_TIMEOUT
                } else if *outcome == Outcome::Unknown {
                    EXIT_UNKNOWN
                } else {
                    EXIT_FAILED
                }
            }
            _ => EXIT_FAILED,
        }
    }

    pub fn to_json_envelope(&self) -> Value {
        let mut obj = json!({
            "ok": false,
            "outcome": self.outcome().as_str(),
            "error": self.code(),
            "message": self.to_string(),
        });
        if let Some(map) = obj.as_object_mut() {
            match self {
                Self::Coded { hint, details, .. } => {
                    if let Some(h) = hint {
                        map.insert("hint".into(), Value::String(h.clone()));
                    }
                    if let Some(d) = details {
                        map.insert("details".into(), d.clone());
                    }
                }
                Self::Protocol(p) => {
                    if let Some(h) = p.hint() {
                        map.insert("hint".into(), Value::String(h.to_string()));
                    }
                }
                _ => {}
            }
        }
        obj
    }
}
