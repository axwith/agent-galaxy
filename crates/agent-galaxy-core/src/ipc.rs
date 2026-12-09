//! Cross-platform JSON-RPC 2.0 daemon IPC (`0600` Unix domain socket on Linux/macOS,
//! Windows Named Pipe on Windows).

use std::path::{Path, PathBuf};
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use serde_json::Value;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};

use crate::error::{CoreError, CoreResult};
use crate::runtime_paths::resolve_runtime_dir;

pub const SOCKET_ENV_VAR: &str = "AGENT_GALAXY_SOCKET";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RpcRequest {
    pub jsonrpc: String,
    pub id: Value,
    pub method: String,
    #[serde(default)]
    pub params: Value,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RpcResponse {
    pub jsonrpc: String,
    pub id: Value,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub result: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<Value>,
}

/// Resolve the cross-platform daemon IPC endpoint (Unix socket or Windows Named Pipe).
pub fn default_ipc_endpoint(runtime_dir: Option<&Path>) -> PathBuf {
    if let Ok(raw) = std::env::var(SOCKET_ENV_VAR) {
        let trimmed = raw.trim();
        if !trimmed.is_empty() {
            return PathBuf::from(trimmed);
        }
    }
    #[cfg(unix)]
    {
        resolve_runtime_dir(runtime_dir).join("daemon.sock")
    }
    #[cfg(windows)]
    {
        let _ = runtime_dir;
        let user = std::env::var("USERNAME").unwrap_or_else(|_| "user".into());
        PathBuf::from(format!(r"\\.\pipe\agent-galaxy-{user}"))
    }
}

/// Handler trait invoked by the IPC daemon for every incoming JSON-RPC method.
#[async_trait::async_trait]
pub trait RpcDispatcher: Send + Sync + 'static {
    async fn dispatch(&self, method: &str, params: Value) -> CoreResult<Value>;
    /// Work that must keep the daemon alive past the idle limit (e.g. a screen recording).
    async fn holds_daemon(&self) -> bool {
        false
    }
}

/// Identity of the running executable (size + mtime). A daemon left running from an older build answers
/// requests with old code; the CLI compares stamps and replaces it (iphone-cli MIT `src/daemon.rs:38-53` idea).
pub fn build_stamp() -> String {
    std::env::current_exe()
        .ok()
        .and_then(|p| std::fs::metadata(p).ok())
        .map(|m| {
            let mt = m.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map(|d| d.as_secs()).unwrap_or(0);
            format!("{}-{}-{}", env!("CARGO_PKG_VERSION"), m.len(), mt)
        })
        .unwrap_or_else(|| env!("CARGO_PKG_VERSION").to_string())
}

thread_local! {
    static IDLE_OVERRIDE: std::cell::Cell<Option<std::time::Duration>> = const { std::cell::Cell::new(None) };
}

fn idle_limit_override() -> Option<std::time::Duration> {
    IDLE_OVERRIDE.with(|c| c.get())
}

/// Tests: run `serve_ipc` on this thread with a short idle limit.
pub fn set_idle_limit_for_thread(d: Option<std::time::Duration>) {
    IDLE_OVERRIDE.with(|c| c.set(d));
}

pub const IDLE_ENV: &str = "AGENT_GALAXY_DAEMON_IDLE_SECS";

