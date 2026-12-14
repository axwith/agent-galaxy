//! Drop-in Pure Rust CLI binary (`agent-galaxy`) for physical Android automation.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use agent_galaxy_core::{
    AndroidAction, AndroidClient, CoreError, CoreResult, EXIT_FAILED, EXIT_OK, EXIT_POLICY,
    EXIT_WAIT_TIMEOUT, LogcatFilter, ObserveOptions, RegionCrop, RpcDispatcher, ScriptRunOptions,
    WaitAuthOptions, WaitLockOptions, WaitOptions, WaitReadyOptions, call_ipc, daemon_is_alive,
    default_ipc_endpoint, find_script, format_human, list_scripts, resolve_runtime_dir,
    resolve_session_key, run_script, serve_ipc,
};
use agent_galaxy_mcp::{
    McpServer, SchemaProfile, build_tool_definitions_for_profile, serve_http_mcp, validate_catalog,
};
use clap::{Args, Parser, Subcommand};
use serde_json::{Map, Value, json};

#[derive(Debug, Parser)]
#[command(
    name = "agent-galaxy",
    version,
    about = "Fast zero-Python Rust CLI & MCP server for physical Android devices over USB/Wireless ADB, zero-APK helper DEX, and scrcpy (read-only by default)."
)]
struct Cli {
    /// Target Android serial or host:port.
    #[arg(long, global = true, env = "AGENT_GALAXY_SERIAL")]
    serial: Option<String>,

    /// Explicitly authorize mutating device actions (default: read-only).
    #[arg(long, global = true, env = "AGENT_GALAXY_ALLOW_CONTROL")]
    allow_control: bool,

    /// Hard-block financial/banking/wallet/crypto packages without confirm_risky override.
    #[arg(long, global = true, env = "AGENT_GALAXY_STRICT_BLOCK")]
    strict_block: bool,

    /// Fail closed with OUT_OF_SCOPE_APP outside this Android package.
    #[arg(long, global = true)]
    lock_package: Option<String>,

    /// Validate policy without mutating the device.
    #[arg(long, global = true)]
    dry_run: bool,

    /// Run against deterministic offline mock backend.
    #[arg(long, global = true)]
    mock: bool,

    /// Override private 0700 runtime directory.
    #[arg(long, global = true, env = "AGENT_GALAXY_RUNTIME_DIR")]
    runtime_dir: Option<PathBuf>,

    /// Private per-worker session key for cooperative control_lock.
    #[arg(long, global = true, env = "AGENT_GALAXY_SESSION")]
    session: Option<String>,

    /// Bypass any running local daemon IPC socket and run directly in-process.
    #[arg(long, global = true)]
    no_daemon: bool,

    /// Grounding model for `locate` / `tap --find`: fast (default, local UI-Venus 2B) | accurate (Claude Haiku 5.5)
    /// | any model ID. See `agent-galaxy grounding models`.
    #[arg(long, global = true, env = "AGENT_GALAXY_GROUNDING_MODEL")]
    grounding_model: Option<String>,

    /// Pretty-print JSON output.
    #[arg(long, global = true)]
    pretty: bool,

    /// Format concise human-readable terminal summary.
    #[arg(long, global = true)]
    human: bool,

    /// Language for --human output (en|ko).
    #[arg(long, global = true, default_value = "en")]
    lang: String,

    #[command(subcommand)]
    command: Commands,
}

#[derive(Debug, Args)]
struct ObserveArgs {
    #[arg(short, long)]
    output: Option<String>,
    #[arg(long, default_value = "auto")]
    elements: String,
    #[arg(long, default_value = "eng")]
    ocr_lang: String,
    #[arg(long)]
    som: bool,
    #[arg(long)]
    grid: bool,
    #[arg(long, default_value_t = 200)]
    grid_step: u32,
    #[arg(long)]
    max_dim: Option<u32>,
    #[arg(long)]
    region: Option<String>,
    #[arg(long)]
    wait_stable: bool,
    #[arg(long, default_value_t = 4.0)]
    stable_timeout: f64,
    #[arg(long, default_value_t = 0.6)]
    stable_settle: f64,
    #[arg(long)]
    no_diff: bool,
    #[arg(long)]
    base64: bool,
    #[arg(long)]
    png: bool,
}

