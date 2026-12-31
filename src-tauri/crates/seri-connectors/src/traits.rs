use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use serde_json::Value;
use seri_core::InterruptRequest;
use seri_extensions::{McpClient, McpToolUiMeta, McpUiResource};
use seri_providers::OAuthSessionManager;
use seri_storage::models::ConnectorAccountRecord;
use seri_storage::secrets::SecretStore;
use seri_storage::Database;
use tokio::sync::mpsc;
use tokio_util::sync::CancellationToken;

use crate::descriptor::ConnectorDescriptor;
use crate::error::ConnectorError;

pub type BoxFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

#[derive(Clone)]
pub struct ConnectorContext {
    pub account: ConnectorAccountRecord,
    pub db: Database,
    pub secrets: Arc<dyn SecretStore>,
    pub oauth: OAuthSessionManager,
    pub mcp: McpClient,
    pub http: reqwest::Client,
    pub allow_http_loopback: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VerifiedIdentity {
    pub external_id: String,
    pub display_name: String,
    pub workspace_name: Option<String>,
    pub masked_hint: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ConnectorToolSpec {
    pub name: String,
    pub description: String,
    pub input_schema: Value,
    pub read_only: bool,
    pub fingerprint: String,
    #[serde(default)]
    pub ui_meta: Option<McpToolUiMeta>,
}

impl ConnectorToolSpec {
    pub fn is_visible_to_model(&self) -> bool {
        self.ui_meta
            .as_ref()
            .is_none_or(McpToolUiMeta::is_visible_to_model)
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ConnectorToolResult {
    pub text: String,
    pub is_error: bool,
    pub structured_content: Option<Value>,
    pub meta: Option<Value>,
}

impl ConnectorToolResult {
    pub fn plain(text: impl Into<String>, is_error: bool) -> Self {
        Self {
            text: text.into(),
            is_error,
            structured_content: None,
            meta: None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ChannelFormattingProfile {
    pub max_message_chars: usize,
    pub supports_streaming_edits: bool,
    pub min_edit_interval_ms: u64,
    pub markdown_dialect: ChannelMarkdownDialect,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChannelMarkdownDialect {
    Plain,
    SlackMrkdwn,
    TelegramHtml,
    CommonMark,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OutboundTarget {
    pub external_chat_id: String,
    pub external_thread_id: Option<String>,
    pub reply_to_message_id: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OutboundButton {
    pub label: String,
    pub callback_data: String,
    pub style: OutboundButtonStyle,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum OutboundButtonStyle {
    Primary,
    Danger,
    Secondary,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OutboundMessage {
    pub text: String,
    pub buttons: Vec<OutboundButton>,
}

impl OutboundMessage {
    pub fn plain(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            buttons: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SentMessageReceipt {
    pub external_message_id: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InboundAttachmentRef {
    pub id: String,
    pub kind: InboundAttachmentKind,
    pub mime_type: Option<String>,
    pub filename: Option<String>,
    pub size_bytes: Option<u64>,
    pub duration_secs: Option<u32>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum InboundAttachmentKind {
    Image,
    Audio,
    Document,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DownloadedAttachment {
    pub mime_type: String,
    pub filename: Option<String>,
    pub bytes: Vec<u8>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InboundEnvelope {
    pub account_id: String,
    pub connector_id: String,
    pub external_event_id: String,
    pub external_message_id: String,
    pub external_chat_id: String,
    pub external_thread_id: Option<String>,
    pub sender_id: String,
    pub sender_display_name: Option<String>,
    pub is_direct_message: bool,
    pub mentions_bot: bool,
    pub text: String,
    pub attachments: Vec<InboundAttachmentRef>,
    pub received_at_ms: i64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RemoteApprovalAction {
    pub account_id: String,
    pub connector_id: String,
    pub external_chat_id: String,
    pub sender_id: String,
    pub nonce: String,
    pub approved: bool,
    pub callback_id: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InboundEvent {
    Message(InboundEnvelope),
    ApprovalAction(RemoteApprovalAction),
    StatusNotice {
        status: crate::descriptor::ConnectorStatus,
        message: Option<String>,
    },
}

/// Stateless hub trait registered once per integration in `ConnectorRegistry`.
pub trait Connector: Send + Sync {
    fn descriptor(&self) -> &ConnectorDescriptor;

    fn verify_account<'a>(
        &'a self,
        ctx: &'a ConnectorContext,
        cancel: CancellationToken,
    ) -> BoxFuture<'a, Result<VerifiedIdentity, ConnectorError>>;

    fn as_tools(&self) -> Option<&dyn ToolAdapter> {
        None
    }

    fn as_channel(&self) -> Option<&dyn ChannelAdapter> {
        None
    }

    fn as_approval_renderer(&self) -> Option<&dyn ApprovalRenderer> {
        None
    }
}

/// Tool capability facet implemented by both `McpBackedConnector` and native tool connectors.
pub trait ToolAdapter: Send + Sync {
    fn list_tools<'a>(
        &'a self,
        ctx: &'a ConnectorContext,
        cancel: CancellationToken,
    ) -> BoxFuture<'a, Result<Vec<ConnectorToolSpec>, ConnectorError>>;

    fn call_tool<'a>(
        &'a self,
        ctx: &'a ConnectorContext,
        tool_name: &'a str,
        arguments: Value,
        cancel: CancellationToken,
    ) -> BoxFuture<'a, Result<ConnectorToolResult, ConnectorError>>;

    fn read_ui_resource<'a>(
        &'a self,
        _ctx: &'a ConnectorContext,
        _uri: &'a str,
        _cancel: CancellationToken,
    ) -> BoxFuture<'a, Result<McpUiResource, ConnectorError>> {
        Box::pin(async {
            Err(ConnectorError::Unsupported(
                "This connector does not serve MCP App UI resources.",
            ))
        })
    }
}

/// Bidirectional conversational channel adapter wrapped by `ChatBridgeSupervisor`.
pub trait ChannelAdapter: Send + Sync {
    fn formatting_profile(&self) -> ChannelFormattingProfile;

    fn connect<'a>(
        &'a self,
        ctx: ConnectorContext,
        inbound_tx: mpsc::Sender<InboundEvent>,
        cancel: CancellationToken,
    ) -> BoxFuture<'a, Result<Arc<dyn ChannelSession>, ConnectorError>>;

    /// Stateless proactive message delivery (used by deterministic Automation `DeliverySink`).
    /// Connectors that support outbound messaging implement this once; the scheduler never
    /// hardcodes connector IDs.
    fn send_proactive<'a>(
        &'a self,
        _ctx: &'a ConnectorContext,
        _target: &'a OutboundTarget,
        _msg: OutboundMessage,
        _cancel: CancellationToken,
    ) -> BoxFuture<'a, Result<SentMessageReceipt, ConnectorError>> {
        Box::pin(async { Err(ConnectorError::Unsupported("proactive_delivery")) })
    }
}

/// Per-account active channel connection handle owned by `ChatBridgeSupervisor`.
pub trait ChannelSession: Send + Sync {
    fn send_message<'a>(
        &'a self,
        target: &'a OutboundTarget,
        msg: OutboundMessage,
        cancel: CancellationToken,
    ) -> BoxFuture<'a, Result<SentMessageReceipt, ConnectorError>>;

    fn edit_message<'a>(
        &'a self,
        _target: &'a OutboundTarget,
        _message_id: &'a str,
        _msg: OutboundMessage,
        _cancel: CancellationToken,
    ) -> BoxFuture<'a, Result<(), ConnectorError>> {
        Box::pin(async { Err(ConnectorError::Unsupported("edit_message")) })
    }

    fn send_typing<'a>(
        &'a self,
        _target: &'a OutboundTarget,
    ) -> BoxFuture<'a, Result<(), ConnectorError>> {
        Box::pin(async { Ok(()) })
    }

    fn acknowledge_callback<'a>(
        &'a self,
        _callback_id: &'a str,
        _text: &'a str,
    ) -> BoxFuture<'a, Result<(), ConnectorError>> {
        Box::pin(async { Ok(()) })
    }

    fn download_attachment<'a>(
        &'a self,
        _att: &'a InboundAttachmentRef,
        _cancel: CancellationToken,
    ) -> BoxFuture<'a, Result<DownloadedAttachment, ConnectorError>> {
        Box::pin(async { Err(ConnectorError::Unsupported("download_attachment")) })
    }

    fn shutdown<'a>(&'a self) -> BoxFuture<'a, ()>;
}

/// Platform-specific InterruptGate approval renderer (DM-only, AllowOnce/Deny only).
pub trait ApprovalRenderer: Send + Sync {
    fn render_approval(&self, req: &InterruptRequest, nonce: &str) -> OutboundMessage;
    fn render_resolved(&self, req: &InterruptRequest, outcome_summary: &str) -> OutboundMessage;
}
