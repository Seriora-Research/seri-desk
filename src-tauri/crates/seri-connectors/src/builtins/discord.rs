use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::Arc;
use std::time::Duration;

use reqwest::Method;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use seri_core::InterruptRequest;
use seri_extensions::compute_tool_fingerprint;
use seri_storage::models::ConnectorBindingKind;
use seri_storage::redact::redact_text;
use seri_storage::secrets::SecretKey;
use tokio::sync::{mpsc, Mutex};
use tokio::task::JoinHandle;
use tokio_util::sync::CancellationToken;
use url::Url;

use crate::builtins::telegram::parse_approval_callback_data;
use crate::descriptor::{
    AuthFlowSpec, ConfigFieldSpec, ConfigFieldType, ConnectorAuthMode, ConnectorBackendKind,
    ConnectorCapabilities, ConnectorCategory, ConnectorDescriptor, ConnectorStatus,
    SetupHelperAction,
};
use crate::error::ConnectorError;
use crate::runtime::outbound::sanitize_outbound_text;
use crate::runtime::BridgeRoutingPolicy;
use crate::traits::{
    ApprovalRenderer, BoxFuture, ChannelAdapter, ChannelFormattingProfile, ChannelMarkdownDialect,
    ChannelSession, Connector, ConnectorContext, ConnectorToolResult, ConnectorToolSpec,
    DownloadedAttachment, InboundAttachmentKind, InboundAttachmentRef, InboundEnvelope,
    InboundEvent, OutboundButton, OutboundButtonStyle, OutboundMessage, OutboundTarget,
    RemoteApprovalAction, SentMessageReceipt, ToolAdapter, VerifiedIdentity,
};
use crate::transport::{now_ms, run_websocket_loop, WsFrameControl, WsUrlOutcome};

const DEFAULT_DISCORD_API_BASE: &str = "https://discord.com/api/v10";
const APPROVAL_CALLBACK_PREFIX: &str = "seri:appr:";
const MAX_DOWNLOAD_BYTES: usize = 20 * 1024 * 1024;
/// Discord Gateway Intents: GUILDS (1<<0) | GUILD_MESSAGES (1<<9) | DIRECT_MESSAGES (1<<12) | MESSAGE_CONTENT (1<<15).
const DISCORD_GATEWAY_INTENTS: u64 = (1 << 0) | (1 << 9) | (1 << 12) | (1 << 15);

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct DiscordAccountConfig {
    #[serde(default)]
    base_url: Option<String>,
}

struct DiscordGatewayState {
    last_seq: Arc<AtomicI64>,
    bot_user_id: Mutex<Option<String>>,
    heartbeat_task: Mutex<Option<JoinHandle<()>>>,
}

impl DiscordGatewayState {
    fn new(initial_bot_id: Option<String>) -> Self {
        Self {
            last_seq: Arc::new(AtomicI64::new(-1)),
            bot_user_id: Mutex::new(initial_bot_id),
            heartbeat_task: Mutex::new(None),
        }
    }

    async fn abort_heartbeat(&self) {
        if let Some(handle) = self.heartbeat_task.lock().await.take() {
            handle.abort();
        }
    }
}

pub struct DiscordConnector {
    descriptor: ConnectorDescriptor,
}

impl Default for DiscordConnector {
    fn default() -> Self {
        Self::new()
    }
}

impl DiscordConnector {
    pub fn new() -> Self {
        let capabilities = ConnectorCapabilities {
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
        let descriptor = ConnectorDescriptor {
            id: "discord".to_string(),
            display_name: "Discord".to_string(),
            tagline: "Chat with Seri via Discord Gateway WSS, send voice notes, and approve actions with buttons.".to_string(),
            category: ConnectorCategory::TeamChat,
            backend: ConnectorBackendKind::Native,
            icon_key: "discord".to_string(),
            docs_url: Some("https://discord.com/developers/docs/topics/gateway".to_string()),
            capabilities,
            auth_modes: vec![ConnectorAuthMode {
                id: "bot-token".to_string(),
                label: "Bot Token".to_string(),
                badge: Some("Fast".to_string()),
                description: "Connect a Discord Bot over outbound Gateway WebSocket v10 with zero webhooks or open ports.".to_string(),
                unlocked_capabilities: capabilities,
                flow: AuthFlowSpec::SecretPaste {
                    helper_actions: vec![SetupHelperAction::OpenUrl {
                        label: "Open Discord Developer Portal".to_string(),
                        url: "https://discord.com/developers/applications".to_string(),
                    }],
                    numbered_hints: vec![
                        "Create an Application in Discord Developer Portal -> Bot and enable 'Message Content Intent'.".to_string(),
                        "Reset & copy the Bot Token, then invite the bot to a server (even a private server of your own) via OAuth2 -> URL Generator -> Guild Install -> bot scope (View Channels, Send Messages, Send Messages in Threads, Read Message History).".to_string(),
                        "Paste the Bot Token below (stored in OS Keychain), then use Pair Owner to bind your Discord user ID.".to_string(),
                    ],
                    fields: vec![ConfigFieldSpec {
                        key: "bot_token".to_string(),
                        label: "Discord Bot Token".to_string(),
                        description: Some("Issued under Bot -> Token in Discord Developer Portal.".to_string()),
                        field_type: ConfigFieldType::Secret,
                        required: true,
                        placeholder: Some("Paste Discord bot token...".to_string()),
                        default_value: None,
                        prefix_hint: None,
                    }],
                    smart_prefix_routing: false,
                    requires_pairing_step: true,
                },
            }],
            mcp_endpoint_aliases: Vec::new(),
            account_config_schema: Vec::new(),
            binding_config_schema: Vec::new(),
        };
        Self { descriptor }
    }
}

fn safe_err(raw: &str) -> String {
    redact_text(raw).text
}

fn load_bot_token(ctx: &ConnectorContext) -> Result<String, ConnectorError> {
    let key = SecretKey::connector_credential(&ctx.account.secret_id)
        .map_err(|err| ConnectorError::Auth(err.to_string()))?;
    let raw = ctx
        .secrets
        .get(&key)
        .map_err(|err| ConnectorError::Auth(err.to_string()))?
        .ok_or_else(|| {
            ConnectorError::Auth("Discord bot token missing from Keychain.".to_string())
        })?;
    let trimmed = raw.trim();
    if trimmed.starts_with('{') {
        if let Ok(map) = serde_json::from_str::<serde_json::Map<String, Value>>(trimmed) {
            if let Some(tok) = map
                .get("bot_token")
                .or_else(|| map.get("token"))
                .and_then(|v| v.as_str())
            {
                let t = tok.trim();
                if !t.is_empty() {
                    return Ok(t.to_string());
                }
            }
        }
    }
    if trimmed.is_empty() {
        return Err(ConnectorError::Auth(
            "Discord bot token is empty.".to_string(),
        ));
    }
    Ok(trimmed.to_string())
}

fn resolve_api_base(ctx: &ConnectorContext) -> Result<String, ConnectorError> {
    let cfg: DiscordAccountConfig =
        serde_json::from_str(&ctx.account.config_json).unwrap_or_default();
    match cfg
        .base_url
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        Some(custom) => {
            let parsed = Url::parse(custom).map_err(|err| {
                ConnectorError::InvalidInput(format!("Invalid Discord baseUrl: {err}"))
            })?;
            let is_loopback = parsed
                .host_str()
                .is_some_and(|h| matches!(h, "127.0.0.1" | "localhost" | "::1"));
            if parsed.scheme() != "https" && !(ctx.allow_http_loopback && is_loopback) {
                return Err(ConnectorError::InvalidInput(
                    "Discord baseUrl must use HTTPS.".to_string(),
                ));
            }
            Ok(custom.trim_end_matches('/').to_string())
        }
        None => Ok(DEFAULT_DISCORD_API_BASE.to_string()),
    }
}

