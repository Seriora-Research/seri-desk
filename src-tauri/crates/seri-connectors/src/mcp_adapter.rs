use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::Value;
use seri_extensions::{
    compute_tool_fingerprint, McpOAuthConfig, McpServerSpec, McpTransportConfig,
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

    fn resolve_spec(
        &self,
        ctx: &ConnectorContext,
    ) -> Result<(McpServerSpec, bool), ConnectorError> {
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
        Ok((spec, cfg.read_only))
    }
}

pub(crate) fn extract_primary_token(raw_secret: &str) -> String {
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

pub fn infer_tool_read_only(
    name: &str,
    read_only_hint: Option<bool>,
    force_read_only: bool,
) -> bool {
    if force_read_only {
        return true;
    }
    if let Some(hint) = read_only_hint {
        return hint;
    }
    let lower = name.trim().to_ascii_lowercase();
    let exact_read_only = [
        "whoami",
        "docs",
        "dns_records",
        "workers_diagram",
        "search",
        "ask_question",
        "status",
        "info",
        "ping",
        "health",
        "version",
    ];
    if exact_read_only.contains(&lower.as_str()) {
        return true;
    }
    let prefixes = [
        "get_",
        "list_",
        "search_",
        "read_",
        "find_",
        "fetch_",
        "query_",
        "inspect_",
        "describe_",
        "view_",
        "show_",
        "lookup_",
        "count_",
        "aggregate_",
        "check_",
        "ask_",
    ];
    prefixes.iter().any(|p| lower.starts_with(p))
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
            let (spec, force_ro) = self.resolve_spec(ctx)?;
            let client = if ctx.allow_http_loopback {
                ctx.mcp.clone().allow_http_loopback(true)
            } else {
                ctx.mcp.clone()
            };
            let descriptors = tokio::select! {
                biased;
                () = cancel.cancelled() => return Err(ConnectorError::Cancelled),
                res = client.list_tools(&ctx.db, &spec) => res?,
            };
            let mut out = Vec::with_capacity(descriptors.len());
            for desc in descriptors {
                let fp =
                    compute_tool_fingerprint(&desc.name, &desc.description, &desc.input_schema);
                let read_only = infer_tool_read_only(&desc.name, desc.read_only_hint, force_ro);
                out.push(ConnectorToolSpec {
                    name: desc.name,
                    description: desc.description,
                    input_schema: desc.input_schema,
                    read_only,
                    fingerprint: fp,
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
            let (spec, _force_ro) = self.resolve_spec(ctx)?;
            let client = if ctx.allow_http_loopback {
                ctx.mcp.clone().allow_http_loopback(true)
            } else {
                ctx.mcp.clone()
            };
            let call_res = tokio::select! {
                biased;
                () = cancel.cancelled() => return Err(ConnectorError::Cancelled),
                res = client.call_tool(&ctx.db, &spec, tool_name, arguments) => res?,
            };
            let text = if call_res.text.is_empty() {
                call_res.content.to_string()
            } else {
                call_res.text
            };
            Ok(ConnectorToolResult {
                text,
                is_error: call_res.is_error,
            })
        })
    }
}

#[cfg(test)]
mod tests {
    use super::infer_tool_read_only;

    #[test]
    fn infer_tool_read_only_respects_force_flag_mcp_annotations_and_heuristics() {
        // Explicit force_read_only always wins.
        assert!(infer_tool_read_only("execute", Some(false), true));

        // MCP annotations.readOnlyHint overrides name heuristics in both directions.
        assert!(infer_tool_read_only(
            "custom_mutate_name",
            Some(true),
            false
        ));
        assert!(!infer_tool_read_only("list_zones", Some(false), false));

        // Without annotations, known Cloudflare and standard read-only names are read-only.
        for ro in [
            "whoami",
            "docs",
            "dns_records",
            "workers_diagram",
            "search",
            "list_projects",
            "get_domain",
            "count_events",
            "aggregate_pageviews",
            "check_status",
        ] {
            assert!(
                infer_tool_read_only(ro, None, false),
                "expected read-only for {ro}"
            );
        }
        assert!(!infer_tool_read_only("execute", None, false));
        assert!(!infer_tool_read_only("submit_feedback", None, false));
        assert!(!infer_tool_read_only("create_record", None, false));
    }
}
