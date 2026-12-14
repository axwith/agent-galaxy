//! Reusable MCP JSON-RPC 2.0 stdio and hardened loopback HTTP `/mcp` server
//! exposing all 25 `android_*` tools (never exposing `resume`).

use std::path::{Path, PathBuf};
use std::sync::Arc;

use agent_galaxy_core::{
    AndroidAction, AndroidClient, CoreError, CoreResult, InlineImageBlock, LogcatFilter,
    ObserveOptions, RegionCrop, ScriptRunOptions, WaitAuthOptions, WaitLockOptions, WaitOptions,
    WaitReadyOptions, ensure_private_dir, find_script, list_scripts, run_script,
    write_private_bytes,
};
use serde_json::{Map, Value, json};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::TcpListener;
use uuid::Uuid;

use crate::schema_compat::{SchemaProfile, validate_catalog};
use crate::schemas::{
    ActParams, AppsParams, AxParams, BatchParams, ConnectParams, ControlLockParams, DevicesParams,
    DiagnoseParams, DndParams, DoctorParams, EmptySessionParams, FindParams, LocateParams, ReadyParams, LogcatParams,
    McpToolDefinition, ObserveParams, PauseParams, PullParams, PushParams, ReadParams,
    RecordParams, ScriptParams, WaitAuthParams, WaitParams, WaitReadyParams,
    build_tool_definitions_for_profile, filter_tools,
};

pub const MCP_PROTOCOL_VERSION: &str = "2024-11-05";
pub const MAX_HTTP_BODY_BYTES: usize = 4 * 1024 * 1024;
pub const HTTP_TOKEN_ENV: &str = "AGENT_GALAXY_MCP_TOKEN";

/// Reusable MCP server wrapping `Arc<AndroidClient>`.
pub struct McpServer {
    client: Arc<AndroidClient>,
    prefix: String,
    tools: Vec<McpToolDefinition>,
    schema_profile: SchemaProfile,
}

impl McpServer {
    pub fn new(
        client: Arc<AndroidClient>,
        prefix: impl Into<String>,
        tool_filter: Option<&[String]>,
        schema_profile: SchemaProfile,
    ) -> Self {
        client.mark_resident();
        let prefix_str = prefix.into();
        let control_enabled = client.policy().allow_control;
        let defs = filter_tools(
            build_tool_definitions_for_profile(&prefix_str, control_enabled, schema_profile),
            tool_filter,
        );
        let violations = validate_catalog(&defs, schema_profile);
        if !violations.is_empty() {
            tracing::warn!(
                profile = schema_profile.as_str(),
                count = violations.len(),
                "MCP tool schema catalog validation reported violations"
            );
        }
        Self {
            client,
            prefix: prefix_str,
            tools: defs,
            schema_profile,
        }
    }

    pub fn client(&self) -> &Arc<AndroidClient> {
        &self.client
    }

    pub fn tools(&self) -> &[McpToolDefinition] {
        &self.tools
    }

    pub const fn schema_profile(&self) -> SchemaProfile {
        self.schema_profile
    }

    /// Run JSON-RPC 2.0 MCP loop over stdin/stdout until EOF.
    pub async fn run_stdio(&self) -> std::io::Result<()> {
        let stdin = tokio::io::stdin();
        let mut stdout = tokio::io::stdout();
        let mut reader = BufReader::new(stdin);
        let mut line = String::new();
        while reader.read_line(&mut line).await? > 0 {
            let trimmed = line.trim();
            if !trimmed.is_empty() {
                if let Some(resp) = self.handle_json_line(trimmed).await {
                    let mut out = serde_json::to_string(&resp).unwrap_or_default();
                    out.push('\n');
                    stdout.write_all(out.as_bytes()).await?;
                    stdout.flush().await?;
                }
            }
            line.clear();
        }
        Ok(())
    }

