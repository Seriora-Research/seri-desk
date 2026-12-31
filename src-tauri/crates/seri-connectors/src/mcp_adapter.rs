use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::Value;
use seri_extensions::{
    compute_tool_fingerprint_with_ui, McpOAuthConfig, McpServerSpec, McpTransportConfig,
    McpUiResource,
};
use seri_storage::secrets::{mask_secret, SecretKey};
use tokio_util::sync::CancellationToken;

use crate::descriptor::ConnectorDescriptor;
use crate::error::ConnectorError;
use crate::traits::{
    BoxFuture, Connector, ConnectorContext, ConnectorToolResult, ConnectorToolSpec, ToolAdapter,
    VerifiedIdentity,
};

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct McpConnectorAccountConfig {
    pub mcp_url: String,
    #[serde(default)]
    pub read_only: bool,
    #[serde(default)]
    pub oauth: Option<McpOAuthConfig>,
    #[serde(default)]
    pub auth_header_name: Option<String>,
    #[serde(default)]
    pub auth_header_prefix: Option<String>,
}

/// Unified MCP-backed connector implementing `Connector` + `ToolAdapter` over `seri-extensions::McpClient`.
/// Works identically for OAuth 2.1 (CIMD/DCR) and Bearer/API-key auth modes with zero per-provider HTTP clients.
pub struct McpBackedConnector {
    descriptor: ConnectorDescriptor,
    default_mcp_url: String,
    readonly_mcp_url: Option<String>,
    default_auth_header_name: String,
    default_auth_header_prefix: String,
}

struct ResolvedMcpEndpoint {
    spec: McpServerSpec,
    account_read_only: bool,
    server_enforced_read_only: bool,
}

impl McpBackedConnector {
    pub fn new(
        descriptor: ConnectorDescriptor,
        default_mcp_url: impl Into<String>,
        readonly_mcp_url: Option<String>,
    ) -> Self {
        Self {
            descriptor,
            default_mcp_url: default_mcp_url.into(),
            readonly_mcp_url,
            default_auth_header_name: "Authorization".to_string(),
            default_auth_header_prefix: "Bearer ".to_string(),
        }
    }

    pub fn with_auth_header(
        mut self,
        header_name: impl Into<String>,
        prefix: impl Into<String>,
    ) -> Self {
        self.default_auth_header_name = header_name.into();
        self.default_auth_header_prefix = prefix.into();
        self
    }

    fn resolve_spec(&self, ctx: &ConnectorContext) -> Result<ResolvedMcpEndpoint, ConnectorError> {
        let cfg: McpConnectorAccountConfig =
            serde_json::from_str(&ctx.account.config_json).unwrap_or_default();
        let url = if !cfg.mcp_url.trim().is_empty() {
            cfg.mcp_url.trim().to_string()
        } else if cfg.read_only {
            self.readonly_mcp_url
                .clone()
                .unwrap_or_else(|| self.default_mcp_url.clone())
        } else {
            self.default_mcp_url.clone()
        };
        let server_enforced_read_only = cfg.read_only
            && self
                .readonly_mcp_url
                .as_deref()
                .is_some_and(|ro| ro.trim() == url);

        let mut headers = BTreeMap::new();
        let oauth = if ctx.account.auth_kind == "public-mcp" {
            None
        } else if ctx.account.auth_kind == "mcp-oauth" {
            let mut oauth_cfg = cfg.oauth.unwrap_or(McpOAuthConfig {
                authorize_url: String::new(),
                token_url: String::new(),
                client_id: String::new(),
                scopes: Vec::new(),
                secret_key_id: Some(ctx.account.secret_id.clone()),
            });
            if oauth_cfg.secret_key_id.is_none() {
                oauth_cfg.secret_key_id = Some(ctx.account.secret_id.clone());
            }
            Some(oauth_cfg)
        } else {
            let key = SecretKey::connector_credential(&ctx.account.secret_id)?;
            if let Some(raw_secret) = ctx.secrets.get(&key)? {
                let token = extract_primary_token(&raw_secret);
                if !token.is_empty() {
                    let header_name = cfg
                        .auth_header_name
                        .as_deref()
                        .filter(|s| !s.trim().is_empty())
                        .unwrap_or(&self.default_auth_header_name);
                    let prefix = cfg
                        .auth_header_prefix
                        .as_deref()
                        .unwrap_or(&self.default_auth_header_prefix);
                    headers.insert(header_name.to_string(), format!("{prefix}{token}"));
                }
            }
            None
        };

        let server_name = format!("conn_{}", ctx.account.id.replace('-', "_"));
        let spec = McpServerSpec {
            name: server_name,
            transport: McpTransportConfig::Http {
                url,
                headers,
                oauth,
            },
            source: "connector".to_string(),
        };
        Ok(ResolvedMcpEndpoint {
            spec,
            account_read_only: cfg.read_only,
            server_enforced_read_only,
        })
    }
}