#[allow(clippy::large_enum_variant)]
#[derive(Debug, Subcommand)]
enum Commands {
    /// Inspect host prerequisites and optional Android device readiness.
    Doctor {
        #[arg(long)]
        device: bool,
    },
    /// Inspect active Rust bridge capabilities, transports, vision, and safety state.
    Capabilities,
    /// Print validated MCP tool schemas (supports 4 provider profiles).
    Schema {
        #[arg(long, default_value = "android_")]
        tool_prefix: String,
        #[arg(long, default_value = "gemini")]
        schema_profile: String,
    },
    /// List connected USB / Wireless ADB devices.
    Devices {
        #[arg(long)]
        mdns: bool,
    },
    /// Inspect Android device status, display geometry, auth/call/banner, and FLAG_SECURE state.
    Status,
    /// List installed Android packages (read-only).
    Apps {
        #[arg(short, long)]
        query: Option<String>,
        #[arg(long, alias = "all")]
        include_system: bool,
    },
    /// Best-effort read-only foreground launcher/app icon layout from Accessibility tree.
    Icons,
    /// Capture screen PNG + @e1..@eN elements (AX / Vision / OCR) + optional Cobalt SoM / grid.
    Observe(ObserveArgs),
    /// Shortcut for `observe`.
    Snapshot(ObserveArgs),
    /// Shortcut for `observe --elements none`.
    Screenshot {
        output_pos: Option<String>,
        #[arg(short, long)]
        output: Option<String>,
    },
    /// Read normalized Android Accessibility tree (embedded MIT helper DEX -> uiautomator).
    Read {
        #[arg(long, alias = "app")]
        app_only: bool,
        #[arg(long)]
        interactive: bool,
        #[arg(long, alias = "all")]
        include_empty: bool,
        #[arg(long)]
        raw: bool,
        #[arg(long)]
        max_elements: Option<usize>,
    },
    /// Parity alias for `read`.
    Ax {
        #[arg(long)]
        interactive: bool,
        #[arg(long)]
        max_elements: Option<usize>,
    },
    /// Find Android Accessibility nodes matching a cross-platform selector DSL query.
    Find {
        selector: String,
        #[arg(long, alias = "all")]
        include_empty: bool,
        #[arg(long)]
        limit: Option<usize>,
        #[arg(long)]
        unique: bool,
    },
    /// Pull a remote Android file to a local 0600 path (read-only).
    Pull {
        remote_path: String,
        local_path: PathBuf,
        #[arg(long)]
        overwrite: bool,
    },
    /// Push a local file onto Android under a safe remote directory (--allow-control).
    Push {
        local_path: String,
        remote_path: String,
    },
    /// Execute a generic policy-checked Android action (--allow-control).
    Act {
        action: String,
        #[arg(long)]
        x: Option<f64>,
        #[arg(long)]
        y: Option<f64>,
        #[arg(long)]
        x2: Option<f64>,
        #[arg(long)]
        y2: Option<f64>,
        #[arg(long, default_value = "pixel")]
        coord_space: String,
        #[arg(long, name = "ref")]
        element_ref: Option<String>,
        #[arg(long)]
        selector: Option<String>,
        #[arg(long)]
        label: Option<String>,
        #[arg(long)]
        text: Option<String>,
        #[arg(long)]
        direction: Option<String>,
        #[arg(long)]
        key: Option<String>,
        #[arg(long)]
        button: Option<String>,
        #[arg(long)]
        package: Option<String>,
        #[arg(long)]
        uri: Option<String>,
        #[arg(long)]
        observation_id: Option<String>,
        #[arg(long)]
        confirm_risky: bool,
        #[arg(long)]
        call_guard: bool,
        #[arg(long)]
        banner_guard: bool,
        #[arg(long)]
        observe_after: bool,
        #[arg(long)]
        som: bool,
    },
    /// Find a described element with the grounding model (default local UI-Venus 2B; see --grounding-model): `locate "파란색 확인 버튼"` (read-only).
    Locate { instruction: String },
    /// Manage the local UI-Venus model server or list grounding models: serve | status | stop | models.
    Grounding {
        #[arg(default_value = "status")]
        action: String,
    },
    /// Set up: `phone` (interactive debugging connection guide) | `claude` | `codex` | `antigravity` | `all` (agent harness wiring).
    Setup {
        #[arg(default_value = "phone")]
        target: String,
        /// Skip the phone connection part when setting up an agent harness.
        #[arg(long)]
        no_phone: bool,
        /// Print what would be done without changing any agent configuration.
        #[arg(long)]
        dry_run: bool,
    },
    /// May an agent act on the phone now? Lock/screen/device/pause blockers with the one human action; charging/stay-awake/port/daemon warnings.
    Ready {
        /// Also check the grounding model server (locate / tap --find).
        #[arg(long)]
        grounding: bool,
    },
    /// Keep the screen on while charging: on | off | status (writes a global setting with --allow-control).
    StayAwake {
        #[arg(default_value = "status")]
        mode: String,
    },
    /// Show the active safety policy: control state, blocked apps / URI schemes, risky label words.
    Policy,
    /// Show the last N entries of the private audit log (typed text is already redacted).
    Audit {
        #[arg(long, default_value_t = 20)]
        tail: usize,
    },
    /// Tap coordinates (`x y`), `@eN` ref, AX selector, or `--find "설명"` via UI-Venus (--allow-control).
    Tap {
        #[arg(required_unless_present = "find")]
        targets: Vec<String>,
        /// Natural-language description located with UI-Venus (also passed to the risky-label gate).
        #[arg(long)]
        find: Option<String>,
        #[arg(long, default_value = "pixel")]
        coord_space: String,
        #[arg(long)]
        long: bool,
        #[arg(long)]
        double: bool,
        #[arg(long)]
        observation_id: Option<String>,
        #[arg(long)]
        confirm_risky: bool,
        #[arg(long)]
        call_guard: bool,
        #[arg(long)]
        banner_guard: bool,
        /// Return right after the tap (default: wait up to 2.5 s for the screen to change and return it).
        #[arg(long)]
        no_wait: bool,
        #[arg(long)]
        observe_after: bool,
        #[arg(long)]
        som: bool,
    },
    /// Swipe by direction (up|down|left|right|back|home_bar) or `x1 y1 x2 y2` (--allow-control).
    Swipe {
        #[arg(required = true)]
        swipe_args: Vec<String>,
        #[arg(long, default_value = "pixel")]
        coord_space: String,
        #[arg(long, default_value_t = 0.35)]
        duration: f64,
        #[arg(long)]
        observe_after: bool,
    },
    /// Scroll up/down/left/right, optionally `--until <selector>` (--allow-control).
    Scroll {
        #[arg(default_value = "down")]
        direction: String,
        #[arg(long)]
        until: Option<String>,
        #[arg(long, default_value_t = 8)]
        max: usize,
        #[arg(long)]
        observe_after: bool,
    },
    /// IME-safe Korean/Unicode text entry with clipboard save/restore (--allow-control).
    Type {
        text: String,
        #[arg(long, default_value = "auto")]
        type_method: String,
        #[arg(long)]
        clear: bool,
        #[arg(long)]
        submit: bool,
        #[arg(long)]
        verify: bool,
        #[arg(long)]
        observe_after: bool,
    },
    /// Tap a target (`@eN` or selector) and type Korean/Unicode text (--allow-control).
    Fill {
        target: String,
        text: String,
        #[arg(long, default_value = "auto")]
        type_method: String,
        #[arg(long)]
        clear: bool,
        #[arg(long)]
        submit: bool,
        #[arg(long)]
        verify: bool,
        #[arg(long)]
        confirm_risky: bool,
        #[arg(long)]
        observe_after: bool,
    },
    /// Send a named key or modifier combo (enter, backspace, ctrl+a, ...) (--allow-control).
    Key {
        key: String,
        #[arg(long, default_value_t = 1)]
        count: u32,
        #[arg(long, default_value_t = 0.03)]
        hold: f64,
        #[arg(long)]
        observe_after: bool,
    },
    /// Press a hardware/navigation button (--allow-control).
    Button {
        button: String,
        #[arg(long, default_value_t = 0.04)]
        hold: f64,
    },
    /// Press Android Home button (--allow-control).
    Home,
    /// Press Android Back button (--allow-control).
    Back,
    /// Rotate display orientation (portrait|landscape|left|right) (--allow-control).
    Rotate { direction: String },
    /// Launch an Android package, activity component, or URI (--allow-control).
    #[command(alias = "open")]
    Launch {
        package: Option<String>,
        #[arg(long)]
        uri: Option<String>,
        #[arg(long)]
        component: Option<String>,
        #[arg(long, alias = "restart")]
        kill_existing: bool,
        #[arg(long)]
        confirm_risky: bool,
        #[arg(long)]
        observe_after: bool,
    },
    /// Force-stop an Android package (--allow-control).
    Terminate {
        package: String,
        #[arg(long)]
        confirm_risky: bool,
    },
    /// Execute a JSON batch of steps (halts immediately on outcome=='unknown').
    Batch {
        #[arg(long)]
        file: Option<PathBuf>,
        #[arg(long)]
        steps: Option<String>,
        #[arg(long)]
        args: Option<String>,
        #[arg(long)]
        continue_on_error: bool,
        #[arg(long)]
        observe_after: bool,
        #[arg(long)]
        som: bool,
    },
    /// Poll until text/selector/screen-change postcondition matches or timeout expires (exit 4).
    Wait {
        #[arg(long)]
        text: Option<String>,
        #[arg(long)]
        gone_text: Option<String>,
        #[arg(long)]
        selector: Option<String>,
        #[arg(long)]
        screen_changed: bool,
        #[arg(long, default_value_t = 15.0)]
        timeout: f64,
        #[arg(long, default_value_t = 0.4)]
        interval: f64,
    },
    /// Hand off Keyguard/BiometricPrompt/FLAG_SECURE screen to human owner and wait for completion.
    WaitAuth {
        #[arg(long)]
        until_unlocked: bool,
        #[arg(long, default_value_t = 120.0)]
        timeout: f64,
        #[arg(long, default_value_t = 0.6)]
        interval: f64,
        #[arg(long, default_value_t = 1.0)]
        settle: f64,
    },
    /// Zero-screenshot readiness wait (control_lock free, unlocked, unpaused, outside sensitive apps).
    WaitReady {
        #[arg(long)]
        gone_package: Option<String>,
        #[arg(long)]
        auto_acquire: bool,
        #[arg(long)]
        owner: Option<String>,
        #[arg(long)]
        reason: Option<String>,
        #[arg(long)]
        ttl: Option<u64>,
        #[arg(long, default_value_t = 300.0)]
        timeout: f64,
        #[arg(long, default_value_t = 0.5)]
        interval: f64,
    },
    /// Pause AI mutations for human takeover.
    Pause {
        #[arg(long)]
        reason: Option<String>,
        /// Emergency stop: also stop screen recording, restore stay-awake, and require a fresh read/observe after resume.
        #[arg(long)]
        emergency: bool,
    },
    /// Resume AI control (local operator terminal ONLY; never exposed over MCP).
    Resume,
    /// Acquire, inspect, release, or FIFO-wait for exclusive multi-worker control lock.
    Lock {
        #[arg(default_value = "status")]
        operation: String,
        #[arg(long)]
        owner: Option<String>,
        #[arg(long)]
        reason: Option<String>,
        #[arg(long)]
        ttl: Option<u64>,
        #[arg(long)]
        auto_acquire: bool,
        #[arg(long)]
        end_keep_awake: bool,
        #[arg(long, default_value_t = 300.0)]
        timeout: f64,
    },
    /// Manage the persistent cross-platform daemon (0600 Unix socket / Windows Named Pipe).
    Daemon {
        #[arg(default_value = "status")]
        action: String,
        #[arg(long)]
        socket: Option<PathBuf>,
    },
    /// Run embedded QuickJS Code Mode script (`android.*` / `phone.*` SDK).
    Script {
        #[arg(long)]
        code: Option<String>,
        /// Run a workflow file (e.g. workflows/youtube-search.js).
        #[arg(long)]
        file: Option<PathBuf>,
        /// Run --code/--file and, if the result is verified:true, save it into the vault (~/.config/agent-galaxy/workflows/<NAME>.js).
        #[arg(long)]
        save: Option<String>,
        #[arg(long)]
        name: Option<String>,
        #[arg(long)]
        list: bool,
        #[arg(long)]
        show: Option<String>,
        #[arg(long)]
        args: Option<String>,
        #[arg(long, default_value_t = 30.0)]
        timeout: f64,
    },
    /// Pair Android 11+ Wireless Debugging (`adb pair <ip>:<port> <code>`).
    PairWifi {
        host_port: String,
        pairing_code: String,
    },
    /// Wireless ADB endpoints: list | connect <ip:port> | keep [port] (fixed TCP port until reboot) | restore (reconnect a saved endpoint that is listening) | disconnect | remove.
    Connect {
        #[arg(default_value = "list")]
        action: String,
        target: Option<String>,
    },
    /// Inspect or switch Android Do Not Disturb.
    Dnd {
        #[arg(default_value = "status")]
        action: String,
    },
    /// Capture and cursor-read Android system logcat.
    Logcat {
        #[arg(default_value = "status")]
        action: String,
        #[arg(long)]
        pid: Option<u32>,
        #[arg(long)]
        tag: Vec<String>,
        #[arg(long)]
        level: Option<String>,
        #[arg(long)]
        grep: Option<String>,
        #[arg(long, default_value_t = 0)]
        after: u64,
        #[arg(long, default_value_t = 200)]
        max: usize,
        #[arg(short, long)]
        output: Option<String>,
    },
    /// Record Android screen to an owner-only 0600 MP4 file.
    Record {
        #[arg(default_value = "status")]
        action: String,
        #[arg(short, long)]
        output: Option<String>,
        #[arg(long, default_value_t = 180.0)]
        max_seconds: f64,
    },
    /// Collect a secret-redacted 0600 diagnostic JSON bundle.
    Diagnose {
        #[arg(long)]
        device: bool,
        #[arg(short, long)]
        output: Option<String>,
    },
    /// Launch the MCP JSON-RPC 2.0 server (stdio or hardened loopback --http).
    Mcp {
        #[arg(long, default_value = "android_")]
        tool_prefix: String,
        #[arg(long)]
        tools: Option<String>,
        #[arg(long, default_value = "gemini")]
        schema_profile: String,
        #[arg(long)]
        http: bool,
        #[arg(long, default_value = "127.0.0.1")]
        host: String,
        #[arg(long, default_value_t = 8765)]
        port: u16,
    },
}