    /// Process a single JSON-RPC 2.0 line. Returns `None` for notifications.
    pub async fn handle_json_line(&self, line: &str) -> Option<Value> {
        let req: Value = match serde_json::from_str(line) {
            Ok(v) => v,
            Err(err) => {
                return Some(json!({
                    "jsonrpc": "2.0",
                    "id": Value::Null,
                    "error": { "code": -32700, "message": format!("Parse error: {err}") }
                }));
            }
        };

        let id = req.get("id").cloned()?;
        let method = req
            .get("method")
            .and_then(Value::as_str)
            .unwrap_or_default();
        let params = req
            .get("params")
            .cloned()
            .unwrap_or_else(|| Value::Object(Map::new()));

        let result = match method {
            "initialize" => Ok(json!({
                "protocolVersion": MCP_PROTOCOL_VERSION,
                "capabilities": { "tools": { "listChanged": false } },
                "serverInfo": {
                    "name": "agent-galaxy",
                    "version": env!("CARGO_PKG_VERSION"),
                },
                "instructions": crate::schemas::CODE_MODE_INSTRUCTIONS,
            })),
            "ping" => Ok(json!({})),
            "tools/list" => Ok(json!({ "tools": self.tools })),
            "tools/call" => {
                let name = params
                    .get("name")
                    .and_then(Value::as_str)
                    .unwrap_or_default();
                let args = params
                    .get("arguments")
                    .cloned()
                    .unwrap_or_else(|| Value::Object(Map::new()));
                Ok(self.call_tool(name, args).await)
            }
            other => Err(json!({
                "code": -32601,
                "message": format!("Method not found: {other}")
            })),
        };

        Some(match result {
            Ok(res) => json!({ "jsonrpc": "2.0", "id": id, "result": res }),
            Err(err) => json!({ "jsonrpc": "2.0", "id": id, "error": err }),
        })
    }

    /// Call one of the 25 enabled MCP tools and return an MCP `CallToolResult`.
    pub async fn call_tool(&self, name: &str, args: Value) -> Value {
        if name.ends_with("resume") {
            return tool_error_result(&CoreError::policy(
                "OPERATOR_ONLY",
                "`resume` is restricted to local terminal operator use and is never exposed over MCP.",
            ));
        }
        if !self.tools.iter().any(|t| t.name == name) {
            return tool_error_result(&CoreError::coded(
                "UNKNOWN_TOOL",
                format!("Tool {name:?} is not enabled on this server."),
            ));
        }

        // Local client-side read-only guard (defense-in-depth)
        let suffix = name.strip_prefix(&self.prefix).unwrap_or(name);
        if !self.client.policy().allow_control && matches!(suffix, "act" | "push" | "batch") {
            return tool_error_result(&CoreError::policy(
                "CONTROL_DISABLED",
                format!(
                    "Tool '{name}' refused in read-only MCP session (start with --allow-control)."
                ),
            ));
        }

        match Box::pin(self.dispatch_tool(suffix, args)).await {
            Ok((payload, inline_img)) => {
                let mut content = vec![json!({
                    "type": "text",
                    "text": serde_json::to_string_pretty(&payload).unwrap_or_else(|_| "{}".into()),
                })];
                if let Some(img) = inline_img {
                    content.push(json!({
                        "type": "image",
                        "data": img.data,
                        "mimeType": img.mime_type,
                    }));
                }
                let is_err = payload.get("ok").and_then(Value::as_bool) == Some(false);
                json!({ "content": content, "isError": is_err })
            }
            Err(err) => tool_error_result(&err),
        }
    }