async fn discord_api_request(
    http: &reqwest::Client,
    base_url: &str,
    method: Method,
    path: &str,
    bot_token: Option<&str>,
    body: Option<Value>,
    cancel: CancellationToken,
) -> Result<Value, ConnectorError> {
    let url = format!("{base_url}/{}", path.trim_start_matches('/'));
    let mut req = http
        .request(method, &url)
        .header("User-Agent", "SeriDesktop (https://seriora.ai, 0.6.0)");
    if let Some(tok) = bot_token {
        req = req.header("Authorization", format!("Bot {tok}"));
    }
    if let Some(payload) = body {
        req = req.json(&payload);
    }
    let resp = tokio::select! {
        biased;
        () = cancel.cancelled() => return Err(ConnectorError::Cancelled),
        res = req.send() => res.map_err(|err| ConnectorError::Http(safe_err(&err.to_string())))?,
    };
    let status = resp.status();
    if status.as_u16() == 401 || status.as_u16() == 403 {
        return Err(ConnectorError::Auth(format!(
            "Discord {path} rejected token (HTTP {status})."
        )));
    }
    if status.as_u16() == 204 {
        return Ok(json!({}));
    }
    let text = resp
        .text()
        .await
        .map_err(|err| ConnectorError::Http(safe_err(&err.to_string())))?;
    if !status.is_success() {
        return Err(ConnectorError::Protocol(safe_err(&format!(
            "Discord {path} failed (HTTP {status}): {text}"
        ))));
    }
    if text.trim().is_empty() {
        return Ok(json!({}));
    }
    serde_json::from_str(&text).map_err(|err| ConnectorError::Protocol(safe_err(&err.to_string())))
}

fn build_discord_components(buttons: &[OutboundButton]) -> Value {
    if buttons.is_empty() {
        return json!([]);
    }
    let items: Vec<Value> = buttons
        .iter()
        .take(5)
        .map(|btn| {
            let style = match btn.style {
                OutboundButtonStyle::Primary => 3,   // Success (green)
                OutboundButtonStyle::Danger => 4,    // Danger (red)
                OutboundButtonStyle::Secondary => 2, // Secondary (gray)
            };
            json!({
                "type": 2,
                "style": style,
                "label": btn.label,
                "custom_id": btn.callback_data,
            })
        })
        .collect();
    json!([{
        "type": 1,
        "components": items,
    }])
}

fn append_gateway_query(raw_ws_url: &str) -> String {
    if let Ok(mut parsed) = Url::parse(raw_ws_url) {
        if parsed.path().is_empty() {
            parsed.set_path("/");
        }
        let has_v = parsed.query_pairs().any(|(k, _)| k == "v");
        if !has_v {
            parsed
                .query_pairs_mut()
                .append_pair("v", "10")
                .append_pair("encoding", "json");
        }
        return parsed.to_string();
    }
    if raw_ws_url.contains("v=") {
        return raw_ws_url.to_string();
    }
    let trimmed = raw_ws_url.trim_end_matches('/');
    format!("{trimmed}/?v=10&encoding=json")
}

fn is_audio_attachment(mime: Option<&str>, filename: Option<&str>) -> bool {
    if let Some(m) = mime {
        if m.to_ascii_lowercase().starts_with("audio/") {
            return true;
        }
    }
    if let Some(name) = filename {
        let lower = name.to_ascii_lowercase();
        return lower.ends_with(".ogg")
            || lower.ends_with(".opus")
            || lower.ends_with(".mp3")
            || lower.ends_with(".wav")
            || lower.ends_with(".m4a")
            || lower.ends_with(".webm");
    }
    false
}

fn is_allowed_discord_cdn_host(host: &str) -> bool {
    let lower = host.to_ascii_lowercase();
    lower == "cdn.discordapp.com"
        || lower == "media.discordapp.net"
        || lower.ends_with(".discordapp.com")
        || lower.ends_with(".discordapp.net")
}