fn parse_region(raw: &str) -> CoreResult<RegionCrop> {
    let nums: Vec<u32> = raw
        .split(',')
        .map(|s| s.trim().parse::<u32>())
        .collect::<Result<Vec<_>, _>>()
        .map_err(|_| {
            CoreError::coded(
                "INVALID_PARAMS",
                format!("Invalid --region '{raw}' (expected x,y,w,h)"),
            )
        })?;
    if nums.len() != 4 {
        return Err(CoreError::coded(
            "INVALID_PARAMS",
            format!("Invalid --region '{raw}' (expected 4 comma-separated integers x,y,w,h)"),
        ));
    }
    Ok(RegionCrop {
        x: nums[0],
        y: nums[1],
        width: nums[2],
        height: nums[3],
    })
}

fn emit_output(cmd_name: &str, payload: &Value, pretty: bool, human: bool, lang: &str) {
    if human {
        println!("{}", format_human(cmd_name, payload, lang));
    } else if pretty {
        println!(
            "{}",
            serde_json::to_string_pretty(payload).unwrap_or_else(|_| "{}".into())
        );
    } else {
        println!(
            "{}",
            serde_json::to_string(payload).unwrap_or_else(|_| "{}".into())
        );
    }
}

#[tokio::main]
async fn main() {
    tracing_subscriber::fmt()
        .with_env_filter(tracing_subscriber::EnvFilter::from_default_env())
        .with_writer(std::io::stderr)
        .init();

    let cli = Cli::parse();
    if let Some(m) = cli.grounding_model.as_deref() {
        agent_galaxy_core::grounding::set_model_override(m);
    }
    let exit_code = run_cli(cli).await;
    std::process::exit(exit_code);
}

async fn run_cli(cli: Cli) -> i32 {
    let cmd_name = match &cli.command {
        Commands::Status => "status",
        Commands::Observe(_) | Commands::Snapshot(_) => "observe",
        Commands::Doctor { .. } => "doctor",
        _ => "command",
    };

    // Fast path for `schema` (zero device I/O)
    if let Commands::Schema {
        ref tool_prefix,
        ref schema_profile,
    } = cli.command
    {
        match SchemaProfile::parse(schema_profile) {
            Ok(profile) => {
                let tools =
                    build_tool_definitions_for_profile(tool_prefix, cli.allow_control, profile);
                let violations = validate_catalog(&tools, profile);
                let payload = json!({
                    "ok": violations.is_empty(),
                    "outcome": "done",
                    "version": env!("CARGO_PKG_VERSION"),
                    "tool_prefix": tool_prefix,
                    "schema_profile": profile.as_str(),
                    "tool_count": tools.len(),
                    "violations": violations,
                    "tools": tools,
                });
                emit_output("schema", &payload, cli.pretty, cli.human, &cli.lang);
                return if violations.is_empty() {
                    EXIT_OK
                } else {
                    EXIT_FAILED
                };
            }
            Err(msg) => {
                let err = CoreError::coded("INVALID_PARAMS", msg);
                emit_output(
                    "schema",
                    &err.to_json_envelope(),
                    cli.pretty,
                    cli.human,
                    &cli.lang,
                );
                return err.exit_code();
            }
        }
    }

    let rt_dir = resolve_runtime_dir(cli.runtime_dir.as_deref());
    let sess_key = resolve_session_key(cli.session.as_deref());

    // Handle `daemon` lifecycle directly
    if let Commands::Daemon {
        ref action,
        ref socket,
    } = cli.command
    {
        let ep = socket
            .clone()
            .unwrap_or_else(|| default_ipc_endpoint(Some(&rt_dir)));
        let act = action.trim().to_ascii_lowercase();
        let res: CoreResult<Value> = match act.as_str() {
            "status" => {
                if daemon_is_alive(&ep).await {
                    call_ipc(&ep, "daemon_status", json!({})).await
                } else {
                    Ok(
                        json!({ "ok": true, "running": false, "daemon": "stopped", "socket": ep.display().to_string() }),
                    )
                }
            }
            "sleep" => {
                if daemon_is_alive(&ep).await {
                    call_ipc(&ep, "daemon_sleep", json!({})).await
                } else {
                    Ok(json!({ "ok": true, "running": false, "slept": false }))
                }
            }
            "stop" => {
                if daemon_is_alive(&ep).await {
                    call_ipc(&ep, "daemon_stop", json!({})).await
                } else {
                    Ok(json!({ "ok": true, "running": false, "stopped": false }))
                }
            }
            "start" => {
                let client = build_client(&cli, &rt_dir);
                client.mark_resident();
                // A fresh daemon owns no helpers yet: clear helpers left by a client that died without `quit`.
                if !cli.mock {
                    client.reap_orphan_helpers(cli.serial.as_deref()).await;
                }
                let disp: Arc<dyn RpcDispatcher> = client.clone();
                if let Err(err) = serve_ipc(ep.clone(), disp).await {
                    Err(err)
                } else {
                    client.sleep_session().await;
                    Ok(
                        json!({ "ok": true, "daemon": "stopped", "socket": ep.display().to_string() }),
                    )
                }
            }
            other => Err(CoreError::coded(
                "INVALID_PARAMS",
                format!("Unsupported daemon action '{other}' (expected start|status|sleep|stop)."),
            )),
        };
        return finish_result("daemon", res, &cli);
    }

    // Handle `mcp` directly
    if let Commands::Mcp {
        ref tool_prefix,
        ref tools,
        ref schema_profile,
        http,
        ref host,
        port,
    } = cli.command
    {
        let profile = match SchemaProfile::parse(schema_profile) {
            Ok(p) => p,
            Err(m) => {
                emit_output(
                    "mcp",
                    &CoreError::coded("INVALID_PARAMS", m).to_json_envelope(),
                    cli.pretty,
                    cli.human,
                    &cli.lang,
                );
                return EXIT_FAILED;
            }
        };
        let client = build_client(&cli, &rt_dir);
        let filter: Option<Vec<String>> = tools.as_ref().map(|s| {
            s.split(',')
                .map(|p| p.trim().to_string())
                .filter(|p| !p.is_empty())
                .collect()
        });
        let srv = Arc::new(McpServer::new(
            client,
            tool_prefix.clone(),
            filter.as_deref(),
            profile,
        ));
        let res = if http {
            serve_http_mcp(srv, host, port).await
        } else {
            srv.run_stdio().await.map_err(CoreError::Io)
        };
        return match res {
            Ok(()) => EXIT_OK,
            Err(err) => {
                emit_output(
                    "mcp",
                    &err.to_json_envelope(),
                    cli.pretty,
                    cli.human,
                    &cli.lang,
                );
                err.exit_code()
            }
        };
    }

    // Automatic CLI -> running daemon IPC routing for stateful commands (unless --no-daemon or --mock)
    if !cli.no_daemon && !cli.mock {
        let ep = default_ipc_endpoint(Some(&rt_dir));
        let is_stateful = matches!(
            cli.command,
            Commands::Pause { .. }
                | Commands::Resume
                | Commands::Record { .. }
                | Commands::Logcat { .. }
        );
        if is_stateful {
            if daemon_is_alive(&ep).await {
                let (method, params) = match &cli.command {
                    Commands::Pause { reason, emergency } => ("pause", json!({ "reason": reason, "emergency": emergency })),
                    Commands::Resume => ("resume", json!({ "operator_cli": true })),
                    Commands::Record {
                        action,
                        output,
                        max_seconds,
                    } => (
                        "record",
                        json!({ "action": action, "serial": cli.serial, "output_path": output, "max_seconds": max_seconds }),
                    ),
                    Commands::Logcat {
                        action,
                        pid,
                        tag,
                        level,
                        grep,
                        after,
                        max,
                        output,
                    } => (
                        "logcat",
                        json!({
                            "action": action,
                            "serial": cli.serial,
                            "pid": pid,
                            "tags": tag,
                            "level": level,
                            "grep": grep,
                            "after": after,
                            "max": max,
                            "output_path": output,
                        }),
                    ),
                    _ => unreachable!(),
                };
                let res = call_ipc(&ep, method, params).await;
                return finish_result(cmd_name, res, &cli);
            }
            if matches!(
                &cli.command,
                Commands::Record { action, .. } if action.eq_ignore_ascii_case("start")
            ) || matches!(
                &cli.command,
                Commands::Logcat { action, .. } if action.eq_ignore_ascii_case("start")
            ) {
                let err = CoreError::with_hint(
                    "DAEMON_REQUIRED",
                    "`record/logcat start` requires a resident daemon process so capture stays alive between CLI invocations.",
                    "Run `agent-galaxy daemon start` first, or use the MCP server / AndroidClient API.",
                );
                emit_output(
                    cmd_name,
                    &err.to_json_envelope(),
                    cli.pretty,
                    cli.human,
                    &cli.lang,
                );
                return EXIT_FAILED;
            }
        }
    }

    let client = build_client(&cli, &rt_dir);
    // Reuse (or start) a daemon so the helper session stays warm across CLI calls.
    if !cli.no_daemon && !cli.mock {
        let ep = default_ipc_endpoint(Some(&rt_dir));
        if let Some(ep) = ensure_daemon(&cli, &ep).await {
            client.set_remote(Some(ep));
        }
    }
    let res = dispatch_command(Arc::clone(&client), &cli, sess_key.as_deref()).await;
    client.sleep_session().await;
    finish_result(cmd_name, res, &cli)
}