    async fn dispatch_tool(
        &self,
        suffix: &str,
        args: Value,
    ) -> CoreResult<(Value, Option<InlineImageBlock>)> {
        match suffix {
            "devices" => {
                let p: DevicesParams = serde_json::from_value(args)?;
                Ok((
                    self.client.devices(p.include_mdns.unwrap_or(false)).await?,
                    None,
                ))
            }
            "capabilities" => Ok((self.client.capabilities().await, None)),
            "status" => {
                let p: EmptySessionParams = serde_json::from_value(args)?;
                Ok((
                    self.client
                        .status(p.serial.as_deref(), p.session_key.as_deref())
                        .await?,
                    None,
                ))
            }
            "control_lock" => {
                let p: ControlLockParams = serde_json::from_value(args)?;
                let op = p.operation.as_deref().unwrap_or("status");
                if op.eq_ignore_ascii_case("wait") {
                    let res = self
                        .client
                        .wait_control_lock(&WaitLockOptions {
                            session_key: p.session_key,
                            owner: p.owner,
                            reason: p.reason,
                            ttl: p.ttl,
                            auto_acquire: p.auto_acquire.unwrap_or(false),
                            timeout: p.timeout,
                            interval: p.interval,
                        })
                        .await?;
                    Ok((serde_json::to_value(res)?, None))
                } else {
                    let res = self
                        .client
                        .control_lock_op(
                            op,
                            p.session_key.as_deref(),
                            p.owner.as_deref(),
                            p.reason.as_deref(),
                            p.ttl,
                            p.end_keep_awake.unwrap_or(false),
                        )
                        .await?;
                    Ok((serde_json::to_value(res)?, None))
                }
            }
            "apps" => {
                let p: AppsParams = serde_json::from_value(args)?;
                Ok((
                    self.client
                        .apps(
                            p.serial.as_deref(),
                            p.query.as_deref(),
                            p.include_system.unwrap_or(false),
                        )
                        .await?,
                    None,
                ))
            }
            "icons" => {
                let p: EmptySessionParams = serde_json::from_value(args)?;
                Ok((self.client.icons(p.serial.as_deref()).await?, None))
            }
            "ax" => {
                let p: AxParams = serde_json::from_value(args)?;
                Ok((
                    self.client
                        .read(
                            p.serial.as_deref(),
                            false,
                            p.interactive_only.unwrap_or(false),
                            false,
                            false,
                            p.max_elements,
                        )
                        .await?,
                    None,
                ))
            }
            "read" => {
                let p: ReadParams = serde_json::from_value(args)?;
                Ok((
                    self.client
                        .read(
                            p.serial.as_deref(),
                            p.app_only.unwrap_or(false),
                            p.interactive_only.unwrap_or(false),
                            p.include_empty.unwrap_or(false),
                            p.raw.unwrap_or(false),
                            p.max_elements,
                        )
                        .await?,
                    None,
                ))
            }
            "find" => {
                let p: FindParams = serde_json::from_value(args)?;
                Ok((
                    self.client
                        .find(
                            &Value::String(p.selector),
                            p.serial.as_deref(),
                            p.include_empty.unwrap_or(false),
                            p.limit,
                            p.unique.unwrap_or(false),
                        )
                        .await?,
                    None,
                ))
            }
            "observe" => {
                let p: ObserveParams = serde_json::from_value(args)?;
                let opts = ObserveOptions {
                    serial: p.serial,
                    output_path: p.output_path,
                    elements_mode: p.elements_mode,
                    ocr_lang: p.ocr_lang,
                    max_dim: p.max_dim,
                    region: p.region.map(|r| RegionCrop {
                        x: r.x,
                        y: r.y,
                        width: r.width,
                        height: r.height,
                    }),
                    grid: p.grid.unwrap_or(false),
                    grid_step: p.grid_step,
                    som: p.som.unwrap_or(false),
                    wait_stable: p.wait_stable.unwrap_or(false),
                    stable_timeout: p.stable_timeout,
                    stable_settle: p.stable_settle,
                    include_diff: p.include_diff.unwrap_or(true),
                    include_image: p.include_image.unwrap_or(false),
                    image_format: p.image_format,
                    image_quality: p.image_quality,
                    point_coords: p.point_coords.unwrap_or(false),
                    include_base64: false,
                    prefer_png: false,
                    restrict_output_to_runtime: true,
                };
                self.client.observe(&opts).await
            }
            "ready" => {
                let p: ReadyParams = serde_json::from_value(args)?;
                Ok((self.client.ready(p.serial.as_deref(), p.grounding.unwrap_or(false)).await?, None))
            }
            "locate" => {
                let p: LocateParams = serde_json::from_value(args)?;
                let res = agent_galaxy_core::grounding::locate_on_device(
                    &self.client,
                    p.serial.as_deref(),
                    self.client.runtime_dir(),
                    &p.instruction,
                )
                .await?;
                Ok((res, None))
            }
            "act" => {
                let mut p: ActParams = serde_json::from_value(args)?;
                let request_id = p.request_id.clone().filter(|s| !s.trim().is_empty());
                if let Some(ref rid) = request_id {
                    if agent_galaxy_core::idempotency::seen(self.client.runtime_dir(), rid) {
                        return Ok((agent_galaxy_core::idempotency::skipped(rid), None));
                    }
                }
                let mut grounding: Option<Value> = None;
                if let Some(desc) = p.find.clone() {
                    // Read-only grounding first; the description is passed as the label so the
                    // risky-label gate sees "결제하기 버튼" even though the tap uses raw coordinates.
                    let loc = agent_galaxy_core::grounding::locate_on_device(
                        &self.client,
                        p.serial.as_deref(),
                        self.client.runtime_dir(),
                        &desc,
                    )
                    .await?;
                    p.x = loc["x"].as_f64();
                    p.y = loc["y"].as_f64();
                    p.coord_space = Some("pixel".into());
                    p.element_ref = None;
                    p.selector = None;
                    p.label = Some(agent_galaxy_core::grounding::gate_label(&desc, &loc));
                    grounding = Some(loc);
                }
                let act = AndroidAction {
                    action: p.action,
                    serial: p.serial,
                    x: p.x,
                    y: p.y,
                    x2: p.x2,
                    y2: p.y2,
                    coord_space: p.coord_space,
                    element_ref: p.element_ref,
                    selector: p.selector.map(Value::String),
                    label: p.label,
                    text: p.text,
                    direction: p.direction,
                    duration: p.duration,
                    hold: p.hold,
                    key: p.key,
                    button: p.button,
                    count: p.count,
                    package: p.package,
                    component: p.component,
                    uri: p.uri,
                    intent_action: p.intent_action,
                    kill_existing: p.kill_existing.unwrap_or(false),
                    type_method: p.type_method,
                    clear: p.clear.unwrap_or(false),
                    submit: p.submit.unwrap_or(false),
                    verify: p.verify.unwrap_or(false),
                    until: p.until.map(Value::String),
                    max_steps: p.max_steps,
                    observation_id: p.observation_id,
                    confirm_risky: p.confirm_risky.unwrap_or(false),
                    call_guard: p.call_guard.unwrap_or(false),
                    banner_guard: p.banner_guard.unwrap_or(false),
                    observe_after: p.observe_after.unwrap_or(false),
                    no_wait: p.no_wait.unwrap_or(false),
                    observe_delay: p.observe_delay,
                    som: p.som.unwrap_or(false),
                    local_path: None,
                    remote_path: None,
                    session_key: p.session_key,
                };
                let mut res = self.client.act(&act).await?;
                if let (Some(g), Value::Object(m)) = (grounding, &mut res) {
                    m.insert("grounding".into(), g);
                }
                if let Some(rid) = request_id {
                    let done = res.get("ok").and_then(Value::as_bool) != Some(false) && !self.client.policy().dry_run;
                    if done {
                        agent_galaxy_core::idempotency::record(self.client.runtime_dir(), &rid);
                    }
                    if let Value::Object(m) = &mut res {
                        m.insert("request_id".into(), json!(rid));
                    }
                }
                Ok((res, None))
            }
            "push" => {
                let p: PushParams = serde_json::from_value(args)?;
                let act = AndroidAction {
                    action: "push_file".into(),
                    serial: p.serial,
                    local_path: Some(p.local_path),
                    remote_path: Some(p.remote_path),
                    session_key: p.session_key,
                    ..Default::default()
                };
                Ok((self.client.act(&act).await?, None))
            }
            "pull" => {
                let p: PullParams = serde_json::from_value(args)?;
                let dest = agent_galaxy_core::validate_mcp_output_path(
                    &p.local_path,
                    self.client.runtime_dir(),
                    "",
                )?;
                Ok((
                    self.client
                        .pull(
                            &p.remote_path,
                            &dest,
                            p.serial.as_deref(),
                            p.overwrite.unwrap_or(false),
                        )
                        .await?,
                    None,
                ))
            }
            "batch" => {
                let p: BatchParams = serde_json::from_value(args)?;
                let steps: Vec<Value> = p
                    .steps
                    .into_iter()
                    .map(|s| serde_json::to_value(s).unwrap_or(Value::Null))
                    .collect();
                Ok((
                    self.client
                        .batch(
                            &steps,
                            p.args.as_ref(),
                            p.stop_on_error.unwrap_or(true),
                            p.observe_after.unwrap_or(false),
                            p.som.unwrap_or(false),
                            p.serial.as_deref(),
                            p.session_key.as_deref(),
                        )
                        .await?,
                    None,
                ))
            }
            "pause" => {
                let p: PauseParams = serde_json::from_value(args)?;
                if p.emergency.unwrap_or(false) {
                    Ok((self.client.emergency_stop(p.reason).await, None))
                } else {
                    Ok((self.client.pause(p.reason), None))
                }
            }
            "wait" => {
                let p: WaitParams = serde_json::from_value(args)?;
                Ok((
                    self.client
                        .wait(&WaitOptions {
                            serial: p.serial,
                            text: p.text,
                            gone_text: p.gone_text,
                            selector: p.selector.map(Value::String),
                            screen_changed: p.screen_changed,
                            since_observation_id: p.since_observation_id,
                            timeout: p.timeout,
                            interval: p.interval,
                        })
                        .await?,
                    None,
                ))
            }
            "wait_auth" => {
                let p: WaitAuthParams = serde_json::from_value(args)?;
                Ok((
                    self.client
                        .wait_auth(&WaitAuthOptions {
                            serial: p.serial,
                            until_unlocked: p.until_unlocked.unwrap_or(false),
                            timeout: p.timeout,
                            interval: p.interval,
                            settle: p.settle,
                        })
                        .await?,
                    None,
                ))
            }
            "wait_ready" => {
                let p: WaitReadyParams = serde_json::from_value(args)?;
                Ok((
                    self.client
                        .wait_ready(&WaitReadyOptions {
                            serial: p.serial,
                            session_key: p.session_key,
                            owner: p.owner,
                            reason: p.reason,
                            ttl: p.ttl,
                            wait_lock: p.wait_lock.unwrap_or(true),
                            wait_unlocked: p.wait_unlocked.unwrap_or(true),
                            wait_unpaused: p.wait_unpaused.unwrap_or(true),
                            avoid_sensitive_apps: p.avoid_sensitive_apps.unwrap_or(true),
                            gone_package: p.gone_package,
                            gone_packages: p.gone_packages.unwrap_or_default(),
                            auto_acquire: p.auto_acquire.unwrap_or(false),
                            timeout: p.timeout,
                            interval: p.interval,
                        })
                        .await?,
                    None,
                ))
            }
            "doctor" => {
                let p: DoctorParams = serde_json::from_value(args)?;
                Ok((
                    self.client
                        .doctor(p.device_checks.unwrap_or(false), p.serial.as_deref())
                        .await?,
                    None,
                ))
            }
            "logcat" => {
                let p: LogcatParams = serde_json::from_value(args)?;
                let filter = LogcatFilter {
                    pid: p.pid,
                    tags: p.tags.unwrap_or_default(),
                    level: p.level,
                    grep: p.grep,
                    after: p.after.unwrap_or(0),
                    limit: p.max.unwrap_or(200),
                };
                Ok((
                    self.client
                        .logcat(
                            &p.action,
                            p.serial.as_deref(),
                            &filter,
                            p.output_path.as_deref(),
                            true,
                        )
                        .await?,
                    None,
                ))
            }
            "record" => {
                let p: RecordParams = serde_json::from_value(args)?;
                Ok((
                    self.client
                        .record(
                            &p.action,
                            p.serial.as_deref(),
                            p.output_path.as_deref(),
                            p.max_seconds.unwrap_or(180.0),
                            true,
                        )
                        .await?,
                    None,
                ))
            }
            "script" => {
                let p: ScriptParams = serde_json::from_value(args)?;
                if p.list_only.unwrap_or(false) {
                    return Ok((json!({ "ok": true, "scripts": list_scripts() }), None));
                }
                if let Some(ref show_name) = p.show {
                    let s = find_script(show_name).ok_or_else(|| {
                        CoreError::coded(
                            "SCRIPT_NOT_FOUND",
                            format!("Script '{show_name}' not found."),
                        )
                    })?;
                    return Ok((json!({ "ok": true, "script": s }), None));
                }
                if p.save.is_some() && p.code.is_none() && p.file.is_none() {
                    return Err(CoreError::coded("INVALID_PARAMS", "`save` needs `code` or `file` (they run, and are saved on verified:true)."));
                }
                let ran_name = if p.code.is_none() && p.file.is_none() { p.name.clone() } else { None };
                let src = if let Some(ref code) = p.code {
                    code.clone()
                } else if let Some(ref f) = p.file {
                    agent_galaxy_core::load_script_file(std::path::Path::new(f))?
                } else if let Some(ref name) = p.name {
                    find_script(name)
                        .ok_or_else(|| {
                            CoreError::coded(
                                "SCRIPT_NOT_FOUND",
                                format!("Script '{name}' not found."),
                            )
                        })?
                        .source
                } else {
                    return Err(CoreError::coded(
                        "INVALID_PARAMS",
                        "script requires `code`, `file` or `name`.",
                    ));
                };
                let mut res = run_script(
                    Arc::clone(&self.client),
                    src.clone(),
                    ScriptRunOptions {
                        args: p.args.unwrap_or_default(),
                        timeout_s: p.timeout_s,
                        memory_mb: p.memory_mb,
                        session_key: p.session_key,
                    },
                )
                .await?;
                res.vault = agent_galaxy_core::vault_after_run_in(
                    &agent_galaxy_core::workflows_dir(), p.save.as_deref(), ran_name.as_deref(), &src, &res);
                Ok((serde_json::to_value(res)?, None))
            }
            "dnd" => {
                let p: DndParams = serde_json::from_value(args)?;
                Ok((
                    self.client
                        .dnd(&p.action, p.serial.as_deref(), p.session_key.as_deref())
                        .await?,
                    None,
                ))
            }
            "connect" => {
                let p: ConnectParams = serde_json::from_value(args)?;
                let op = p.action.as_deref().unwrap_or("list");
                if op.eq_ignore_ascii_case("pair") {
                    let target = p.target.as_deref().unwrap_or("");
                    let code = p.pairing_code.as_deref().unwrap_or("");
                    Ok((self.client.pair_wifi(target, code).await?, None))
                } else {
                    Ok((self.client.connect_op(op, p.target.as_deref()).await?, None))
                }
            }
            "diagnose" => {
                let p: DiagnoseParams = serde_json::from_value(args)?;
                Ok((
                    self.client
                        .diagnose(
                            p.device_checks.unwrap_or(false),
                            p.output_path.as_deref(),
                            p.serial.as_deref(),
                            true,
                        )
                        .await?,
                    None,
                ))
            }
            other => Err(CoreError::coded(
                "UNKNOWN_TOOL",
                format!("Unhandled tool '{other}'"),
            )),
        }
    }
}

