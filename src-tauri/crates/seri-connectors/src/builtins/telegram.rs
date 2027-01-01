use std::sync::Arc;

use serde::Deserialize;
use serde_json::{json, Value};
use seri_core::InterruptRequest;
use seri_storage::models::ConnectorBindingKind;
use seri_storage::redact::redact_text;
use seri_storage::secrets::SecretKey;
use tokio::sync::mpsc;
use tokio::task::JoinHandle;
use tokio_util::sync::CancellationToken;
use url::Url;

use crate::descriptor::{
    AuthFlowSpec, ConfigFieldSpec, ConfigFieldType, ConnectorAuthMode, ConnectorBackendKind,
    ConnectorCapabilities, ConnectorCategory, ConnectorDescriptor, SetupHelperAction,
};
use crate::error::ConnectorError;
use crate::runtime::{sanitize_outbound_text, BridgeRoutingPolicy};
use crate::traits::{
    ApprovalRenderer, BoxFuture, ChannelAdapter, ChannelFormattingProfile, ChannelMarkdownDialect,
    ChannelSession, Connector, ConnectorContext, ConnectorToolResult, ConnectorToolSpec,
    DownloadedAttachment, InboundAttachmentKind, InboundAttachmentRef, InboundEnvelope,
    InboundEvent, OutboundButton, OutboundButtonStyle, OutboundMessage, OutboundTarget,
    RemoteApprovalAction, SentMessageReceipt, ToolAdapter, VerifiedIdentity,
};
use crate::transport::{now_ms, run_long_poll_loop, LongPollOutcome};

const DEFAULT_TELEGRAM_API_BASE: &str = "https://api.telegram.org";
const DEFAULT_POLL_TIMEOUT_SECS: u64 = 25;
const MAX_DOWNLOAD_BYTES: usize = 20 * 1024 * 1024;
const APPROVAL_CALLBACK_PREFIX: &str = "seri:appr:";

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
struct TelegramAccountConfig {
    #[serde(default)]
    base_url: Option<String>,
    #[serde(default)]
    poll_timeout_secs: Option<u64>,
}

#[derive(Debug, Deserialize)]
struct TelegramApiResponse<T> {
    ok: bool,
    result: Option<T>,
    description: Option<String>,
    error_code: Option<i64>,
}

#[derive(Debug, Deserialize)]
struct TelegramUser {
    id: i64,
    username: Option<String>,
    first_name: Option<String>,
    last_name: Option<String>,
}

#[derive(Debug, Deserialize)]
struct TelegramChat {
    id: i64,
    #[serde(rename = "type")]
    chat_type: String,
}

#[derive(Debug, Deserialize)]
struct TelegramVoice {
    file_id: String,
    mime_type: Option<String>,
    file_size: Option<u64>,
    duration: Option<u32>,
}

#[derive(Debug, Deserialize)]
struct TelegramAudio {
    file_id: String,
    mime_type: Option<String>,
    file_name: Option<String>,
    file_size: Option<u64>,
    duration: Option<u32>,
}

#[derive(Debug, Deserialize)]
struct TelegramPhotoSize {
    file_id: String,
    file_size: Option<u64>,
}

#[derive(Debug, Deserialize)]
struct TelegramMessage {
    message_id: i64,
    message_thread_id: Option<i64>,
    from: Option<TelegramUser>,
    chat: TelegramChat,
    text: Option<String>,
    caption: Option<String>,
    voice: Option<TelegramVoice>,
    audio: Option<TelegramAudio>,
    photo: Option<Vec<TelegramPhotoSize>>,
    reply_to_message: Option<Box<TelegramReplyRef>>,
}

#[derive(Debug, Deserialize)]
struct TelegramReplyRef {
    from: Option<TelegramUser>,
}

#[derive(Debug, Deserialize)]
struct TelegramCallbackQuery {
    id: String,
    from: TelegramUser,
    message: Option<TelegramMessage>,
    data: Option<String>,
}

#[derive(Debug, Deserialize)]
struct TelegramUpdate {
    update_id: i64,
    message: Option<TelegramMessage>,
    callback_query: Option<TelegramCallbackQuery>,
}

#[derive(Debug, Deserialize)]
struct TelegramSentMessage {
    message_id: i64,
}

#[derive(Debug, Deserialize)]
struct TelegramFileInfo {
    file_path: Option<String>,
    file_size: Option<u64>,
}

pub struct TelegramConnector {
    descriptor: ConnectorDescriptor,
}

impl Default for TelegramConnector {
    fn default() -> Self {
        Self::new()
    }
}

