use std::sync::Arc;
use std::time::Duration;

use serde::Deserialize;
use serde_json::{json, Value};
use seri_core::InterruptRequest;
use seri_storage::models::ConnectorBindingKind;
use seri_storage::redact::redact_text;
use seri_storage::secrets::SecretKey;
use tokio::sync::mpsc;
use tokio::task::JoinHandle;
use tokio_util::sync::CancellationToken;
use url::{form_urlencoded, Url};

use crate::builtins::telegram::parse_approval_callback_data;
use crate::descriptor::{
    AuthFlowSpec, ConfigFieldSpec, ConfigFieldType, ConnectorAuthMode, ConnectorBackendKind,
    ConnectorCapabilities, ConnectorCategory, ConnectorDescriptor, SetupHelperAction,
};
use crate::error::ConnectorError;
use crate::mcp_adapter::McpBackedConnector;
use crate::runtime::{sanitize_outbound_text, BridgeRoutingPolicy};
use crate::traits::{
    ApprovalRenderer, BoxFuture, ChannelAdapter, ChannelFormattingProfile, ChannelMarkdownDialect,
    ChannelSession, Connector, ConnectorContext, ConnectorToolResult, ConnectorToolSpec,
    DownloadedAttachment, InboundAttachmentKind, InboundAttachmentRef, InboundEnvelope,
    InboundEvent, OutboundButton, OutboundButtonStyle, OutboundMessage, OutboundTarget,
    RemoteApprovalAction, SentMessageReceipt, ToolAdapter, VerifiedIdentity,
};
use crate::transport::{now_ms, run_websocket_loop, WsFrameControl, WsUrlOutcome};

const DEFAULT_SLACK_API_BASE: &str = "https://slack.com/api";
const SLACK_MCP_ENDPOINT: &str = "https://mcp.slack.com/mcp";
const MAX_DOWNLOAD_BYTES: usize = 20 * 1024 * 1024;
const APPROVAL_CALLBACK_PREFIX: &str = "seri:appr:";

pub const SLACK_APP_MANIFEST_YAML: &str = r#"display_information:
  name: Seri Desktop
  description: Local-first AI coding assistant bridge (Socket Mode)
features:
  bot_user:
    display_name: Seri
    always_online: true
oauth_config:
  scopes:
    bot:
      - app_mentions:read
      - channels:history
      - channels:read
      - chat:write
      - files:read
      - im:history
      - im:read
      - im:write
      - users:read
settings:
  event_subscriptions:
    bot_events:
      - app_mention
      - message.im
  interactivity:
    is_enabled: true
  org_deploy_enabled: false
  socket_mode_enabled: true
  token_rotation_enabled: false
"#;

pub fn build_slack_manifest_create_url() -> String {
    let encoded: String =
        form_urlencoded::byte_serialize(SLACK_APP_MANIFEST_YAML.as_bytes()).collect();
    format!("https://api.slack.com/apps?new_app=1&manifest_yaml={encoded}")
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
struct SlackAccountConfig {
    #[serde(default)]
    base_url: Option<String>,
}

#[derive(Debug, Clone)]
struct SlackCredentials {
    bot_token: String,
    app_token: String,
}

#[derive(Debug, Deserialize)]
struct SlackApiEnvelope {
    ok: bool,
    error: Option<String>,
    #[serde(flatten)]
    extra: Value,
}

pub struct SlackConnector {
    descriptor: ConnectorDescriptor,
    mcp_fallback: McpBackedConnector,
}

impl Default for SlackConnector {
    fn default() -> Self {
        Self::new()
    }
}

impl SlackConnector {
    pub fn new() -> Self {
        let full_caps = ConnectorCapabilities {
            chat_channel: true,
            tools: true,
            triggers: false,
            remote_approvals: true,
            streaming_edits: true,
            threads: true,
            attachments_in: true,
            attachments_out: false,
            reactions: false,
        };
        let mcp_only_caps = ConnectorCapabilities {
            tools: true,
            ..Default::default()
        };

        let descriptor = ConnectorDescriptor {
            id: "slack".to_string(),
            display_name: "Slack".to_string(),
            tagline: "Chat with Seri via Slack Socket Mode, approve actions with Block Kit buttons, or use Slack MCP tools.".to_string(),
            category: ConnectorCategory::TeamChat,
            backend: ConnectorBackendKind::Hybrid,
            icon_key: "slack".to_string(),
            docs_url: Some("https://api.slack.com/apis/socket-mode".to_string()),
            capabilities: full_caps,
            auth_modes: vec![
                ConnectorAuthMode {
                    id: "socket-mode".to_string(),
                    label: "Full Chat Bridge (Socket Mode)".to_string(),
                    badge: Some("Recommended".to_string()),
                    description: "1-click prefilled Slack App Manifest + Socket Mode WSS. Runs 100% outbound from your machine with Block Kit approvals and thread replies.".to_string(),
                    unlocked_capabilities: full_caps,
                    flow: AuthFlowSpec::SecretPaste {
                        helper_actions: vec![
                            SetupHelperAction::OpenUrl {
                                label: "Create Slack App (1-Click Manifest)".to_string(),
                                url: build_slack_manifest_create_url(),
                            },
                            SetupHelperAction::CopySnippet {
                                label: "Copy Manifest YAML".to_string(),
                                snippet: SLACK_APP_MANIFEST_YAML.to_string(),
                            },
                        ],
                        numbered_hints: vec![
                            "Click 'Create Slack App (1-Click Manifest)', pick your workspace, and confirm Create.".to_string(),
                            "Click 'Install to Workspace' and copy the Bot User OAuth Token (xoxb-...).".to_string(),
                            "In Basic Information -> App-Level Tokens, generate a token with connections:write (xapp-...) and paste both below.".to_string(),
                        ],
                        fields: vec![
                            ConfigFieldSpec {
                                key: "bot_token".to_string(),
                                label: "Bot User OAuth Token".to_string(),
                                description: Some("Starts with xoxb-".to_string()),
                                field_type: ConfigFieldType::Secret,
                                required: true,
                                placeholder: Some("xoxb-...".to_string()),
                                default_value: None,
                                prefix_hint: Some("xoxb-".to_string()),
                            },
                            ConfigFieldSpec {
                                key: "app_token".to_string(),
                                label: "App-Level Socket Token".to_string(),
                                description: Some("Starts with xapp- (connections:write scope)".to_string()),
                                field_type: ConfigFieldType::Secret,
                                required: true,
                                placeholder: Some("xapp-...".to_string()),
                                default_value: None,
                                prefix_hint: Some("xapp-".to_string()),
                            },
                        ],
                        smart_prefix_routing: true,
                        requires_pairing_step: true,
                    },
                },
                ConnectorAuthMode {
                    id: "mcp-oauth".to_string(),
                    label: "Quick Tools (Slack MCP)".to_string(),
                    badge: Some("1-Click OAuth".to_string()),
                    description: "Authorize Slack Remote MCP in your browser to search channels and messages as agent tools (no persistent chat bridge).".to_string(),
                    unlocked_capabilities: mcp_only_caps,
                    flow: AuthFlowSpec::McpOAuth {
                        mcp_endpoint_url: SLACK_MCP_ENDPOINT.to_string(),
                        readonly_endpoint_url: None,
                        fallback_scopes: Vec::new(),
                        scopes_summary: vec![
                            "Search Slack messages and threads via Slack MCP".to_string(),
                            "Send messages only when approved by your Permission Gate".to_string(),
                        ],
                    },
                },
            ],
            mcp_endpoint_aliases: Vec::new(),
            account_config_schema: Vec::new(),
            binding_config_schema: Vec::new(),
        };

        let mcp_fallback = McpBackedConnector::new(descriptor.clone(), SLACK_MCP_ENDPOINT, None);
        Self {
            descriptor,
            mcp_fallback,
        }
    }
}

fn is_mcp_mode(ctx: &ConnectorContext) -> bool {
    ctx.account.auth_kind == "mcp-oauth"
}

fn safe_err(raw: &str) -> String {
    redact_text(raw).text
}

fn load_slack_credentials(ctx: &ConnectorContext) -> Result<SlackCredentials, ConnectorError> {
    let key = SecretKey::connector_credential(&ctx.account.secret_id)
        .map_err(|err| ConnectorError::Auth(err.to_string()))?;
    let raw = ctx
        .secrets
        .get(&key)
        .map_err(|err| ConnectorError::Auth(err.to_string()))?
        .ok_or_else(|| {
            ConnectorError::Auth("Slack credentials missing from Keychain.".to_string())
        })?;
    let map: serde_json::Map<String, Value> = serde_json::from_str(raw.trim()).map_err(|_| {
        ConnectorError::Auth(
            "Slack Socket Mode requires both Bot Token (xoxb-...) and App Token (xapp-...)."
                .to_string(),
        )
    })?;
    let bot_token = map
        .get("bot_token")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| ConnectorError::Auth("Missing Slack bot_token (xoxb-...).".to_string()))?
        .to_string();
    let app_token = map
        .get("app_token")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| ConnectorError::Auth("Missing Slack app_token (xapp-...).".to_string()))?
        .to_string();
    Ok(SlackCredentials {
        bot_token,
        app_token,
    })
}