fn tool_error_result(err: &CoreError) -> Value {
    json!({
        "content": [{
            "type": "text",
            "text": serde_json::to_string_pretty(&err.to_json_envelope()).unwrap_or_else(|_| "{}".into()),
        }],
        "isError": true,
    })
}

/// Ensure a `0600` Bearer token exists at `<runtime_dir>/mcp_http.token`.
pub fn ensure_http_bearer_token(runtime_dir: &Path) -> CoreResult<(String, PathBuf)> {
    let dir = ensure_private_dir(runtime_dir)?;
    let token_path = dir.join("mcp_http.token");
    if let Ok(env_tok) = std::env::var(HTTP_TOKEN_ENV) {
        let trimmed = env_tok.trim();
        if !trimmed.is_empty() {
            write_private_bytes(&token_path, format!("{trimmed}\n").as_bytes())?;
            return Ok((trimmed.to_string(), token_path));
        }
    }
    if token_path.is_file() {
        if let Ok(existing) = std::fs::read_to_string(&token_path) {
            let trimmed = existing.trim();
            if trimmed.len() >= 16 {
                return Ok((trimmed.to_string(), token_path));
            }
        }
    }
    let tok = format!("{}{}", Uuid::new_v4().simple(), Uuid::new_v4().simple());
    write_private_bytes(&token_path, format!("{tok}\n").as_bytes())?;
    Ok((tok, token_path))
}

fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0u8;
    for (x, y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

fn is_loopback_host(host: &str) -> bool {
    let h = host.trim().to_ascii_lowercase();
    let bare = h.split(':').next().unwrap_or(&h);
    matches!(bare, "127.0.0.1" | "localhost" | "[::1]" | "::1")
}

/// Run the hardened loopback-only HTTP `/mcp` server (`0600` Bearer token, `Host`/`Origin` check, 4 MiB cap).
pub async fn serve_http_mcp(server: Arc<McpServer>, host: &str, port: u16) -> CoreResult<()> {
    if !is_loopback_host(host) {
        return Err(CoreError::policy(
            "UNSAFE_HTTP_BIND",
            format!("HTTP /mcp is loopback-only; refusing bind to non-loopback host '{host}'."),
        ));
    }
    let (token, token_path) = ensure_http_bearer_token(server.client().runtime_dir())?;
    let listener = TcpListener::bind((host, port)).await?;
    let bound_port = listener.local_addr()?.port();
    eprintln!(
        "{}",
        json!({
            "mcp_http": "listening",
            "url": format!("http://{host}:{bound_port}/mcp"),
            "token_file": token_path.display().to_string(),
        })
    );

    loop {
        let (mut stream, _) = listener.accept().await?;
        let srv = Arc::clone(&server);
        let tok = token.clone();
        tokio::spawn(async move {
            let mut buf = Vec::with_capacity(4096);
            let mut chunk = [0u8; 4096];
            let header_end = loop {
                match stream.read(&mut chunk).await {
                    Ok(0) => return,
                    Ok(n) => {
                        buf.extend_from_slice(&chunk[..n]);
                        if let Some(pos) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
                            break pos + 4;
                        }
                        if buf.len() > 32 * 1024 {
                            let _ = write_http(
                                &mut stream,
                                431,
                                &json!({"error": "HEADERS_TOO_LARGE"}),
                            )
                            .await;
                            return;
                        }
                    }
                    Err(_) => return,
                }
            };

            let header_text = String::from_utf8_lossy(&buf[..header_end]);
            let mut lines = header_text.lines();
            let req_line = lines.next().unwrap_or("");
            let mut parts = req_line.split_whitespace();
            let method = parts.next().unwrap_or("");
            let path = parts.next().unwrap_or("");
            if method != "POST" || path != "/mcp" {
                let _ = write_http(&mut stream, 404, &json!({"error": "NOT_FOUND"})).await;
                return;
            }

            let mut host_hdr = String::new();
            let mut origin_hdr: Option<String> = None;
            let mut auth_hdr = String::new();
            let mut content_len: usize = 0;

            for line in lines {
                if let Some((k, v)) = line.split_once(':') {
                    match k.trim().to_ascii_lowercase().as_str() {
                        "host" => host_hdr = v.trim().to_string(),
                        "origin" => origin_hdr = Some(v.trim().to_string()),
                        "authorization" => auth_hdr = v.trim().to_string(),
                        "content-length" => content_len = v.trim().parse().unwrap_or(0),
                        _ => {}
                    }
                }
            }

            // 1. DNS-rebinding Host validation
            if !host_hdr.is_empty() && !is_loopback_host(&host_hdr) {
                let _ = write_http(&mut stream, 403, &json!({"error": "FORBIDDEN_HOST"})).await;
                return;
            }
            // 2. CSRF Origin validation
            if let Some(ref orig) = origin_hdr {
                let stripped = orig
                    .strip_prefix("http://")
                    .or_else(|| orig.strip_prefix("https://"))
                    .unwrap_or(orig);
                let orig_host = stripped.split('/').next().unwrap_or("");
                if !is_loopback_host(orig_host) {
                    let _ =
                        write_http(&mut stream, 403, &json!({"error": "FORBIDDEN_ORIGIN"})).await;
                    return;
                }
            }
            // 3. Mandatory Bearer token (constant-time comparison)
            let provided = auth_hdr
                .strip_prefix("Bearer ")
                .map(str::trim)
                .unwrap_or("");
            if !constant_time_eq(provided.as_bytes(), tok.as_bytes()) {
                let _ = write_http(&mut stream, 401, &json!({"error": "UNAUTHORIZED"})).await;
                return;
            }
            // 4. 4 MiB body cap
            if content_len > MAX_HTTP_BODY_BYTES {
                let _ = write_http(&mut stream, 413, &json!({"error": "PAYLOAD_TOO_LARGE"})).await;
                return;
            }

            while buf.len() - header_end < content_len {
                match stream.read(&mut chunk).await {
                    Ok(0) => break,
                    Ok(n) => buf.extend_from_slice(&chunk[..n]),
                    Err(_) => return,
                }
            }
            let body =
                String::from_utf8_lossy(&buf[header_end..buf.len().min(header_end + content_len)]);
            match srv.handle_json_line(&body).await {
                Some(resp) => {
                    let _ = write_http(&mut stream, 200, &resp).await;
                }
                None => {
                    let _ = write_http(&mut stream, 202, &json!({"ok": true})).await;
                }
            }
        });
    }
}