fn build_client(cli: &Cli, rt_dir: &Path) -> Arc<AndroidClient> {
    Arc::new(if cli.mock {
        AndroidClient::mock(
            cli.allow_control,
            cli.strict_block,
            cli.dry_run,
            cli.lock_package.clone(),
            Some(rt_dir),
        )
    } else {
        AndroidClient::adb(
            cli.serial.clone(),
            cli.allow_control,
            cli.strict_block,
            cli.dry_run,
            cli.lock_package.clone(),
            Some(rt_dir),
        )
    })
}

fn finish_result(cmd_name: &str, res: CoreResult<Value>, cli: &Cli) -> i32 {
    match res {
        Ok(payload) => {
            emit_output(cmd_name, &payload, cli.pretty, cli.human, &cli.lang);
            if payload.get("ok").and_then(Value::as_bool) == Some(false) {
                match payload.get("error").and_then(Value::as_str) {
                    Some("WAIT_TIMEOUT") | Some("LOCK_WAIT_TIMEOUT") => EXIT_WAIT_TIMEOUT,
                    Some("CONTROL_DISABLED")
                    | Some("PAUSED_BY_HUMAN")
                    | Some("BLOCKED_SENSITIVE_APP")
                    | Some("OUT_OF_SCOPE_APP")
                    | Some("BLOCKED_URI_SCHEME")
                    | Some("OPERATOR_ONLY") => EXIT_POLICY,
                    _ => EXIT_FAILED,
                }
            } else {
                EXIT_OK
            }
        }
        Err(err) => {
            emit_output(
                cmd_name,
                &err.to_json_envelope(),
                cli.pretty,
                cli.human,
                &cli.lang,
            );
            err.exit_code()
        }
    }
}