fn resolve_api_base(ctx: &ConnectorContext) -> Result<String, ConnectorError> {
    let cfg: SlackAccountConfig =
        serde_json::from_str(&ctx.account.config_json).unwrap_or_default();
    match cfg
        .base_url
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        Some(custom) => {
            let parsed = Url::parse(custom).map_err(|err| {
                ConnectorError::InvalidInput(format!("Invalid Slack baseUrl: {err}"))
            })?;
            let is_loopback = parsed
                .host_str()
                .is_some_and(|h| matches!(h, "127.0.0.1" | "localhost" | "::1"));
            if parsed.scheme() != "https" && !(ctx.allow_http_loopback && is_loopback) {
                return Err(ConnectorError::InvalidInput(
                    "Slack baseUrl must use HTTPS.".to_string(),
                ));
            }
            Ok(custom.trim_end_matches('/').to_string())
        }
        None => Ok(DEFAULT_SLACK_API_BASE.to_string()),
    }
}

async fn slack_api_post(
    http: &reqwest::Client,
    base_url: &str,
    method: &str,
    bearer_token: &str,
    body: Value,
    cancel: CancellationToken,
) -> Result<Value, ConnectorError> {
    let url = format!("{base_url}/{method}");
    let resp = tokio::select! {
        biased;
        () = cancel.cancelled() => return Err(ConnectorError::Cancelled),
        res = http
            .post(&url)
            .bearer_auth(bearer_token)
            .json(&body)
            .send() => res.map_err(|err| ConnectorError::Http(safe_err(&err.to_string())))?,
    };
    let status = resp.status();
    let parsed: SlackApiEnvelope = resp
        .json()
        .await
        .map_err(|err| ConnectorError::Protocol(safe_err(&err.to_string())))?;

    if status.as_u16() == 401 || status.as_u16() == 403 {
        return Err(ConnectorError::Auth(format!(
            "Slack {method} rejected token (HTTP {status})."
        )));
    }
    if !parsed.ok {
        let code = parsed.error.unwrap_or_else(|| "unknown_error".to_string());
        if matches!(
            code.as_str(),
            "invalid_auth" | "token_revoked" | "account_inactive" | "not_authed"
        ) {
            return Err(ConnectorError::Auth(format!("Slack {method}: {code}")));
        }
        return Err(ConnectorError::Protocol(safe_err(&format!(
            "Slack {method}: {code}"
        ))));
    }
    Ok(parsed.extra)
}

fn build_block_kit_payload(text: &str, buttons: &[OutboundButton]) -> Value {
    let mut blocks = vec![json!({
        "type": "section",
        "text": {
            "type": "mrkdwn",
            "text": text
        }
    })];
    if !buttons.is_empty() {
        let elements: Vec<Value> = buttons
            .iter()
            .enumerate()
            .map(|(idx, btn)| {
                let mut el = json!({
                    "type": "button",
                    "text": { "type": "plain_text", "text": btn.label },
                    "action_id": format!("seri_appr_{idx}"),
                    "value": btn.callback_data,
                });
                match btn.style {
                    OutboundButtonStyle::Primary => el["style"] = json!("primary"),
                    OutboundButtonStyle::Danger => el["style"] = json!("danger"),
                    OutboundButtonStyle::Secondary => {}
                }
                el
            })
            .collect();
        blocks.push(json!({
            "type": "actions",
            "elements": elements
        }));
    }
    json!(blocks)
}