impl TelegramConnector {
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
            id: "telegram".to_string(),
            display_name: "Telegram".to_string(),
            tagline: "Chat with Seri from Telegram DMs, send voice notes, and approve actions remotely.".to_string(),
            category: ConnectorCategory::Messaging,
            backend: ConnectorBackendKind::Native,
            icon_key: "telegram".to_string(),
            docs_url: Some("https://core.telegram.org/bots/tutorial".to_string()),
            capabilities,
            auth_modes: vec![ConnectorAuthMode {
                id: "bot-token".to_string(),
                label: "Bot Token".to_string(),
                badge: Some("Fast".to_string()),
                description: "Create a private Telegram bot via @BotFather. Runs via outbound long-polling with zero webhooks or open ports.".to_string(),
                unlocked_capabilities: capabilities,
                flow: AuthFlowSpec::SecretPaste {
                    helper_actions: vec![SetupHelperAction::OpenUrl {
                        label: "Open @BotFather".to_string(),
                        url: "https://t.me/BotFather".to_string(),
                    }],
                    numbered_hints: vec![
                        "Open @BotFather in Telegram, send /newbot, and copy the HTTP API token.".to_string(),
                        "Paste the bot token below. Seri validates it live and saves it in your OS Keychain.".to_string(),
                        "After connecting, use Pair Owner so only your Telegram account can message Seri.".to_string(),
                    ],
                    fields: vec![ConfigFieldSpec {
                        key: "bot_token".to_string(),
                        label: "Bot Token".to_string(),
                        description: Some("Issued by @BotFather (format: 123456789:AAH...).".to_string()),
                        field_type: ConfigFieldType::Secret,
                        required: true,
                        placeholder: Some("123456789:AAH...".to_string()),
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

fn load_bot_token(ctx: &ConnectorContext) -> Result<String, ConnectorError> {
    let key = SecretKey::connector_credential(&ctx.account.secret_id)
        .map_err(|err| ConnectorError::Auth(err.to_string()))?;
    let raw = ctx
        .secrets
        .get(&key)
        .map_err(|err| ConnectorError::Auth(err.to_string()))?
        .ok_or_else(|| {
            ConnectorError::Auth("Telegram bot token missing from Keychain.".to_string())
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
            "Telegram bot token is empty.".to_string(),
        ));
    }
    Ok(trimmed.to_string())
}

fn resolve_api_base(ctx: &ConnectorContext) -> Result<(String, u64), ConnectorError> {
    let cfg: TelegramAccountConfig =
        serde_json::from_str(&ctx.account.config_json).unwrap_or_default();
    let base = match cfg
        .base_url
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        Some(custom) => {
            let parsed = Url::parse(custom).map_err(|err| {
                ConnectorError::InvalidInput(format!("Invalid Telegram baseUrl: {err}"))
            })?;
            let is_loopback = parsed
                .host_str()
                .is_some_and(|h| matches!(h, "127.0.0.1" | "localhost" | "::1"));
            if parsed.scheme() != "https" && !(ctx.allow_http_loopback && is_loopback) {
                return Err(ConnectorError::InvalidInput(
                    "Telegram baseUrl must use HTTPS.".to_string(),
                ));
            }
            custom.trim_end_matches('/').to_string()
        }
        None => DEFAULT_TELEGRAM_API_BASE.to_string(),
    };
    let timeout = cfg
        .poll_timeout_secs
        .unwrap_or(DEFAULT_POLL_TIMEOUT_SECS)
        .clamp(1, 50);
    Ok((base, timeout))
}

fn safe_err(raw: &str) -> String {
    redact_text(raw).text
}

fn format_user_display(user: &TelegramUser) -> String {
    match (&user.first_name, &user.last_name, &user.username) {
        (Some(f), Some(l), _) if !l.trim().is_empty() => format!("{} {}", f.trim(), l.trim()),
        (Some(f), _, _) if !f.trim().is_empty() => f.trim().to_string(),
        (_, _, Some(u)) if !u.trim().is_empty() => format!("@{u}"),
        _ => user.id.to_string(),
    }
}

pub fn parse_approval_callback_data(data: &str) -> Option<(String, bool)> {
    let rest = data.trim().strip_prefix(APPROVAL_CALLBACK_PREFIX)?;
    let (nonce, flag) = rest.split_once(':')?;
    if nonce.len() < 8 || !nonce.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let approved = match flag {
        "1" => true,
        "0" => false,
        _ => return None,
    };
    Some((nonce.to_ascii_lowercase(), approved))
}

fn build_inline_keyboard(buttons: &[OutboundButton]) -> Option<Value> {
    if buttons.is_empty() {
        return None;
    }
    let row: Vec<Value> = buttons
        .iter()
        .map(|btn| {
            json!({
                "text": btn.label,
                "callback_data": btn.callback_data,
            })
        })
        .collect();
    Some(json!({ "inline_keyboard": [row] }))
}

impl Connector for TelegramConnector {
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
            let (base_url, _) = resolve_api_base(ctx)?;
            let url = format!("{base_url}/bot{token}/getMe");

            let resp = tokio::select! {
                biased;
                () = cancel.cancelled() => return Err(ConnectorError::Cancelled),
                res = ctx.http.get(&url).send() => res.map_err(|err| ConnectorError::Http(safe_err(&err.to_string())))?,
            };
            let status = resp.status();
            let body: TelegramApiResponse<TelegramUser> = resp
                .json()
                .await
                .map_err(|err| ConnectorError::Protocol(safe_err(&err.to_string())))?;

            if status.as_u16() == 401 || status.as_u16() == 403 || body.error_code == Some(401) {
                return Err(ConnectorError::Auth(
                    "Invalid Telegram bot token (rejected by Telegram getMe).".to_string(),
                ));
            }
            if !body.ok {
                return Err(ConnectorError::Protocol(safe_err(
                    body.description
                        .as_deref()
                        .unwrap_or("Telegram getMe returned ok=false"),
                )));
            }
            let me = body.result.ok_or_else(|| {
                ConnectorError::Protocol("Telegram getMe missing result payload.".to_string())
            })?;
            let username = me
                .username
                .clone()
                .unwrap_or_else(|| format!("bot_{}", me.id));
            Ok(VerifiedIdentity {
                external_id: me.id.to_string(),
                display_name: format!("@{username}"),
                workspace_name: Some(username.clone()),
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

impl ToolAdapter for TelegramConnector {
    fn list_tools<'a>(
        &'a self,
        _ctx: &'a ConnectorContext,
        _cancel: CancellationToken,
    ) -> BoxFuture<'a, Result<Vec<ConnectorToolSpec>, ConnectorError>> {
        Box::pin(async move {
            let schema = json!({
                "type": "object",
                "properties": {
                    "text": {
                        "type": "string",
                        "description": "Message text to send via the paired Telegram bot."
                    },
                    "chat_id": {
                        "type": "string",
                        "description": "Optional Telegram chat ID. Omit to send to the paired owner DM."
                    }
                },
                "required": ["text"]
            });
            let fp = blake3::hash(b"telegram:send_message:v1")
                .to_hex()
                .to_string();
            Ok(vec![ConnectorToolSpec {
                name: "send_message".to_string(),
                description:
                    "Send a Telegram message via this connected bot (defaults to paired owner DM)."
                        .to_string(),
                input_schema: schema,
                read_only: false,
                fingerprint: fp,
                ui_meta: None,
            }])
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
            if tool_name != "send_message" {
                return Err(ConnectorError::NotFound(format!(
                    "Unknown Telegram tool '{tool_name}'"
                )));
            }
            let text = arguments
                .get("text")
                .and_then(|v| v.as_str())
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .ok_or_else(|| ConnectorError::Protocol("Missing required 'text'.".to_string()))?;

            let chat_id = match arguments
                .get("chat_id")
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
                                "No chat_id provided and no paired DM or group chat configured for this Telegram bot."
                                    .to_string(),
                            )
                        })?
                }
            };

            let token = load_bot_token(ctx)?;
            let (base_url, _) = resolve_api_base(ctx)?;
            let safe_text = sanitize_outbound_text(text, std::slice::from_ref(&token));
            let receipt = telegram_send_message_http(
                &ctx.http,
                &base_url,
                &token,
                &OutboundTarget {
                    external_chat_id: chat_id.clone(),
                    external_thread_id: None,
                    reply_to_message_id: None,
                },
                OutboundMessage::plain(safe_text),
                cancel,
            )
            .await?;
            Ok(ConnectorToolResult::plain(
                format!(
                    "Sent Telegram message {} to chat {chat_id}.",
                    receipt.external_message_id
                ),
                false,
            ))
        })
    }
}