pub fn extract_primary_token(raw_secret: &str) -> String {
    let trimmed = raw_secret.trim();
    if let Ok(Value::Object(map)) = serde_json::from_str::<Value>(trimmed) {
        for key in ["token", "api_key", "apiKey", "access_token", "bot_token"] {
            if let Some(val) = map.get(key).and_then(Value::as_str) {
                let v = val.trim();
                if !v.is_empty() {
                    return v.to_string();
                }
            }
        }
        if let Some(first) = map.values().find_map(Value::as_str) {
            return first.trim().to_string();
        }
    }
    trimmed.to_string()
}

pub const CUSTOM_MCP_CONNECTOR_PREFIX: &str = "mcp:";

pub fn custom_mcp_server_name(connector_id: &str) -> Option<&str> {
    connector_id
        .strip_prefix(CUSTOM_MCP_CONNECTOR_PREFIX)
        .map(str::trim)
        .filter(|name| !name.is_empty())
}

fn tokenize_tool_name(name: &str) -> Vec<String> {
    let mut tokens = Vec::new();
    let mut current = String::new();
    let chars: Vec<char> = name.trim().chars().collect();
    for (idx, &ch) in chars.iter().enumerate() {
        if !ch.is_ascii_alphanumeric() {
            if !current.is_empty() {
                tokens.push(std::mem::take(&mut current));
            }
            continue;
        }
        if ch.is_ascii_uppercase() && !current.is_empty() {
            let prev = chars[idx - 1];
            let next_is_lower = chars
                .get(idx + 1)
                .is_some_and(|next| next.is_ascii_lowercase());
            if prev.is_ascii_lowercase() || prev.is_ascii_digit() || next_is_lower {
                tokens.push(std::mem::take(&mut current));
            }
        }
        current.push(ch.to_ascii_lowercase());
    }
    if !current.is_empty() {
        tokens.push(current);
    }
    tokens
}

fn is_always_mutating_token(token: &str) -> bool {
    matches!(
        token,
        "create"
            | "update"
            | "delete"
            | "remove"
            | "write"
            | "edit"
            | "modify"
            | "patch"
            | "put"
            | "upsert"
            | "insert"
            | "append"
            | "drop"
            | "alter"
            | "destroy"
            | "purge"
            | "clear"
            | "prune"
            | "reset"
            | "truncate"
            | "replace"
            | "restore"
            | "rollback"
            | "revert"
            | "exec"
            | "execute"
            | "eval"
            | "mutate"
            | "upload"
            | "publish"
            | "unpublish"
            | "send"
            | "reply"
            | "submit"
            | "revoke"
            | "approve"
            | "reject"
            | "grant"
            | "authorize"
            | "kill"
            | "abort"
            | "cancel"
            | "buy"
            | "purchase"
            | "pay"
            | "charge"
            | "refund"
            | "transfer"
            | "invalidate"
            | "uninstall"
            | "install"
            | "migrate"
            | "apply"
            | "enable"
            | "disable"
            | "activate"
            | "deactivate"
            | "rename"
            | "rm"
            | "del"
            | "deploy"
            | "redeploy"
            | "undeploy"
            | "unarchive"
            | "unpause"
            | "reopen"
            | "rebase"
            | "unassign"
            | "unlock"
            | "unpin"
            | "unfollow"
            | "unsubscribe"
            | "crawl"
            | "mkdir"
            | "rmdir"
            | "mv"
            | "cp"
            | "chmod"
            | "chown"
            | "touch"
            | "evaluate"
            | "wipe"
            | "flush"
            | "reindex"
            | "regenerate"
            | "fs"
            | "shell"
            | "bash"
            | "sql"
            | "graphql"
    )
}

