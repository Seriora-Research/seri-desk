use serde::{Deserialize, Serialize};
use seri_storage::models::{ConnectorAccountRecord, ConnectorBindingRecord};
use specta_typescript::Number;

/// Public static CIMD client metadata URL for Seri Desktop (RFC draft-ietf-oauth-client-id-metadata-document).
/// Zero server runtime, zero secrets, no user tokens ever touch this host.
pub const DEFAULT_CIMD_CLIENT_ID_URL: &str = "https://seri-agent.seriora.ai/oauth/client.json";
pub const DEFAULT_OAUTH_LOOPBACK_PORT: u16 = 47891;
pub const DEFAULT_OAUTH_CALLBACK_PATH: &str = "/auth/callback";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "kebab-case")]
pub enum ConnectorCategory {
    Messaging,
    TeamChat,
    IssueTracking,
    Knowledge,
    DevOps,
    Productivity,
    Finance,
    Business,
    Design,
    Research,
    CustomMcp,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "kebab-case")]
pub enum ConnectorBackendKind {
    Native,
    McpRemote,
    Hybrid,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct ConnectorCapabilities {
    pub chat_channel: bool,
    pub tools: bool,
    pub triggers: bool,
    pub remote_approvals: bool,
    pub streaming_edits: bool,
    pub threads: bool,
    pub attachments_in: bool,
    pub attachments_out: bool,
    pub reactions: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct SelectOption {
    pub value: String,
    pub label: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(
    tag = "kind",
    rename_all = "kebab-case",
    rename_all_fields = "camelCase"
)]
pub enum ConfigFieldType {
    Text,
    Secret,
    Url,
    Toggle,
    Number { min: Option<i32>, max: Option<i32> },
    Select { options: Vec<SelectOption> },
    StringList,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct ConfigFieldSpec {
    pub key: String,
    pub label: String,
    pub description: Option<String>,
    pub field_type: ConfigFieldType,
    pub required: bool,
    pub placeholder: Option<String>,
    pub default_value: Option<String>,
    pub prefix_hint: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(
    tag = "kind",
    rename_all = "kebab-case",
    rename_all_fields = "camelCase"
)]
pub enum SetupHelperAction {
    OpenUrl { label: String, url: String },
    CopySnippet { label: String, snippet: String },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(
    tag = "kind",
    rename_all = "kebab-case",
    rename_all_fields = "camelCase"
)]
pub enum AuthFlowSpec {
    /// Zero-config OAuth 2.1 PKCE using CIMD with automatic RFC 7591 DCR fallback.
    #[serde(rename = "mcp-oauth")]
    McpOAuth {
        mcp_endpoint_url: String,
        readonly_endpoint_url: Option<String>,
        fallback_scopes: Vec<String>,
        scopes_summary: Vec<String>,
    },
    /// Zero-auth public remote MCP server (1-click instant connect, no login required).
    #[serde(rename = "public-mcp")]
    PublicMcp {
        mcp_endpoint_url: String,
        scopes_summary: Vec<String>,
    },
    /// Standard OAuth 2.0 + PKCE with loopback callback.
    #[serde(rename = "oauth-pkce")]
    OAuthPkce {
        authorize_url: String,
        token_url: String,
        client_id: Option<String>,
        scopes: Vec<String>,
        scopes_summary: Vec<String>,
    },
    /// RFC 8628 Device Authorization Flow (no client_secret, no loopback port).
    #[serde(rename = "oauth-device-flow")]
    OAuthDeviceFlow {
        device_auth_url: String,
        token_url: String,
        client_id: String,
        scopes: Vec<String>,
        scopes_summary: Vec<String>,
    },
    /// 1-click import from an already-authenticated local CLI (e.g. `gh auth token`).
    LocalImport {
        source_label: String,
        command_hint: String,
        description: String,
    },
    /// Guided token/secret paste with optional 1-click deep-link or prefilled manifest URL.
    SecretPaste {
        helper_actions: Vec<SetupHelperAction>,
        numbered_hints: Vec<String>,
        fields: Vec<ConfigFieldSpec>,
        smart_prefix_routing: bool,
        requires_pairing_step: bool,
    },
    /// Live QR pairing matrix streamed from Rust (for companion-device protocols).
    QrPairing {
        instructions: Vec<String>,
        supports_phone_code_fallback: bool,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct ConnectorAuthMode {
    pub id: String,
    pub label: String,
    pub badge: Option<String>,
    pub description: String,
    pub unlocked_capabilities: ConnectorCapabilities,
    pub flow: AuthFlowSpec,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct ConnectorDescriptor {
    pub id: String,
    pub display_name: String,
    pub tagline: String,
    pub category: ConnectorCategory,
    pub backend: ConnectorBackendKind,
    pub icon_key: String,
    pub docs_url: Option<String>,
    pub capabilities: ConnectorCapabilities,
    pub auth_modes: Vec<ConnectorAuthMode>,
    #[serde(default)]
    pub mcp_endpoint_aliases: Vec<String>,
    pub account_config_schema: Vec<ConfigFieldSpec>,
    pub binding_config_schema: Vec<ConfigFieldSpec>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "kebab-case")]
pub enum ConnectorStatus {
    Disconnected,
    Connecting,
    Connected,
    Reconnecting,
    ReauthRequired,
    Paused,
    Error,
}

impl ConnectorStatus {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Disconnected => "disconnected",
            Self::Connecting => "connecting",
            Self::Connected => "connected",
            Self::Reconnecting => "reconnecting",
            Self::ReauthRequired => "reauth-required",
            Self::Paused => "paused",
            Self::Error => "error",
        }
    }

    pub fn from_db_str(raw: &str) -> Self {
        match raw.trim() {
            "connecting" => Self::Connecting,
            "connected" => Self::Connected,
            "reconnecting" => Self::Reconnecting,
            "reauth-required" => Self::ReauthRequired,
            "paused" => Self::Paused,
            "error" => Self::Error,
            _ => Self::Disconnected,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct ConnectorToolView {
    pub qualified_name: String,
    pub name: String,
    pub description: String,
    pub read_only: bool,
    pub fingerprint: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct ConnectorAccountView {
    pub id: String,
    pub connector_id: String,
    pub label: String,
    pub auth_kind: String,
    pub masked_hint: Option<String>,
    pub external_identity_json: String,
    pub config_json: String,
    pub enabled: bool,
    pub status: ConnectorStatus,
    pub last_error: Option<String>,
    #[specta(type = Number)]
    pub created_at_ms: i64,
    #[specta(type = Number)]
    pub updated_at_ms: i64,
}

impl From<ConnectorAccountRecord> for ConnectorAccountView {
    fn from(rec: ConnectorAccountRecord) -> Self {
        Self {
            id: rec.id,
            connector_id: rec.connector_id,
            label: rec.label,
            auth_kind: rec.auth_kind,
            masked_hint: rec.masked_hint,
            external_identity_json: rec.external_identity_json,
            config_json: rec.config_json,
            enabled: rec.enabled,
            status: ConnectorStatus::from_db_str(&rec.status),
            last_error: rec.last_error,
            created_at_ms: rec.created_at_ms,
            updated_at_ms: rec.updated_at_ms,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct ConnectorOverview {
    pub descriptors: Vec<ConnectorDescriptor>,
    pub accounts: Vec<ConnectorAccountView>,
    pub bindings: Vec<ConnectorBindingRecord>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct ConnectorHealthResult {
    pub account_id: String,
    pub ok: bool,
    pub status: ConnectorStatus,
    pub identity_summary: Option<String>,
    pub tool_count: u32,
    pub message: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct ConnectorStatusChangedEvent {
    pub account_id: String,
    pub connector_id: String,
    pub status: ConnectorStatus,
    pub last_error: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(
    tag = "kind",
    rename_all = "kebab-case",
    rename_all_fields = "camelCase"
)]
pub enum ConnectorAuthProgressEvent {
    #[serde(rename = "oauth-url-ready")]
    OAuthUrlReady {
        connector_id: String,
        authorize_url: String,
    },
    PairingPromptReady {
        account_id: String,
        connector_id: String,
        code: String,
        deep_link_url: Option<String>,
    },
    PairingCandidateReceived {
        account_id: String,
        connector_id: String,
        sender_id: String,
        sender_display_name: Option<String>,
    },
    Completed {
        connector_id: String,
        account_id: String,
    },
    Failed {
        connector_id: String,
        message: String,
    },
}