/// Idle limit for the daemon: `$AGENT_GALAXY_DAEMON_IDLE_SECS` (0 = never), default 30 minutes.
pub fn idle_limit() -> Option<std::time::Duration> {
    let secs = std::env::var(IDLE_ENV).ok().and_then(|v| v.trim().parse::<u64>().ok()).unwrap_or(1800);
    (secs > 0).then(|| std::time::Duration::from_secs(secs))
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DaemonState {
    Absent,
    Same,
    Stale(String),
}

/// Is a daemon listening at `endpoint`, and is it this build?
pub async fn daemon_state(endpoint: &Path, my_stamp: &str) -> DaemonState {
    if !daemon_is_alive(endpoint).await {
        return DaemonState::Absent;
    }
    match tokio::time::timeout(std::time::Duration::from_millis(800), call_ipc(endpoint, "build_stamp", serde_json::json!({}))).await {
        Ok(Ok(v)) => {
            let theirs = v.get("stamp").and_then(Value::as_str).unwrap_or("").to_string();
            if theirs == my_stamp { DaemonState::Same } else { DaemonState::Stale(theirs) }
        }
        _ => DaemonState::Stale(String::new()), // pre-stamp daemon: does not know the method
    }
}

#[cfg(unix)]
pub async fn serve_ipc(endpoint: PathBuf, dispatcher: Arc<dyn RpcDispatcher>) -> CoreResult<()> {
    if let Some(parent) = endpoint.parent() {
        crate::runtime_paths::ensure_private_dir(parent)?;
    }
    if endpoint.exists() {
        let _ = std::fs::remove_file(&endpoint);
    }
    let listener = tokio::net::UnixListener::bind(&endpoint)?;
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&endpoint, std::fs::Permissions::from_mode(0o600));
    }

    let shutdown_notify = Arc::new(tokio::sync::Notify::new());
    let mut sigterm = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())?;
    let last = Arc::new(std::sync::Mutex::new(std::time::Instant::now()));
    let idle = idle_limit_override().or_else(idle_limit);
    let mut tick = tokio::time::interval(std::time::Duration::from_millis(if idle.is_some_and(|d| d.as_secs() < 5) { 100 } else { 30_000 }));
    loop {
        tokio::select! {
            _ = tokio::signal::ctrl_c() => break,
            _ = sigterm.recv() => break,
            _ = shutdown_notify.notified() => break,
            _ = tick.tick() => {
                if let Some(limit) = idle {
                    let quiet = last.lock().unwrap().elapsed();
                    if quiet >= limit && !dispatcher.holds_daemon().await {
                        break;
                    }
                }
            }
            accept_res = listener.accept() => {
                let (stream, _) = accept_res?;
                *last.lock().unwrap() = std::time::Instant::now();
                let disp = Arc::clone(&dispatcher);
                let stop = Arc::clone(&shutdown_notify);
                let last2 = Arc::clone(&last);
                tokio::spawn(async move {
                    let (read_half, mut write_half) = stream.into_split();
                    let mut reader = BufReader::new(read_half);
                    let mut line = String::new();
                    while reader.read_line(&mut line).await.unwrap_or(0) > 0 {
                        let (resp, should_stop) = handle_rpc_line(&line, &disp).await;
                        *last2.lock().unwrap() = std::time::Instant::now();
                        if let Ok(mut out) = serde_json::to_string(&resp) {
                            out.push('\n');
                            let _ = write_half.write_all(out.as_bytes()).await;
                            let _ = write_half.flush().await;
                        }
                        line.clear();
                        if should_stop {
                            stop.notify_one();
                            break;
                        }
                    }
                });
            }
        }
    }
    let _ = std::fs::remove_file(&endpoint);
    Ok(())
}

#[cfg(unix)]
pub async fn call_ipc(endpoint: &Path, method: &str, params: Value) -> CoreResult<Value> {
    let stream = tokio::net::UnixStream::connect(endpoint).await?;
    let (read_half, mut write_half) = stream.into_split();
    let req = RpcRequest {
        jsonrpc: "2.0".into(),
        id: Value::Number(1.into()),
        method: method.into(),
        params,
    };
    let mut raw = serde_json::to_string(&req)?;
    raw.push('\n');
    write_half.write_all(raw.as_bytes()).await?;
    write_half.flush().await?;

    let mut reader = BufReader::new(read_half);
    let mut line = String::new();
    reader.read_line(&mut line).await?;
    let resp: RpcResponse = serde_json::from_str(&line)?;
    if let Some(err) = resp.error {
        let code = err
            .get("error")
            .and_then(Value::as_str)
            .unwrap_or("RPC_ERROR")
            .to_string();
        let msg = err
            .get("message")
            .and_then(Value::as_str)
            .unwrap_or("daemon RPC error")
            .to_string();
        return Err(CoreError::with_details(code, msg, None, err));
    }
    Ok(resp.result.unwrap_or(Value::Null))
}