impl Connector for SlackConnector {
    fn descriptor(&self) -> &ConnectorDescriptor {
        &self.descriptor
    }

    fn verify_account<'a>(
        &'a self,
        ctx: &'a ConnectorContext,
        cancel: CancellationToken,
    ) -> BoxFuture<'a, Result<VerifiedIdentity, ConnectorError>> {
        if is_mcp_mode(ctx) {
            return self.mcp_fallback.verify_account(ctx, cancel);
        }
        Box::pin(async move {
            let creds = load_slack_credentials(ctx)?;
            let base_url = resolve_api_base(ctx)?;

            let auth_res = slack_api_post(
                &ctx.http,
                &base_url,
                "auth.test",
                &creds.bot_token,
                json!({}),
                cancel.clone(),
            )
            .await?;

            // Also verify App-Level Token has Socket Mode `connections:write`.
            let _ws_probe = slack_api_post(
                &ctx.http,
                &base_url,
                "apps.connections.open",
                &creds.app_token,
                json!({}),
                cancel,
            )
            .await?;

            let user_id = auth_res
                .get("user_id")
                .and_then(|v| v.as_str())
                .unwrap_or("unknown")
                .to_string();
            let user_name = auth_res
                .get("user")
                .and_then(|v| v.as_str())
                .unwrap_or("seri")
                .to_string();
            let team = auth_res
                .get("team")
                .and_then(|v| v.as_str())
                .map(ToOwned::to_owned);

            let display_name = match &team {
                Some(t) => format!("@{user_name} ({t})"),
                None => format!("@{user_name}"),
            };

            Ok(VerifiedIdentity {
                external_id: user_id,
                display_name,
                workspace_name: team,
                masked_hint: Some(format!("@{user_name}")),
            })
        })
    }

    fn as_tools(&self) -> Option<&dyn ToolAdapter> {
        Some(self)
    }

    fn as_channel(&self) -> Option<&dyn ChannelAdapter> {
        Some(self)
    }

    fn as_approval_renderer(&self) -> Option<&dyn ApprovalRenderer> {
        Some(self)
    }
}