impl ApprovalRenderer for TelegramConnector {
    fn render_approval(&self, req: &InterruptRequest, nonce: &str) -> OutboundMessage {
        let (tool_name, summary) = match req {
            InterruptRequest::PermissionApproval {
                tool_name, summary, ..
            } => (tool_name.as_str(), summary.as_str()),
            _ => ("action", "Permission approval required"),
        };
        OutboundMessage {
            text: format!(
                "Seri approval needed (Allow Once only)\nTool: {tool_name}\n{summary}\n\nTap a button below or reply:\napprove {nonce}\ndeny {nonce}"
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
            "Seri approval — {outcome_summary}\nTool: {tool_name}\n{summary}"
        ))
    }
}

impl ChannelAdapter for TelegramConnector {
    fn formatting_profile(&self) -> ChannelFormattingProfile {
        ChannelFormattingProfile {
            max_message_chars: 4_000,
            supports_streaming_edits: true,
            min_edit_interval_ms: 1_200,
            markdown_dialect: ChannelMarkdownDialect::Plain,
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
            let (base_url, _) = resolve_api_base(ctx)?;
            msg.text = sanitize_outbound_text(&msg.text, std::slice::from_ref(&token));
            telegram_send_message_http(&ctx.http, &base_url, &token, target, msg, cancel).await
        })
    }

    fn connect<'a>(
        &'a self,
        ctx: ConnectorContext,
        inbound_tx: mpsc::Sender<InboundEvent>,
        cancel: CancellationToken,
    ) -> BoxFuture<'a, Result<Arc<dyn ChannelSession>, ConnectorError>> {
        Box::pin(async move {
            let token = load_bot_token(&ctx)?;
            let (base_url, poll_timeout_secs) = resolve_api_base(&ctx)?;

            let identity: Value =
                serde_json::from_str(&ctx.account.external_identity_json).unwrap_or_default();
            let bot_id = identity
                .get("externalId")
                .and_then(|v| v.as_str())
                .and_then(|s| s.parse::<i64>().ok());
            let bot_username = identity
                .get("workspaceName")
                .or_else(|| identity.get("displayName"))
                .and_then(|v| v.as_str())
                .map(|s| s.trim().trim_start_matches('@').to_ascii_lowercase())
                .filter(|s| !s.is_empty());

            let account_id = ctx.account.id.clone();
            let connector_id = ctx.account.connector_id.clone();
            let db = ctx.db.clone();
            let http = ctx.http.clone();
            let poll_http = http.clone();
            let poll_base = base_url.clone();
            let poll_token = token.clone();
            let poll_cancel = cancel.child_token();
            let loop_cancel = poll_cancel.clone();
            let tx_events = inbound_tx.clone();
            let tx_status = inbound_tx;

            let poller = tokio::spawn(async move {
                run_long_poll_loop(
                    db,
                    account_id.clone(),
                    "telegram_update_offset".to_string(),
                    loop_cancel,
                    move |cursor, req_cancel| {
                        let http = poll_http.clone();
                        let base = poll_base.clone();
                        let tok = poll_token.clone();
                        async move {
                            poll_telegram_updates(
                                &http,
                                &base,
                                &tok,
                                cursor.as_deref(),
                                poll_timeout_secs,
                                req_cancel,
                            )
                            .await
                        }
                    },
                    move |update| {
                        let tx = tx_events.clone();
                        let account_id = account_id.clone();
                        let connector_id = connector_id.clone();
                        let bot_username = bot_username.clone();
                        async move {
                            if let Some(event) = translate_telegram_update(
                                &account_id,
                                &connector_id,
                                bot_id,
                                bot_username.as_deref(),
                                update,
                            ) {
                                let _ = tx.send(event).await;
                            }
                        }
                    },
                    move |status, message| {
                        let _ = tx_status.try_send(InboundEvent::StatusNotice { status, message });
                    },
                )
                .await;
            });

            Ok(Arc::new(TelegramChannelSession {
                http,
                base_url,
                token,
                cancel: poll_cancel,
                poller: tokio::sync::Mutex::new(Some(poller)),
            }) as Arc<dyn ChannelSession>)
        })
    }
}

