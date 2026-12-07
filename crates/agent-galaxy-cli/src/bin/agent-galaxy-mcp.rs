//! Dedicated `agent-galaxy-mcp` stdio & hardened loopback HTTP `/mcp` server binary.

use std::path::PathBuf;
use std::sync::Arc;

use agent_galaxy_core::AndroidClient;
use agent_galaxy_mcp::{McpServer, SchemaProfile, serve_http_mcp, validate_catalog};
use anyhow::Result;
use clap::Parser;

#[derive(Debug, Parser)]
#[command(
    name = "agent-galaxy-mcp",
    version,
    about = "Zero-Python Rust MCP stdio & loopback HTTP server for physical Android automation."
)]
struct McpCli {
    /// Explicitly authorize mutating device control (default: read-only).
    #[arg(long, env = "AGENT_GALAXY_ALLOW_CONTROL")]
    allow_control: bool,

    /// Hard-block financial/banking/wallet/crypto packages without confirm_risky override.
    #[arg(long, env = "AGENT_GALAXY_STRICT_BLOCK")]
    strict_block: bool,

    /// Fail closed with OUT_OF_SCOPE_APP outside this Android package.
    #[arg(long)]
    lock_package: Option<String>,

    /// Validate actions without mutating the device.
    #[arg(long)]
    dry_run: bool,

    /// Run against deterministic in-memory mock backend.
    #[arg(long)]
    mock: bool,

    /// Target Android serial or host:port.
    #[arg(long, env = "AGENT_GALAXY_SERIAL")]
    serial: Option<String>,

    /// Override private 0700 runtime directory.
    #[arg(long, env = "AGENT_GALAXY_RUNTIME_DIR")]
    runtime_dir: Option<PathBuf>,

    /// MCP tool name prefix (default: android_; pass phone_ for single-device parity).
    #[arg(long, default_value = "android_")]
    tool_prefix: String,

    /// Optional comma-separated subset of MCP tools to expose.
    #[arg(long, env = "AGENT_GALAXY_MCP_TOOLS")]
    tools: Option<String>,

    /// JSON Schema profile for tools/list: strict_mcp, gemini (default), openai, openapi.
    #[arg(long, default_value = "gemini", env = "AGENT_GALAXY_SCHEMA_PROFILE")]
    schema_profile: String,

    /// Print the validated MCP tools/list catalog as JSON and exit (zero device I/O).
    #[arg(long)]
    print_tools: bool,

    /// Serve hardened loopback-only HTTP /mcp instead of stdio (requires Bearer token).
    #[arg(long)]
    http: bool,

    /// Loopback bind address for --http (default: 127.0.0.1).
    #[arg(long, default_value = "127.0.0.1")]
    host: String,

    /// Port for --http (default: 8765).
    #[arg(long, default_value_t = 8765)]
    port: u16,
}

#[tokio::main]
async fn main() -> Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(tracing_subscriber::EnvFilter::from_default_env())
        .with_writer(std::io::stderr)
        .init();

    let args = McpCli::parse();
    let profile = SchemaProfile::parse(&args.schema_profile).map_err(anyhow::Error::msg)?;

    let client = Arc::new(if args.mock || args.print_tools {
        AndroidClient::mock(
            args.allow_control,
            args.strict_block,
            args.dry_run,
            args.lock_package,
            args.runtime_dir.as_deref(),
        )
    } else {
        AndroidClient::adb(
            args.serial,
            args.allow_control,
            args.strict_block,
            args.dry_run,
            args.lock_package,
            args.runtime_dir.as_deref(),
        )
    });

    let filter: Option<Vec<String>> = args.tools.map(|s| {
        s.split(',')
            .map(|p| p.trim().to_string())
            .filter(|p| !p.is_empty())
            .collect()
    });
    let server = Arc::new(McpServer::new(
        client,
        args.tool_prefix,
        filter.as_deref(),
        profile,
    ));

    if args.print_tools {
        let violations = validate_catalog(server.tools(), profile);
        let payload = serde_json::json!({
            "ok": violations.is_empty(),
            "schema_profile": profile.as_str(),
            "tool_count": server.tools().len(),
            "violations": violations,
            "tools": server.tools(),
        });
        println!("{}", serde_json::to_string_pretty(&payload)?);
        if !violations.is_empty() {
            anyhow::bail!(
                "schema validation failed with {} violation(s)",
                violations.len()
            );
        }
        return Ok(());
    }

    if args.http {
        serve_http_mcp(server, &args.host, args.port).await?;
    } else {
        server.run_stdio().await?;
    }
    Ok(())
}
