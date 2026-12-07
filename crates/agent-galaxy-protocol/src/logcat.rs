//! Resident `adb logcat -v threadtime` ring buffer with `seq` cursor and filters.

use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, OnceLock};

use regex::Regex;
use serde::{Deserialize, Serialize};
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::process::{Child, Command};
use tokio::task::JoinHandle;

use crate::adb::AdbClient;
use crate::error::{ProtocolError, ProtocolResult};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LogcatEntry {
    pub seq: u64,
    pub timestamp: String,
    pub pid: u32,
    pub tid: u32,
    pub level: String,
    pub tag: String,
    pub message: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct LogcatFilter {
    pub pid: Option<u32>,
    pub tags: Vec<String>,
    pub level: Option<String>,
    pub grep: Option<String>,
    pub after: u64,
    pub limit: usize,
}

fn level_rank(level: &str) -> u8 {
    match level.trim().to_ascii_uppercase().chars().next() {
        Some('V') => 1,
        Some('D') => 2,
        Some('I') => 3,
        Some('W') => 4,
        Some('E') => 5,
        Some('F') | Some('A') => 6,
        _ => 0,
    }
}

/// Parse one `adb logcat -v threadtime` line into a structured `LogcatEntry`.
pub fn parse_logcat_line(line: &str, seq: u64) -> Option<LogcatEntry> {
    static RE: OnceLock<Regex> = OnceLock::new();
    let re = RE.get_or_init(|| {
        Regex::new(
            r"^(\d{2}-\d{2}\s+\d{2}:\d{2}:\d{2}\.\d{3})\s+(\d+)\s+(\d+)\s+([VDIWEFA])\s+([^:]+?)\s*:\s?(.*)$",
        )
        .unwrap()
    });
    let caps = re.captures(line.trim_end())?;
    Some(LogcatEntry {
        seq,
        timestamp: caps[1].to_string(),
        pid: caps[2].parse().unwrap_or(0),
        tid: caps[3].parse().unwrap_or(0),
        level: caps[4].to_string(),
        tag: caps[5].trim().to_string(),
        message: caps[6].to_string(),
    })
}

struct InnerState {
    running: bool,
    serial: Option<String>,
    next_seq: u64,
    max_entries: usize,
    entries: VecDeque<LogcatEntry>,
    output_path: Option<PathBuf>,
}

type LogcatProcess = Arc<tokio::sync::Mutex<Option<(Child, JoinHandle<()>)>>>;

/// Resident in-memory logcat ring buffer with incremental `seq` cursor reads.
#[derive(Clone)]
pub struct LogcatCapture {
    state: Arc<Mutex<InnerState>>,
    child: LogcatProcess,
    mock: bool,
}

impl LogcatCapture {
    pub fn new(mock: bool) -> Self {
        Self {
            state: Arc::new(Mutex::new(InnerState {
                running: false,
                serial: None,
                next_seq: 1,
                max_entries: 5000,
                entries: VecDeque::with_capacity(512),
                output_path: None,
            })),
            child: Arc::new(tokio::sync::Mutex::new(None)),
            mock,
        }
    }

    pub async fn start(
        &self,
        adb: Option<&AdbClient>,
        serial: &str,
        max_entries: usize,
        output_path: Option<PathBuf>,
    ) -> ProtocolResult<serde_json::Value> {
        self.stop().await;

        {
            let mut st = self.state.lock().unwrap();
            st.running = true;
            st.serial = Some(serial.to_string());
            st.max_entries = max_entries.clamp(100, 50_000);
            st.output_path = output_path.clone();
            if self.mock {
                for (lvl, tag, msg) in [
                    (
                        "I",
                        "ActivityTaskManager",
                        "START u0 {cmp=com.android.settings/.Settings}",
                    ),
                    ("D", "AgentAndroid", "Mock logcat stream started"),
                    ("W", "Settings", "Wi-Fi scan throttled"),
                ] {
                    let seq = st.next_seq;
                    st.next_seq += 1;
                    st.entries.push_back(LogcatEntry {
                        seq,
                        timestamp: "12-07 10:00:00.000".into(),
                        pid: 1234,
                        tid: 1234,
                        level: lvl.into(),
                        tag: tag.into(),
                        message: msg.into(),
                    });
                }
            }
        }

        if let Some(ref p) = output_path {
            if let Some(parent) = p.parent() {
                std::fs::create_dir_all(parent)?;
            }
            if !p.exists() {
                std::fs::write(p, b"")?;
            }
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                let _ = std::fs::set_permissions(p, std::fs::Permissions::from_mode(0o600));
            }
        }

        if !self.mock {
            let adb_client = adb.ok_or_else(|| {
                ProtocolError::coded("ADB_NOT_FOUND", "ADB client required for live logcat.")
            })?;
            let adb_bin = adb_client.resolve_adb_path()?;
            let mut child = Command::new(&adb_bin)
                .args(["-s", serial, "logcat", "-v", "threadtime", "-T", "25"])
                .stdin(std::process::Stdio::null())
                .stdout(std::process::Stdio::piped())
                .stderr(std::process::Stdio::null())
                .kill_on_drop(true)
                .spawn()?;

            let stdout = child.stdout.take().expect("piped stdout");
            let state_bg = Arc::clone(&self.state);
            let out_bg = output_path.clone();
            let handle = tokio::spawn(async move {
                let mut reader = BufReader::new(stdout);
                let mut line = String::new();
                while let Ok(n) = reader.read_line(&mut line).await {
                    if n == 0 {
                        break;
                    }
                    let parsed = {
                        let mut st = state_bg.lock().unwrap();
                        let seq = st.next_seq;
                        if let Some(entry) = parse_logcat_line(&line, seq) {
                            st.next_seq += 1;
                            while st.entries.len() >= st.max_entries {
                                st.entries.pop_front();
                            }
                            st.entries.push_back(entry.clone());
                            Some(entry)
                        } else {
                            None
                        }
                    };
                    if let (Some(entry), Some(path)) = (parsed, out_bg.as_ref()) {
                        if let Ok(mut json_line) = serde_json::to_string(&entry) {
                            json_line.push('\n');
                            use std::io::Write;
                            if let Ok(mut f) = std::fs::OpenOptions::new()
                                .create(true)
                                .append(true)
                                .open(path)
                            {
                                let _ = f.write_all(json_line.as_bytes());
                            }
                        }
                    }
                    line.clear();
                }
            });
            *self.child.lock().await = Some((child, handle));
        }

        Ok(self.status())
    }

    pub fn read(&self, filter: &LogcatFilter) -> ProtocolResult<serde_json::Value> {
        let min_rank = filter.level.as_deref().map(level_rank).unwrap_or(0);
        let grep_re = match filter.grep.as_deref() {
            Some(pat) if !pat.trim().is_empty() => Some(Regex::new(pat).map_err(|e| {
                ProtocolError::coded("INVALID_PARAMS", format!("Invalid grep regex: {e}"))
            })?),
            _ => None,
        };
        let limit = if filter.limit == 0 {
            200
        } else {
            filter.limit.min(5000)
        };

        let st = self.state.lock().unwrap();
        let mut matched = Vec::new();
        for e in &st.entries {
            if e.seq <= filter.after {
                continue;
            }
            if let Some(pid) = filter.pid {
                if e.pid != pid {
                    continue;
                }
            }
            if !filter.tags.is_empty()
                && !filter
                    .tags
                    .iter()
                    .any(|t| e.tag.eq_ignore_ascii_case(t.trim()))
            {
                continue;
            }
            if min_rank > 0 && level_rank(&e.level) < min_rank {
                continue;
            }
            if let Some(ref re) = grep_re {
                if !re.is_match(&e.message) && !re.is_match(&e.tag) {
                    continue;
                }
            }
            matched.push(e.clone());
            if matched.len() >= limit {
                break;
            }
        }
        let next_cursor = matched
            .last()
            .map(|e| e.seq)
            .unwrap_or_else(|| st.next_seq.saturating_sub(1));
        Ok(serde_json::json!({
            "ok": true,
            "outcome": "done",
            "running": st.running,
            "count": matched.len(),
            "next_cursor": next_cursor,
            "entries": matched,
        }))
    }

    pub async fn stop(&self) -> serde_json::Value {
        if let Some((mut child, handle)) = self.child.lock().await.take() {
            handle.abort();
            let _ = child.kill().await;
        }
        let mut st = self.state.lock().unwrap();
        st.running = false;
        serde_json::json!({
            "ok": true,
            "outcome": "done",
            "running": false,
            "buffered": st.entries.len(),
        })
    }

    pub fn status(&self) -> serde_json::Value {
        let st = self.state.lock().unwrap();
        serde_json::json!({
            "ok": true,
            "outcome": "done",
            "running": st.running,
            "serial": st.serial,
            "buffered": st.entries.len(),
            "next_cursor": st.next_seq.saturating_sub(1),
            "output_path": st.output_path.as_ref().map(|p| p.display().to_string()),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_threadtime_logcat_line() {
        let e =
            parse_logcat_line("12-06 22:10:01.123  1234  5678 W MyTag : warning text", 7).unwrap();
        assert_eq!(e.seq, 7);
        assert_eq!(e.pid, 1234);
        assert_eq!(e.level, "W");
        assert_eq!(e.tag, "MyTag");
        assert_eq!(e.message, "warning text");
    }
}