#[cfg(windows)]
pub async fn serve_ipc(endpoint: PathBuf, dispatcher: Arc<dyn RpcDispatcher>) -> CoreResult<()> {
    use tokio::net::windows::named_pipe::ServerOptions;
    let pipe_name = endpoint.to_string_lossy().to_string();
    let shutdown_notify = Arc::new(tokio::sync::Notify::new());
    loop {
        let server = ServerOptions::new().create(&pipe_name)?;
        tokio::select! {
            _ = tokio::signal::ctrl_c() => break,
            _ = shutdown_notify.notified() => break,
            res = server.connect() => {
                res?;
                let disp = Arc::clone(&dispatcher);
                let stop = Arc::clone(&shutdown_notify);
                tokio::spawn(async move {
                    let (read_half, mut write_half) = tokio::io::split(server);
                    let mut reader = BufReader::new(read_half);
                    let mut line = String::new();
                    while reader.read_line(&mut line).await.unwrap_or(0) > 0 {
                        let (resp, should_stop) = handle_rpc_line(&line, &disp).await;
                        if let Ok(mut out) = serde_json::to_string(&resp) {
                            out.push('\n');
                            let _ = write_half.write_all(out.as_bytes()).await;
                            let _ = write_half.flush().await;
                        }
                        line.clear();
                        if should_stop {
                            stop.notify_one();
                            break;
                        }
                    }
                });
            }
        }
    }
    Ok(())
}

#[cfg(windows)]
pub async fn call_ipc(endpoint: &Path, method: &str, params: Value) -> CoreResult<Value> {
    use tokio::net::windows::named_pipe::ClientOptions;
    let pipe_name = endpoint.to_string_lossy().to_string();
    let client = ClientOptions::new().open(&pipe_name)?;
    let (read_half, mut write_half) = tokio::io::split(client);
    let req = RpcRequest {
        jsonrpc: "2.0".into(),
        id: Value::Number(1.into()),
        method: method.into(),
        params,
    };
    let mut raw = serde_json::to_string(&req)?;
    raw.push('\n');
    write_half.write_all(raw.as_bytes()).await?;
    write_half.flush().await?;
    let mut reader = BufReader::new(read_half);
    let mut line = String::new();
    reader.read_line(&mut line).await?;
    let resp: RpcResponse = serde_json::from_str(&line)?;
    if let Some(err) = resp.error {
        let code = err
            .get("error")
            .and_then(Value::as_str)
            .unwrap_or("RPC_ERROR")
            .to_string();
        let msg = err
            .get("message")
            .and_then(Value::as_str)
            .unwrap_or("daemon RPC error")
            .to_string();
        return Err(CoreError::with_details(code, msg, None, err));
    }
    Ok(resp.result.unwrap_or(Value::Null))
}

/// Check whether a resident daemon is currently reachable at `endpoint`.
pub async fn daemon_is_alive(endpoint: &Path) -> bool {
    #[cfg(unix)]
    if !endpoint.exists() {
        return false;
    }
    tokio::time::timeout(
        std::time::Duration::from_millis(500),
        call_ipc(endpoint, "ping", serde_json::json!({})),
    )
    .await
    .is_ok_and(|r| r.is_ok())
}

async fn handle_rpc_line(line: &str, dispatcher: &Arc<dyn RpcDispatcher>) -> (RpcResponse, bool) {
    match serde_json::from_str::<RpcRequest>(line) {
        Ok(req) if req.method == "build_stamp" => (
            RpcResponse { jsonrpc: "2.0".into(), id: req.id, result: Some(serde_json::json!({ "stamp": build_stamp() })), error: None },
            false,
        ),
        Ok(req) => {
            let stop = matches!(req.method.as_str(), "shutdown" | "daemon_stop");
            match dispatcher.dispatch(&req.method, req.params).await {
                Ok(result) => (
                    RpcResponse {
                        jsonrpc: "2.0".into(),
                        id: req.id,
                        result: Some(result),
                        error: None,
                    },
                    stop,
                ),
                Err(err) => (
                    RpcResponse {
                        jsonrpc: "2.0".into(),
                        id: req.id,
                        result: None,
                        error: Some(err.to_json_envelope()),
                    },
                    false,
                ),
            }
        }
        Err(err) => (
            RpcResponse {
                jsonrpc: "2.0".into(),
                id: Value::Null,
                result: None,
                error: Some(serde_json::json!({
                    "ok": false,
                    "outcome": "not_sent",
                    "error": "INVALID_JSON_RPC",
                    "message": err.to_string(),
                })),
            },
            false,
        ),
    }
}