async fn discord_send_message_http(
    http: &reqwest::Client,
    base_url: &str,
    bot_token: &str,
    target: &OutboundTarget,
    msg: OutboundMessage,
    cancel: CancellationToken,
) -> Result<SentMessageReceipt, ConnectorError> {
    let channel_id = target
        .external_thread_id
        .as_deref()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or(&target.external_chat_id);
    let mut payload = json!({
        "content": msg.text,
    });
    if !msg.buttons.is_empty() {
        payload["components"] = build_discord_components(&msg.buttons);
    }
    if let Some(reply_id) = target.reply_to_message_id.as_deref() {
        payload["message_reference"] = json!({
            "message_id": reply_id,
            "fail_if_not_exists": false,
        });
    }
    let res = discord_api_request(
        http,
        base_url,
        Method::POST,
        &format!("channels/{channel_id}/messages"),
        Some(bot_token),
        Some(payload),
        cancel,
    )
    .await?;
    let msg_id = res
        .get("id")
        .and_then(|v| v.as_str())
        .ok_or_else(|| ConnectorError::Protocol("Discord send_message missing id.".to_string()))?;
    Ok(SentMessageReceipt {
        external_message_id: msg_id.to_string(),
    })
}

fn translate_discord_message(
    account_id: &str,
    connector_id: &str,
    bot_user_id: Option<&str>,
    data: &Value,
) -> Option<InboundEvent> {
    let author = data.get("author")?;
    if author.get("bot").and_then(|v| v.as_bool()).unwrap_or(false) {
        return None;
    }
    let sender_id = author.get("id").and_then(|v| v.as_str())?.to_string();
    if bot_user_id == Some(sender_id.as_str()) {
        return None;
    }

    let message_id = data.get("id").and_then(|v| v.as_str())?.to_string();
    let channel_id = data.get("channel_id").and_then(|v| v.as_str())?.to_string();
    let is_dm = data.get("guild_id").is_none() || data.get("guild_id").is_some_and(Value::is_null);

    let sender_display_name = author
        .get("global_name")
        .or_else(|| author.get("username"))
        .and_then(|v| v.as_str())
        .map(ToOwned::to_owned);

    let raw_content = data.get("content").and_then(|v| v.as_str()).unwrap_or("");
    let mentioned_in_array = bot_user_id.is_some_and(|uid| {
        data.get("mentions")
            .and_then(|v| v.as_array())
            .is_some_and(|arr| {
                arr.iter()
                    .any(|u| u.get("id").and_then(|v| v.as_str()) == Some(uid))
            })
    });
    let replied_to_bot = bot_user_id.is_some_and(|uid| {
        data.get("referenced_message")
            .and_then(|m| m.get("author"))
            .and_then(|a| a.get("id"))
            .and_then(|v| v.as_str())
            == Some(uid)
    });
    let mentions_bot = is_dm
        || mentioned_in_array
        || replied_to_bot
        || bot_user_id.is_some_and(|uid| {
            raw_content.contains(&format!("<@{uid}>"))
                || raw_content.contains(&format!("<@!{uid}>"))
        });

    let cleaned_text = match bot_user_id {
        Some(uid) => raw_content
            .replace(&format!("<@{uid}>"), "")
            .replace(&format!("<@!{uid}>"), "")
            .trim()
            .to_string(),
        None => raw_content.trim().to_string(),
    };

    let mut attachments = Vec::new();
    if let Some(items) = data.get("attachments").and_then(|v| v.as_array()) {
        for item in items {
            let Some(url) = item.get("url").and_then(|v| v.as_str()) else {
                continue;
            };
            let mime = item.get("content_type").and_then(|v| v.as_str());
            let filename = item.get("filename").and_then(|v| v.as_str());
            let kind = if is_audio_attachment(mime, filename) {
                InboundAttachmentKind::Audio
            } else if mime.is_some_and(|m| m.to_ascii_lowercase().starts_with("image/")) {
                InboundAttachmentKind::Image
            } else {
                InboundAttachmentKind::Document
            };
            attachments.push(InboundAttachmentRef {
                id: url.to_string(),
                kind,
                mime_type: mime.map(ToOwned::to_owned),
                filename: filename.map(ToOwned::to_owned),
                size_bytes: item.get("size").and_then(|v| v.as_u64()),
                duration_secs: item
                    .get("duration_secs")
                    .and_then(|v| v.as_f64())
                    .map(|d| d.round().max(0.0) as u32),
            });
        }
    }

    if cleaned_text.is_empty() && attachments.is_empty() {
        return None;
    }

    Some(InboundEvent::Message(InboundEnvelope {
        account_id: account_id.to_string(),
        connector_id: connector_id.to_string(),
        external_event_id: format!("discord_msg_{message_id}"),
        external_message_id: message_id,
        external_chat_id: channel_id,
        external_thread_id: None,
        sender_id,
        sender_display_name,
        is_direct_message: is_dm,
        mentions_bot,
        text: cleaned_text,
        attachments,
        received_at_ms: now_ms(),
    }))
}

fn translate_discord_interaction(
    account_id: &str,
    connector_id: &str,
    data: &Value,
) -> Option<(RemoteApprovalAction, String, String)> {
    // Type 3 = MESSAGE_COMPONENT (button click)
    if data.get("type").and_then(|v| v.as_u64()) != Some(3) {
        return None;
    }
    let custom_id = data
        .get("data")
        .and_then(|d| d.get("custom_id"))
        .and_then(|v| v.as_str())?;
    let (nonce, approved) = parse_approval_callback_data(custom_id)?;

    let interaction_id = data.get("id").and_then(|v| v.as_str())?.to_string();
    let interaction_token = data.get("token").and_then(|v| v.as_str())?.to_string();
    let sender_id = data
        .get("user")
        .and_then(|u| u.get("id"))
        .or_else(|| {
            data.get("member")
                .and_then(|m| m.get("user"))
                .and_then(|u| u.get("id"))
        })
        .and_then(|v| v.as_str())?
        .to_string();
    let chat_id = data
        .get("channel_id")
        .and_then(|v| v.as_str())
        .unwrap_or(&sender_id)
        .to_string();

    let action = RemoteApprovalAction {
        account_id: account_id.to_string(),
        connector_id: connector_id.to_string(),
        external_chat_id: chat_id,
        sender_id,
        nonce,
        approved,
        callback_id: Some(format!("{interaction_id}:{interaction_token}")),
    };
    Some((action, interaction_id, interaction_token))
}

