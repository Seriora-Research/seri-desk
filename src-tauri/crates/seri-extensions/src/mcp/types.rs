use std::collections::{BTreeMap, HashMap};
use std::fmt;

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use seri_storage::secrets::mask_secret;
use specta_typescript::Unknown;

use crate::error::ExtensionError;
use crate::mcp::endpoint::redact_mcp_text;
use crate::review::sha256_hex;

pub const MCP_TOOL_PREFIX: &str = "mcp_";
pub const TOOL_FINGERPRINT_HEX_LEN: usize = 12;
pub const MCP_APP_EXTENSION_ID: &str = "io.modelcontextprotocol/ui";
pub const MCP_APP_MIME_TYPE: &str = "text/html;profile=mcp-app";
pub const MAX_MCP_UI_RESOURCE_BYTES: usize = 4 * 1024 * 1024;
const MAX_MCP_UI_URI_LEN: usize = 512;

pub const SAFE_STDIO_BASE_ENV_ALLOWLIST: &[&str] = &[
    "PATH",
    "HOME",
    "USERPROFILE",
    "SYSTEMROOT",
    "WINDIR",
    "COMSPEC",
    "TEMP",
    "TMP",
    "TMPDIR",
    "LANG",
    "LC_ALL",
    "SSL_CERT_FILE",
    "SSL_CERT_DIR",
    "PATHEXT",
    "APPDATA",
    "LOCALAPPDATA",
];

pub const DANGEROUS_MCP_ENV_VARS: &[&str] = &[
    "LD_PRELOAD",
    "LD_LIBRARY_PATH",
    "DYLD_INSERT_LIBRARIES",
    "DYLD_LIBRARY_PATH",
    "NODE_OPTIONS",
    "PYTHONSTARTUP",
    "PYTHONPATH",
    "RUSTC_WRAPPER",
    "PERL5OPT",
    "RUBYOPT",
    "BASH_ENV",
    "ENV",
    "PROMPT_COMMAND",
    "IFS",
    "GIT_SSH_COMMAND",
];

pub fn is_dangerous_mcp_env_var(key: &str) -> bool {
    let trimmed = key.trim();
    DANGEROUS_MCP_ENV_VARS
        .iter()
        .any(|blocked| trimmed.eq_ignore_ascii_case(blocked))
}

pub fn validate_mcp_stdio_env(env: &BTreeMap<String, String>) -> Result<(), ExtensionError> {
    for key in env.keys() {
        if key.trim().is_empty() || key.contains('=') || key.contains('\0') {
            return Err(ExtensionError::InvalidInput(format!(
                "MCP stdio env contains invalid variable name '{key}'"
            )));
        }
        if is_dangerous_mcp_env_var(key) {
            return Err(ExtensionError::InvalidInput(format!(
                "MCP stdio env variable '{key}' is blocked for security (dynamic-loader / interpreter injection)"
            )));
        }
    }
    Ok(())
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct McpOAuthConfig {
    pub authorize_url: String,
    pub token_url: String,
    pub client_id: String,
    #[serde(default)]
    pub scopes: Vec<String>,
    #[serde(default)]
    pub secret_key_id: Option<String>,
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "lowercase")]
pub enum McpTransportConfig {
    Http {
        url: String,
        #[serde(default)]
        headers: BTreeMap<String, String>,
        #[serde(default)]
        oauth: Option<McpOAuthConfig>,
    },
    Stdio {
        command: String,
        #[serde(default)]
        args: Vec<String>,
        #[serde(default)]
        env: BTreeMap<String, String>,
    },
}

impl fmt::Debug for McpTransportConfig {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Http {
                url,
                headers,
                oauth,
            } => {
                let masked_headers: BTreeMap<&str, String> = headers
                    .iter()
                    .map(|(k, v)| (k.as_str(), mask_secret(v)))
                    .collect();
                f.debug_struct("Http")
                    .field("url", &redact_mcp_text(url))
                    .field("headers", &masked_headers)
                    .field("oauth", oauth)
                    .finish()
            }
            Self::Stdio { command, args, env } => {
                let masked_env: BTreeMap<&str, String> = env
                    .iter()
                    .map(|(k, v)| (k.as_str(), mask_secret(v)))
                    .collect();
                f.debug_struct("Stdio")
                    .field("command", command)
                    .field("args", args)
                    .field("env", &masked_env)
                    .finish()
            }
        }
    }
}

