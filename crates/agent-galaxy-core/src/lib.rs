//! Embeddable async Source-of-Truth crate for `agent-galaxy`.

pub mod backend;
pub mod control_lock;
pub mod error;
pub mod grounding;
pub mod idempotency;
pub mod ipc;
pub mod policy;
pub mod ready;
pub mod runtime_paths;
pub mod scripting;
pub mod selector;
pub mod setup;
pub mod service;

pub use agent_galaxy_protocol::LogcatFilter;
pub use agent_galaxy_vision::{InlineImageBlock, RegionCrop};
pub use backend::{AdbBackend, AndroidBackend, MOCK_DEVICE_SERIAL, MockAndroidBackend};
pub use control_lock::{
    ControlLock, ControlLockResponse, ControlLockWaitResponse, KeepAwakeManager, PublicLease,
    SESSION_ENV, WaitLockOptions, resolve_session_key,
};
pub use error::{
    CoreError, CoreResult, EXIT_FAILED, EXIT_OK, EXIT_POLICY, EXIT_UNKNOWN, EXIT_WAIT_TIMEOUT,
    Outcome,
};
pub use ipc::{
    DaemonState, RpcDispatcher, RpcRequest, RpcResponse, SOCKET_ENV_VAR, build_stamp, call_ipc, daemon_is_alive,
    daemon_state, default_ipc_endpoint, serve_ipc, should_autostart_daemon,
};
pub use policy::{
    CONTROL_ENV_VAR, ControlPolicy, DEFAULT_BLOCKED_PACKAGE_PREFIXES, DEFAULT_BLOCKED_URI_SCHEMES,
    STRICT_BLOCK_ENV_VAR,
};
pub use runtime_paths::{
    RUNTIME_DIR_ENV, ensure_private_dir, resolve_runtime_dir, validate_mcp_output_path,
    write_private_bytes,
};
pub use scripting::{
    SavedScript, ScriptRunOptions, ScriptRunResult, ScriptStats, builtin_scripts, find_script, list_scripts, load_script_file, save_script, workflows_dir,
    record_run_in, read_stats_in, result_verified, vault_after_run_in,
    run_script,
};
pub use selector::SelectorQuery;
pub use service::{
    AndroidAction, AndroidClient, ObserveOptions, WaitAuthOptions, WaitOptions, WaitReadyOptions,
    format_human,
};