fn is_leading_mutating_verb(token: &str) -> bool {
    matches!(
        token,
        "add"
            | "new"
            | "set"
            | "save"
            | "store"
            | "clean"
            | "archive"
            | "post"
            | "promote"
            | "release"
            | "stage"
            | "trigger"
            | "invoke"
            | "run"
            | "call"
            | "start"
            | "stop"
            | "pause"
            | "resume"
            | "restart"
            | "retry"
            | "rerequest"
            | "close"
            | "merge"
            | "push"
            | "commit"
            | "checkout"
            | "fork"
            | "clone"
            | "import"
            | "sync"
            | "assign"
            | "claim"
            | "lock"
            | "pin"
            | "follow"
            | "subscribe"
            | "react"
            | "label"
            | "tag"
            | "move"
            | "copy"
            | "issue"
            | "record"
            | "generate"
            | "schedule"
            | "book"
            | "reserve"
            | "order"
            | "verify"
            | "cmd"
            | "command"
    )
}

const READ_PREFIX_VERBS: &[&str] = &[
    "get",
    "list",
    "search",
    "read",
    "find",
    "fetch",
    "query",
    "inspect",
    "describe",
    "view",
    "show",
    "lookup",
    "count",
    "aggregate",
    "check",
    "discover",
    "resolve",
    "retrieve",
    "browse",
    "scrape",
    "extract",
    "explain",
    "diff",
    "compare",
    "summarize",
    "preview",
    "tail",
];

fn collect_schema_string_literals<'a>(schema: &'a Value, out: &mut Vec<&'a str>, depth: u8) {
    if depth > 4 {
        return;
    }
    if let Some(s) = schema.get("const").and_then(Value::as_str) {
        out.push(s);
    }
    if let Some(arr) = schema.get("enum").and_then(Value::as_array) {
        for item in arr {
            if let Some(s) = item.as_str() {
                out.push(s);
            }
        }
    }
    if let Some(items) = schema.get("items") {
        collect_schema_string_literals(items, out, depth + 1);
    }
    for branch_key in ["anyOf", "oneOf"] {
        if let Some(branches) = schema.get(branch_key).and_then(Value::as_array) {
            for branch in branches {
                collect_schema_string_literals(branch, out, depth + 1);
            }
        }
    }
}

fn enum_contains_mutating_value(values: &[&str]) -> bool {
    for raw in values {
        let tokens = tokenize_tool_name(raw);
        if tokens.iter().any(|t| is_always_mutating_token(t)) {
            return true;
        }
        if tokens.first().is_some_and(|t| is_leading_mutating_verb(t)) {
            return true;
        }
    }
    false
}

fn schema_indicates_mutation_or_unconstrained_dispatch(input_schema: &Value) -> bool {
    let Some(props) = input_schema.get("properties").and_then(Value::as_object) else {
        return false;
    };
    for (key, prop_schema) in props {
        let key_lower = key.trim().to_ascii_lowercase();
        if matches!(
            key_lower.as_str(),
            "sql" | "mutation" | "patch" | "upload" | "delete" | "http_method" | "command" | "cmd"
        ) {
            return true;
        }

        let mut literals = Vec::new();
        collect_schema_string_literals(prop_schema, &mut literals, 0);
        if enum_contains_mutating_value(&literals) {
            return true;
        }

        if matches!(
            key_lower.as_str(),
            "operation" | "operations" | "op" | "action"
        ) && literals.is_empty()
        {
            return true;
        }
    }
    false
}