#[cfg(all(test, unix))]
mod daemon_tests {
    use super::*;

    struct Echo;
    #[async_trait::async_trait]
    impl RpcDispatcher for Echo {
        async fn dispatch(&self, method: &str, _p: Value) -> CoreResult<Value> {
            Ok(serde_json::json!({ "ok": true, "method": method }))
        }
    }

    /// Unix socket paths are capped at 104 bytes on macOS; a long $TMPDIR (e.g. an isolated witness HOME) makes
    /// bind fail, so the socket tests use a short base directory.
    fn short_tmp() -> tempfile::TempDir {
        let base = if cfg!(unix) { std::path::PathBuf::from("/tmp") } else { std::env::temp_dir() };
        tempfile::Builder::new().prefix("ag").tempdir_in(base).unwrap()
    }

    #[tokio::test(flavor = "current_thread")]
    async fn daemon_build_stamp_mismatch() {
        let tmp = short_tmp();
        let ep = tmp.path().join("d.sock");
        let ep2 = ep.clone();
        let srv = tokio::spawn(async move { serve_ipc(ep2, Arc::new(Echo)).await });
        for _ in 0..50 {
            if ep.exists() { break; }
            tokio::time::sleep(std::time::Duration::from_millis(20)).await;
        }
        assert_eq!(daemon_state(&ep, &build_stamp()).await, DaemonState::Same);
        match daemon_state(&ep, "0.0.0-older-build").await {
            DaemonState::Stale(theirs) => assert_eq!(theirs, build_stamp()),
            other => panic!("expected Stale, got {other:?}"),
        }
        let _ = call_ipc(&ep, "daemon_stop", serde_json::json!({})).await;
        let _ = srv.await;
        assert_eq!(daemon_state(&ep, &build_stamp()).await, DaemonState::Absent);
    }

    #[tokio::test(flavor = "current_thread")]
    async fn daemon_autostart_and_idle_exit() {
        // idle exit: with a 300 ms limit and no requests the server returns on its own
        set_idle_limit_for_thread(Some(std::time::Duration::from_millis(300)));
        let tmp = short_tmp();
        let ep = tmp.path().join("idle.sock");
        let t = std::time::Instant::now();
        let r = tokio::time::timeout(std::time::Duration::from_secs(3), serve_ipc(ep.clone(), Arc::new(Echo))).await;
        set_idle_limit_for_thread(None);
        assert!(r.is_ok(), "daemon did not exit when idle");
        assert!(r.as_ref().unwrap().is_ok(), "server failed instead of idling: {r:?}");
        assert!(t.elapsed() >= std::time::Duration::from_millis(300));
        assert!(!ep.exists(), "socket removed on idle exit");
        // autostart policy
        assert!(should_autostart_daemon("observe", false, false, None));
        assert!(!should_autostart_daemon("observe", true, false, None));
        assert!(!should_autostart_daemon("observe", false, true, None));
        assert!(!should_autostart_daemon("daemon", false, false, None));
        assert!(!should_autostart_daemon("observe", false, false, Some("0")));
    }
}


/// Start a daemon automatically for device commands? (not for daemon/mcp/setup/schema, not with --no-daemon /
/// --mock, and not when `AGENT_GALAXY_AUTO_DAEMON=0`). iphone-cli MIT `src/client.rs:114-120` idea.
pub fn should_autostart_daemon(cmd: &str, no_daemon: bool, mock: bool, env_flag: Option<&str>) -> bool {
    if no_daemon || mock || env_flag.map(|v| v.trim() == "0").unwrap_or(false) {
        return false;
    }
    !matches!(cmd, "daemon" | "mcp" | "setup" | "schema" | "pair-wifi" | "connect" | "grounding" | "policy" | "audit" | "pause" | "resume")
}