impl Connector for DiscordConnector {
    fn descriptor(&self) -> &ConnectorDescriptor {
        &self.descriptor
    }

    fn verify_account<'a>(
        &'a self,
        ctx: &'a ConnectorContext,
        cancel: CancellationToken,
    ) -> BoxFuture<'a, Result<VerifiedIdentity, ConnectorError>> {
        Box::pin(async move {
            let token = load_bot_token(ctx)?;
            let base_url = resolve_api_base(ctx)?;

            let me = discord_api_request(
                &ctx.http,
                &base_url,
                Method::GET,
                "users/@me",
                Some(&token),
                None,
                cancel.clone(),
            )
            .await?;

            // Also verify gateway URL is mintable with this bot token.
            let gw = discord_api_request(
                &ctx.http,
                &base_url,
                Method::GET,
                "gateway/bot",
                Some(&token),
                None,
                cancel,
            )
            .await?;
            if gw
                .get("url")
                .and_then(|v| v.as_str())
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .is_none()
            {
                return Err(ConnectorError::Protocol(
                    "Discord /gateway/bot response missing url.".to_string(),
                ));
            }

            let bot_id = me
                .get("id")
                .and_then(|v| v.as_str())
                .unwrap_or("unknown")
                .to_string();
            let username = me
                .get("username")
                .and_then(|v| v.as_str())
                .unwrap_or("seri-bot")
                .to_string();
            Ok(VerifiedIdentity {
                external_id: bot_id,
                display_name: format!("@{username}"),
                workspace_name: None,
                masked_hint: Some(format!("@{username}")),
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

impl ToolAdapter for DiscordConnector {
    fn list_tools<'a>(
        &'a self,
        _ctx: &'a ConnectorContext,
        _cancel: CancellationToken,
    ) -> BoxFuture<'a, Result<Vec<ConnectorToolSpec>, ConnectorError>> {
        Box::pin(async move {
            let specs = vec![
                (
                    "list_channels",
                    "List Discord servers (guilds) the bot belongs to, or channels inside a specific guild_id.",
                    json!({
                        "type": "object",
                        "properties": {
                            "guild_id": { "type": "string", "description": "Optional Discord guild ID to list channels for." }
                        }
                    }),
                    true,
                ),
                (
                    "read_messages",
                    "Read recent messages from a Discord channel or thread.",
                    json!({
                        "type": "object",
                        "properties": {
                            "channel_id": { "type": "string", "description": "Discord channel or thread ID." },
                            "limit": { "type": "integer", "minimum": 1, "maximum": 50 }
                        },
                        "required": ["channel_id"]
                    }),
                    true,
                ),
                (
                    "send_message",
                    "Send a message to a Discord channel, thread, or paired owner DM.",
                    json!({
                        "type": "object",
                        "properties": {
                            "channel_id": { "type": "string", "description": "Optional Discord channel ID; defaults to paired owner DM." },
                            "text": { "type": "string", "description": "Message text to send." }
                        },
                        "required": ["text"]
                    }),
                    false,
                ),
            ];
            Ok(specs
                .into_iter()
                .map(|(name, desc, schema, read_only)| ConnectorToolSpec {
                    name: name.to_string(),
                    description: desc.to_string(),
                    fingerprint: compute_tool_fingerprint(name, desc, &schema),
                    input_schema: schema,
                    read_only,
                })
                .collect())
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
            let token = load_bot_token(ctx)?;
            let base_url = resolve_api_base(ctx)?;
            match tool_name {
                "list_channels" => {
                    if let Some(guild_id) = arguments
                        .get("guild_id")
                        .and_then(|v| v.as_str())
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                    {
                        let res = discord_api_request(
                            &ctx.http,
                            &base_url,
                            Method::GET,
                            &format!("guilds/{guild_id}/channels"),
                            Some(&token),
                            None,
                            cancel,
                        )
                        .await?;
                        let channels = res.as_array().cloned().unwrap_or_default();
                        let lines: Vec<String> = channels
                            .iter()
                            .map(|c| {
                                let id = c.get("id").and_then(|v| v.as_str()).unwrap_or("?");
                                let name =
                                    c.get("name").and_then(|v| v.as_str()).unwrap_or("unnamed");
                                format!("- `{id}` #{name}")
                            })
                            .collect();
                        Ok(ConnectorToolResult {
                            text: if lines.is_empty() {
                                "No accessible channels found in guild.".to_string()
                            } else {
                                lines.join("\n")
                            },
                            is_error: false,
                        })
                    } else {
                        let res = discord_api_request(
                            &ctx.http,
                            &base_url,
                            Method::GET,
                            "users/@me/guilds",
                            Some(&token),
                            None,
                            cancel,
                        )
                        .await?;
                        let guilds = res.as_array().cloned().unwrap_or_default();
                        let lines: Vec<String> = guilds
                            .iter()
                            .map(|g| {
                                let id = g.get("id").and_then(|v| v.as_str()).unwrap_or("?");
                                let name =
                                    g.get("name").and_then(|v| v.as_str()).unwrap_or("server");
                                format!("- guild `{id}` — {name}")
                            })
                            .collect();
                        Ok(ConnectorToolResult {
                            text: if lines.is_empty() {
                                "Bot is not in any Discord servers yet (DMs still work directly)."
                                    .to_string()
                            } else {
                                lines.join("\n")
                            },
                            is_error: false,
                        })
                    }
                }
                "read_messages" => {
                    let channel_id = arguments
                        .get("channel_id")
                        .and_then(|v| v.as_str())
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                        .ok_or_else(|| {
                            ConnectorError::InvalidInput(
                                "Missing required 'channel_id'.".to_string(),
                            )
                        })?;
                    let limit = arguments
                        .get("limit")
                        .and_then(|v| v.as_u64())
                        .unwrap_or(20)
                        .clamp(1, 50);
                    let res = discord_api_request(
                        &ctx.http,
                        &base_url,
                        Method::GET,
                        &format!("channels/{channel_id}/messages?limit={limit}"),
                        Some(&token),
                        None,
                        cancel,
                    )
                    .await?;
                    let msgs = res.as_array().cloned().unwrap_or_default();
                    let lines: Vec<String> = msgs
                        .iter()
                        .map(|m| {
                            let author = m
                                .get("author")
                                .and_then(|a| a.get("username"))
                                .and_then(|v| v.as_str())
                                .unwrap_or("user");
                            let id = m.get("id").and_then(|v| v.as_str()).unwrap_or("");
                            let content = m.get("content").and_then(|v| v.as_str()).unwrap_or("");
                            format!("[{id}] @{author}: {content}")
                        })
                        .collect();
                    Ok(ConnectorToolResult {
                        text: if lines.is_empty() {
                            "No messages found.".to_string()
                        } else {
                            lines.join("\n")
                        },
                        is_error: false,
                    })
                }
                "send_message" => {
                    let text = arguments
                        .get("text")
                        .and_then(|v| v.as_str())
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                        .ok_or_else(|| {
                            ConnectorError::InvalidInput("Missing required 'text'.".to_string())
                        })?;
                    let channel_id = match arguments
                        .get("channel_id")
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
                                        "No channel_id specified and no paired DM or channel configured."
                                            .to_string(),
                                    )
                                })?
                        }
                    };
                    let safe_text = sanitize_outbound_text(text, std::slice::from_ref(&token));
                    let receipt = discord_send_message_http(
                        &ctx.http,
                        &base_url,
                        &token,
                        &OutboundTarget {
                            external_chat_id: channel_id.clone(),
                            external_thread_id: None,
                            reply_to_message_id: None,
                        },
                        OutboundMessage::plain(safe_text),
                        cancel,
                    )
                    .await?;
                    Ok(ConnectorToolResult {
                        text: format!(
                            "Sent Discord message {} to channel {channel_id}.",
                            receipt.external_message_id
                        ),
                        is_error: false,
                    })
                }
                _ => Err(ConnectorError::NotFound(format!(
                    "Unknown Discord tool '{tool_name}'"
                ))),
            }
        })
    }
}

