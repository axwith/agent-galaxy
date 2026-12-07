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
    loop {
        tokio::select! {
            _ = tokio::signal::ctrl_c() => break,
            _ = sigterm.recv() => break,
            _ = shutdown_notify.notified() => break,
            accept_res = listener.accept() => {
                let (stream, _) = accept_res?;
                let disp = Arc::clone(&dispatcher);
                let stop = Arc::clone(&shutdown_notify);
                tokio::spawn(async move {
                    let (read_half, mut write_half) = stream.into_split();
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