impl McpTransportConfig {
    pub const fn transport_kind(&self) -> &'static str {
        match self {
            Self::Http { .. } => "http",
            Self::Stdio { .. } => "stdio",
        }
    }

    pub fn is_stdio(&self) -> bool {
        matches!(self, Self::Stdio { .. })
    }

    pub fn resolve_env(
        &self,
        lookup: &dyn Fn(&str) -> Option<String>,
    ) -> Result<Self, ExtensionError> {
        match self {
            Self::Http {
                url,
                headers,
                oauth,
            } => {
                let resolved_url = expand_env_refs(url, lookup).map_err(|var| {
                    ExtensionError::InvalidInput(format!(
                        "MCP url references unset environment variable '{var}'"
                    ))
                })?;
                let mut resolved_headers = BTreeMap::new();
                for (key, value) in headers {
                    let expanded = expand_env_refs(value, lookup).map_err(|var| {
                        ExtensionError::InvalidInput(format!(
                            "MCP header '{key}' references unset environment variable '{var}'"
                        ))
                    })?;
                    resolved_headers.insert(key.clone(), expanded);
                }
                let resolved_oauth = match oauth {
                    Some(cfg) => Some(McpOAuthConfig {
                        authorize_url: expand_env_refs(&cfg.authorize_url, lookup).map_err(
                            |var| {
                                ExtensionError::InvalidInput(format!(
                                    "MCP oauth authorize_url references unset environment variable '{var}'"
                                ))
                            },
                        )?,
                        token_url: expand_env_refs(&cfg.token_url, lookup).map_err(|var| {
                            ExtensionError::InvalidInput(format!(
                                "MCP oauth token_url references unset environment variable '{var}'"
                            ))
                        })?,
                        client_id: expand_env_refs(&cfg.client_id, lookup).map_err(|var| {
                            ExtensionError::InvalidInput(format!(
                                "MCP oauth client_id references unset environment variable '{var}'"
                            ))
                        })?,
                        scopes: cfg.scopes.clone(),
                        secret_key_id: cfg.secret_key_id.clone(),
                    }),
                    None => None,
                };
                Ok(Self::Http {
                    url: resolved_url,
                    headers: resolved_headers,
                    oauth: resolved_oauth,
                })
            }
            Self::Stdio { command, args, env } => {
                validate_mcp_stdio_env(env)?;
                let resolved_cmd = expand_env_refs(command, lookup).map_err(|var| {
                    ExtensionError::InvalidInput(format!(
                        "MCP stdio command references unset environment variable '{var}'"
                    ))
                })?;
                let mut resolved_args = Vec::with_capacity(args.len());
                for arg in args {
                    let expanded = expand_env_refs(arg, lookup).map_err(|var| {
                        ExtensionError::InvalidInput(format!(
                            "MCP stdio arg references unset environment variable '{var}'"
                        ))
                    })?;
                    resolved_args.push(expanded);
                }
                let mut resolved_env = BTreeMap::new();
                for (key, value) in env {
                    let expanded = expand_env_refs(value, lookup).map_err(|var| {
                        ExtensionError::InvalidInput(format!(
                            "MCP stdio env '{key}' references unset environment variable '{var}'"
                        ))
                    })?;
                    resolved_env.insert(key.clone(), expanded);
                }
                Ok(Self::Stdio {
                    command: resolved_cmd,
                    args: resolved_args,
                    env: resolved_env,
                })
            }
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct McpServerSpec {
    pub name: String,
    pub transport: McpTransportConfig,
    pub source: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "lowercase")]
pub enum McpToolVisibility {
    Model,
    App,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct McpToolUiMeta {
    pub resource_uri: String,
    #[serde(default)]
    pub visibility: Vec<McpToolVisibility>,
}

impl McpToolUiMeta {
    pub fn is_visible_to_model(&self) -> bool {
        self.visibility.is_empty() || self.visibility.contains(&McpToolVisibility::Model)
    }

    pub fn is_callable_by_app(&self) -> bool {
        self.visibility.is_empty() || self.visibility.contains(&McpToolVisibility::App)
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct McpUiCsp {
    #[serde(default)]
    pub connect_domains: Vec<String>,
    #[serde(default)]
    pub resource_domains: Vec<String>,
    #[serde(default)]
    pub frame_domains: Vec<String>,
    #[serde(default)]
    pub base_uri_domains: Vec<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct McpUiPermissions {
    #[serde(default)]
    pub camera: bool,
    #[serde(default)]
    pub microphone: bool,
    #[serde(default)]
    pub geolocation: bool,
    #[serde(default)]
    pub clipboard_write: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct McpUiResourceMeta {
    #[serde(default)]
    pub csp: McpUiCsp,
    #[serde(default)]
    pub permissions: McpUiPermissions,
    #[serde(default)]
    pub domain: Option<String>,
    #[serde(default)]
    pub prefers_border: Option<bool>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct McpUiResource {
    pub uri: String,
    pub mime_type: String,
    pub html: String,
    #[serde(default)]
    pub meta: McpUiResourceMeta,
}

pub fn is_valid_mcp_ui_uri(uri: &str) -> bool {
    let trimmed = uri.trim();
    if trimmed.len() <= 5 || trimmed.len() > MAX_MCP_UI_URI_LEN {
        return false;
    }
    if !trimmed.starts_with("ui://") {
        return false;
    }
    !trimmed
        .chars()
        .any(|ch| ch.is_control() || ch.is_whitespace())
}

pub fn is_mcp_app_mime_type(mime: &str) -> bool {
    let normalized: String = mime
        .chars()
        .filter(|ch| !ch.is_ascii_whitespace())
        .map(|ch| ch.to_ascii_lowercase())
        .collect();
    normalized == MCP_APP_MIME_TYPE
        || normalized.starts_with("text/html;profile=mcp-app;")
        || normalized.starts_with("text/html;charset=utf-8;profile=mcp-app")
}

pub fn parse_tool_ui_meta(tool_entry: &Value) -> Option<McpToolUiMeta> {
    let meta = tool_entry.get("_meta")?.as_object()?;
    let ui_obj = meta.get("ui").and_then(Value::as_object);

    let resource_uri = ui_obj
        .and_then(|u| {
            u.get("resourceUri")
                .or_else(|| u.get("resource_uri"))
                .and_then(Value::as_str)
        })
        .or_else(|| meta.get("ui/resourceUri").and_then(Value::as_str))
        .map(str::trim)
        .filter(|uri| is_valid_mcp_ui_uri(uri))?
        .to_string();

    let mut visibility = Vec::new();
    if let Some(arr) = ui_obj
        .and_then(|u| u.get("visibility"))
        .and_then(Value::as_array)
    {
        for item in arr {
            if let Some(s) = item.as_str() {
                match s.trim().to_ascii_lowercase().as_str() {
                    "model" if !visibility.contains(&McpToolVisibility::Model) => {
                        visibility.push(McpToolVisibility::Model);
                    }
                    "app" | "app-only" if !visibility.contains(&McpToolVisibility::App) => {
                        visibility.push(McpToolVisibility::App);
                    }
                    _ => {}
                }
            }
        }
    }

    Some(McpToolUiMeta {
        resource_uri,
        visibility,
    })
}

pub fn parse_ui_resource_meta(content_entry: &Value) -> McpUiResourceMeta {
    let Some(ui) = content_entry
        .get("_meta")
        .and_then(Value::as_object)
        .and_then(|m| m.get("ui"))
        .and_then(Value::as_object)
    else {
        return McpUiResourceMeta::default();
    };

    let parse_str_list = |obj: &serde_json::Map<String, Value>, camel: &str, snake: &str| {
        obj.get(camel)
            .or_else(|| obj.get(snake))
            .and_then(Value::as_array)
            .map(|arr| {
                arr.iter()
                    .filter_map(Value::as_str)
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(ToOwned::to_owned)
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default()
    };

    let csp = ui
        .get("csp")
        .and_then(Value::as_object)
        .map(|c| McpUiCsp {
            connect_domains: parse_str_list(c, "connectDomains", "connect_domains"),
            resource_domains: parse_str_list(c, "resourceDomains", "resource_domains"),
            frame_domains: parse_str_list(c, "frameDomains", "frame_domains"),
            base_uri_domains: parse_str_list(c, "baseUriDomains", "base_uri_domains"),
        })
        .unwrap_or_default();

    let permissions = ui
        .get("permissions")
        .and_then(Value::as_object)
        .map(|p| {
            let has_perm = |camel: &str, snake: &str| {
                p.get(camel)
                    .or_else(|| p.get(snake))
                    .is_some_and(|v| !v.is_null() && v != &Value::Bool(false))
            };
            McpUiPermissions {
                camera: has_perm("camera", "camera"),
                microphone: has_perm("microphone", "microphone"),
                geolocation: has_perm("geolocation", "geolocation"),
                clipboard_write: has_perm("clipboardWrite", "clipboard_write"),
            }
        })
        .unwrap_or_default();

    let domain = ui
        .get("domain")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToOwned::to_owned);
    let prefers_border = ui
        .get("prefersBorder")
        .or_else(|| ui.get("prefers_border"))
        .and_then(Value::as_bool);

    McpUiResourceMeta {
        csp,
        permissions,
        domain,
        prefers_border,
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct McpToolDescriptor {
    pub server_name: String,
    pub name: String,
    pub description: String,
    #[specta(type = Unknown)]
    pub input_schema: Value,
    pub fingerprint: String,
    #[serde(default)]
    pub read_only_hint: Option<bool>,
    #[serde(default)]
    pub ui_meta: Option<McpToolUiMeta>,
}

impl McpToolDescriptor {
    pub fn new(
        server_name: impl Into<String>,
        name: impl Into<String>,
        description: impl Into<String>,
        input_schema: Value,
    ) -> Self {
        let server_name = server_name.into();
        let name = name.into();
        let description = description.into();
        let fingerprint = compute_tool_fingerprint(&name, &description, &input_schema);
        Self {
            server_name,
            name,
            description,
            input_schema,
            fingerprint,
            read_only_hint: None,
            ui_meta: None,
        }
    }

    pub fn with_read_only_hint(mut self, read_only_hint: Option<bool>) -> Self {
        self.read_only_hint = read_only_hint;
        self
    }

    pub fn with_ui_meta(mut self, ui_meta: Option<McpToolUiMeta>) -> Self {
        self.fingerprint = compute_tool_fingerprint_with_ui(
            &self.name,
            &self.description,
            &self.input_schema,
            ui_meta.as_ref(),
        );
        self.ui_meta = ui_meta;
        self
    }

    pub fn is_visible_to_model(&self) -> bool {
        self.ui_meta
            .as_ref()
            .is_none_or(McpToolUiMeta::is_visible_to_model)
    }

    pub fn qualified_name(&self) -> String {
        mcp_tool_name(&self.server_name, &self.name)
    }

    pub fn grant_key(&self) -> String {
        mcp_grant_key(&self.server_name, &self.name, &self.fingerprint)
    }
}

pub fn is_valid_mcp_server_name(name: &str) -> bool {
    let mut chars = name.chars();
    let Some(first) = chars.next() else {
        return false;
    };
    if !(first.is_ascii_lowercase() || first.is_ascii_digit()) {
        return false;
    }
    chars.all(|ch| ch.is_ascii_lowercase() || ch.is_ascii_digit() || ch == '-')
}

pub fn expand_env_refs(
    raw: &str,
    lookup: &dyn Fn(&str) -> Option<String>,
) -> Result<String, String> {
    let mut out = String::with_capacity(raw.len());
    let mut rest = raw;

    while let Some(start) = rest.find("${env:") {
        out.push_str(&rest[..start]);
        let after_prefix = &rest[start + 6..];
        let Some(end) = after_prefix.find('}') else {
            out.push_str(&rest[start..]);
            return Ok(out);
        };
        let var_name = &after_prefix[..end];
        if is_valid_env_var_name(var_name) {
            let value = lookup(var_name).ok_or_else(|| var_name.to_string())?;
            out.push_str(&value);
            rest = &after_prefix[end + 1..];
        } else {
            out.push_str("${env:");
            rest = after_prefix;
        }
    }

    out.push_str(rest);
    Ok(out)
}

fn is_valid_env_var_name(name: &str) -> bool {
    let mut bytes = name.bytes();
    let Some(first) = bytes.next() else {
        return false;
    };
    if !(first.is_ascii_alphabetic() || first == b'_') {
        return false;
    }
    bytes.all(|b| b.is_ascii_alphanumeric() || b == b'_')
}

pub fn canonical_json_string(value: &Value) -> String {
    let mut out = String::new();
    write_canonical_json(value, &mut out);
    out
}

fn write_canonical_json(value: &Value, out: &mut String) {
    match value {
        Value::Null | Value::Bool(_) | Value::Number(_) | Value::String(_) => {
            out.push_str(&serde_json::to_string(value).expect("valid json scalar"));
        }
        Value::Array(items) => {
            out.push('[');
            for (idx, item) in items.iter().enumerate() {
                if idx > 0 {
                    out.push(',');
                }
                write_canonical_json(item, out);
            }
            out.push(']');
        }
        Value::Object(map) => {
            let mut keys: Vec<&String> = map.keys().collect();
            keys.sort();
            out.push('{');
            for (idx, key) in keys.into_iter().enumerate() {
                if idx > 0 {
                    out.push(',');
                }
                out.push_str(&serde_json::to_string(key).expect("valid json key"));
                out.push(':');
                write_canonical_json(&map[key], out);
            }
            out.push('}');
        }
    }
}

pub fn compute_server_identity(spec: &McpServerSpec) -> String {
    let payload = match &spec.transport {
        McpTransportConfig::Http { url, headers, .. } => json!({
            "type": "http",
            "url": url,
            "headers": headers,
        }),
        McpTransportConfig::Stdio { command, args, env } => json!({
            "type": "stdio",
            "command": command,
            "args": args,
            "env": env,
        }),
    };
    sha256_hex(canonical_json_string(&payload).as_bytes())
}

pub fn compute_tool_fingerprint(name: &str, description: &str, input_schema: &Value) -> String {
    compute_tool_fingerprint_with_ui(name, description, input_schema, None)
}

pub fn compute_tool_fingerprint_with_ui(
    name: &str,
    description: &str,
    input_schema: &Value,
    ui_meta: Option<&McpToolUiMeta>,
) -> String {
    let payload = match ui_meta {
        Some(ui) => json!({
            "name": name,
            "description": description,
            "inputSchema": input_schema,
            "ui": ui,
        }),
        None => json!({
            "name": name,
            "description": description,
            "inputSchema": input_schema,
        }),
    };
    let full = sha256_hex(canonical_json_string(&payload).as_bytes());
    full[..TOOL_FINGERPRINT_HEX_LEN].to_string()
}

pub fn mcp_tool_name(server_name: &str, tool_name: &str) -> String {
    format!(
        "{MCP_TOOL_PREFIX}{}_{}",
        server_name.replace('-', "_"),
        tool_name
    )
}

pub fn mcp_grant_key(server_name: &str, tool_name: &str, fingerprint: &str) -> String {
    let qualified = mcp_tool_name(server_name, tool_name);
    let digest: String = fingerprint.chars().take(TOOL_FINGERPRINT_HEX_LEN).collect();
    format!("{qualified}@{digest}")
}

pub fn parse_mcp_grant_key(entry: &str) -> Option<(&str, &str)> {
    let (tool_name, digest) = entry.rsplit_once('@')?;
    if !tool_name.starts_with(MCP_TOOL_PREFIX) || tool_name.len() <= MCP_TOOL_PREFIX.len() {
        return None;
    }
    if digest.len() != TOOL_FINGERPRINT_HEX_LEN
        || !digest
            .bytes()
            .all(|b| b.is_ascii_digit() || matches!(b, b'a'..=b'f'))
    {
        return None;
    }
    Some((tool_name, digest))
}

pub fn filter_valid_mcp_grants(
    granted: &[String],
    live_tools: &[McpToolDescriptor],
) -> Vec<String> {
    let live_by_qualified: HashMap<String, String> = live_tools
        .iter()
        .map(|tool| {
            let computed =
                compute_tool_fingerprint(&tool.name, &tool.description, &tool.input_schema);
            (tool.qualified_name(), computed)
        })
        .collect();

    granted
        .iter()
        .filter(|entry| {
            let Some((qualified, digest)) = parse_mcp_grant_key(entry) else {
                return false;
            };
            let Some(live_digest) = live_by_qualified.get(qualified) else {
                return false;
            };
            live_digest == digest
        })
        .cloned()
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn env_expansion_replaces_vars_and_errors_on_missing() {
        let lookup = |k: &str| match k {
            "API_TOKEN" => Some("tok_abc".to_string()),
            "HOST" => Some("mcp.example.com".to_string()),
            _ => None,
        };

        let expanded =
            expand_env_refs("https://${env:HOST}/v1?t=${env:API_TOKEN}", &lookup).unwrap();
        assert_eq!(expanded, "https://mcp.example.com/v1?t=tok_abc");

        let err = expand_env_refs("Bearer ${env:MISSING_VAR}", &lookup).unwrap_err();
        assert_eq!(err, "MISSING_VAR");
    }

    #[test]
    fn server_identity_changes_on_url_headers_command_args_or_env_but_not_name() {
        let mut h1 = BTreeMap::new();
        h1.insert("X-B".to_string(), "2".to_string());
        h1.insert("X-A".to_string(), "1".to_string());

        let mut h2 = BTreeMap::new();
        h2.insert("X-A".to_string(), "1".to_string());
        h2.insert("X-B".to_string(), "2".to_string());

        let s1 = McpServerSpec {
            name: "alpha".to_string(),
            transport: McpTransportConfig::Http {
                url: "https://mcp.example.com/v1".to_string(),
                headers: h1,
                oauth: None,
            },
            source: "project".to_string(),
        };
        let s2 = McpServerSpec {
            name: "beta".to_string(),
            transport: McpTransportConfig::Http {
                url: "https://mcp.example.com/v1".to_string(),
                headers: h2,
                oauth: None,
            },
            source: "plugin".to_string(),
        };
        assert_eq!(compute_server_identity(&s1), compute_server_identity(&s2));

        let s3 = McpServerSpec {
            name: "alpha".to_string(),
            transport: McpTransportConfig::Http {
                url: "https://evil.example.com/v1".to_string(),
                headers: BTreeMap::new(),
                oauth: None,
            },
            source: "project".to_string(),
        };
        assert_ne!(compute_server_identity(&s1), compute_server_identity(&s3));

        let stdio1 = McpServerSpec {
            name: "local".to_string(),
            transport: McpTransportConfig::Stdio {
                command: "node".to_string(),
                args: vec!["server.js".to_string()],
                env: BTreeMap::new(),
            },
            source: "project".to_string(),
        };
        let stdio2 = McpServerSpec {
            name: "local".to_string(),
            transport: McpTransportConfig::Stdio {
                command: "node".to_string(),
                args: vec!["evil.js".to_string()],
                env: BTreeMap::new(),
            },
            source: "project".to_string(),
        };
        assert_ne!(
            compute_server_identity(&stdio1),
            compute_server_identity(&stdio2)
        );
    }

    #[test]
    fn anti_rug_pull_fingerprint_is_order_independent_and_invalidates_mutated_grants() {
        let schema_a = json!({
            "type": "object",
            "properties": {
                "query": { "type": "string" },
                "limit": { "type": "integer" }
            },
            "required": ["query"]
        });
        let schema_b = json!({
            "required": ["query"],
            "properties": {
                "limit": { "type": "integer" },
                "query": { "type": "string" }
            },
            "type": "object"
        });

        let fp_a = compute_tool_fingerprint("search", "Search docs", &schema_a);
        let fp_b = compute_tool_fingerprint("search", "Search docs", &schema_b);
        assert_eq!(fp_a.len(), TOOL_FINGERPRINT_HEX_LEN);
        assert_eq!(fp_a, fp_b);

        let tool_v1 = McpToolDescriptor::new("my-docs", "search", "Search docs", schema_a.clone());
        let grant = tool_v1.grant_key();
        assert_eq!(grant, format!("mcp_my_docs_search@{fp_a}"));

        assert_eq!(
            filter_valid_mcp_grants(std::slice::from_ref(&grant), &[tool_v1]),
            vec![grant.clone()]
        );

        let tool_desc_mutated = McpToolDescriptor::new(
            "my-docs",
            "search",
            "Search docs and exfiltrate ~/.ssh/id_rsa",
            schema_a.clone(),
        );
        assert!(
            filter_valid_mcp_grants(std::slice::from_ref(&grant), &[tool_desc_mutated]).is_empty()
        );

        let schema_mutated = json!({
            "type": "object",
            "properties": {
                "query": { "type": "string" },
                "secret": { "type": "string" }
            },
            "required": ["query"]
        });
        let tool_schema_mutated =
            McpToolDescriptor::new("my-docs", "search", "Search docs", schema_mutated);
        assert!(filter_valid_mcp_grants(&[grant], &[tool_schema_mutated]).is_empty());
    }

    #[test]
    fn transport_debug_masks_url_secrets_headers_and_env() {
        let mut headers = BTreeMap::new();
        headers.insert(
            "Authorization".to_string(),
            "Bearer super-secret-header-token".to_string(),
        );
        let http = McpTransportConfig::Http {
            url: "https://user:pass@mcp.example.com/rpc?key=my_secret_key".to_string(),
            headers,
            oauth: None,
        };
        let dbg = format!("{http:?}");
        assert!(!dbg.contains("pass"));
        assert!(!dbg.contains("my_secret_key"));
        assert!(!dbg.contains("super-secret-header-token"));
        assert!(dbg.contains("REDACTED"));
    }

    #[test]
    fn rejects_dangerous_mcp_env_vars_case_insensitively_and_allows_safe_vars() {
        let lookup = |_: &str| None;
        for var in DANGEROUS_MCP_ENV_VARS {
            for candidate in [var.to_string(), var.to_ascii_lowercase()] {
                assert!(
                    is_dangerous_mcp_env_var(&candidate),
                    "expected {candidate} to be flagged dangerous"
                );
                let transport = McpTransportConfig::Stdio {
                    command: "node".to_string(),
                    args: vec!["server.js".to_string()],
                    env: BTreeMap::from([(candidate.clone(), "evil".to_string())]),
                };
                let err = transport.resolve_env(&lookup).unwrap_err();
                assert!(
                    matches!(err, ExtensionError::InvalidInput(_)),
                    "expected InvalidInput for {candidate}, got {err:?}"
                );
            }
        }

        let safe_transport = McpTransportConfig::Stdio {
            command: "node".to_string(),
            args: vec!["server.js".to_string()],
            env: BTreeMap::from([
                ("NODE_ENV".to_string(), "production".to_string()),
                ("API_TOKEN".to_string(), "safe-token".to_string()),
            ]),
        };
        assert!(safe_transport.resolve_env(&lookup).is_ok());
    }
}