async fn poll_telegram_updates(
    http: &reqwest::Client,
    base_url: &str,
    token: &str,
    cursor: Option<&str>,
    timeout_secs: u64,
    cancel: CancellationToken,
) -> LongPollOutcome<TelegramUpdate> {
    let mut url = format!(
        "{base_url}/bot{token}/getUpdates?timeout={timeout_secs}&allowed_updates=%5B%22message%22%2C%22callback_query%22%5D"
    );
    if let Some(offset) = cursor {
        url.push_str(&format!("&offset={offset}"));
    }

    let req = http
        .get(&url)
        .timeout(std::time::Duration::from_secs(timeout_secs + 15))
        .send();

    let resp = tokio::select! {
        biased;
        () = cancel.cancelled() => return LongPollOutcome::TransientError("cancelled".to_string()),
        res = req => match res {
            Ok(r) => r,
            Err(err) => return LongPollOutcome::TransientError(safe_err(&err.to_string())),
        },
    };

    let status = resp.status();
    if status.as_u16() == 409 {
        return LongPollOutcome::Conflict(
            "Another Telegram client or webhook is already polling this bot token (HTTP 409). Pause or remove the other consumer to resume."
                .to_string(),
        );
    }
    if status.as_u16() == 401 || status.as_u16() == 403 {
        return LongPollOutcome::Unauthorized(
            "Telegram bot token was revoked or unauthorized (HTTP 401).".to_string(),
        );
    }

    let parsed: TelegramApiResponse<Vec<TelegramUpdate>> = match resp.json().await {
        Ok(p) => p,
        Err(err) => return LongPollOutcome::TransientError(safe_err(&err.to_string())),
    };

    if !parsed.ok {
        if parsed.error_code == Some(409) {
            return LongPollOutcome::Conflict(safe_err(
                parsed
                    .description
                    .as_deref()
                    .unwrap_or("Telegram 409 Conflict: terminated by other getUpdates request"),
            ));
        }
        if parsed.error_code == Some(401) {
            return LongPollOutcome::Unauthorized(safe_err(
                parsed
                    .description
                    .as_deref()
                    .unwrap_or("Telegram unauthorized"),
            ));
        }
        return LongPollOutcome::TransientError(safe_err(
            parsed
                .description
                .as_deref()
                .unwrap_or("Telegram getUpdates returned ok=false"),
        ));
    }

    let items = parsed.result.unwrap_or_default();
    let next_cursor = items
        .iter()
        .map(|u| u.update_id)
        .max()
        .map(|max_id| (max_id + 1).to_string());
    LongPollOutcome::Batch { items, next_cursor }
}

