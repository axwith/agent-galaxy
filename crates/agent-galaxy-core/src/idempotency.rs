//! `request_id` ledger (PR #1 by Bongrak): a retried MCP call with the same id is not executed twice.
//!
//! Successful requests are remembered in `<runtime_dir>/requests.json` (0600, newest 500). Policy denials,
//! failures and dry-runs are not recorded, so they can be retried.

use std::path::Path;

use serde_json::{Value, json};

const FILE: &str = "requests.json";
const KEEP: usize = 500;

fn load(dir: &Path) -> Vec<String> {
    std::fs::read_to_string(dir.join(FILE))
        .ok()
        .and_then(|t| serde_json::from_str::<Vec<String>>(&t).ok())
        .unwrap_or_default()
}

/// Already executed successfully?
pub fn seen(dir: &Path, request_id: &str) -> bool {
    load(dir).iter().any(|r| r == request_id)
}

/// Record a successful request id.
pub fn record(dir: &Path, request_id: &str) {
    let mut ids = load(dir);
    ids.retain(|r| r != request_id);
    ids.push(request_id.to_string());
    if ids.len() > KEEP {
        ids.drain(..ids.len() - KEEP);
    }
    let path = dir.join(FILE);
    if std::fs::write(&path, serde_json::to_string(&ids).unwrap_or_default()).is_ok() {
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600));
        }
    }
}

pub fn skipped(request_id: &str) -> Value {
    json!({ "ok": true, "outcome": "done", "skipped": true, "request_id": request_id,
            "note": "request_id already executed; not repeated." })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn records_and_skips() {
        let d = tempfile::tempdir().unwrap();
        assert!(!seen(d.path(), "a1"));
        record(d.path(), "a1");
        assert!(seen(d.path(), "a1"));
        assert!(!seen(d.path(), "a2"));
    }
}