impl ToolAdapter for SlackConnector {
    fn list_tools<'a>(
        &'a self,
        ctx: &'a ConnectorContext,
        cancel: CancellationToken,
    ) -> BoxFuture<'a, Result<Vec<ConnectorToolSpec>, ConnectorError>> {
        if is_mcp_mode(ctx) {
            return self.mcp_fallback.list_tools(ctx, cancel);
        }
        Box::pin(async move {
            Ok(vec![
                ConnectorToolSpec {
                    name: "list_channels".to_string(),
                    description: "List Slack channels and DMs visible to the Seri bot.".to_string(),
                    input_schema: json!({
                        "type": "object",
                        "properties": {
                            "limit": { "type": "integer", "description": "Max channels to return (default 50)." }
                        }
                    }),
                    read_only: true,
                    fingerprint: blake3::hash(b"slack:list_channels:v1").to_hex().to_string(),
                    ui_meta: None,
                },
                ConnectorToolSpec {
                    name: "read_thread".to_string(),
                    description: "Read recent messages from a Slack channel or thread.".to_string(),
                    input_schema: json!({
                        "type": "object",
                        "properties": {
                            "channel": { "type": "string", "description": "Slack channel ID (e.g. C0123456)." },
                            "thread_ts": { "type": "string", "description": "Optional thread root timestamp." },
                            "limit": { "type": "integer", "description": "Max messages to fetch (default 20)." }
                        },
                        "required": ["channel"]
                    }),
                    read_only: true,
                    fingerprint: blake3::hash(b"slack:read_thread:v1").to_hex().to_string(),
                    ui_meta: None,
                },
                ConnectorToolSpec {
                    name: "post_message".to_string(),
                    description:
                        "Post a message to a Slack channel or DM (defaults to paired owner DM)."
                            .to_string(),
                    input_schema: json!({
                        "type": "object",
                        "properties": {
                            "text": { "type": "string", "description": "Message text to post." },
                            "channel": { "type": "string", "description": "Optional channel ID; omit to send to paired owner DM." },
                            "thread_ts": { "type": "string", "description": "Optional thread timestamp to reply in." }
                        },
                        "required": ["text"]
                    }),
                    read_only: false,
                    fingerprint: blake3::hash(b"slack:post_message:v1").to_hex().to_string(),
                    ui_meta: None,
                },
            ])
        })
    }

    fn call_tool<'a>(
        &'a self,
        ctx: &'a ConnectorContext,
        tool_name: &'a str,
        arguments: Value,
        cancel: CancellationToken,
    ) -> BoxFuture<'a, Result<ConnectorToolResult, ConnectorError>> {
        if is_mcp_mode(ctx) {
            return self
                .mcp_fallback
                .call_tool(ctx, tool_name, arguments, cancel);
        }
        Box::pin(async move {
            let creds = load_slack_credentials(ctx)?;
            let base_url = resolve_api_base(ctx)?;
            match tool_name {
                "list_channels" => {
                    let limit = arguments
                        .get("limit")
                        .and_then(|v| v.as_u64())
                        .unwrap_or(50)
                        .clamp(1, 200);
                    let res = slack_api_post(
                        &ctx.http,
                        &base_url,
                        "conversations.list",
                        &creds.bot_token,
                        json!({
                            "types": "public_channel,private_channel,im",
                            "limit": limit
                        }),
                        cancel,
                    )
                    .await?;
                    let channels = res
                        .get("channels")
                        .and_then(|v| v.as_array())
                        .cloned()
                        .unwrap_or_default();
                    let lines: Vec<String> = channels
                        .iter()
                        .map(|c| {
                            let id = c.get("id").and_then(|v| v.as_str()).unwrap_or("?");
                            let name = c
                                .get("name")
                                .and_then(|v| v.as_str())
                                .unwrap_or("direct-message");
                            format!("- `{id}` #{name}")
                        })
                        .collect();
                    Ok(ConnectorToolResult::plain(
                        if lines.is_empty() {
                            "No accessible Slack channels found.".to_string()
                        } else {
                            lines.join("\n")
                        },
                        false,
                    ))
                }
                "read_thread" => {
                    let channel = arguments
                        .get("channel")
                        .and_then(|v| v.as_str())
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                        .ok_or_else(|| {
                            ConnectorError::InvalidInput("Missing required 'channel'.".to_string())
                        })?;
                    let limit = arguments
                        .get("limit")
                        .and_then(|v| v.as_u64())
                        .unwrap_or(20)
                        .clamp(1, 100);
                    let res = if let Some(ts) = arguments
                        .get("thread_ts")
                        .and_then(|v| v.as_str())
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                    {
                        slack_api_post(
                            &ctx.http,
                            &base_url,
                            "conversations.replies",
                            &creds.bot_token,
                            json!({ "channel": channel, "ts": ts, "limit": limit }),
                            cancel,
                        )
                        .await?
                    } else {
                        slack_api_post(
                            &ctx.http,
                            &base_url,
                            "conversations.history",
                            &creds.bot_token,
                            json!({ "channel": channel, "limit": limit }),
                            cancel,
                        )
                        .await?
                    };
                    let msgs = res
                        .get("messages")
                        .and_then(|v| v.as_array())
                        .cloned()
                        .unwrap_or_default();
                    let lines: Vec<String> = msgs
                        .iter()
                        .map(|m| {
                            let user = m.get("user").and_then(|v| v.as_str()).unwrap_or("bot");
                            let ts = m.get("ts").and_then(|v| v.as_str()).unwrap_or("");
                            let text = m.get("text").and_then(|v| v.as_str()).unwrap_or("");
                            format!("[{ts}] <{user}>: {text}")
                        })
                        .collect();
                    Ok(ConnectorToolResult::plain(
                        if lines.is_empty() {
                            "No messages found.".to_string()
                        } else {
                            lines.join("\n")
                        },
                        false,
                    ))
                }
                "post_message" => {
                    let text = arguments
                        .get("text")
                        .and_then(|v| v.as_str())
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                        .ok_or_else(|| {
                            ConnectorError::InvalidInput("Missing required 'text'.".to_string())
                        })?;
                    let channel = match arguments
                        .get("channel")
                        .and_then(|v| v.as_str())
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                    {
                        Some(explicit) => explicit.to_string(),
                        None => {
                            let bindings = ctx
                                .db
                                .list_connector_bindings_for_account(&ctx.account.id)?;
                            bindings
                                .into_iter()
                                .filter(|b| b.kind == ConnectorBindingKind::Channel && b.enabled)
                                .find_map(|b| {
                                    BridgeRoutingPolicy::from_json(&b.routing_policy_json)
                                        .default_chat_id()
                                        .map(ToOwned::to_owned)
                                })
                                .ok_or_else(|| {
                                    ConnectorError::InvalidInput(
                                        "No channel specified and no paired DM or channel configured."
                                            .to_string(),
                                    )
                                })?
                        }
                    };
                    let thread_ts = arguments
                        .get("thread_ts")
                        .and_then(|v| v.as_str())
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                        .map(ToOwned::to_owned);
                    let known = vec![creds.bot_token.clone(), creds.app_token.clone()];
                    let safe_text = sanitize_outbound_text(text, &known);
                    let receipt = slack_post_message_http(
                        &ctx.http,
                        &base_url,
                        &creds.bot_token,
                        &OutboundTarget {
                            external_chat_id: channel.clone(),
                            external_thread_id: thread_ts,
                            reply_to_message_id: None,
                        },
                        OutboundMessage::plain(safe_text),
                        cancel,
                    )
                    .await?;
                    Ok(ConnectorToolResult::plain(
                        format!(
                            "Posted Slack message {} to {channel}.",
                            receipt.external_message_id
                        ),
                        false,
                    ))
                }
                _ => Err(ConnectorError::NotFound(format!(
                    "Unknown Slack tool '{tool_name}'"
                ))),
            }
        })
    }
}

impl ApprovalRenderer for SlackConnector {
    fn render_approval(&self, req: &InterruptRequest, nonce: &str) -> OutboundMessage {
        let (tool_name, summary) = match req {
            InterruptRequest::PermissionApproval {
                tool_name, summary, ..
            } => (tool_name.as_str(), summary.as_str()),
            _ => ("action", "Permission approval required"),
        };
        OutboundMessage {
            text: format!(
                "*Seri approval needed* _(Allow Once only)_\n*Tool:* `{tool_name}`\n{summary}\n\nClick a button or reply `approve {nonce}` / `deny {nonce}`"
            ),
            buttons: vec![
                OutboundButton {
                    label: "Allow Once".to_string(),
                    callback_data: format!("{APPROVAL_CALLBACK_PREFIX}{nonce}:1"),
                    style: OutboundButtonStyle::Primary,
                },
                OutboundButton {
                    label: "Deny".to_string(),
                    callback_data: format!("{APPROVAL_CALLBACK_PREFIX}{nonce}:0"),
                    style: OutboundButtonStyle::Danger,
                },
            ],
        }
    }

    fn render_resolved(&self, req: &InterruptRequest, outcome_summary: &str) -> OutboundMessage {
        let (tool_name, summary) = match req {
            InterruptRequest::PermissionApproval {
                tool_name, summary, ..
            } => (tool_name.as_str(), summary.as_str()),
            _ => ("action", "Approval prompt"),
        };
        OutboundMessage::plain(format!(
            "*Seri approval — {outcome_summary}*\n*Tool:* `{tool_name}`\n{summary}"
        ))
    }
}

impl ChannelAdapter for SlackConnector {
    fn formatting_profile(&self) -> ChannelFormattingProfile {
        ChannelFormattingProfile {
            max_message_chars: 3_800,
            supports_streaming_edits: true,
            min_edit_interval_ms: 1_500,
            markdown_dialect: ChannelMarkdownDialect::SlackMrkdwn,
        }
    }