async fn dispatch_command(
    client: Arc<AndroidClient>,
    cli: &Cli,
    session_key: Option<&str>,
) -> CoreResult<Value> {
    let serial = cli.serial.as_deref();
    match &cli.command {
        Commands::Doctor { device } => client.doctor(*device, serial).await,
        Commands::Capabilities => Ok(client.capabilities().await),
        Commands::Devices { mdns } => client.devices(*mdns).await,
        Commands::Status => client.status(serial, session_key).await,
        Commands::Apps {
            query,
            include_system,
        } => client.apps(serial, query.as_deref(), *include_system).await,
        Commands::Icons => client.icons(serial).await,
        Commands::Observe(a) | Commands::Snapshot(a) => {
            let region = match a.region.as_deref() {
                Some(r) => Some(parse_region(r)?),
                None => None,
            };
            let (obs, _) = client
                .observe(&ObserveOptions {
                    serial: cli.serial.clone(),
                    output_path: a.output.clone(),
                    elements_mode: Some(a.elements.clone()),
                    ocr_lang: Some(a.ocr_lang.clone()),
                    max_dim: a.max_dim,
                    region,
                    grid: a.grid,
                    grid_step: Some(a.grid_step),
                    som: a.som,
                    wait_stable: a.wait_stable,
                    stable_timeout: Some(a.stable_timeout),
                    stable_settle: Some(a.stable_settle),
                    include_diff: !a.no_diff,
                    include_image: false,
                    include_base64: a.base64,
                    prefer_png: a.png,
                    ..Default::default()
                })
                .await?;
            Ok(obs)
        }
        Commands::Screenshot { output_pos, output } => {
            let (obs, _) = client
                .observe(&ObserveOptions {
                    serial: cli.serial.clone(),
                    output_path: output.clone().or_else(|| output_pos.clone()),
                    elements_mode: Some("none".into()),
                    ..Default::default()
                })
                .await?;
            Ok(obs)
        }
        Commands::Read {
            app_only,
            interactive,
            include_empty,
            raw,
            max_elements,
        } => {
            client
                .read(
                    serial,
                    *app_only,
                    *interactive,
                    *include_empty,
                    *raw,
                    *max_elements,
                )
                .await
        }
        Commands::Ax {
            interactive,
            max_elements,
        } => {
            client
                .read(serial, false, *interactive, false, false, *max_elements)
                .await
        }
        Commands::Find {
            selector,
            include_empty,
            limit,
            unique,
        } => {
            client
                .find(
                    &Value::String(selector.clone()),
                    serial,
                    *include_empty,
                    *limit,
                    *unique,
                )
                .await
        }
        Commands::Pull {
            remote_path,
            local_path,
            overwrite,
        } => {
            client
                .pull(remote_path, local_path, serial, *overwrite)
                .await
        }
        Commands::Push {
            local_path,
            remote_path,
        } => {
            client
                .act(&AndroidAction {
                    action: "push_file".into(),
                    serial: cli.serial.clone(),
                    local_path: Some(local_path.clone()),
                    remote_path: Some(remote_path.clone()),
                    session_key: session_key.map(ToString::to_string),
                    ..Default::default()
                })
                .await
        }
        Commands::Act {
            action,
            x,
            y,
            x2,
            y2,
            coord_space,
            element_ref,
            selector,
            label,
            text,
            direction,
            key,
            button,
            package,
            uri,
            observation_id,
            confirm_risky,
            call_guard,
            banner_guard,
            observe_after,
            som,
        } => {
            client
                .act(&AndroidAction {
                    action: action.clone(),
                    serial: cli.serial.clone(),
                    x: *x,
                    y: *y,
                    x2: *x2,
                    y2: *y2,
                    coord_space: Some(coord_space.clone()),
                    element_ref: element_ref.clone(),
                    selector: selector.clone().map(Value::String),
                    label: label.clone(),
                    text: text.clone(),
                    direction: direction.clone(),
                    key: key.clone(),
                    button: button.clone(),
                    package: package.clone(),
                    uri: uri.clone(),
                    observation_id: observation_id.clone(),
                    confirm_risky: *confirm_risky,
                    call_guard: *call_guard,
                    banner_guard: *banner_guard,
                    observe_after: *observe_after,
                    som: *som,
                    session_key: session_key.map(ToString::to_string),
                    ..Default::default()
                })
                .await
        }
        Commands::Locate { instruction } => locate_cmd(&client, cli, instruction).await,
        Commands::Grounding { action } => grounding_cmd(cli, action).await,
        Commands::Setup { target, no_phone, dry_run } => match target.as_str() {
            "phone" => setup_phone_cmd(&client).await,
            other => setup_harness_cmd(&client, other, *no_phone, *dry_run).await,
        },
        Commands::Ready { grounding } => client.ready(cli.serial.as_deref(), *grounding).await,
        Commands::StayAwake { mode } => stay_awake_cmd(&client, cli, mode).await,
        Commands::Policy => {
            use agent_galaxy_core::policy::{DEFAULT_BLOCKED_URI_SCHEMES, RISKY_LABEL_KEYWORDS};
            let p = client.policy();
            Ok(json!({
                "ok": true,
                "outcome": "done",
                "allow_control": p.allow_control,
                "strict_block": p.strict_block,
                "paused": p.is_paused(),
                "blocked_package_prefixes": p.blocked_prefixes,
                "blocked_uri_schemes": DEFAULT_BLOCKED_URI_SCHEMES,
                "risky_label_keywords": RISKY_LABEL_KEYWORDS,
                "notes": [
                    "Blocked apps and risky labels need --confirm-risky with explicit owner approval; --strict-block makes apps non-overridable.",
                    "resume is terminal-only and never exposed over MCP.",
                ],
            }))
        }
        Commands::Audit { tail } => {
            let path = client.runtime_dir().join("audit.jsonl");
            let text = std::fs::read_to_string(&path).unwrap_or_default();
            let lines: Vec<Value> = text
                .lines()
                .rev()
                .take(*tail)
                .filter_map(|l| serde_json::from_str(l).ok())
                .collect::<Vec<_>>()
                .into_iter()
                .rev()
                .collect();
            Ok(json!({"ok": true, "outcome": "done", "path": path.display().to_string(), "count": lines.len(), "entries": lines}))
        }
        Commands::Tap {
            targets,
            find,
            coord_space,
            long,
            double,
            observation_id,
            confirm_risky,
            call_guard,
            banner_guard,
            observe_after,
            no_wait,
            som,
        } => {
            let mut act = AndroidAction {
                action: if *double {
                    "double_tap".into()
                } else if *long {
                    "long_press".into()
                } else {
                    "tap".into()
                },
                serial: cli.serial.clone(),
                coord_space: Some(coord_space.clone()),
                observation_id: observation_id.clone(),
                confirm_risky: *confirm_risky,
                call_guard: *call_guard,
                banner_guard: *banner_guard,
                observe_after: *observe_after,
                no_wait: *no_wait,
                som: *som,
                session_key: session_key.map(ToString::to_string),
                ..Default::default()
            };
            if let Some(desc) = find {
                let loc = locate_cmd(&client, cli, desc).await?;
                act.x = loc["x"].as_f64();
                act.y = loc["y"].as_f64();
                act.coord_space = Some("pixel".into());
                // Risky-label gate sees the description AND the control actually under the point.
                act.label = Some(agent_galaxy_core::grounding::gate_label(desc, &loc));
                let mut res = client.act(&act).await?;
                if let Value::Object(ref mut m) = res {
                    m.insert("find".into(), json!(desc));
                    m.insert("grounding".into(), loc);
                }
                return Ok(res);
            }
            if targets.len() == 2 {
                if let (Ok(x), Ok(y)) = (targets[0].parse::<f64>(), targets[1].parse::<f64>()) {
                    act.x = Some(x);
                    act.y = Some(y);
                } else {
                    act.selector = Some(Value::String(targets.join(" ")));
                }
            } else if targets[0].starts_with("@e") {
                act.element_ref = Some(targets[0].clone());
            } else {
                act.selector = Some(Value::String(targets.join(" ")));
            }
            client.act(&act).await
        }
        Commands::Swipe {
            swipe_args,
            coord_space,
            duration,
            observe_after,
        } => {
            let mut act = AndroidAction {
                action: "swipe".into(),
                serial: cli.serial.clone(),
                coord_space: Some(coord_space.clone()),
                duration: Some(*duration),
                observe_after: *observe_after,
                session_key: session_key.map(ToString::to_string),
                ..Default::default()
            };
            if swipe_args.len() == 4 {
                act.x = swipe_args[0].parse().ok();
                act.y = swipe_args[1].parse().ok();
                act.x2 = swipe_args[2].parse().ok();
                act.y2 = swipe_args[3].parse().ok();
            } else {
                act.direction = Some(swipe_args[0].clone());
            }
            client.act(&act).await
        }
        Commands::Scroll {
            direction,
            until,
            max,
            observe_after,
        } => {
            client
                .act(&AndroidAction {
                    action: "scroll".into(),
                    serial: cli.serial.clone(),
                    direction: Some(direction.clone()),
                    until: until.clone().map(Value::String),
                    max_steps: Some(*max),
                    observe_after: *observe_after,
                    session_key: session_key.map(ToString::to_string),
                    ..Default::default()
                })
                .await
        }
        Commands::Type {
            text,
            type_method,
            clear,
            submit,
            verify,
            observe_after,
        } => {
            client
                .act(&AndroidAction {
                    action: "type_text".into(),
                    serial: cli.serial.clone(),
                    text: Some(text.clone()),
                    type_method: Some(type_method.clone()),
                    clear: *clear,
                    submit: *submit,
                    verify: *verify,
                    observe_after: *observe_after,
                    session_key: session_key.map(ToString::to_string),
                    ..Default::default()
                })
                .await
        }
        Commands::Fill {
            target,
            text,
            type_method,
            clear,
            submit,
            verify,
            confirm_risky,
            observe_after,
        } => {
            let mut act = AndroidAction {
                action: "fill".into(),
                serial: cli.serial.clone(),
                text: Some(text.clone()),
                type_method: Some(type_method.clone()),
                clear: *clear,
                submit: *submit,
                verify: *verify,
                confirm_risky: *confirm_risky,
                observe_after: *observe_after,
                session_key: session_key.map(ToString::to_string),
                ..Default::default()
            };
            if target.starts_with("@e") {
                act.element_ref = Some(target.clone());
            } else {
                act.selector = Some(Value::String(target.clone()));
            }
            client.act(&act).await
        }
        Commands::Key {
            key,
            count,
            hold,
            observe_after,
        } => {
            client
                .act(&AndroidAction {
                    action: "press_key".into(),
                    serial: cli.serial.clone(),
                    key: Some(key.clone()),
                    count: Some(*count),
                    hold: Some(*hold),
                    observe_after: *observe_after,
                    session_key: session_key.map(ToString::to_string),
                    ..Default::default()
                })
                .await
        }
        Commands::Button { button, hold } => {
            client
                .act(&AndroidAction {
                    action: "press_button".into(),
                    serial: cli.serial.clone(),
                    button: Some(button.clone()),
                    hold: Some(*hold),
                    session_key: session_key.map(ToString::to_string),
                    ..Default::default()
                })
                .await
        }
        Commands::Home => {
            client
                .act(&AndroidAction {
                    action: "home".into(),
                    serial: cli.serial.clone(),
                    session_key: session_key.map(ToString::to_string),
                    ..Default::default()
                })
                .await
        }
        Commands::Back => {
            client
                .act(&AndroidAction {
                    action: "back".into(),
                    serial: cli.serial.clone(),
                    session_key: session_key.map(ToString::to_string),
                    ..Default::default()
                })
                .await
        }
        Commands::Rotate { direction } => {
            client
                .act(&AndroidAction {
                    action: "rotate".into(),
                    serial: cli.serial.clone(),
                    direction: Some(direction.clone()),
                    session_key: session_key.map(ToString::to_string),
                    ..Default::default()
                })
                .await
        }
        Commands::Launch {
            package,
            uri,
            component,
            kill_existing,
            confirm_risky,
            observe_after,
        } => {
            client
                .act(&AndroidAction {
                    action: "launch_app".into(),
                    serial: cli.serial.clone(),
                    package: package.clone(),
                    uri: uri.clone(),
                    component: component.clone(),
                    kill_existing: *kill_existing,
                    confirm_risky: *confirm_risky,
                    observe_after: *observe_after,
                    session_key: session_key.map(ToString::to_string),
                    ..Default::default()
                })
                .await
        }
        Commands::Terminate {
            package,
            confirm_risky,
        } => {
            client
                .act(&AndroidAction {
                    action: "terminate_app".into(),
                    serial: cli.serial.clone(),
                    package: Some(package.clone()),
                    confirm_risky: *confirm_risky,
                    session_key: session_key.map(ToString::to_string),
                    ..Default::default()
                })
                .await
        }
        Commands::Batch {
            file,
            steps,
            args,
            continue_on_error,
            observe_after,
            som,
        } => {
            let raw = if let Some(p) = file {
                std::fs::read_to_string(p)?
            } else if let Some(s) = steps {
                s.clone()
            } else {
                return Err(CoreError::coded(
                    "INVALID_PARAMS",
                    "batch requires --file <path> or --steps <json>.",
                ));
            };
            let parsed_steps: Vec<Value> = serde_json::from_str(&raw)?;
            let parsed_args: Option<Map<String, Value>> = match args {
                Some(a) => Some(serde_json::from_str(a)?),
                None => None,
            };
            client
                .batch(
                    &parsed_steps,
                    parsed_args.as_ref(),
                    !*continue_on_error,
                    *observe_after,
                    *som,
                    serial,
                    session_key,
                )
                .await
        }
        Commands::Wait {
            text,
            gone_text,
            selector,
            screen_changed,
            timeout,
            interval,
        } => {
            client
                .wait(&WaitOptions {
                    serial: cli.serial.clone(),
                    text: text.clone(),
                    gone_text: gone_text.clone(),
                    selector: selector.clone().map(Value::String),
                    screen_changed: Some(*screen_changed),
                    since_observation_id: None,
                    timeout: Some(*timeout),
                    interval: Some(*interval),
                })
                .await
        }
        Commands::WaitAuth {
            until_unlocked,
            timeout,
            interval,
            settle,
        } => {
            client
                .wait_auth(&WaitAuthOptions {
                    serial: cli.serial.clone(),
                    until_unlocked: *until_unlocked,
                    timeout: Some(*timeout),
                    interval: Some(*interval),
                    settle: Some(*settle),
                })
                .await
        }
        Commands::WaitReady {
            gone_package,
            auto_acquire,
            owner,
            reason,
            ttl,
            timeout,
            interval,
        } => {
            client
                .wait_ready(&WaitReadyOptions {
                    serial: cli.serial.clone(),
                    session_key: session_key.map(ToString::to_string),
                    owner: owner.clone(),
                    reason: reason.clone(),
                    ttl: *ttl,
                    wait_lock: true,
                    wait_unlocked: true,
                    wait_unpaused: true,
                    avoid_sensitive_apps: true,
                    gone_package: gone_package.clone(),
                    gone_packages: Vec::new(),
                    auto_acquire: *auto_acquire,
                    timeout: Some(*timeout),
                    interval: Some(*interval),
                })
                .await
        }
        Commands::Pause { reason, emergency } => Ok(if *emergency {
            client.emergency_stop(reason.clone()).await
        } else {
            client.pause(reason.clone())
        }),
        Commands::Resume => client.resume(true),
        Commands::Lock {
            operation,
            owner,
            reason,
            ttl,
            auto_acquire,
            end_keep_awake,
            timeout,
        } => {
            if operation.eq_ignore_ascii_case("wait") {
                let res = client
                    .wait_control_lock(&WaitLockOptions {
                        session_key: session_key.map(ToString::to_string),
                        owner: owner.clone(),
                        reason: reason.clone(),
                        ttl: *ttl,
                        auto_acquire: *auto_acquire,
                        timeout: Some(*timeout),
                        interval: Some(0.5),
                    })
                    .await?;
                Ok(serde_json::to_value(res)?)
            } else {
                let res = client
                    .control_lock_op(
                        operation,
                        session_key,
                        owner.as_deref(),
                        reason.as_deref(),
                        *ttl,
                        *end_keep_awake,
                    )
                    .await?;
                Ok(serde_json::to_value(res)?)
            }
        }
        Commands::Script {
            code,
            file,
            save,
            name,
            list,
            show,
            args,
            timeout,
        } => {
            if *list {
                return Ok(json!({ "ok": true, "scripts": list_scripts() }));
            }
            if let Some(s_name) = show {
                let s = find_script(s_name).ok_or_else(|| {
                    CoreError::coded("SCRIPT_NOT_FOUND", format!("Script '{s_name}' not found."))
                })?;
                return Ok(json!({ "ok": true, "script": s }));
            }
            if save.is_some() && code.is_none() && file.is_none() {
                return Err(CoreError::coded("INVALID_PARAMS", "--save needs --code or --file (it runs them and saves on verified:true)."));
            }
            let src = if let Some(c) = code {
                c.clone()
            } else if let Some(f) = file {
                agent_galaxy_core::load_script_file(f)?
            } else if let Some(n) = name {
                find_script(n)
                    .ok_or_else(|| {
                        CoreError::coded("SCRIPT_NOT_FOUND", format!("Script '{n}' not found."))
                    })?
                    .source
            } else {
                return Err(CoreError::coded(
                    "INVALID_PARAMS",
                    "script requires --code <js>, --file <path>, --name <name>, --list, or --show <name>.",
                ));
            };
            let parsed_args: Map<String, Value> = match args {
                Some(a) => serde_json::from_str(a)?,
                None => Map::new(),
            };
            let mut res = run_script(
                client,
                src.clone(),
                ScriptRunOptions {
                    args: parsed_args,
                    timeout_s: Some(*timeout),
                    memory_mb: Some(64),
                    session_key: session_key.map(ToString::to_string),
                },
            )
            .await?;
            let ran_name = if code.is_none() && file.is_none() { name.as_deref() } else { None };
            res.vault = agent_galaxy_core::vault_after_run_in(
                &agent_galaxy_core::workflows_dir(), save.as_deref(), ran_name, &src, &res);
            Ok(serde_json::to_value(res)?)
        }
        Commands::PairWifi {
            host_port,
            pairing_code,
        } => client.pair_wifi(host_port, pairing_code).await,
        Commands::Connect { action, target } => client.connect_op(action, target.as_deref()).await,
        Commands::Dnd { action } => client.dnd(action, serial, session_key).await,
        Commands::Logcat {
            action,
            pid,
            tag,
            level,
            grep,
            after,
            max,
            output,
        } => {
            let filter = LogcatFilter {
                pid: *pid,
                tags: tag.clone(),
                level: level.clone(),
                grep: grep.clone(),
                after: *after,
                limit: *max,
            };
            client
                .logcat(action, serial, &filter, output.as_deref(), false)
                .await
        }
        Commands::Record {
            action,
            output,
            max_seconds,
        } => {
            client
                .record(action, serial, output.as_deref(), *max_seconds, false)
                .await
        }
        Commands::Diagnose { device, output } => {
            client
                .diagnose(*device, output.as_deref(), serial, false)
                .await
        }
        Commands::Schema { .. } | Commands::Daemon { .. } | Commands::Mcp { .. } => unreachable!(),
    }
}