fn translate_telegram_update(
    account_id: &str,
    connector_id: &str,
    bot_id: Option<i64>,
    bot_username: Option<&str>,
    update: TelegramUpdate,
) -> Option<InboundEvent> {
    if let Some(cb) = update.callback_query {
        let data = cb.data.as_deref()?;
        let (nonce, approved) = parse_approval_callback_data(data)?;
        let chat_id = cb
            .message
            .as_ref()
            .map(|m| m.chat.id.to_string())
            .unwrap_or_else(|| cb.from.id.to_string());
        return Some(InboundEvent::ApprovalAction(RemoteApprovalAction {
            account_id: account_id.to_string(),
            connector_id: connector_id.to_string(),
            external_chat_id: chat_id,
            sender_id: cb.from.id.to_string(),
            nonce,
            approved,
            callback_id: Some(cb.id),
        }));
    }

    let msg = update.message?;
    let sender = msg.from?;
    let text = msg.text.or(msg.caption).unwrap_or_default();
    let mut attachments = Vec::new();

    if let Some(voice) = msg.voice {
        attachments.push(InboundAttachmentRef {
            id: voice.file_id,
            kind: InboundAttachmentKind::Audio,
            mime_type: Some(voice.mime_type.unwrap_or_else(|| "audio/ogg".to_string())),
            filename: Some("voice.ogg".to_string()),
            size_bytes: voice.file_size,
            duration_secs: voice.duration,
        });
    }
    if let Some(audio) = msg.audio {
        attachments.push(InboundAttachmentRef {
            id: audio.file_id,
            kind: InboundAttachmentKind::Audio,
            mime_type: Some(audio.mime_type.unwrap_or_else(|| "audio/mpeg".to_string())),
            filename: audio.file_name,
            size_bytes: audio.file_size,
            duration_secs: audio.duration,
        });
    }
    if let Some(photos) = msg.photo {
        if let Some(largest) = photos.into_iter().last() {
            attachments.push(InboundAttachmentRef {
                id: largest.file_id,
                kind: InboundAttachmentKind::Image,
                mime_type: Some("image/jpeg".to_string()),
                filename: Some("photo.jpg".to_string()),
                size_bytes: largest.file_size,
                duration_secs: None,
            });
        }
    }

    if text.trim().is_empty() && attachments.is_empty() {
        return None;
    }

    let is_dm = msg.chat.chat_type == "private";
    let replied_to_bot = msg
        .reply_to_message
        .as_deref()
        .and_then(|r| r.from.as_ref())
        .is_some_and(|u| bot_id == Some(u.id));
    let mentioned_by_name = bot_username.is_some_and(|u| {
        text.to_ascii_lowercase()
            .contains(&format!("@{}", u.to_ascii_lowercase()))
    });
    let cleaned_text = match bot_username {
        Some(u) if !u.trim().is_empty() => strip_telegram_bot_mention(&text, u),
        _ => text.trim().to_string(),
    };
    if cleaned_text.is_empty() && attachments.is_empty() {
        return None;
    }

    Some(InboundEvent::Message(InboundEnvelope {
        account_id: account_id.to_string(),
        connector_id: connector_id.to_string(),
        external_event_id: format!("tg_upd_{}", update.update_id),
        external_message_id: msg.message_id.to_string(),
        external_chat_id: msg.chat.id.to_string(),
        external_thread_id: msg.message_thread_id.map(|id| id.to_string()),
        sender_id: sender.id.to_string(),
        sender_display_name: Some(format_user_display(&sender)),
        is_direct_message: is_dm,
        mentions_bot: is_dm || replied_to_bot || mentioned_by_name,
        text: cleaned_text,
        attachments,
        received_at_ms: now_ms(),
    }))
}

fn strip_telegram_bot_mention(text: &str, bot_username: &str) -> String {
    let target = format!("@{}", bot_username.trim().trim_start_matches('@'));
    if target.len() <= 1 {
        return text.trim().to_string();
    }
    let target_lower = target.to_ascii_lowercase();
    let lower = text.to_ascii_lowercase();
    let mut out = String::with_capacity(text.len());
    let mut cursor = 0;

    while let Some(rel) = lower[cursor..].find(&target_lower) {
        let start = cursor + rel;
        let end = start + target.len();
        let after = text[end..].chars().next();
        let after_ok = after.is_none_or(|c| !c.is_ascii_alphanumeric() && c != '_' && c != '.');
        let before = text[..start].chars().next_back();
        let in_slash_cmd = text[..start]
            .rsplit(|c: char| c.is_whitespace())
            .next()
            .is_some_and(|tok| tok.starts_with('/'));
        let before_ok = before.is_none_or(char::is_whitespace) || in_slash_cmd;

        if before_ok && after_ok {
            out.push_str(&text[cursor..start]);
            cursor = end;
        } else {
            out.push_str(&text[cursor..end]);
            cursor = end;
        }
    }
    out.push_str(&text[cursor..]);
    out.trim().to_string()
}