    fn send_proactive<'a>(
        &'a self,
        ctx: &'a ConnectorContext,
        target: &'a OutboundTarget,
        mut msg: OutboundMessage,
        cancel: CancellationToken,
    ) -> BoxFuture<'a, Result<SentMessageReceipt, ConnectorError>> {
        Box::pin(async move {
            if is_mcp_mode(ctx) {
                return Err(ConnectorError::Unsupported(
                    "Slack MCP mode provides tools only; connect Slack Socket Mode for message delivery.",
                ));
            }
            let creds = load_slack_credentials(ctx)?;
            let base_url = resolve_api_base(ctx)?;
            let known = vec![creds.bot_token.clone(), creds.app_token.clone()];
            msg.text = sanitize_outbound_text(&msg.text, &known);
            slack_post_message_http(&ctx.http, &base_url, &creds.bot_token, target, msg, cancel)
                .await
        })
    }

    fn connect<'a>(
        &'a self,
        ctx: ConnectorContext,
        inbound_tx: mpsc::Sender<InboundEvent>,
        cancel: CancellationToken,
    ) -> BoxFuture<'a, Result<Arc<dyn ChannelSession>, ConnectorError>> {
        Box::pin(async move {
            if is_mcp_mode(&ctx) {
                return Err(ConnectorError::Unsupported(
                    "Slack MCP mode provides tools only; use Socket Mode for bidirectional chat.",
                ));
            }
            let creds = load_slack_credentials(&ctx)?;
            let base_url = resolve_api_base(&ctx)?;

            let identity: Value =
                serde_json::from_str(&ctx.account.external_identity_json).unwrap_or_default();
            let bot_user_id = identity
                .get("externalId")
                .and_then(|v| v.as_str())
                .map(ToOwned::to_owned);

            let account_id = ctx.account.id.clone();
            let connector_id = ctx.account.connector_id.clone();
            let http = ctx.http.clone();
            let ws_http = http.clone();
            let ws_base = base_url.clone();
            let ws_app_token = creds.app_token.clone();
            let ws_cancel = cancel.child_token();
            let loop_cancel = ws_cancel.clone();
            let tx_events = inbound_tx.clone();
            let tx_status = inbound_tx;
            let allow_loopback = ctx.allow_http_loopback;

            let worker = tokio::spawn(async move {
                run_websocket_loop(
                    loop_cancel,
                    Duration::from_secs(25),
                    move |req_cancel| {
                        let http = ws_http.clone();
                        let base = ws_base.clone();
                        let app_tok = ws_app_token.clone();
                        async move {
                            match slack_api_post(
                                &http,
                                &base,
                                "apps.connections.open",
                                &app_tok,
                                json!({}),
                                req_cancel,
                            )
                            .await
                            {
                                Ok(val) => match val.get("url").and_then(|v| v.as_str()) {
                                    Some(u) if !u.trim().is_empty() => {
                                        WsUrlOutcome::Url(u.to_string())
                                    }
                                    _ => WsUrlOutcome::TransientError(
                                        "Slack apps.connections.open response missing url"
                                            .to_string(),
                                    ),
                                },
                                Err(ConnectorError::Auth(msg)) => WsUrlOutcome::Unauthorized(msg),
                                Err(err) => WsUrlOutcome::TransientError(err.to_string()),
                            }
                        }
                    },
                    move |frame_text, out_tx| {
                        let tx = tx_events.clone();
                        let acc_id = account_id.clone();
                        let conn_id = connector_id.clone();
                        let bot_uid = bot_user_id.clone();
                        async move {
                            let Ok(envelope) = serde_json::from_str::<Value>(&frame_text) else {
                                return WsFrameControl::Continue;
                            };

                            // Critical Slack Socket Mode requirement: ACK envelope_id immediately (<3s).
                            if let Some(env_id) =
                                envelope.get("envelope_id").and_then(|v| v.as_str())
                            {
                                let _ = out_tx.send(json!({ "envelope_id": env_id }).to_string());
                            }

                            let frame_type =
                                envelope.get("type").and_then(|v| v.as_str()).unwrap_or("");
                            match frame_type {
                                "disconnect" => {
                                    let reason = envelope
                                        .get("reason")
                                        .and_then(|v| v.as_str())
                                        .map(ToOwned::to_owned);
                                    WsFrameControl::Reconnect(reason)
                                }
                                "events_api" => {
                                    if let Some(ev) = translate_slack_events_api(
                                        &acc_id,
                                        &conn_id,
                                        bot_uid.as_deref(),
                                        &envelope,
                                    ) {
                                        let _ = tx.send(ev).await;
                                    }
                                    WsFrameControl::Continue
                                }
                                "interactive" => {
                                    if let Some(ev) =
                                        translate_slack_interactive(&acc_id, &conn_id, &envelope)
                                    {
                                        let _ = tx.send(ev).await;
                                    }
                                    WsFrameControl::Continue
                                }
                                _ => WsFrameControl::Continue,
                            }
                        }
                    },
                    move |status, message| {
                        let _ = tx_status.try_send(InboundEvent::StatusNotice { status, message });
                    },
                )
                .await;
            });

            Ok(Arc::new(SlackChannelSession {
                http,
                base_url,
                bot_token: creds.bot_token,
                allow_http_loopback: allow_loopback,
                cancel: ws_cancel,
                worker: tokio::sync::Mutex::new(Some(worker)),
            }) as Arc<dyn ChannelSession>)
        })
    }
}