// ---------------------------------------------------------------- UI-Venus grounding

/// Screenshot -> UI-Venus point -> smallest labeled AX element at it (shared with MCP via core::grounding).
async fn locate_cmd(client: &Arc<AndroidClient>, cli: &Cli, instruction: &str) -> CoreResult<Value> {
    let rt = resolve_runtime_dir(cli.runtime_dir.as_deref());
    agent_galaxy_core::grounding::locate_on_device(client, cli.serial.as_deref(), &rt, instruction).await
}

/// `stay-awake on|off|status` via `svc power stayon` (status is read-only; on/off need --allow-control).
async fn stay_awake_cmd(client: &Arc<AndroidClient>, cli: &Cli, mode: &str) -> CoreResult<Value> {
    let serial = match cli.serial.clone() {
        Some(s) => s,
        None => client.status(None, None).await?["serial"].as_str().unwrap_or_default().to_string(),
    };
    let adb = |args: &[&str]| -> CoreResult<String> {
        let out = std::process::Command::new("adb")
            .args(["-s", &serial, "shell"])
            .args(args)
            .output()
            .map_err(|e| CoreError::coded("ADB_ERROR", e.to_string()))?;
        Ok(String::from_utf8_lossy(&out.stdout).trim().to_string())
    };
    match mode {
        "status" => {}
        "on" | "off" => {
            if !cli.allow_control {
                return Err(CoreError::policy("CONTROL_DISABLED", "stay-awake on/off changes a device setting; pass --allow-control."));
            }
            adb(&["svc", "power", "stayon", if mode == "on" { "true" } else { "false" }])?;
        }
        other => return Err(CoreError::coded("INVALID_PARAMS", format!("mode must be on|off|status, got {other:?}"))),
    }
    let raw = adb(&["settings", "get", "global", "stay_on_while_plugged_in"])?;
    let v = raw.parse::<i64>().unwrap_or(0);
    Ok(json!({"ok": true, "outcome": "done", "serial": serial, "stay_on_while_plugged_in": v, "enabled": v != 0}))
}