async fn telegram_send_message_http(
    http: &reqwest::Client,
    base_url: &str,
    token: &str,
    target: &OutboundTarget,
    msg: OutboundMessage,
    cancel: CancellationToken,
) -> Result<SentMessageReceipt, ConnectorError> {
    let url = format!("{base_url}/bot{token}/sendMessage");
    let mut payload = json!({
        "chat_id": target.external_chat_id,
        "text": msg.text,
    });
    if let Some(thread_id) = target
        .external_thread_id
        .as_deref()
        .and_then(|s| s.parse::<i64>().ok())
    {
        payload["message_thread_id"] = json!(thread_id);
    }
    if let Some(reply_id) = target
        .reply_to_message_id
        .as_deref()
        .and_then(|s| s.parse::<i64>().ok())
    {
        payload["reply_parameters"] = json!({
            "message_id": reply_id,
            "allow_sending_without_reply": true,
        });
    }
    if let Some(markup) = build_inline_keyboard(&msg.buttons) {
        payload["reply_markup"] = markup;
    }

    let resp = tokio::select! {
        biased;
        () = cancel.cancelled() => return Err(ConnectorError::Cancelled),
        res = http.post(&url).json(&payload).send() => {
            res.map_err(|err| ConnectorError::Http(safe_err(&err.to_string())))?
        }
    };
    let body: TelegramApiResponse<TelegramSentMessage> = resp
        .json()
        .await
        .map_err(|err| ConnectorError::Protocol(safe_err(&err.to_string())))?;
    if !body.ok {
        return Err(ConnectorError::Protocol(safe_err(
            body.description
                .as_deref()
                .unwrap_or("Telegram sendMessage failed"),
        )));
    }
    let sent = body.result.ok_or_else(|| {
        ConnectorError::Protocol("Telegram sendMessage missing result.".to_string())
    })?;
    Ok(SentMessageReceipt {
        external_message_id: sent.message_id.to_string(),
    })
}

struct TelegramChannelSession {
    http: reqwest::Client,
    base_url: String,
    token: String,
    cancel: CancellationToken,
    poller: tokio::sync::Mutex<Option<JoinHandle<()>>>,
}