fn translate_slack_events_api(
    account_id: &str,
    connector_id: &str,
    bot_user_id: Option<&str>,
    envelope: &Value,
) -> Option<InboundEvent> {
    let payload = envelope.get("payload")?;
    let event = payload.get("event")?;
    let ev_type = event.get("type").and_then(|v| v.as_str())?;
    if ev_type != "message" && ev_type != "app_mention" {
        return None;
    }

    // Ignore bot messages, edits, deletions, and self echoes.
    if event.get("bot_id").is_some() {
        return None;
    }
    if let Some(subtype) = event.get("subtype").and_then(|v| v.as_str()) {
        if subtype != "file_share" {
            return None;
        }
    }
    let sender_id = event.get("user").and_then(|v| v.as_str())?.to_string();
    if bot_user_id == Some(sender_id.as_str()) {
        return None;
    }

    let channel_id = event.get("channel").and_then(|v| v.as_str())?.to_string();
    let ts = event.get("ts").and_then(|v| v.as_str())?.to_string();
    let is_dm = event
        .get("channel_type")
        .and_then(|v| v.as_str())
        .is_some_and(|t| t == "im")
        || channel_id.starts_with('D');
    let thread_ts = event
        .get("thread_ts")
        .and_then(|v| v.as_str())
        .map(ToOwned::to_owned)
        .or_else(|| (!is_dm).then(|| ts.clone()));

    let raw_text = event.get("text").and_then(|v| v.as_str()).unwrap_or("");
    let cleaned_text = match bot_user_id {
        Some(uid) => raw_text
            .replace(&format!("<@{uid}>"), "")
            .trim()
            .to_string(),
        None => raw_text.trim().to_string(),
    };

    let mut attachments = Vec::new();
    if let Some(files) = event.get("files").and_then(|v| v.as_array()) {
        for f in files {
            let Some(url) = f
                .get("url_private_download")
                .or_else(|| f.get("url_private"))
                .and_then(|v| v.as_str())
            else {
                continue;
            };
            let mime = f
                .get("mimetype")
                .and_then(|v| v.as_str())
                .unwrap_or("application/octet-stream");
            let kind = if mime.starts_with("audio/") {
                InboundAttachmentKind::Audio
            } else if mime.starts_with("image/") {
                InboundAttachmentKind::Image
            } else {
                InboundAttachmentKind::Document
            };
            attachments.push(InboundAttachmentRef {
                id: url.to_string(),
                kind,
                mime_type: Some(mime.to_string()),
                filename: f
                    .get("name")
                    .and_then(|v| v.as_str())
                    .map(ToOwned::to_owned),
                size_bytes: f.get("size").and_then(|v| v.as_u64()),
                duration_secs: None,
            });
        }
    }

    if cleaned_text.is_empty() && attachments.is_empty() {
        return None;
    }

    // Deduplicate by Slack's canonical (channel_id, ts) message key so workspaces
    // subscribed to both `app_mention` and `message.channels` never double-process a message.
    let event_id = format!("slack_ts_{channel_id}_{ts}");

    Some(InboundEvent::Message(InboundEnvelope {
        account_id: account_id.to_string(),
        connector_id: connector_id.to_string(),
        external_event_id: event_id,
        external_message_id: ts,
        external_chat_id: channel_id,
        external_thread_id: thread_ts,
        sender_id,
        sender_display_name: None,
        is_direct_message: is_dm,
        mentions_bot: is_dm
            || ev_type == "app_mention"
            || bot_user_id.is_some_and(|uid| raw_text.contains(&format!("<@{uid}>"))),
        text: cleaned_text,
        attachments,
        received_at_ms: now_ms(),
    }))
}

fn translate_slack_interactive(
    account_id: &str,
    connector_id: &str,
    envelope: &Value,
) -> Option<InboundEvent> {
    let payload = envelope.get("payload")?;
    let actions = payload.get("actions").and_then(|v| v.as_array())?;
    let first = actions.first()?;
    let value = first.get("value").and_then(|v| v.as_str())?;
    let (nonce, approved) = parse_approval_callback_data(value)?;

    let sender_id = payload
        .get("user")
        .and_then(|u| u.get("id"))
        .and_then(|v| v.as_str())?
        .to_string();
    let chat_id = payload
        .get("channel")
        .and_then(|c| c.get("id"))
        .and_then(|v| v.as_str())
        .unwrap_or(&sender_id)
        .to_string();

    Some(InboundEvent::ApprovalAction(RemoteApprovalAction {
        account_id: account_id.to_string(),
        connector_id: connector_id.to_string(),
        external_chat_id: chat_id,
        sender_id,
        nonce,
        approved,
        callback_id: None,
    }))
}

async fn slack_post_message_http(
    http: &reqwest::Client,
    base_url: &str,
    bot_token: &str,
    target: &OutboundTarget,
    msg: OutboundMessage,
    cancel: CancellationToken,
) -> Result<SentMessageReceipt, ConnectorError> {
    let mut payload = json!({
        "channel": target.external_chat_id,
        "text": msg.text,
    });
    if let Some(thread_ts) = target.external_thread_id.as_deref() {
        payload["thread_ts"] = json!(thread_ts);
    }
    if !msg.buttons.is_empty() {
        payload["blocks"] = build_block_kit_payload(&msg.text, &msg.buttons);
    }
    let res = slack_api_post(
        http,
        base_url,
        "chat.postMessage",
        bot_token,
        payload,
        cancel,
    )
    .await?;
    let ts = res.get("ts").and_then(|v| v.as_str()).ok_or_else(|| {
        ConnectorError::Protocol("Slack chat.postMessage missing ts.".to_string())
    })?;
    Ok(SentMessageReceipt {
        external_message_id: ts.to_string(),
    })
}

struct SlackChannelSession {
    http: reqwest::Client,
    base_url: String,
    bot_token: String,
    allow_http_loopback: bool,
    cancel: CancellationToken,
    worker: tokio::sync::Mutex<Option<JoinHandle<()>>>,
}