async fn write_http(
    stream: &mut tokio::net::TcpStream,
    status: u16,
    body: &Value,
) -> std::io::Result<()> {
    let reason = match status {
        200 => "OK",
        202 => "Accepted",
        401 => "Unauthorized",
        403 => "Forbidden",
        404 => "Not Found",
        413 => "Payload Too Large",
        431 => "Request Header Fields Too Large",
        _ => "Error",
    };
    let payload = serde_json::to_vec(body).unwrap_or_else(|_| b"{}".to_vec());
    let head = format!(
        "HTTP/1.1 {status} {reason}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        payload.len()
    );
    stream.write_all(head.as_bytes()).await?;
    stream.write_all(&payload).await?;
    stream.flush().await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn mcp_enforces_read_only_operator_only_resume_and_inline_jpeg() {
        let tmp = tempfile::tempdir().unwrap();
        let client = Arc::new(AndroidClient::mock(
            false,
            false,
            false,
            None,
            Some(tmp.path()),
        ));
        let srv = McpServer::new(client, "android_", None, SchemaProfile::Gemini);
        assert_eq!(srv.tools().len(), 27);

        let act_res = srv
            .call_tool("android_act", json!({ "action": "home" }))
            .await;
        assert_eq!(act_res["isError"], true);
        assert!(
            act_res["content"][0]["text"]
                .as_str()
                .unwrap()
                .contains("CONTROL_DISABLED")
        );

        let res_resume = srv.call_tool("android_resume", json!({})).await;
        assert_eq!(res_resume["isError"], true);
        assert!(
            res_resume["content"][0]["text"]
                .as_str()
                .unwrap()
                .contains("OPERATOR_ONLY")
        );

        let obs_res = srv
            .call_tool(
                "android_observe",
                json!({ "som": true, "include_image": true }),
            )
            .await;
        assert_eq!(obs_res["isError"], false);
        assert_eq!(obs_res["content"].as_array().unwrap().len(), 2);
        assert_eq!(obs_res["content"][1]["mimeType"], "image/jpeg");
    }
}