/// `grounding serve|status|stop|models` — run `mlx_vlm.server` with UI-Venus in the background (Apple Silicon),
/// or list the selectable grounding models.
async fn grounding_cmd(cli: &Cli, action: &str) -> CoreResult<Value> {
    use agent_galaxy_core::grounding::{current_model, is_cloud, DEFAULT_MODEL, DEFAULT_URL, MODEL_CHOICES, URL_ENV};
    let rt = resolve_runtime_dir(cli.runtime_dir.as_deref());
    let pid_file = rt.join("grounding.pid");
    let url = std::env::var(URL_ENV).unwrap_or_else(|_| DEFAULT_URL.into());
    let selected = current_model();
    let backend = if is_cloud(&selected) { "cloud" } else { "local" };
    // The local server only ever hosts a local model; with a cloud model selected it serves the `fast` default.
    let model = if is_cloud(&selected) { DEFAULT_MODEL.to_string() } else { selected.clone() };
    let port = url.rsplit_once(':').and_then(|(_, p)| p.split('/').next()?.parse::<u16>().ok()).unwrap_or(8391);
    let alive = tokio::net::TcpStream::connect(("127.0.0.1", port)).await.is_ok();
    match action {
        "models" => Ok(json!({
            "ok": true, "outcome": "done", "selected": selected, "backend": backend,
            "recommended": ["fast", "accurate"],
            "choices": MODEL_CHOICES.iter().map(|(name, id, note)| json!({"name": name, "model": id, "note": note})).collect::<Vec<_>>(),
            "usage": "--grounding-model fast|accurate|<model id>  (or AGENT_GALAXY_GROUNDING_MODEL)",
        })),
        "status" => Ok(json!({"ok": true, "outcome": "done", "selected": selected, "backend": backend,
                              "local_server_running": alive, "running": alive, "url": url, "model": model})),
        "stop" => {
            let pid = std::fs::read_to_string(&pid_file).ok().and_then(|s| s.trim().parse::<i32>().ok());
            if let Some(pid) = pid {
                let _ = std::process::Command::new("kill").arg(pid.to_string()).status();
                let _ = std::fs::remove_file(&pid_file);
            }
            Ok(json!({"ok": true, "outcome": "done", "stopped_pid": pid}))
        }
        "serve" => {
            if alive {
                return Ok(json!({"ok": true, "outcome": "done", "running": true, "already": true, "url": url}));
            }
            // Prefer a project venv, else uvx (downloads mlx-vlm once).
            let launcher = std::env::var("AGENT_GALAXY_GROUNDING_CMD").ok();
            let mut cmd = match launcher {
                Some(c) => {
                    let mut c2 = std::process::Command::new("sh");
                    c2.arg("-c").arg(c);
                    c2
                }
                None => {
                    let mut c2 = std::process::Command::new("uvx");
                    c2.args(["--from", "mlx-vlm>=0.8", "mlx_vlm.server", "--model", &model, "--host", "127.0.0.1",
                             "--port", &port.to_string(), "--max-pixels", "1003520"]);
                    c2
                }
            };
            let log = std::fs::File::create(rt.join("grounding.log"))
                .map_err(|e| CoreError::coded("GROUNDING_ERROR", e.to_string()))?;
            let child = cmd
                .stdout(log.try_clone().map_err(|e| CoreError::coded("GROUNDING_ERROR", e.to_string()))?)
                .stderr(log)
                .stdin(std::process::Stdio::null())
                .spawn()
                .map_err(|e| CoreError::coded("GROUNDING_UNAVAILABLE", format!("cannot start model server: {e}")))?;
            let _ = std::fs::write(&pid_file, child.id().to_string());
            for _ in 0..180 {
                tokio::time::sleep(std::time::Duration::from_secs(1)).await;
                if tokio::net::TcpStream::connect(("127.0.0.1", port)).await.is_ok() {
                    return Ok(json!({"ok": true, "outcome": "done", "running": true, "pid": child.id(), "url": url, "model": model}));
                }
            }
            Err(CoreError::coded("GROUNDING_TIMEOUT", format!("model server did not come up; see {}", rt.join("grounding.log").display())))
        }
        other => Err(CoreError::coded("INVALID_PARAMS", format!("grounding action must be serve|status|stop|models, got {other:?}"))),
    }
}

// ---------------------------------------------------------------------------------------------
// `agent-galaxy setup phone` — interactive onboarding (check → tell the human → Enter → re-check).

fn prompt_line(q: &str) -> Option<String> {
    use std::io::Write;
    print!("{q}");
    let _ = std::io::stdout().flush();
    let mut s = String::new();
    match std::io::stdin().read_line(&mut s) {
        Ok(0) | Err(_) => None,
        Ok(_) => Some(s.trim().to_string()),
    }
}

fn print_step(step: &agent_galaxy_core::setup::GuideStep, total: usize) {
    println!("\n[{}/{}] {}", step.n, total, step.title);
    for l in step.on_phone {
        println!("  - {l}");
    }
}

async fn online_serials(client: &Arc<AndroidClient>) -> Vec<String> {
    match client.devices(false).await {
        Ok(v) => v["devices"]
            .as_array()
            .map(|a| {
                a.iter()
                    .filter(|d| d["state"].as_str() == Some("device"))
                    .filter_map(|d| d["serial"].as_str().map(str::to_string))
                    .collect()
            })
            .unwrap_or_default(),
        Err(_) => Vec::new(),
    }
}

/// Wait for the human: Enter re-checks, `q` gives up. Returns false on `q`/EOF.
fn wait_enter(msg: &str) -> bool {
    !matches!(prompt_line(&format!("  {msg} (끝났으면 Enter, 그만두려면 q): ")).as_deref(), None | Some("q") | Some("Q"))
}