impl ChannelSession for SlackChannelSession {
    fn send_message<'a>(
        &'a self,
        target: &'a OutboundTarget,
        msg: OutboundMessage,
        cancel: CancellationToken,
    ) -> BoxFuture<'a, Result<SentMessageReceipt, ConnectorError>> {
        Box::pin(async move {
            slack_post_message_http(
                &self.http,
                &self.base_url,
                &self.bot_token,
                target,
                msg,
                cancel,
            )
            .await
        })
    }

    fn edit_message<'a>(
        &'a self,
        target: &'a OutboundTarget,
        message_id: &'a str,
        msg: OutboundMessage,
        cancel: CancellationToken,
    ) -> BoxFuture<'a, Result<(), ConnectorError>> {
        Box::pin(async move {
            let payload = json!({
                "channel": target.external_chat_id,
                "ts": message_id,
                "text": msg.text,
                "blocks": build_block_kit_payload(&msg.text, &msg.buttons),
            });
            slack_api_post(
                &self.http,
                &self.base_url,
                "chat.update",
                &self.bot_token,
                payload,
                cancel,
            )
            .await?;
            Ok(())
        })
    }

    fn download_attachment<'a>(
        &'a self,
        att: &'a InboundAttachmentRef,
        cancel: CancellationToken,
    ) -> BoxFuture<'a, Result<DownloadedAttachment, ConnectorError>> {
        Box::pin(async move {
            let parsed = Url::parse(&att.id).map_err(|err| {
                ConnectorError::InvalidInput(format!("Invalid Slack file URL: {err}"))
            })?;
            let is_loopback = parsed
                .host_str()
                .is_some_and(|h| matches!(h, "127.0.0.1" | "localhost" | "::1"));
            if parsed.scheme() != "https" && !(self.allow_http_loopback && is_loopback) {
                return Err(ConnectorError::InvalidInput(
                    "Slack attachment URL must use HTTPS.".to_string(),
                ));
            }
            let resp = tokio::select! {
                biased;
                () = cancel.cancelled() => return Err(ConnectorError::Cancelled),
                res = self.http.get(&att.id).bearer_auth(&self.bot_token).send() => {
                    res.map_err(|err| ConnectorError::Http(safe_err(&err.to_string())))?
                }
            };
            let bytes = resp
                .bytes()
                .await
                .map_err(|err| ConnectorError::Http(safe_err(&err.to_string())))?;
            if bytes.len() > MAX_DOWNLOAD_BYTES {
                return Err(ConnectorError::Protocol(
                    "Slack attachment exceeds 20 MB limit.".to_string(),
                ));
            }
            Ok(DownloadedAttachment {
                mime_type: att
                    .mime_type
                    .clone()
                    .unwrap_or_else(|| "application/octet-stream".to_string()),
                filename: att.filename.clone(),
                bytes: bytes.to_vec(),
            })
        })
    }

    fn shutdown<'a>(&'a self) -> BoxFuture<'a, ()> {
        Box::pin(async move {
            self.cancel.cancel();
            if let Some(handle) = self.worker.lock().await.take() {
                handle.abort();
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use futures_util::{SinkExt, StreamExt};
    use seri_extensions::McpClient;
    use seri_providers::OAuthSessionManager;
    use seri_storage::models::CreateConnectorAccountInput;
    use seri_storage::secrets::{MemorySecretStore, SecretStore};
    use seri_storage::Database;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;
    use tokio_tungstenite::tungstenite::Message;

    use super::*;

    fn synthetic_bot_token() -> String {
        concat!("xoxb", "-0000000000-0000000000-LocalUnitTestSlackBotToken").to_string()
    }

    fn synthetic_app_token() -> String {
        concat!(
            "xapp",
            "-1-A0000000000-0000000000000-localunittestslackapptoken00000000"
        )
        .to_string()
    }

    #[test]
    fn slack_manifest_url_is_valid_and_contains_socket_mode() {
        let url = build_slack_manifest_create_url();
        assert!(url.starts_with("https://api.slack.com/apps?new_app=1&manifest_yaml="));
        assert!(SLACK_APP_MANIFEST_YAML.contains("socket_mode_enabled: true"));
        assert!(SLACK_APP_MANIFEST_YAML.contains("app_mention"));
    }

    #[tokio::test]
    async fn slack_socket_mode_verifies_receives_dm_and_block_kit_approval_and_acks() {
        // 1. Start mock Socket Mode WebSocket server.
        let ws_listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let ws_addr = ws_listener.local_addr().unwrap();
        let ack_count = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let ack_done = Arc::new(tokio::sync::Notify::new());
        let ack_srv = Arc::clone(&ack_count);
        let ack_done_srv = Arc::clone(&ack_done);
        let ws_server = tokio::spawn(async move {
            if let Ok((stream, _)) = ws_listener.accept().await {
                let mut ws = tokio_tungstenite::accept_async(stream).await.unwrap();
                ws.send(Message::Text(r#"{"type":"hello"}"#.into()))
                    .await
                    .unwrap();

                // Inbound DM event
                ws.send(Message::Text(
                    json!({
                        "envelope_id": "env-dm-1",
                        "type": "events_api",
                        "payload": {
                            "event_id": "Ev123",
                            "event": {
                                "type": "message",
                                "channel_type": "im",
                                "channel": "D999",
                                "user": "U42",
                                "text": "status check",
                                "ts": "1700000000.000100"
                            }
                        }
                    })
                    .to_string()
                    .into(),
                ))
                .await
                .unwrap();

                if let Some(Ok(Message::Text(ack))) = ws.next().await {
                    if ack.contains("env-dm-1") {
                        ack_srv.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                    }
                }

                // Inbound Block Kit approval click
                ws.send(Message::Text(
                    json!({
                        "envelope_id": "env-appr-2",
                        "type": "interactive",
                        "payload": {
                            "type": "block_actions",
                            "user": { "id": "U42" },
                            "channel": { "id": "D999" },
                            "actions": [{ "action_id": "seri_appr_0", "value": "seri:appr:deadbeef01020304:1" }]
                        }
                    })
                    .to_string()
                    .into(),
                ))
                .await
                .unwrap();

                if let Some(Ok(Message::Text(ack))) = ws.next().await {
                    if ack.contains("env-appr-2") {
                        ack_srv.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                        ack_done_srv.notify_waiters();
                    }
                }

                tokio::time::sleep(Duration::from_millis(500)).await;
            }
        });

        // 2. Start mock Slack Web API HTTP server.
        let http_listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let http_addr = http_listener.local_addr().unwrap();
        let ws_url_for_http = format!("ws://{ws_addr}");
        let http_server = tokio::spawn(async move {
            loop {
                let Ok((mut sock, _)) = http_listener.accept().await else {
                    break;
                };
                let ws_u = ws_url_for_http.clone();
                tokio::spawn(async move {
                    let mut buf = vec![0u8; 8192];
                    let n = sock.read(&mut buf).await.unwrap_or(0);
                    let req = String::from_utf8_lossy(&buf[..n]);
                    let path = req
                        .lines()
                        .next()
                        .and_then(|l| l.split_whitespace().nth(1))
                        .unwrap_or("/");
                    let body = if path.ends_with("/auth.test") {
                        json!({ "ok": true, "user_id": "UBOT", "user": "seri", "team": "Seriora" })
                            .to_string()
                    } else if path.ends_with("/apps.connections.open") {
                        json!({ "ok": true, "url": ws_u }).to_string()
                    } else if path.ends_with("/chat.postMessage") {
                        json!({ "ok": true, "ts": "1700000001.000200" }).to_string()
                    } else {
                        json!({ "ok": true }).to_string()
                    };
                    let resp = format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                        body.len()
                    );
                    let _ = sock.write_all(resp.as_bytes()).await;
                });
            }
        });

        let db = Database::open_in_memory().unwrap();
        let secrets: Arc<dyn SecretStore> = Arc::new(MemorySecretStore::new());
        let secret_id = "slack-test-1";
        let key = SecretKey::connector_credential(secret_id).unwrap();
        secrets
            .set(
                &key,
                &json!({
                    "bot_token": synthetic_bot_token(),
                    "app_token": synthetic_app_token(),
                })
                .to_string(),
            )
            .unwrap();

        let account = db
            .create_connector_account(CreateConnectorAccountInput {
                id: None,
                connector_id: "slack".to_string(),
                label: "Slack".to_string(),
                auth_kind: "socket-mode".to_string(),
                secret_id: secret_id.to_string(),
                masked_hint: None,
                external_identity_json: json!({ "externalId": "UBOT" }).to_string(),
                config_json: json!({ "baseUrl": format!("http://{http_addr}") }).to_string(),
                enabled: true,
                status: "connecting".to_string(),
            })
            .unwrap();

        let http = reqwest::Client::new();
        let oauth = OAuthSessionManager::new(Arc::clone(&secrets), http.clone());
        let mcp = McpClient::with_oauth(&oauth);
        let ctx = ConnectorContext {
            account,
            db,
            secrets,
            oauth,
            mcp,
            http,
            allow_http_loopback: true,
        };

        let conn = SlackConnector::new();
        let identity = conn
            .verify_account(&ctx, CancellationToken::new())
            .await
            .unwrap();
        assert_eq!(identity.external_id, "UBOT");
        assert_eq!(identity.workspace_name.as_deref(), Some("Seriora"));

        let (tx, mut rx) = mpsc::channel(16);
        let session = conn
            .as_channel()
            .unwrap()
            .connect(ctx, tx, CancellationToken::new())
            .await
            .unwrap();

        let mut saw_dm = false;
        let mut saw_appr = false;
        for _ in 0..8 {
            let Ok(Some(ev)) = tokio::time::timeout(Duration::from_secs(3), rx.recv()).await else {
                break;
            };
            match ev {
                InboundEvent::Message(env) => {
                    assert_eq!(env.sender_id, "U42");
                    assert_eq!(env.text, "status check");
                    assert!(env.is_direct_message);
                    saw_dm = true;
                }
                InboundEvent::ApprovalAction(act) => {
                    assert_eq!(act.nonce, "deadbeef01020304");
                    assert!(act.approved);
                    saw_appr = true;
                    break;
                }
                _ => {}
            }
        }
        assert!(saw_dm);
        assert!(saw_appr);
        if ack_count.load(std::sync::atomic::Ordering::SeqCst) < 2 {
            let _ = tokio::time::timeout(Duration::from_secs(2), ack_done.notified()).await;
        }
        assert_eq!(ack_count.load(std::sync::atomic::Ordering::SeqCst), 2);

        // Verify Block Kit send & update
        let target = OutboundTarget {
            external_chat_id: "D999".to_string(),
            external_thread_id: None,
            reply_to_message_id: None,
        };
        let receipt = session
            .send_message(
                &target,
                conn.render_approval(
                    &InterruptRequest::PermissionApproval {
                        interrupt_id: "i1".into(),
                        call_id: "c1".into(),
                        tool_name: "shell".into(),
                        category: "shell".into(),
                        summary: "Run cargo test".into(),
                        detail: String::new(),
                        allow_project_grant: false,
                        suggested_shell_prefix: None,
                    },
                    "deadbeef01020304",
                ),
                CancellationToken::new(),
            )
            .await
            .unwrap();
        assert_eq!(receipt.external_message_id, "1700000001.000200");
        session
            .edit_message(
                &target,
                &receipt.external_message_id,
                OutboundMessage::plain("Resolved"),
                CancellationToken::new(),
            )
            .await
            .unwrap();

        session.shutdown().await;
        ws_server.abort();
        http_server.abort();
    }

    #[test]
    fn slack_app_mention_and_channel_message_deduplicate_to_same_canonical_event_id() {
        let app_mention = json!({
            "payload": {
                "event_id": "Ev111",
                "event": {
                    "type": "app_mention",
                    "channel": "C777",
                    "user": "U42",
                    "text": "<@UBOT> /pair 27B96F",
                    "ts": "1700000009.000100"
                }
            }
        });
        let channel_msg = json!({
            "payload": {
                "event_id": "Ev222",
                "event": {
                    "type": "message",
                    "channel_type": "channel",
                    "channel": "C777",
                    "user": "U42",
                    "text": "<@UBOT> /pair 27B96F",
                    "ts": "1700000009.000100"
                }
            }
        });
        let Some(InboundEvent::Message(ev1)) =
            translate_slack_events_api("acc-1", "slack", Some("UBOT"), &app_mention)
        else {
            panic!("expected app_mention");
        };
        let Some(InboundEvent::Message(ev2)) =
            translate_slack_events_api("acc-1", "slack", Some("UBOT"), &channel_msg)
        else {
            panic!("expected channel message");
        };
        assert_eq!(ev1.external_event_id, ev2.external_event_id);
        assert!(!ev1.is_direct_message);
        assert_eq!(ev1.text, "/pair 27B96F");
    }
}