impl ApprovalRenderer for DiscordConnector {
    fn render_approval(&self, req: &InterruptRequest, nonce: &str) -> OutboundMessage {
        let (tool_name, summary) = match req {
            InterruptRequest::PermissionApproval {
                tool_name, summary, ..
            } => (tool_name.as_str(), summary.as_str()),
            _ => ("action", "Permission approval required"),
        };
        OutboundMessage {
            text: format!(
                "**Seri approval needed** *(Allow Once only)*\n**Tool:** `{tool_name}`\n{summary}\n\nClick a button or reply `approve {nonce}` / `deny {nonce}`"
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
            "**Seri approval — {outcome_summary}**\n**Tool:** `{tool_name}`\n{summary}"
        ))
    }
}

impl ChannelAdapter for DiscordConnector {
    fn formatting_profile(&self) -> ChannelFormattingProfile {
        ChannelFormattingProfile {
            max_message_chars: 1_900,
            supports_streaming_edits: true,
            min_edit_interval_ms: 1_500,
            markdown_dialect: ChannelMarkdownDialect::CommonMark,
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
            let token = load_bot_token(ctx)?;
            let base_url = resolve_api_base(ctx)?;
            msg.text = sanitize_outbound_text(&msg.text, std::slice::from_ref(&token));
            discord_send_message_http(&ctx.http, &base_url, &token, target, msg, cancel).await
        })
    }

    fn connect<'a>(
        &'a self,
        ctx: ConnectorContext,
        inbound_tx: mpsc::Sender<InboundEvent>,
        cancel: CancellationToken,
    ) -> BoxFuture<'a, Result<Arc<dyn ChannelSession>, ConnectorError>> {
        Box::pin(async move {
            let bot_token = load_bot_token(&ctx)?;
            let base_url = resolve_api_base(&ctx)?;

            let identity: Value =
                serde_json::from_str(&ctx.account.external_identity_json).unwrap_or_default();
            let initial_bot_id = identity
                .get("externalId")
                .and_then(|v| v.as_str())
                .map(ToOwned::to_owned);

            let gw_state = Arc::new(DiscordGatewayState::new(initial_bot_id));
            let gw_state_for_session = Arc::clone(&gw_state);

            let account_id = ctx.account.id.clone();
            let connector_id = ctx.account.connector_id.clone();
            let http = ctx.http.clone();
            let ws_http = http.clone();
            let ack_http = http.clone();
            let ws_base = base_url.clone();
            let ack_base = base_url.clone();
            let ws_token = bot_token.clone();
            let identify_token = bot_token.clone();
            let ws_cancel = cancel.child_token();
            let loop_cancel = ws_cancel.clone();
            let hb_parent_cancel = ws_cancel.clone();
            let tx_events = inbound_tx.clone();
            let tx_status = inbound_tx;
            let allow_loopback = ctx.allow_http_loopback;

            let worker = tokio::spawn(async move {
                run_websocket_loop(
                    loop_cancel,
                    Duration::from_secs(30),
                    move |req_cancel| {
                        let http = ws_http.clone();
                        let base = ws_base.clone();
                        let tok = ws_token.clone();
                        let state = Arc::clone(&gw_state);
                        async move {
                            state.abort_heartbeat().await;
                            match discord_api_request(
                                &http,
                                &base,
                                Method::GET,
                                "gateway/bot",
                                Some(&tok),
                                None,
                                req_cancel,
                            )
                            .await
                            {
                                Ok(val) => match val.get("url").and_then(|v| v.as_str()) {
                                    Some(u) if !u.trim().is_empty() => {
                                        WsUrlOutcome::Url(append_gateway_query(u.trim()))
                                    }
                                    _ => WsUrlOutcome::TransientError(
                                        "Discord /gateway/bot response missing url".to_string(),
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
                        let tok = identify_token.clone();
                        let state = Arc::clone(&gw_state_for_session);
                        let hb_cancel = hb_parent_cancel.clone();
                        let ack_http = ack_http.clone();
                        let ack_base = ack_base.clone();
                        async move {
                            let Ok(payload) = serde_json::from_str::<Value>(&frame_text) else {
                                return WsFrameControl::Continue;
                            };
                            if let Some(seq) = payload.get("s").and_then(|v| v.as_i64()) {
                                state.last_seq.store(seq, Ordering::Relaxed);
                            }
                            let Some(op) = payload.get("op").and_then(|v| v.as_u64()) else {
                                return WsFrameControl::Continue;
                            };
                            match op {
                                // Opcode 10: Hello -> start heartbeat & send Identify (Opcode 2)
                                10 => {
                                    let interval_ms = payload
                                        .get("d")
                                        .and_then(|d| d.get("heartbeat_interval"))
                                        .and_then(|v| v.as_u64())
                                        .unwrap_or(41_250)
                                        .max(50);
                                    state.abort_heartbeat().await;
                                    let seq_ref = Arc::clone(&state.last_seq);
                                    let hb_tx = out_tx.clone();
                                    let hb_task = tokio::spawn(async move {
                                        let mut ticker = tokio::time::interval(
                                            Duration::from_millis(interval_ms),
                                        );
                                        ticker.tick().await;
                                        loop {
                                            tokio::select! {
                                                biased;
                                                () = hb_cancel.cancelled() => break,
                                                _ = ticker.tick() => {
                                                    let s = seq_ref.load(Ordering::Relaxed);
                                                    let d_val = if s >= 0 { json!(s) } else { Value::Null };
                                                    let hb = json!({ "op": 1, "d": d_val }).to_string();
                                                    if hb_tx.send(hb).is_err() {
                                                        break;
                                                    }
                                                }
                                            }
                                        }
                                    });
                                    *state.heartbeat_task.lock().await = Some(hb_task);

                                    let identify = json!({
                                        "op": 2,
                                        "d": {
                                            "token": tok,
                                            "intents": DISCORD_GATEWAY_INTENTS,
                                            "properties": {
                                                "os": std::env::consts::OS,
                                                "browser": "seri-desk",
                                                "device": "seri-desk"
                                            }
                                        }
                                    });
                                    let _ = out_tx.send(identify.to_string());
                                    WsFrameControl::Continue
                                }
                                // Opcode 1: Server-requested immediate heartbeat
                                1 => {
                                    let s = state.last_seq.load(Ordering::Relaxed);
                                    let d_val = if s >= 0 { json!(s) } else { Value::Null };
                                    let _ = out_tx.send(json!({ "op": 1, "d": d_val }).to_string());
                                    WsFrameControl::Continue
                                }
                                // Opcode 7: Reconnect
                                7 => WsFrameControl::Reconnect(Some(
                                    "Discord gateway requested reconnect".to_string(),
                                )),
                                // Opcode 9: Invalid Session
                                9 => WsFrameControl::Reconnect(Some(
                                    "Discord gateway invalid session".to_string(),
                                )),
                                // Opcode 0: Dispatch
                                0 => {
                                    let event_type =
                                        payload.get("t").and_then(|v| v.as_str()).unwrap_or("");
                                    let Some(data) = payload.get("d") else {
                                        return WsFrameControl::Continue;
                                    };
                                    match event_type {
                                        "READY" => {
                                            if let Some(uid) = data
                                                .get("user")
                                                .and_then(|u| u.get("id"))
                                                .and_then(|v| v.as_str())
                                            {
                                                *state.bot_user_id.lock().await =
                                                    Some(uid.to_string());
                                            }
                                        }
                                        "MESSAGE_CREATE" => {
                                            let bot_uid = state.bot_user_id.lock().await.clone();
                                            if let Some(ev) = translate_discord_message(
                                                &acc_id,
                                                &conn_id,
                                                bot_uid.as_deref(),
                                                data,
                                            ) {
                                                let _ = tx.send(ev).await;
                                            }
                                        }
                                        "INTERACTION_CREATE" => {
                                            if let Some((action, int_id, int_tok)) =
                                                translate_discord_interaction(
                                                    &acc_id, &conn_id, data,
                                                )
                                            {
                                                // Immediately defer-update so Discord never displays "This interaction failed".
                                                let http_clone = ack_http.clone();
                                                let base_clone = ack_base.clone();
                                                tokio::spawn(async move {
                                                    let _ = discord_api_request(
                                                        &http_clone,
                                                        &base_clone,
                                                        Method::POST,
                                                        &format!(
                                                            "interactions/{int_id}/{int_tok}/callback"
                                                        ),
                                                        None,
                                                        Some(json!({ "type": 6 })),
                                                        CancellationToken::new(),
                                                    )
                                                    .await;
                                                });
                                                let _ = tx
                                                    .send(InboundEvent::ApprovalAction(action))
                                                    .await;
                                            }
                                        }
                                        _ => {}
                                    }
                                    WsFrameControl::Continue
                                }
                                _ => WsFrameControl::Continue,
                            }
                        }
                    },
                    move |status: ConnectorStatus, msg: Option<String>| {
                        let _ = tx_status.try_send(InboundEvent::StatusNotice {
                            status,
                            message: msg,
                        });
                    },
                )
                .await;
            });

            Ok(Arc::new(DiscordChannelSession {
                http,
                base_url,
                bot_token,
                allow_http_loopback: allow_loopback,
                cancel: ws_cancel,
                worker: Mutex::new(Some(worker)),
            }) as Arc<dyn ChannelSession>)
        })
    }
}

struct DiscordChannelSession {
    http: reqwest::Client,
    base_url: String,
    bot_token: String,
    allow_http_loopback: bool,
    cancel: CancellationToken,
    worker: Mutex<Option<JoinHandle<()>>>,
}

impl ChannelSession for DiscordChannelSession {
    fn send_message<'a>(
        &'a self,
        target: &'a OutboundTarget,
        msg: OutboundMessage,
        cancel: CancellationToken,
    ) -> BoxFuture<'a, Result<SentMessageReceipt, ConnectorError>> {
        Box::pin(async move {
            discord_send_message_http(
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
            let channel_id = target
                .external_thread_id
                .as_deref()
                .filter(|s| !s.trim().is_empty())
                .unwrap_or(&target.external_chat_id);
            let payload = json!({
                "content": msg.text,
                "components": build_discord_components(&msg.buttons),
            });
            discord_api_request(
                &self.http,
                &self.base_url,
                Method::PATCH,
                &format!("channels/{channel_id}/messages/{message_id}"),
                Some(&self.bot_token),
                Some(payload),
                cancel,
            )
            .await?;
            Ok(())
        })
    }

    fn send_typing<'a>(
        &'a self,
        target: &'a OutboundTarget,
    ) -> BoxFuture<'a, Result<(), ConnectorError>> {
        Box::pin(async move {
            let channel_id = target
                .external_thread_id
                .as_deref()
                .filter(|s| !s.trim().is_empty())
                .unwrap_or(&target.external_chat_id);
            let _ = discord_api_request(
                &self.http,
                &self.base_url,
                Method::POST,
                &format!("channels/{channel_id}/typing"),
                Some(&self.bot_token),
                None,
                CancellationToken::new(),
            )
            .await;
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
                ConnectorError::InvalidInput(format!("Invalid Discord attachment URL: {err}"))
            })?;
            let host = parsed.host_str().unwrap_or("");
            let is_loopback = matches!(host, "127.0.0.1" | "localhost" | "::1");
            if self.allow_http_loopback && is_loopback {
                // Allowed for local loopback integration tests.
            } else if parsed.scheme() != "https" || !is_allowed_discord_cdn_host(host) {
                return Err(ConnectorError::InvalidInput(
                    "Discord attachment URL must use HTTPS on Discord CDN.".to_string(),
                ));
            }

            // Never send Discord Bot token to CDN attachment URLs.
            let resp = tokio::select! {
                biased;
                () = cancel.cancelled() => return Err(ConnectorError::Cancelled),
                res = self.http.get(&att.id).send() => {
                    res.map_err(|err| ConnectorError::Http(safe_err(&err.to_string())))?
                }
            };
            if !resp.status().is_success() {
                return Err(ConnectorError::Http(format!(
                    "Discord attachment download failed (HTTP {}).",
                    resp.status()
                )));
            }
            let bytes = resp
                .bytes()
                .await
                .map_err(|err| ConnectorError::Http(safe_err(&err.to_string())))?;
            if bytes.len() > MAX_DOWNLOAD_BYTES {
                return Err(ConnectorError::Protocol(
                    "Discord attachment exceeds 20 MB limit.".to_string(),
                ));
            }
            Ok(DownloadedAttachment {
                mime_type: att
                    .mime_type
                    .clone()
                    .unwrap_or_else(|| "audio/ogg".to_string()),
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

    fn synthetic_discord_token() -> String {
        concat!(
            "MTIzNDU2Nzg5MDEyMzQ1Njc4",
            ".FakeUnit.",
            "TestDiscordToken0001"
        )
        .to_string()
    }

    #[tokio::test]
    async fn discord_gateway_verifies_identifies_receives_dm_voice_and_button_approval() {
        let ws_listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let ws_addr = ws_listener.local_addr().unwrap();
        let ws_url = format!("ws://{ws_addr}");

        let http_listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let http_addr = http_listener.local_addr().unwrap();
        let base_url = format!("http://{http_addr}");
        let audio_url = format!("{base_url}/cdn/voice-message.ogg");

        let ws_url_for_http = ws_url.clone();
        let ack_received = Arc::new(tokio::sync::Notify::new());
        let ack_notify = Arc::clone(&ack_received);

        let http_server = tokio::spawn(async move {
            loop {
                let Ok((mut socket, _)) = http_listener.accept().await else {
                    break;
                };
                let ws_url_resp = ws_url_for_http.clone();
                let ack_notify = Arc::clone(&ack_notify);
                tokio::spawn(async move {
                    let mut buf = vec![0u8; 8192];
                    let n = socket.read(&mut buf).await.unwrap_or(0);
                    let req = String::from_utf8_lossy(&buf[..n]);
                    let first_line = req.lines().next().unwrap_or("");
                    let (status, content_type, body): (&str, &str, Vec<u8>) =
                        if first_line.contains("GET /users/@me ") {
                            (
                                "200 OK",
                                "application/json",
                                json!({ "id": "999001", "username": "seri_bot" })
                                    .to_string()
                                    .into_bytes(),
                            )
                        } else if first_line.contains("GET /gateway/bot ") {
                            (
                                "200 OK",
                                "application/json",
                                json!({ "url": ws_url_resp }).to_string().into_bytes(),
                            )
                        } else if first_line.contains("POST /interactions/int-1/tok-1/callback") {
                            ack_notify.notify_one();
                            ("204 No Content", "application/json", Vec::new())
                        } else if first_line.contains("POST /channels/dm-42/messages") {
                            (
                                "200 OK",
                                "application/json",
                                json!({ "id": "msg-out-1" }).to_string().into_bytes(),
                            )
                        } else if first_line.contains("GET /cdn/voice-message.ogg") {
                            ("200 OK", "audio/ogg", b"OggS-fake-voice".to_vec())
                        } else {
                            ("200 OK", "application/json", b"{}".to_vec())
                        };
                    let header = format!(
                        "HTTP/1.1 {status}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                        body.len()
                    );
                    let _ = socket.write_all(header.as_bytes()).await;
                    let _ = socket.write_all(&body).await;
                });
            }
        });

        let audio_url_for_ws = audio_url.clone();
        let ws_server = tokio::spawn(async move {
            let (stream, _) = ws_listener.accept().await.unwrap();
            let mut ws = tokio_tungstenite::accept_async(stream).await.unwrap();

            // 1. Send Opcode 10 Hello
            let hello = json!({ "op": 10, "d": { "heartbeat_interval": 10_000 } }).to_string();
            ws.send(Message::Text(hello.into())).await.unwrap();

            // 2. Expect Opcode 2 Identify with valid intents
            let identify_frame = ws.next().await.unwrap().unwrap().into_text().unwrap();
            let identify_json: Value = serde_json::from_str(&identify_frame).unwrap();
            assert_eq!(identify_json["op"], 2);
            assert_eq!(identify_json["d"]["intents"], DISCORD_GATEWAY_INTENTS);

            // 3. Send READY
            ws.send(Message::Text(
                json!({
                    "op": 0,
                    "s": 1,
                    "t": "READY",
                    "d": { "session_id": "sess-1", "user": { "id": "999001", "username": "seri_bot" } }
                })
                .to_string()
                .into(),
            ))
            .await
            .unwrap();

            // 4. Send DM voice note MESSAGE_CREATE
            ws.send(Message::Text(
                json!({
                    "op": 0,
                    "s": 2,
                    "t": "MESSAGE_CREATE",
                    "d": {
                        "id": "msg-in-1",
                        "channel_id": "dm-42",
                        "content": "",
                        "author": { "id": "owner-7", "username": "lionel", "bot": false },
                        "attachments": [{
                            "id": "att-1",
                            "filename": "voice-message.ogg",
                            "content_type": "audio/ogg",
                            "size": 15,
                            "duration_secs": 2.4,
                            "url": audio_url_for_ws
                        }]
                    }
                })
                .to_string()
                .into(),
            ))
            .await
            .unwrap();

            // 5. Send button click INTERACTION_CREATE for Allow Once
            ws.send(Message::Text(
                json!({
                    "op": 0,
                    "s": 3,
                    "t": "INTERACTION_CREATE",
                    "d": {
                        "id": "int-1",
                        "token": "tok-1",
                        "type": 3,
                        "channel_id": "dm-42",
                        "user": { "id": "owner-7" },
                        "data": { "custom_id": format!("{APPROVAL_CALLBACK_PREFIX}deadbeef99:1") }
                    }
                })
                .to_string()
                .into(),
            ))
            .await
            .unwrap();

            tokio::time::sleep(Duration::from_millis(250)).await;
        });

        let db = Database::open_in_memory().unwrap();
        let secrets = Arc::new(MemorySecretStore::new());
        let token = synthetic_discord_token();
        secrets
            .set(
                &SecretKey::connector_credential("disc-test").unwrap(),
                &token,
            )
            .unwrap();
        let account = db
            .create_connector_account(CreateConnectorAccountInput {
                id: Some("acc-disc".to_string()),
                connector_id: "discord".to_string(),
                label: "Discord".to_string(),
                auth_kind: "bot-token".to_string(),
                secret_id: "disc-test".to_string(),
                masked_hint: None,
                external_identity_json: "{}".to_string(),
                config_json: json!({ "baseUrl": base_url }).to_string(),
                enabled: true,
                status: "connecting".to_string(),
            })
            .unwrap();

        let ctx = ConnectorContext {
            account,
            db,
            secrets: secrets.clone(),
            oauth: OAuthSessionManager::new(secrets, reqwest::Client::new()),
            mcp: McpClient::new(reqwest::Client::new()),
            http: reqwest::Client::new(),
            allow_http_loopback: true,
        };

        let connector = DiscordConnector::new();
        let identity = connector
            .verify_account(&ctx, CancellationToken::new())
            .await
            .unwrap();
        assert_eq!(identity.external_id, "999001");
        assert_eq!(identity.display_name, "@seri_bot");

        let (tx, mut rx) = mpsc::channel(16);
        let cancel = CancellationToken::new();
        let session = connector.connect(ctx, tx, cancel.clone()).await.unwrap();

        let mut got_voice = None;
        let mut got_approval = None;
        let deadline = tokio::time::Instant::now() + Duration::from_secs(5);
        while (got_voice.is_none() || got_approval.is_none())
            && tokio::time::Instant::now() < deadline
        {
            if let Ok(Some(ev)) = tokio::time::timeout(Duration::from_secs(2), rx.recv()).await {
                match ev {
                    InboundEvent::Message(env) => got_voice = Some(env),
                    InboundEvent::ApprovalAction(act) => got_approval = Some(act),
                    InboundEvent::StatusNotice { .. } => {}
                }
            }
        }

        let voice_env = got_voice.expect("expected DM voice message");
        assert!(voice_env.is_direct_message);
        assert_eq!(voice_env.sender_id, "owner-7");
        assert_eq!(voice_env.attachments.len(), 1);
        assert_eq!(voice_env.attachments[0].kind, InboundAttachmentKind::Audio);

        let downloaded = session
            .download_attachment(&voice_env.attachments[0], CancellationToken::new())
            .await
            .unwrap();
        assert_eq!(downloaded.bytes, b"OggS-fake-voice");

        let approval = got_approval.expect("expected button approval action");
        assert_eq!(approval.nonce, "deadbeef99");
        assert!(approval.approved);
        assert_eq!(approval.sender_id, "owner-7");

        tokio::time::timeout(Duration::from_secs(2), ack_received.notified())
            .await
            .expect("expected immediate Discord interaction callback ack");

        let receipt = session
            .send_message(
                &OutboundTarget {
                    external_chat_id: "dm-42".to_string(),
                    external_thread_id: None,
                    reply_to_message_id: None,
                },
                OutboundMessage::plain("hello"),
                CancellationToken::new(),
            )
            .await
            .unwrap();
        assert_eq!(receipt.external_message_id, "msg-out-1");

        session.shutdown().await;
        ws_server.abort();
        http_server.abort();
    }

    #[test]
    fn discord_reply_to_bot_sets_mentions_bot_and_guild_message_is_non_dm() {
        let reply_payload = json!({
            "id": "msg-2",
            "channel_id": "guild-chan-1",
            "guild_id": "guild-99",
            "content": "Hola",
            "author": { "id": "owner-7", "username": "lio", "bot": false },
            "mentions": [],
            "referenced_message": {
                "id": "msg-1",
                "author": { "id": "999001", "username": "seri_bot", "bot": true }
            }
        });
        let Some(InboundEvent::Message(env)) =
            translate_discord_message("acc-1", "discord", Some("999001"), &reply_payload)
        else {
            panic!("expected inbound message");
        };
        assert!(!env.is_direct_message);
        assert!(env.mentions_bot);
        assert_eq!(env.text, "Hola");
    }
}
