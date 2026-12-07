//! Reusable MCP JSON-RPC 2.0 server crate for `agent-galaxy`.

pub mod schema_compat;
pub mod schemas;
pub mod server;

pub use schema_compat::{
    SchemaProfile, SchemaViolation, normalize_schema_for_profile, validate_catalog,
    validate_schema_for_profile,
};
pub use schemas::{McpToolDefinition, build_tool_definitions_for_profile, filter_tools};
pub use server::{
    HTTP_TOKEN_ENV, MAX_HTTP_BODY_BYTES, MCP_PROTOCOL_VERSION, McpServer, ensure_http_bearer_token,
    serve_http_mcp,
};