impl ChannelSession for TelegramChannelSession {
    fn send_message<'a>(
        &'a self,
        target: &'a OutboundTarget,
        msg: OutboundMessage,
        cancel: CancellationToken,
    ) -> BoxFuture<'a, Result<SentMessageReceipt, ConnectorError>> {
        Box::pin(async move {
            telegram_send_message_http(&self.http, &self.base_url, &self.token, target, msg, cancel)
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
            let msg_id = message_id.parse::<i64>().map_err(|_| {
                ConnectorError::Protocol(format!("Invalid Telegram message_id '{message_id}'"))
            })?;
            let url = format!("{}/bot{}/editMessageText", self.base_url, self.token);
            let mut payload = json!({
                "chat_id": target.external_chat_id,
                "message_id": msg_id,
                "text": msg.text,
            });
            if let Some(markup) = build_inline_keyboard(&msg.buttons) {
                payload["reply_markup"] = markup;
            } else {
                // Explicitly clear any previous inline keyboard when neutralizing resolved approvals.
                payload["reply_markup"] = json!({ "inline_keyboard": [] });
            }

            let resp = tokio::select! {
                biased;
                () = cancel.cancelled() => return Err(ConnectorError::Cancelled),
                res = self.http.post(&url).json(&payload).send() => {
                    res.map_err(|err| ConnectorError::Http(safe_err(&err.to_string())))?
                }
            };
            let body: TelegramApiResponse<Value> = resp
                .json()
                .await
                .map_err(|err| ConnectorError::Protocol(safe_err(&err.to_string())))?;
            if !body.ok {
                let desc = body.description.unwrap_or_default();
                if desc.contains("message is not modified") {
                    return Ok(());
                }
                return Err(ConnectorError::Protocol(safe_err(&desc)));
            }
            Ok(())
        })
    }

    fn send_typing<'a>(
        &'a self,
        target: &'a OutboundTarget,
    ) -> BoxFuture<'a, Result<(), ConnectorError>> {
        Box::pin(async move {
            let url = format!("{}/bot{}/sendChatAction", self.base_url, self.token);
            let _ = self
                .http
                .post(&url)
                .json(&json!({
                    "chat_id": target.external_chat_id,
                    "action": "typing",
                }))
                .send()
                .await;
            Ok(())
        })
    }

    fn acknowledge_callback<'a>(
        &'a self,
        callback_id: &'a str,
        text: &'a str,
    ) -> BoxFuture<'a, Result<(), ConnectorError>> {
        Box::pin(async move {
            let url = format!("{}/bot{}/answerCallbackQuery", self.base_url, self.token);
            let _ = self
                .http
                .post(&url)
                .json(&json!({
                    "callback_query_id": callback_id,
                    "text": text,
                }))
                .send()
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
            let get_file_url = format!(
                "{}/bot{}/getFile?file_id={}",
                self.base_url, self.token, att.id
            );
            let resp = tokio::select! {
                biased;
                () = cancel.cancelled() => return Err(ConnectorError::Cancelled),
                res = self.http.get(&get_file_url).send() => {
                    res.map_err(|err| ConnectorError::Http(safe_err(&err.to_string())))?
                }
            };
            let body: TelegramApiResponse<TelegramFileInfo> = resp
                .json()
                .await
                .map_err(|err| ConnectorError::Protocol(safe_err(&err.to_string())))?;
            let file_info = body.result.ok_or_else(|| {
                ConnectorError::Protocol("Telegram getFile returned no result.".to_string())
            })?;
            if file_info
                .file_size
                .is_some_and(|s| s as usize > MAX_DOWNLOAD_BYTES)
            {
                return Err(ConnectorError::Protocol(
                    "Telegram attachment exceeds 20 MB limit.".to_string(),
                ));
            }
            let file_path = file_info.file_path.ok_or_else(|| {
                ConnectorError::Protocol("Telegram getFile missing file_path.".to_string())
            })?;

            let dl_url = format!("{}/file/bot{}/{}", self.base_url, self.token, file_path);
            let dl_resp = tokio::select! {
                biased;
                () = cancel.cancelled() => return Err(ConnectorError::Cancelled),
                res = self.http.get(&dl_url).send() => {
                    res.map_err(|err| ConnectorError::Http(safe_err(&err.to_string())))?
                }
            };
            let bytes = dl_resp
                .bytes()
                .await
                .map_err(|err| ConnectorError::Http(safe_err(&err.to_string())))?;
            if bytes.len() > MAX_DOWNLOAD_BYTES {
                return Err(ConnectorError::Protocol(
                    "Telegram attachment exceeds 20 MB limit.".to_string(),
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
            if let Some(handle) = self.poller.lock().await.take() {
                handle.abort();
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};

    use seri_extensions::McpClient;
    use seri_providers::OAuthSessionManager;
    use seri_storage::models::CreateConnectorAccountInput;
    use seri_storage::secrets::{MemorySecretStore, SecretStore};
    use seri_storage::Database;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    use super::*;
    use crate::descriptor::ConnectorStatus;

    fn synthetic_tg_token() -> String {
        concat!("123456789", ":", "AAFakeTokenForLocalUnitTest0123456789").to_string()
    }

    fn make_ctx(base_url: &str) -> ConnectorContext {
        let db = Database::open_in_memory().unwrap();
        let secrets: Arc<dyn SecretStore> = Arc::new(MemorySecretStore::new());
        let secret_id = "tg-unit-test";
        let key = SecretKey::connector_credential(secret_id).unwrap();
        secrets.set(&key, &synthetic_tg_token()).unwrap();

        let account = db
            .create_connector_account(CreateConnectorAccountInput {
                id: None,
                connector_id: "telegram".to_string(),
                label: "Test Bot".to_string(),
                auth_kind: "bot-token".to_string(),
                secret_id: secret_id.to_string(),
                masked_hint: None,
                external_identity_json: json!({
                    "externalId": "999",
                    "displayName": "@seri_test_bot",
                    "workspaceName": "seri_test_bot"
                })
                .to_string(),
                config_json: json!({
                    "baseUrl": base_url,
                    "pollTimeoutSecs": 1
                })
                .to_string(),
                enabled: true,
                status: "connecting".to_string(),
            })
            .unwrap();

        let http = reqwest::Client::new();
        let oauth = OAuthSessionManager::new(Arc::clone(&secrets), http.clone());
        let mcp = McpClient::with_oauth(&oauth);
        ConnectorContext {
            account,
            db,
            secrets,
            oauth,
            mcp,
            http,
            allow_http_loopback: true,
        }
    }

    async fn spawn_mock_telegram_server() -> (String, Arc<AtomicUsize>, JoinHandle<()>) {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let poll_count = Arc::new(AtomicUsize::new(0));
        let poll_count_srv = Arc::clone(&poll_count);

        let handle = tokio::spawn(async move {
            loop {
                let Ok((mut sock, _)) = listener.accept().await else {
                    break;
                };
                let poll_n = Arc::clone(&poll_count_srv);
                tokio::spawn(async move {
                    let mut buf = vec![0u8; 8192];
                    let n = sock.read(&mut buf).await.unwrap_or(0);
                    let req = String::from_utf8_lossy(&buf[..n]);
                    let first_line = req.lines().next().unwrap_or("");
                    let path = first_line.split_whitespace().nth(1).unwrap_or("/");

                    let (status, body) = if path.contains("/getMe") {
                        (
                            "200 OK",
                            json!({
                                "ok": true,
                                "result": {
                                    "id": 999,
                                    "username": "seri_test_bot",
                                    "first_name": "Seri"
                                }
                            })
                            .to_string(),
                        )
                    } else if path.contains("/getUpdates") {
                        let c = poll_n.fetch_add(1, Ordering::SeqCst);
                        if c == 0 {
                            (
                                "200 OK",
                                json!({
                                    "ok": true,
                                    "result": [
                                        {
                                            "update_id": 500,
                                            "message": {
                                                "message_id": 10,
                                                "from": { "id": 42, "first_name": "Lionel" },
                                                "chat": { "id": 42, "type": "private" },
                                                "text": "hello seri"
                                            }
                                        },
                                        {
                                            "update_id": 501,
                                            "callback_query": {
                                                "id": "cb-7",
                                                "from": { "id": 42, "first_name": "Lionel" },
                                                "message": {
                                                    "message_id": 11,
                                                    "chat": { "id": 42, "type": "private" }
                                                },
                                                "data": "seri:appr:a1b2c3d4e5f60708:1"
                                            }
                                        }
                                    ]
                                })
                                .to_string(),
                            )
                        } else {
                            (
                                "409 Conflict",
                                json!({
                                    "ok": false,
                                    "error_code": 409,
                                    "description": "Conflict: terminated by other getUpdates request"
                                })
                                .to_string(),
                            )
                        }
                    } else if path.contains("/sendMessage") {
                        (
                            "200 OK",
                            json!({ "ok": true, "result": { "message_id": 77 } }).to_string(),
                        )
                    } else {
                        ("200 OK", json!({ "ok": true, "result": true }).to_string())
                    };

                    let resp = format!(
                        "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                        body.len()
                    );
                    let _ = sock.write_all(resp.as_bytes()).await;
                });
            }
        });

        (format!("http://{addr}"), poll_count, handle)
    }

    #[tokio::test]
    async fn telegram_verify_poll_approval_and_409_conflict_flow() {
        let (base_url, _polls, server) = spawn_mock_telegram_server().await;
        let ctx = make_ctx(&base_url);
        let conn = TelegramConnector::new();

        // 1. Live getMe verification
        let identity = conn
            .verify_account(&ctx, CancellationToken::new())
            .await
            .unwrap();
        assert_eq!(identity.external_id, "999");
        assert_eq!(identity.display_name, "@seri_test_bot");

        // 2. Connect long-poll session -> receives text message, approval callback, then 409 Paused
        let (tx, mut rx) = mpsc::channel(16);
        let cancel = CancellationToken::new();
        let session = conn
            .as_channel()
            .unwrap()
            .connect(ctx.clone(), tx, cancel.clone())
            .await
            .unwrap();

        let mut saw_msg = false;
        let mut saw_approval = false;
        let mut saw_paused = false;

        for _ in 0..8 {
            let Ok(Some(ev)) =
                tokio::time::timeout(std::time::Duration::from_secs(3), rx.recv()).await
            else {
                break;
            };
            match ev {
                InboundEvent::Message(env) => {
                    assert_eq!(env.sender_id, "42");
                    assert_eq!(env.text, "hello seri");
                    assert!(env.is_direct_message);
                    saw_msg = true;
                }
                InboundEvent::ApprovalAction(act) => {
                    assert_eq!(act.nonce, "a1b2c3d4e5f60708");
                    assert!(act.approved);
                    assert_eq!(act.callback_id.as_deref(), Some("cb-7"));
                    saw_approval = true;
                }
                InboundEvent::StatusNotice {
                    status: ConnectorStatus::Paused,
                    ..
                } => {
                    saw_paused = true;
                    break;
                }
                _ => {}
            }
        }
        assert!(saw_msg);
        assert!(saw_approval);
        assert!(saw_paused);

        // Cursor advanced to 502 monotonically.
        assert_eq!(
            ctx.db
                .get_connector_cursor(&ctx.account.id, "telegram_update_offset")
                .unwrap()
                .as_deref(),
            Some("502")
        );

        // 3. Send & edit message via session
        let target = OutboundTarget {
            external_chat_id: "42".to_string(),
            external_thread_id: None,
            reply_to_message_id: None,
        };
        let receipt = session
            .send_message(
                &target,
                conn.render_approval(
                    &InterruptRequest::PermissionApproval {
                        interrupt_id: "int-1".into(),
                        call_id: "call-1".into(),
                        tool_name: "write_file".into(),
                        category: "project-write".into(),
                        summary: "Write notes.md".into(),
                        detail: String::new(),
                        allow_project_grant: false,
                        suggested_shell_prefix: None,
                    },
                    "a1b2c3d4e5f60708",
                ),
                CancellationToken::new(),
            )
            .await
            .unwrap();
        assert_eq!(receipt.external_message_id, "77");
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
        server.abort();
    }

    #[test]
    fn telegram_group_mention_stripping_cleans_commands_without_corrupting_emails() {
        assert_eq!(
            strip_telegram_bot_mention("/pair@seri_test_bot 27B96F", "seri_test_bot"),
            "/pair 27B96F"
        );
        assert_eq!(
            strip_telegram_bot_mention("@SERI_TEST_BOT /threads", "seri_test_bot"),
            "/threads"
        );
        assert_eq!(
            strip_telegram_bot_mention("email me@seri_test_bot.com", "seri_test_bot"),
            "email me@seri_test_bot.com"
        );
    }
}
