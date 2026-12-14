pub mod client;
pub mod endpoint;
pub mod types;

pub use client::{
    approve_mcp_server, approve_stdio_server, cache_server_catalog, is_server_approved,
    is_stdio_approved, mcp_tools_to_definitions, parse_mcp_servers_file,
    parse_mcp_servers_file_with_env, requires_explicit_server_approval, sync_server_trust,
    verify_tool_fingerprint, McpClient, McpServersParseResult, McpToolCallResult,
    DEFAULT_MCP_TIMEOUT, MCP_PROTOCOL_VERSION,
};
pub use endpoint::{redact_mcp_text, McpEndpoint};
pub use types::{
    canonical_json_string, compute_server_identity, compute_tool_fingerprint, expand_env_refs,
    filter_valid_mcp_grants, is_dangerous_mcp_env_var, is_valid_mcp_server_name, mcp_grant_key,
    mcp_tool_name, parse_mcp_grant_key, validate_mcp_stdio_env, McpOAuthConfig, McpServerSpec,
    McpToolDescriptor, McpTransportConfig, DANGEROUS_MCP_ENV_VARS, MCP_TOOL_PREFIX,
    SAFE_STDIO_BASE_ENV_ALLOWLIST, TOOL_FINGERPRINT_HEX_LEN,
};