async fn setup_phone_cmd(client: &Arc<AndroidClient>) -> CoreResult<Value> {
    use agent_galaxy_core::setup::{StepCheck, final_advice, guide_for, redact_pairing, valid_host_port, valid_pairing_code};
    use std::io::IsTerminal;

    if !std::io::stdin().is_terminal() {
        // Agents cannot answer prompts: hand the steps to the human instead.
        return Ok(json!({
            "ok": false, "error": "NOT_INTERACTIVE",
            "message": "`agent-galaxy setup phone` asks questions; run it in a terminal. Steps for the human:",
            "usb": guide_for("usb"), "wifi": guide_for("wifi"),
        }));
    }
    println!("agent-galaxy 폰 연결 안내 — 화면에 나온 순서대로 폰에서 하고 Enter를 누르세요.");
    let mut transport = String::new();
    if let Some(s) = online_serials(client).await.first() {
        println!("이미 연결된 폰이 있습니다: {s}");
        transport = if s.contains(':') || s.contains("._adb-tls-connect") { "wifi".into() } else { "usb".into() };
    }
    if transport.is_empty() {
        let pick = prompt_line("연결 방식: [1] USB 케이블  [2] 무선(와이파이)  (기본 2): ").unwrap_or_default();
        transport = if pick == "1" { "usb".into() } else { "wifi".into() };
    }
    let steps = guide_for(&transport);
    let total = steps.len();
    let mut paired_code = String::new();
    for step in &steps {
        // Already connected: skip the connection steps, keep fixed port / stay awake / ready.
        let connected = !online_serials(client).await.is_empty();
        if connected && matches!(step.id, "developer_options" | "usb_debugging" | "wireless_debugging" | "pair" | "connect") {
            continue;
        }
        print_step(step, total);
        match step.check {
            StepCheck::None => {
                if !wait_enter("폰에서 위 단계를 마쳤나요?") {
                    return Ok(json!({ "ok": false, "error": "SETUP_ABORTED", "at": step.id }));
                }
            }
            StepCheck::DeviceOnline => loop {
                if !online_serials(client).await.is_empty() {
                    println!("  ✓ 폰이 보입니다.");
                    break;
                }
                if !wait_enter("아직 폰이 안 보입니다. 케이블·USB 디버깅·허용 창을 확인해 주세요.") {
                    return Ok(json!({ "ok": false, "error": "SETUP_ABORTED", "at": step.id }));
                }
            },
            StepCheck::Paired => loop {
                let Some(hp) = prompt_line("  페어링 창의 IP 주소 및 포트 (예: 192.168.0.12:37123): ") else {
                    return Ok(json!({ "ok": false, "error": "SETUP_ABORTED", "at": step.id }));
                };
                if !valid_host_port(&hp) {
                    println!("  형식이 맞지 않습니다. 숫자.숫자.숫자.숫자:포트 로 입력해 주세요.");
                    continue;
                }
                let Some(code) = prompt_line("  Wi-Fi 페어링 코드 6자리: ") else {
                    return Ok(json!({ "ok": false, "error": "SETUP_ABORTED", "at": step.id }));
                };
                if !valid_pairing_code(&code) {
                    println!("  코드는 숫자 6자리입니다.");
                    continue;
                }
                match client.pair_wifi(&hp, &code).await {
                    Ok(_) => {
                        println!("  ✓ 페어링됐습니다.");
                        paired_code = code;
                        break;
                    }
                    Err(e) => {
                        println!("  페어링 실패: {}", redact_pairing(&e.to_string(), &code));
                        println!("  페어링 창이 닫혔으면 다시 열어 새 코드로 시도하세요.");
                    }
                }
            },
            StepCheck::WifiConnected => {
                // After pairing, adb usually connects by itself over mDNS within a few seconds.
                for _ in 0..8 {
                    if !online_serials(client).await.is_empty() {
                        break;
                    }
                    tokio::time::sleep(std::time::Duration::from_millis(750)).await;
                }
                loop {
                    if let Some(s) = online_serials(client).await.first() {
                        println!("  ✓ 무선으로 연결됐습니다: {s}");
                        break;
                    }
                    let Some(ep) = prompt_line("  무선 디버깅 화면 맨 위 IP 주소 및 포트 (q는 그만두기): ") else {
                        return Ok(json!({ "ok": false, "error": "SETUP_ABORTED", "at": step.id }));
                    };
                    if ep.eq_ignore_ascii_case("q") {
                        return Ok(json!({ "ok": false, "error": "SETUP_ABORTED", "at": step.id }));
                    }
                    if !valid_host_port(&ep) {
                        println!("  형식이 맞지 않습니다.");
                        continue;
                    }
                    if let Err(e) = client.connect_op("connect", Some(&ep)).await {
                        println!("  연결 실패: {}", redact_pairing(&e.to_string(), &paired_code));
                    }
                }
            }
            StepCheck::FixedPort => match client.connect_op("keep", None).await {
                Ok(v) => println!("  ✓ 고정 포트: {}", v["connected"].as_str().unwrap_or("?")),
                Err(e) => println!("  고정 포트를 열지 못했습니다(건너뜀): {e}"),
            },
            StepCheck::StayAwake => {
                let ans = prompt_line("  충전 중 화면 켜짐 유지를 켤까요? [Y/n]: ").unwrap_or_default();
                if !ans.eq_ignore_ascii_case("n") {
                    let serial = online_serials(client).await.first().cloned().unwrap_or_default();
                    let ok = std::process::Command::new("adb")
                        .args(["-s", &serial, "shell", "svc", "power", "stayon", "true"])
                        .stdin(std::process::Stdio::null())
                        .stdout(std::process::Stdio::null())
                        .status()
                        .map(|s| s.success())
                        .unwrap_or(false);
                    println!("  {}", if ok { "✓ 켰습니다." } else { "켜지 못했습니다 — 나중에 `agent-galaxy --allow-control stay-awake on`." });
                }
            }
            StepCheck::Ready => loop {
                let r = client.ready(None, false).await?;
                if r["ready"] == true {
                    println!("  ✓ 준비됐습니다.");
                    let power = client.ready(None, false).await.unwrap_or_default();
                    let charging = power["device"]["charging"].as_bool();
                    let fixed = power["items"].as_array().map(|a| a.iter().any(|i| i["name"] == "fixed_port" && i["status"] == "ok")).unwrap_or(false);
                    let stay = power["items"].as_array().map(|a| a.iter().any(|i| i["name"] == "stay_awake" && i["status"] == "ok")).unwrap_or(false);
                    println!();
                    for line in final_advice(&transport, fixed, stay, charging) {
                        println!("- {line}");
                    }
                    return Ok(json!({ "ok": true, "ready": true, "transport": transport, "device": r["device"] }));
                }
                for b in r["blockers"].as_array().cloned().unwrap_or_default() {
                    println!("  ✗ {}", b["human_action"].as_str().unwrap_or(""));
                }
                if !wait_enter("위 내용을 처리했나요?") {
                    return Ok(json!({ "ok": false, "error": "SETUP_ABORTED", "at": "ready", "blockers": r["blockers"] }));
                }
            },
        }
    }
    Ok(json!({ "ok": true, "transport": transport }))
}

/// Agent harness wiring (claude | codex | antigravity | all), then the phone unless `--no-phone`.
async fn setup_harness_cmd(client: &Arc<AndroidClient>, target: &str, no_phone: bool, dry_run: bool) -> CoreResult<Value> {
    use std::io::IsTerminal;
    let target = target.to_string();
    let mut steps = tokio::task::spawn_blocking(move || agent_galaxy_core::setup::setup_harness(&target, dry_run))
        .await
        .map_err(|e| CoreError::coded("SETUP_FAILED", e.to_string()))?
        .map_err(|e| CoreError::coded("INVALID_PARAMS", e))?;
    let mut phone = Value::Null;
    if !no_phone {
        let r = client.ready(None, false).await.unwrap_or_else(|e| json!({ "ready": false, "error": e.to_string() }));
        let no_device = r["blockers"].as_array().map(|b| b.iter().any(|x| x["code"] == "NO_DEVICE")).unwrap_or(true);
        if no_device && std::io::stdin().is_terminal() && !dry_run {
            phone = setup_phone_cmd(client).await?;
        } else {
            phone = r.clone();
        }
        steps.push(agent_galaxy_core::setup::SetupStep {
            harness: "phone".into(),
            name: "ready".into(),
            ok: phone["ready"] == true,
            detail: phone["blockers"].as_array().map(|b| b.iter().filter_map(|x| x["code"].as_str()).collect::<Vec<_>>().join(",")).unwrap_or_default(),
            fix: (phone["ready"] != true).then(|| "agent-galaxy setup phone".to_string()),
        });
    }
    let mut harnesses: Vec<Value> = Vec::new();
    for s in &steps {
        if let Some(h) = harnesses.iter_mut().find(|h| h["harness"] == s.harness.as_str()) {
            h["ok"] = json!(h["ok"] == true && s.ok);
        } else {
            harnesses.push(json!({ "harness": s.harness, "ok": s.ok }));
        }
    }
    let ok = steps.iter().all(|s| s.ok);
    let fixes: Vec<String> = steps.iter().filter_map(|s| s.fix.clone()).collect();
    Ok(json!({ "ok": ok, "dry_run": dry_run, "harnesses": harnesses, "steps": steps, "fix": fixes,
               "next": if ok { "새 세션을 열면 스킬·MCP가 잡힙니다. 작업 전 `agent-galaxy ready`." } else { "fix 목록을 실행한 뒤 다시 `agent-galaxy setup`." } }))
}

/// Short name of the subcommand, for the daemon autostart policy.
fn command_key(c: &Commands) -> &'static str {
    match c {
        Commands::Daemon { .. } => "daemon",
        Commands::Mcp { .. } => "mcp",
        Commands::Setup { .. } => "setup",
        Commands::Schema { .. } => "schema",
        Commands::PairWifi { .. } => "pair-wifi",
        Commands::Connect { .. } => "connect",
        Commands::Grounding { .. } => "grounding",
        Commands::Policy => "policy",
        Commands::Audit { .. } => "audit",
        Commands::Pause { .. } => "pause",
        Commands::Resume => "resume",
        _ => "device",
    }
}

/// Use the running daemon if it is this build (and can act when we need to act); replace a stale one;
/// start one for device commands (iphone-cli MIT `src/client.rs:114-120`, `src/daemon.rs:38-53` ideas).
async fn ensure_daemon(cli: &Cli, ep: &Path) -> Option<PathBuf> {
    let mine = agent_galaxy_core::build_stamp();
    match agent_galaxy_core::daemon_state(ep, &mine).await {
        agent_galaxy_core::DaemonState::Same => {
            let ctl = call_ipc(ep, "ping", json!({})).await.ok().and_then(|v| v["control_enabled"].as_bool()).unwrap_or(false);
            if !cli.allow_control || ctl {
                return Some(ep.to_path_buf());
            }
            eprintln!("agent-galaxy: running daemon is read-only; restarting it with --allow-control");
            let _ = call_ipc(ep, "daemon_stop", json!({})).await;
        }
        agent_galaxy_core::DaemonState::Stale(_) => {
            eprintln!("agent-galaxy: running daemon is from an older build; restarting it");
            let _ = call_ipc(ep, "daemon_stop", json!({})).await;
        }
        agent_galaxy_core::DaemonState::Absent => {}
    }
    let env_flag = std::env::var("AGENT_GALAXY_AUTO_DAEMON").ok();
    if !agent_galaxy_core::should_autostart_daemon(command_key(&cli.command), cli.no_daemon, cli.mock, env_flag.as_deref()) {
        return None;
    }
    let exe = std::env::current_exe().ok()?;
    let mut cmd = std::process::Command::new(exe);
    if cli.allow_control {
        cmd.arg("--allow-control");
    }
    if let Some(ref rt) = cli.runtime_dir {
        cmd.arg("--runtime-dir").arg(rt);
    }
    cmd.args(["daemon", "start"])
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null());
    cmd.spawn().ok()?;
    for _ in 0..40 {
        if daemon_is_alive(ep).await {
            return Some(ep.to_path_buf());
        }
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    }
    None
}