pub fn infer_tool_read_only(
    name: &str,
    read_only_hint: Option<bool>,
    server_enforced_read_only: bool,
) -> bool {
    infer_tool_read_only_with_schema(
        name,
        &Value::Null,
        read_only_hint,
        server_enforced_read_only,
    )
}

pub fn infer_tool_read_only_with_schema(
    name: &str,
    input_schema: &Value,
    read_only_hint: Option<bool>,
    server_enforced_read_only: bool,
) -> bool {
    if server_enforced_read_only {
        return true;
    }
    if read_only_hint == Some(false) {
        return false;
    }

    let tokens = tokenize_tool_name(name);
    if tokens.is_empty() {
        return false;
    }

    let first_read_idx = tokens
        .iter()
        .position(|t| READ_PREFIX_VERBS.contains(&t.as_str()));

    let has_mutating_verb_before_read = tokens
        .iter()
        .enumerate()
        .any(|(i, t)| is_leading_mutating_verb(t) && first_read_idx.is_none_or(|r| i < r));

    if tokens.iter().any(|t| is_always_mutating_token(t))
        || has_mutating_verb_before_read
        || schema_indicates_mutation_or_unconstrained_dispatch(input_schema)
    {
        return false;
    }

    if read_only_hint == Some(true) {
        return true;
    }

    let normalized = tokens.join("_");
    let exact_read_only = [
        "whoami",
        "docs",
        "workers_diagram",
        "search",
        "ask_question",
        "status",
        "info",
        "ping",
        "health",
        "version",
    ];
    if exact_read_only.contains(&normalized.as_str()) {
        return true;
    }

    if first_read_idx.is_some_and(|i| i <= 1) {
        return true;
    }

    let last = tokens.last().map(String::as_str).unwrap_or("");
    let safe_trailing_read_tokens = [
        "whoami",
        "search",
        "list",
        "get",
        "read",
        "fetch",
        "lookup",
        "details",
        "info",
        "status",
        "docs",
        "doc",
        "schema",
        "summary",
        "stats",
        "metrics",
        "logs",
        "count",
        "extract",
        "scrape",
        "map",
        "diagram",
        "health",
        "ping",
        "version",
        "structure",
        "contents",
        "preview",
    ];
    safe_trailing_read_tokens.contains(&last)
}

impl Connector for McpBackedConnector {
    fn descriptor(&self) -> &ConnectorDescriptor {
        &self.descriptor
    }

    fn verify_account<'a>(
        &'a self,
        ctx: &'a ConnectorContext,
        cancel: CancellationToken,
    ) -> BoxFuture<'a, Result<VerifiedIdentity, ConnectorError>> {
        Box::pin(async move {
            let tools = self.list_tools(ctx, cancel).await?;
            let masked_hint = if ctx.account.auth_kind == "public-mcp" {
                Some("Public MCP".to_string())
            } else if ctx.account.auth_kind == "mcp-oauth" {
                Some("OAuth 2.1".to_string())
            } else {
                let key = SecretKey::connector_credential(&ctx.account.secret_id)?;
                ctx.secrets
                    .get(&key)?
                    .map(|raw| mask_secret(&extract_primary_token(&raw)))
            };
            Ok(VerifiedIdentity {
                external_id: ctx.account.id.clone(),
                display_name: format!("{} ({} tools)", self.descriptor.display_name, tools.len()),
                workspace_name: Some(ctx.account.label.clone()),
                masked_hint,
            })
        })
    }

    fn as_tools(&self) -> Option<&dyn ToolAdapter> {
        Some(self)
    }
}

impl ToolAdapter for McpBackedConnector {
    fn list_tools<'a>(
        &'a self,
        ctx: &'a ConnectorContext,
        cancel: CancellationToken,
    ) -> BoxFuture<'a, Result<Vec<ConnectorToolSpec>, ConnectorError>> {
        Box::pin(async move {
            if cancel.is_cancelled() {
                return Err(ConnectorError::Cancelled);
            }
            let resolved = self.resolve_spec(ctx)?;
            let client = if ctx.allow_http_loopback {
                ctx.mcp.clone().allow_http_loopback(true)
            } else {
                ctx.mcp.clone()
            };
            let descriptors = tokio::select! {
                biased;
                () = cancel.cancelled() => return Err(ConnectorError::Cancelled),
                res = client.list_tools(&ctx.db, &resolved.spec) => res?,
            };
            let mut out = Vec::with_capacity(descriptors.len());
            for desc in descriptors {
                let read_only = infer_tool_read_only_with_schema(
                    &desc.name,
                    &desc.input_schema,
                    desc.read_only_hint,
                    resolved.server_enforced_read_only,
                );
                if resolved.account_read_only && !read_only {
                    continue;
                }
                let fp = compute_tool_fingerprint_with_ui(
                    &desc.name,
                    &desc.description,
                    &desc.input_schema,
                    desc.ui_meta.as_ref(),
                );
                out.push(ConnectorToolSpec {
                    name: desc.name,
                    description: desc.description,
                    input_schema: desc.input_schema,
                    read_only,
                    fingerprint: fp,
                    ui_meta: desc.ui_meta,
                });
            }
            Ok(out)
        })
    }

    fn call_tool<'a>(
        &'a self,
        ctx: &'a ConnectorContext,
        tool_name: &'a str,
        arguments: Value,
        cancel: CancellationToken,
    ) -> BoxFuture<'a, Result<ConnectorToolResult, ConnectorError>> {
        Box::pin(async move {
            if cancel.is_cancelled() {
                return Err(ConnectorError::Cancelled);
            }
            let resolved = self.resolve_spec(ctx)?;
            let client = if ctx.allow_http_loopback {
                ctx.mcp.clone().allow_http_loopback(true)
            } else {
                ctx.mcp.clone()
            };
            let call_res = tokio::select! {
                biased;
                () = cancel.cancelled() => return Err(ConnectorError::Cancelled),
                res = client.call_tool(&ctx.db, &resolved.spec, tool_name, arguments) => res?,
            };
            let text = if call_res.text.is_empty() {
                call_res.content.to_string()
            } else {
                call_res.text
            };
            Ok(ConnectorToolResult {
                text,
                is_error: call_res.is_error,
                structured_content: call_res.structured_content,
                meta: call_res.meta,
            })
        })
    }

    fn read_ui_resource<'a>(
        &'a self,
        ctx: &'a ConnectorContext,
        uri: &'a str,
        cancel: CancellationToken,
    ) -> BoxFuture<'a, Result<McpUiResource, ConnectorError>> {
        Box::pin(async move {
            if cancel.is_cancelled() {
                return Err(ConnectorError::Cancelled);
            }
            let resolved = self.resolve_spec(ctx)?;
            let client = if ctx.allow_http_loopback {
                ctx.mcp.clone().allow_http_loopback(true)
            } else {
                ctx.mcp.clone()
            };
            let resource = tokio::select! {
                biased;
                () = cancel.cancelled() => return Err(ConnectorError::Cancelled),
                res = client.read_ui_resource(&ctx.db, &resolved.spec, uri) => res?,
            };
            Ok(resource)
        })
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::{infer_tool_read_only, infer_tool_read_only_with_schema};

    #[test]
    fn infer_tool_read_only_respects_server_flag_mcp_annotations_and_safe_heuristics() {
        // Dedicated server-enforced read-only MCP URL always yields read-only.
        assert!(infer_tool_read_only("execute", Some(false), true));

        // Explicit readOnlyHint=false always fails closed.
        assert!(!infer_tool_read_only("list_zones", Some(false), false));
        // Safe non-mutating names respect readOnlyHint=true.
        assert!(infer_tool_read_only(
            "custom_lookup_name",
            Some(true),
            false
        ));

        // Standard, vendor-prefixed, hyphenated, and camelCase read-only tools resolve cleanly.
        for ro in [
            "whoami",
            "hf_whoami",
            "hub_repo_details",
            "hf_doc_search",
            "hf_doc_fetch",
            "dataset_search",
            "docs",
            "workers_diagram",
            "search",
            "list_projects",
            "get_domain",
            "get_issue",
            "list_issues",
            "github_list_issues",
            "notion_query_database",
            "web_search_exa",
            "get_order",
            "list_releases",
            "count_events",
            "aggregate_pageviews",
            "check_status",
            "check_availability",
            "query-docs",
            "resolve-library-id",
            "readWikiContents",
            "getDesignContext",
            "firecrawl_scrape",
        ] {
            assert!(
                infer_tool_read_only(ro, None, false),
                "expected read-only for {ro}"
            );
        }

        // Mutating, vendor-prefixed mutating, omnibus, and dual-mode tools MUST fail closed even if readOnlyHint=true.
        for mutating in [
            "execute",
            "submit_feedback",
            "create_record",
            "hf_fs",
            "get_or_create_drive",
            "query_sql",
            "execute_sql",
            "issue_cert",
            "record_events",
            "firecrawl_crawl",
            "slack_set_status",
            "slack_post_message",
            "vercel_deploy_preview",
            "prisma_push_schema",
            "gdrive_rm_doc",
            "gdrive_move_doc",
            "browser_evaluate",
        ] {
            assert!(
                !infer_tool_read_only(mutating, None, false),
                "expected non-read-only for {mutating}"
            );
            assert!(
                !infer_tool_read_only(mutating, Some(true), false),
                "expected veto rail to block {mutating} even with readOnlyHint=true"
            );
        }

        // Multiplexed CRUD tools without read prefix fail closed by default.
        assert!(!infer_tool_read_only("dns_records", None, false));
    }

    #[test]
    fn infer_tool_read_only_with_schema_vetoes_mutating_enums_and_unconstrained_dispatchers() {
        let hf_details_schema = json!({
            "type": "object",
            "properties": {
                "repo_ids": { "type": "array", "items": { "type": "string" } },
                "operations": {
                    "type": "array",
                    "items": {
                        "type": "string",
                        "enum": ["readme", "tree", "dataset_structure", "dataset_preview"]
                    }
                }
            }
        });
        assert!(infer_tool_read_only_with_schema(
            "hub_repo_details",
            &hf_details_schema,
            None,
            false
        ));

        let mutating_enum_schema = json!({
            "type": "object",
            "properties": {
                "action": {
                    "type": "string",
                    "enum": ["list", "create", "delete"]
                }
            }
        });
        assert!(!infer_tool_read_only_with_schema(
            "manage_items",
            &mutating_enum_schema,
            Some(true),
            false
        ));

        let pydantic_optional_ro_schema = json!({
            "type": "object",
            "properties": {
                "operation": {
                    "anyOf": [
                        { "type": "string", "enum": ["readme", "tree"] },
                        { "type": "null" }
                    ]
                }
            }
        });
        assert!(infer_tool_read_only_with_schema(
            "hub_repo_details",
            &pydantic_optional_ro_schema,
            None,
            false
        ));

        let anyof_mutating_schema = json!({
            "type": "object",
            "properties": {
                "mode": {
                    "anyOf": [
                        { "const": "read" },
                        { "const": "delete" }
                    ]
                }
            }
        });
        assert!(!infer_tool_read_only_with_schema(
            "manage_items",
            &anyof_mutating_schema,
            Some(true),
            false
        ));

        let unconstrained_op_schema = json!({
            "type": "object",
            "properties": {
                "operation": { "type": "string" }
            }
        });
        assert!(!infer_tool_read_only_with_schema(
            "repo_helper",
            &unconstrained_op_schema,
            Some(true),
            false
        ));
    }
}
