use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use specta_typescript::{Number, Unknown};

use crate::redact::SecretKind;

pub const GENERAL_PROJECT_ID: &str = "general";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "lowercase")]
pub enum ProjectKind {
    General,
    Workspace,
}

impl ProjectKind {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::General => "general",
            Self::Workspace => "workspace",
        }
    }

    pub fn from_db_str(value: &str) -> Option<Self> {
        match value {
            "general" => Some(Self::General),
            "workspace" => Some(Self::Workspace),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct ProjectDefaultRoute {
    pub provider_id: String,
    pub model_id: String,
    pub credential_kind: String,
    #[serde(default)]
    pub credential_id: Option<String>,
    #[serde(default)]
    pub reasoning_effort: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct Project {
    pub id: String,
    pub name: String,
    pub kind: ProjectKind,
    pub roots: Vec<String>,
    pub archived: bool,
    #[serde(default)]
    pub pinned: bool,
    #[serde(default)]
    pub default_route: Option<ProjectDefaultRoute>,
    #[specta(type = Number)]
    pub created_at_ms: i64,
    #[specta(type = Number)]
    pub updated_at_ms: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct CreateProjectInput {
    pub name: String,
    pub roots: Vec<String>,
}

fn deserialize_double_option<'de, T, D>(deserializer: D) -> Result<Option<Option<T>>, D::Error>
where
    T: Deserialize<'de>,
    D: serde::Deserializer<'de>,
{
    Deserialize::deserialize(deserializer).map(Some)
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct UpdateProjectInput {
    pub name: Option<String>,
    pub roots: Option<Vec<String>>,
    pub archived: Option<bool>,
    #[serde(default)]
    pub pinned: Option<bool>,
    #[serde(default, deserialize_with = "deserialize_double_option")]
    #[specta(type = Option<ProjectDefaultRoute>)]
    pub default_route: Option<Option<ProjectDefaultRoute>>,
}

#[derive(
    Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize, specta::Type,
)]
#[serde(rename_all = "kebab-case")]
pub enum SessionWorkspaceMode {
    #[default]
    Inherit,
    Worktree,
}

impl SessionWorkspaceMode {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Inherit => "inherit",
            Self::Worktree => "worktree",
        }
    }

    pub fn from_db_str(raw: &str) -> Option<Self> {
        match raw {
            "inherit" => Some(Self::Inherit),
            "worktree" => Some(Self::Worktree),
            _ => None,
        }
    }
}

#[derive(
    Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize, specta::Type,
)]
#[serde(rename_all = "kebab-case")]
pub enum WorkspaceIsolationMode {
    #[default]
    LocalCheckout,
    GitWorktree,
    OverlaySandbox,
}

impl WorkspaceIsolationMode {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::LocalCheckout => "local-checkout",
            Self::GitWorktree => "git-worktree",
            Self::OverlaySandbox => "overlay-sandbox",
        }
    }

    pub fn from_db_str(raw: &str) -> Option<Self> {
        match raw {
            "local-checkout" => Some(Self::LocalCheckout),
            "git-worktree" => Some(Self::GitWorktree),
            "overlay-sandbox" => Some(Self::OverlaySandbox),
            _ => None,
        }
    }
}

#[derive(
    Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize, specta::Type,
)]
#[serde(rename_all = "kebab-case")]
pub enum SessionAgentState {
    #[default]
    Idle,
    Working,
    WaitingHuman,
    Error,
}

impl SessionAgentState {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Idle => "idle",
            Self::Working => "working",
            Self::WaitingHuman => "waiting-human",
            Self::Error => "error",
        }
    }

    pub fn from_db_str(raw: &str) -> Option<Self> {
        match raw {
            "idle" => Some(Self::Idle),
            "working" => Some(Self::Working),
            "waiting-human" => Some(Self::WaitingHuman),
            "error" => Some(Self::Error),
            _ => None,
        }
    }
}

#[derive(
    Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize, specta::Type,
)]
#[serde(rename_all = "kebab-case")]
pub enum SessionRuntimeKind {
    #[default]
    Native,
    Acp,
}

impl SessionRuntimeKind {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Native => "native",
            Self::Acp => "acp",
        }
    }

    pub fn from_db_str(raw: &str) -> Option<Self> {
        match raw {
            "native" => Some(Self::Native),
            "acp" => Some(Self::Acp),
            _ => None,
        }
    }
}

#[derive(
    Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize, specta::Type,
)]
#[serde(rename_all = "kebab-case")]
pub enum IntegrationThreadKind {
    Bridge,
    #[default]
    McpThread,
}

impl IntegrationThreadKind {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Bridge => "bridge",
            Self::McpThread => "mcp-thread",
        }
    }

    pub fn from_db_str(raw: &str) -> Option<Self> {
        match raw {
            "bridge" => Some(Self::Bridge),
            "mcp-thread" => Some(Self::McpThread),
            _ => None,
        }
    }
}

fn default_route_inherited() -> bool {
    true
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct IntegrationThreadMeta {
    pub connector_id: String,
    pub account_id: Option<String>,
    pub kind: IntegrationThreadKind,
    pub scope_label: String,
    pub scoped_tools_only: bool,
    pub read_only: bool,
    pub watch_interval_mins: Option<u32>,
    pub unread_count: u32,
    pub digest_summary: String,
    #[specta(type = Number)]
    pub digest_updated_at_ms: i64,
    #[serde(default = "default_route_inherited")]
    pub route_inherited: bool,
    #[serde(default)]
    pub linked_external_chat_id: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct UpdateSessionRouteResult {
    pub session: SessionSummary,
    pub cascaded_children: Vec<SessionSummary>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct BlueprintChildSpec {
    pub connector_id: String,
    #[serde(default)]
    pub account_id: Option<String>,
    pub scope_label: String,
    #[serde(default = "default_route_inherited")]
    pub scoped_tools_only: bool,
    #[serde(default)]
    pub read_only: bool,
    #[serde(default)]
    pub watch_interval_mins: Option<u32>,
    #[serde(default = "default_route_inherited")]
    pub route_inherited: bool,
    #[serde(default)]
    pub model_provider: Option<String>,
    #[serde(default)]
    pub model_id: Option<String>,
    #[serde(default)]
    pub credential_kind: Option<String>,
    #[serde(default)]
    pub credential_id: Option<String>,
    #[serde(default)]
    pub reasoning_effort: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct TreeBlueprint {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub agent_name: Option<String>,
    #[serde(default)]
    pub system_prompt_override: Option<String>,
    #[serde(default)]
    pub workspace_mode: SessionWorkspaceMode,
    #[serde(default)]
    pub model_provider: Option<String>,
    #[serde(default)]
    pub model_id: Option<String>,
    #[serde(default)]
    pub credential_kind: Option<String>,
    #[serde(default)]
    pub credential_id: Option<String>,
    #[serde(default)]
    pub reasoning_effort: Option<String>,
    #[serde(default)]
    pub children: Vec<BlueprintChildSpec>,
    #[specta(type = Number)]
    pub created_at_ms: i64,
    #[specta(type = Number)]
    pub updated_at_ms: i64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CreateTreeBlueprintInput {
    pub name: String,
    pub description: String,
    pub agent_name: Option<String>,
    pub system_prompt_override: Option<String>,
    pub workspace_mode: SessionWorkspaceMode,
    pub model_provider: Option<String>,
    pub model_id: Option<String>,
    pub credential_kind: Option<String>,
    pub credential_id: Option<String>,
    pub reasoning_effort: Option<String>,
    pub children: Vec<BlueprintChildSpec>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct InstantiateTreeBlueprintResult {
    pub parent: SessionSummary,
    pub children: Vec<SessionSummary>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CreateIntegrationThreadInput {
    pub project_id: String,
    pub parent_session_id: Option<String>,
    pub title: Option<String>,
    pub connector_id: String,
    pub account_id: Option<String>,
    pub kind: IntegrationThreadKind,
    pub scope_label: String,
    pub scoped_tools_only: bool,
    pub read_only: bool,
    pub watch_interval_mins: Option<u32>,
    pub model_provider: Option<String>,
    pub model_id: Option<String>,
    pub credential_kind: Option<String>,
    pub credential_id: Option<String>,
    pub reasoning_effort: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct UpdateIntegrationThreadInput {
    pub scope_label: Option<String>,
    pub scoped_tools_only: Option<bool>,
    pub read_only: Option<bool>,
    pub watch_interval_mins: Option<Option<u32>>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct SessionSummary {
    pub id: String,
    pub project_id: String,
    pub parent_session_id: Option<String>,
    #[specta(type = Option<Number>)]
    pub fork_from_seq: Option<i64>,
    pub title: String,
    pub model_provider: Option<String>,
    pub model_id: Option<String>,
    pub credential_kind: Option<String>,
    pub reasoning_effort: Option<String>,
    #[serde(default)]
    pub agent_name: Option<String>,
    #[serde(default)]
    pub system_prompt_override: Option<String>,
    #[serde(default)]
    pub credential_id: Option<String>,
    #[serde(default)]
    pub workspace_mode: SessionWorkspaceMode,
    #[serde(default)]
    pub worktree_path: Option<String>,
    #[serde(default)]
    pub worktree_branch: Option<String>,
    #[serde(default)]
    pub execution_device_id: Option<String>,
    #[serde(default)]
    pub execution_ssh_host: Option<String>,
    #[serde(default)]
    pub isolation_mode: WorkspaceIsolationMode,
    #[serde(default)]
    pub agent_state: SessionAgentState,
    #[serde(default)]
    pub unread_mail_count: u32,
    #[serde(default)]
    pub runtime_kind: SessionRuntimeKind,
    #[serde(default)]
    pub acp_agent_id: Option<String>,
    #[serde(default)]
    pub acp_session_id: Option<String>,
    #[serde(default)]
    pub integration_thread: Option<IntegrationThreadMeta>,
    #[serde(default)]
    pub pinned: bool,
    #[serde(default)]
    pub archived: bool,
    #[serde(default)]
    pub marked_unread: bool,
    #[serde(default)]
    #[specta(type = Option<Number>)]
    pub sort_order: Option<i64>,
    #[serde(default)]
    #[specta(type = Option<Number>)]
    pub last_message_at_ms: Option<i64>,
    #[specta(type = Number)]
    pub created_at_ms: i64,
    #[specta(type = Number)]
    pub updated_at_ms: i64,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct UpdateSessionMetadataInput {
    #[serde(default)]
    pub pinned: Option<bool>,
    #[serde(default)]
    pub archived: Option<bool>,
    #[serde(default)]
    pub marked_unread: Option<bool>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct UpdateSessionExecutionTargetInput {
    /// Canonical device ID (`Some(None)` clears to follow current device; `None` leaves unchanged).
    #[serde(default)]
    pub execution_device_id: Option<Option<String>>,
    /// SSH host alias from `~/.ssh/config` (`Some(None)` clears; `None` leaves unchanged).
    #[serde(default)]
    pub execution_ssh_host: Option<Option<String>>,
    #[serde(default)]
    pub isolation_mode: Option<WorkspaceIsolationMode>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct SshHostProfileRecord {
    pub host_alias: String,
    pub daemon_port: u16,
    #[specta(type = Option<Number>)]
    pub last_used_at_ms: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct PreviewTunnelRecord {
    pub id: String,
    pub session_id: Option<String>,
    pub target_port: u16,
    pub listen_port: u16,
    pub label: Option<String>,
    #[specta(type = Number)]
    pub created_at_ms: i64,
    #[specta(type = Number)]
    pub expires_at_ms: i64,
    #[specta(type = Option<Number>)]
    pub revoked_at_ms: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WebAuthnCredentialRecord {
    pub device_id: String,
    pub credential_id_b64: String,
    pub public_key_cose: Vec<u8>,
    pub sign_count: u32,
    pub created_at_ms: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct DeviceCapabilityCacheRecord {
    pub device_id: String,
    pub capabilities_json: String,
    #[specta(type = Number)]
    pub updated_at_ms: i64,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct MarkReadOutcome {
    pub sessions_cleared: u32,
    pub mail_cleared: u32,
    pub integration_threads_cleared: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct CreateAgentSessionInput {
    pub project_id: String,
    pub parent_session_id: Option<String>,
    pub title: Option<String>,
    pub agent_name: Option<String>,
    pub system_prompt_override: Option<String>,
    pub model_provider: Option<String>,
    pub model_id: Option<String>,
    pub credential_kind: Option<String>,
    pub credential_id: Option<String>,
    pub reasoning_effort: Option<String>,
    #[serde(default)]
    pub workspace_mode: SessionWorkspaceMode,
    pub worktree_path: Option<String>,
    pub worktree_branch: Option<String>,
}

#[derive(
    Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize, specta::Type,
)]
#[serde(rename_all = "kebab-case")]
pub enum MailboxMessageKind {
    #[default]
    Task,
    Reply,
    Note,
    Handoff,
}

impl MailboxMessageKind {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Task => "task",
            Self::Reply => "reply",
            Self::Note => "note",
            Self::Handoff => "handoff",
        }
    }

    pub fn from_db_str(raw: &str) -> Option<Self> {
        match raw {
            "task" => Some(Self::Task),
            "reply" => Some(Self::Reply),
            "note" => Some(Self::Note),
            "handoff" => Some(Self::Handoff),
            _ => None,
        }
    }
}

#[derive(
    Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize, specta::Type,
)]
#[serde(rename_all = "kebab-case")]
pub enum MailboxMessageStatus {
    #[default]
    Unread,
    Delivered,
    Processed,
    Dropped,
}

impl MailboxMessageStatus {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Unread => "unread",
            Self::Delivered => "delivered",
            Self::Processed => "processed",
            Self::Dropped => "dropped",
        }
    }

    pub fn from_db_str(raw: &str) -> Option<Self> {
        match raw {
            "unread" => Some(Self::Unread),
            "delivered" => Some(Self::Delivered),
            "processed" => Some(Self::Processed),
            "dropped" => Some(Self::Dropped),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct MailboxContextRef {
    pub kind: String,
    pub label: String,
    pub target: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct SessionMailRecord {
    pub id: String,
    pub project_id: String,
    pub from_session_id: Option<String>,
    pub from_agent_name: Option<String>,
    #[serde(default)]
    pub from_session_title: Option<String>,
    pub to_session_id: String,
    #[serde(default)]
    pub to_agent_name: Option<String>,
    #[serde(default)]
    pub to_session_title: Option<String>,
    pub kind: MailboxMessageKind,
    pub hop_depth: u32,
    pub correlation_id: Option<String>,
    pub body: String,
    pub context_refs: Vec<MailboxContextRef>,
    #[serde(default)]
    pub is_tainted: bool,
    pub status: MailboxMessageStatus,
    #[specta(type = Number)]
    pub created_at_ms: i64,
    #[specta(type = Option<Number>)]
    pub delivered_at_ms: Option<i64>,
    #[specta(type = Option<Number>)]
    pub processed_at_ms: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NewSessionMailInput {
    pub project_id: String,
    pub from_session_id: Option<String>,
    pub to_session_id: String,
    pub kind: MailboxMessageKind,
    pub hop_depth: u32,
    pub correlation_id: Option<String>,
    pub body: String,
    pub context_refs: Vec<MailboxContextRef>,
    #[serde(default)]
    pub is_tainted: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct CreateSessionInput {
    pub project_id: String,
    pub title: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionCompactState {
    pub window_start: usize,
    pub recap_json: Option<serde_json::Value>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct StoredMessage {
    #[specta(type = Number)]
    pub seq: i64,
    pub role: String,
    #[specta(type = Unknown)]
    pub json: serde_json::Value,
    pub search_text: String,
    #[specta(type = Number)]
    pub created_at_ms: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct MessageSearchHit {
    pub session_id: String,
    pub project_id: String,
    pub session_title: String,
    #[specta(type = Number)]
    pub seq: i64,
    pub snippet: String,
    #[specta(type = Number)]
    pub created_at_ms: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct ArtifactRecord {
    pub id: String,
    pub session_id: String,
    pub sha256: String,
    pub mime: String,
    #[specta(type = Number)]
    pub bytes: i64,
    pub rel_path: String,
    #[specta(type = Number)]
    pub created_at_ms: i64,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct ScrubReport {
    #[specta(type = Number)]
    pub messages_scrubbed: u64,
    #[specta(type = Number)]
    pub recaps_scrubbed: u64,
    #[specta(type = BTreeMap<SecretKind, Number>)]
    pub findings_by_kind: BTreeMap<SecretKind, usize>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct DbIntegrityReport {
    pub foreign_keys_ok: bool,
    pub foreign_key_errors: Vec<String>,
    pub fts5_ok: bool,
    pub fts5_error: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct CatalogCacheEntry {
    pub source: String,
    pub etag: Option<String>,
    pub payload_json: String,
    #[specta(type = Number)]
    pub fetched_at_ms: i64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "kebab-case")]
pub enum LocalPreset {
    Ollama,
    LmStudio,
    LlamaCpp,
    Custom,
}

impl LocalPreset {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Ollama => "ollama",
            Self::LmStudio => "lm-studio",
            Self::LlamaCpp => "llama-cpp",
            Self::Custom => "custom",
        }
    }

    pub fn from_db_str(value: &str) -> Option<Self> {
        match value {
            "ollama" => Some(Self::Ollama),
            "lm-studio" => Some(Self::LmStudio),
            "llama-cpp" => Some(Self::LlamaCpp),
            "custom" => Some(Self::Custom),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct LocalEndpointRecord {
    pub id: String,
    pub name: String,
    pub preset: LocalPreset,
    pub base_url: String,
    pub enabled: bool,
    #[specta(type = Number)]
    pub created_at_ms: i64,
    #[specta(type = Number)]
    pub updated_at_ms: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct CreateLocalEndpointInput {
    pub name: String,
    pub preset: LocalPreset,
    pub base_url: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct UpdateLocalEndpointInput {
    pub name: Option<String>,
    pub base_url: Option<String>,
    pub enabled: Option<bool>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct LocalModelOverrideRecord {
    pub endpoint_id: String,
    pub model_id: String,
    pub context_window: Option<u32>,
    pub max_output_tokens: Option<u32>,
    pub supports_tool_calling: Option<bool>,
    pub supports_vision: Option<bool>,
    pub reasoning_wire_format: Option<String>,
    #[specta(type = Number)]
    pub updated_at_ms: i64,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct UpsertLocalModelOverrideInput {
    pub endpoint_id: String,
    pub model_id: String,
    pub context_window: Option<u32>,
    pub max_output_tokens: Option<u32>,
    pub supports_tool_calling: Option<bool>,
    pub supports_vision: Option<bool>,
    pub reasoning_wire_format: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "kebab-case")]
pub enum CheckpointKind {
    Mutation,
    PreUndo,
    Barrier,
}

impl CheckpointKind {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Mutation => "mutation",
            Self::PreUndo => "pre-undo",
            Self::Barrier => "barrier",
        }
    }

    pub fn from_db_str(value: &str) -> Option<Self> {
        match value {
            "mutation" => Some(Self::Mutation),
            "pre-undo" => Some(Self::PreUndo),
            "barrier" => Some(Self::Barrier),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "lowercase")]
pub enum CheckpointEntryState {
    Present,
    Absent,
}

impl CheckpointEntryState {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Present => "present",
            Self::Absent => "absent",
        }
    }

    pub fn from_db_str(value: &str) -> Option<Self> {
        match value {
            "present" => Some(Self::Present),
            "absent" => Some(Self::Absent),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct CheckpointRecord {
    pub id: String,
    pub session_id: String,
    pub project_id: String,
    #[specta(type = Number)]
    pub seq: i64,
    pub kind: CheckpointKind,
    pub tool_name: String,
    pub summary: String,
    #[specta(type = Number)]
    pub created_at_ms: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct CheckpointEntryRecord {
    pub checkpoint_id: String,
    pub path: String,
    pub state: CheckpointEntryState,
    pub blake3_hash: Option<String>,
    #[specta(type = Option<Number>)]
    pub bytes: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct NewCheckpointEntry {
    pub path: String,
    pub state: CheckpointEntryState,
    pub blake3_hash: Option<String>,
    #[specta(type = Option<Number>)]
    pub bytes: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct NewCheckpointInput {
    pub session_id: String,
    pub project_id: String,
    pub kind: CheckpointKind,
    pub tool_name: String,
    pub summary: String,
    pub entries: Vec<NewCheckpointEntry>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "lowercase")]
pub enum RestoreActionKind {
    Restore,
    Delete,
    Preserve,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct RestorePlanEntry {
    pub path: String,
    pub action: RestoreActionKind,
    pub reason: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct RestorePlan {
    pub target_checkpoint_id: String,
    pub entries: Vec<RestorePlanEntry>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct RestoreOutcome {
    pub pre_undo_checkpoint_id: String,
    pub restored: Vec<String>,
    pub deleted: Vec<String>,
    pub preserved: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "lowercase")]
pub enum PlanStatus {
    Pending,
    Approved,
    Declined,
    Superseded,
}

impl PlanStatus {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Pending => "pending",
            Self::Approved => "approved",
            Self::Declined => "declined",
            Self::Superseded => "superseded",
        }
    }

    pub fn from_db_str(value: &str) -> Option<Self> {
        match value {
            "pending" => Some(Self::Pending),
            "approved" => Some(Self::Approved),
            "declined" => Some(Self::Declined),
            "superseded" => Some(Self::Superseded),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct PlanRecord {
    pub id: String,
    pub session_id: String,
    pub project_id: String,
    pub title: String,
    pub markdown: String,
    pub status: PlanStatus,
    pub feedback: Option<String>,
    #[specta(type = Number)]
    pub created_at_ms: i64,
    #[specta(type = Number)]
    pub updated_at_ms: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct CreatePlanInput {
    pub session_id: String,
    pub project_id: String,
    pub title: String,
    pub markdown: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "kebab-case")]
pub enum ReviewProposalKind {
    Memory,
    Skill,
    Policy,
    ReflexPatch,
    ConnectorAction,
}

impl ReviewProposalKind {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Memory => "memory",
            Self::Skill => "skill",
            Self::Policy => "policy",
            Self::ReflexPatch => "reflex-patch",
            Self::ConnectorAction => "connector-action",
        }
    }

    pub fn from_db_str(value: &str) -> Option<Self> {
        match value {
            "memory" => Some(Self::Memory),
            "skill" => Some(Self::Skill),
            "policy" => Some(Self::Policy),
            "reflex-patch" => Some(Self::ReflexPatch),
            "connector-action" => Some(Self::ConnectorAction),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "lowercase")]
pub enum ReviewProposalStatus {
    Pending,
    Approved,
    Rejected,
}

impl ReviewProposalStatus {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Pending => "pending",
            Self::Approved => "approved",
            Self::Rejected => "rejected",
        }
    }

    pub fn from_db_str(value: &str) -> Option<Self> {
        match value {
            "pending" => Some(Self::Pending),
            "approved" => Some(Self::Approved),
            "rejected" => Some(Self::Rejected),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct ReviewProposalRecord {
    pub id: String,
    pub kind: ReviewProposalKind,
    pub scope: String,
    pub project_id: Option<String>,
    pub target_path: String,
    pub title: String,
    pub proposed_content: String,
    pub base_sha256: Option<String>,
    pub status: ReviewProposalStatus,
    #[specta(type = Number)]
    pub created_at_ms: i64,
    #[specta(type = Option<Number>)]
    pub resolved_at_ms: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct NewReviewProposalInput {
    pub kind: ReviewProposalKind,
    pub scope: String,
    pub project_id: Option<String>,
    pub target_path: String,
    pub title: String,
    pub proposed_content: String,
    pub base_sha256: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct PluginStateRecord {
    pub plugin_id: String,
    pub scope_key: String,
    pub enabled: bool,
    pub install_path: String,
    pub source_url: Option<String>,
    pub trusted_digest: Option<String>,
    #[specta(type = Number)]
    pub updated_at_ms: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct UpsertPluginStateInput {
    pub plugin_id: String,
    pub scope_key: String,
    pub enabled: bool,
    pub install_path: String,
    pub source_url: Option<String>,
    pub trusted_digest: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct McpTrustRecord {
    pub server_key: String,
    pub server_identity: String,
    pub transport: String,
    pub approved_stdio: bool,
    pub tool_fingerprints_json: String,
    pub catalog_json: Option<String>,
    #[specta(type = Number)]
    pub updated_at_ms: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct UpsertMcpTrustInput {
    pub server_key: String,
    pub server_identity: String,
    pub transport: String,
    pub approved_stdio: bool,
    pub tool_fingerprints_json: String,
    pub catalog_json: Option<String>,
}

#[derive(
    Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize, specta::Type,
)]
#[serde(rename_all = "lowercase")]
pub enum ScheduleCadenceKind {
    Once,
    #[default]
    Interval,
    Cron,
}

impl ScheduleCadenceKind {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Once => "once",
            Self::Interval => "interval",
            Self::Cron => "cron",
        }
    }

    pub fn from_db_str(value: &str) -> Option<Self> {
        match value {
            "once" => Some(Self::Once),
            "interval" => Some(Self::Interval),
            "cron" => Some(Self::Cron),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "lowercase")]
pub enum SchedulePhase {
    Idle,
    Claimed,
    Firing,
}

impl SchedulePhase {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Idle => "idle",
            Self::Claimed => "claimed",
            Self::Firing => "firing",
        }
    }

    pub fn from_db_str(value: &str) -> Option<Self> {
        match value {
            "idle" => Some(Self::Idle),
            "claimed" => Some(Self::Claimed),
            "firing" => Some(Self::Firing),
            _ => None,
        }
    }
}

#[derive(
    Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize, specta::Type,
)]
#[serde(rename_all = "kebab-case")]
pub enum ScheduleRunStatus {
    Claimed,
    Running,
    #[default]
    Ok,
    TimedOut,
    Failed,
    Paused,
    Skipped,
}

impl ScheduleRunStatus {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Claimed => "claimed",
            Self::Running => "running",
            Self::Ok => "ok",
            Self::TimedOut => "timed-out",
            Self::Failed => "failed",
            Self::Paused => "paused",
            Self::Skipped => "skipped",
        }
    }

    pub fn from_db_str(value: &str) -> Option<Self> {
        match value {
            "claimed" => Some(Self::Claimed),
            "running" => Some(Self::Running),
            "ok" => Some(Self::Ok),
            "timed-out" => Some(Self::TimedOut),
            "failed" => Some(Self::Failed),
            "paused" => Some(Self::Paused),
            "skipped" => Some(Self::Skipped),
            _ => None,
        }
    }
}

#[derive(
    Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize, specta::Type,
)]
#[serde(rename_all = "kebab-case")]
pub enum ScheduleMisfirePolicy {
    #[default]
    CatchUpOnce,
    SkipMissed,
}

impl ScheduleMisfirePolicy {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::CatchUpOnce => "catch-up-once",
            Self::SkipMissed => "skip-missed",
        }
    }

    pub fn from_db_str(value: &str) -> Option<Self> {
        match value {
            "catch-up-once" => Some(Self::CatchUpOnce),
            "skip-missed" => Some(Self::SkipMissed),
            _ => None,
        }
    }
}

#[derive(
    Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize, specta::Type,
)]
#[serde(rename_all = "kebab-case")]
pub enum ScheduleRunTriggerReason {
    #[default]
    Scheduled,
    CatchUp,
    Manual,
}

impl ScheduleRunTriggerReason {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Scheduled => "scheduled",
            Self::CatchUp => "catch-up",
            Self::Manual => "manual",
        }
    }

    pub fn from_db_str(value: &str) -> Option<Self> {
        match value {
            "scheduled" => Some(Self::Scheduled),
            "catch-up" => Some(Self::CatchUp),
            "manual" => Some(Self::Manual),
            _ => None,
        }
    }
}

#[derive(
    Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize, specta::Type,
)]
#[serde(rename_all = "kebab-case")]
pub enum ScheduleTargetKind {
    #[default]
    Prompt,
    Reflex,
}

impl ScheduleTargetKind {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Prompt => "prompt",
            Self::Reflex => "reflex",
        }
    }

    pub fn from_db_str(value: &str) -> Option<Self> {
        match value {
            "prompt" => Some(Self::Prompt),
            "reflex" => Some(Self::Reflex),
            _ => None,
        }
    }
}

fn default_true_bool() -> bool {
    true
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(
    tag = "kind",
    rename_all = "kebab-case",
    rename_all_fields = "camelCase"
)]
pub enum AutomationCapabilityGrant {
    ConnectorAccount {
        account_id: String,
        connector_id: String,
        #[serde(default = "default_true_bool")]
        read_only: bool,
    },
    McpServer {
        server_name: String,
        #[serde(default = "default_true_bool")]
        read_only: bool,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(
    tag = "kind",
    rename_all = "kebab-case",
    rename_all_fields = "camelCase"
)]
pub enum AutomationDeliveryTarget {
    SeriInbox {
        #[serde(default = "default_true_bool")]
        desktop_notification: bool,
    },
    ConnectorChannel {
        account_id: String,
        connector_id: String,
        #[serde(default)]
        target_chat_id: Option<String>,
        #[serde(default)]
        target_label: Option<String>,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct ScheduleDeliveryReceipt {
    pub target_label: String,
    pub connector_id: Option<String>,
    pub delivered: bool,
    #[serde(default)]
    pub skipped_quiet: bool,
    #[serde(default)]
    pub error: Option<String>,
}

#[derive(
    Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize, specta::Type,
)]
#[serde(rename_all = "kebab-case")]
pub enum ScheduleTriggerKind {
    #[default]
    Cron,
    ConnectorWatch,
    OsEvent,
}

impl ScheduleTriggerKind {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Cron => "cron",
            Self::ConnectorWatch => "connector-watch",
            Self::OsEvent => "os-event",
        }
    }

    pub fn from_db_str(value: &str) -> Option<Self> {
        match value {
            "cron" => Some(Self::Cron),
            "connector-watch" | "connector_watch" => Some(Self::ConnectorWatch),
            "os-event" | "os_event" => Some(Self::OsEvent),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct ScheduleRecord {
    pub id: String,
    pub project_id: String,
    pub name: String,
    pub prompt: String,
    #[serde(default)]
    pub trigger_kind: ScheduleTriggerKind,
    #[serde(default)]
    pub trigger_config_json: Option<String>,
    #[serde(default)]
    pub target_kind: ScheduleTargetKind,
    #[serde(default)]
    pub reflex_id: Option<String>,
    #[serde(default)]
    pub target_session_id: Option<String>,
    #[serde(default)]
    pub reflex_params: std::collections::BTreeMap<String, String>,
    pub cadence_kind: ScheduleCadenceKind,
    pub cadence_value: String,
    pub timezone: String,
    pub allow_web_tools: bool,
    #[serde(default)]
    pub capability_grants: Vec<AutomationCapabilityGrant>,
    #[serde(default)]
    pub delivery_targets: Vec<AutomationDeliveryTarget>,
    #[serde(default)]
    pub notify_only_on_actionable: bool,
    pub retention_days: u32,
    pub max_duration_seconds: u32,
    #[serde(default)]
    pub misfire_policy: ScheduleMisfirePolicy,
    #[serde(default = "default_misfire_window_seconds")]
    pub misfire_window_seconds: u32,
    #[serde(default)]
    pub model_provider: Option<String>,
    #[serde(default)]
    pub model_id: Option<String>,
    #[serde(default)]
    pub credential_kind: Option<String>,
    #[serde(default)]
    pub credential_id: Option<String>,
    #[serde(default)]
    pub reasoning_effort: Option<String>,
    pub enabled: bool,
    pub phase: SchedulePhase,
    #[specta(type = Option<Number>)]
    pub next_run_at_ms: Option<i64>,
    #[specta(type = Option<Number>)]
    pub last_run_at_ms: Option<i64>,
    pub consecutive_failures: u32,
    #[specta(type = Option<Number>)]
    pub backoff_until_ms: Option<i64>,
    pub pause_reason: Option<String>,
    #[specta(type = Number)]
    pub created_at_ms: i64,
    #[specta(type = Number)]
    pub updated_at_ms: i64,
}

fn default_misfire_window_seconds() -> u32 {
    43_200
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct CreateScheduleInput {
    pub project_id: String,
    pub name: String,
    #[serde(default)]
    pub prompt: String,
    #[serde(default)]
    pub trigger_kind: ScheduleTriggerKind,
    #[serde(default)]
    pub trigger_config_json: Option<String>,
    #[serde(default)]
    pub target_kind: ScheduleTargetKind,
    #[serde(default)]
    pub reflex_id: Option<String>,
    #[serde(default)]
    pub reflex_params: Option<std::collections::BTreeMap<String, String>>,
    pub cadence_kind: ScheduleCadenceKind,
    pub cadence_value: String,
    pub timezone: Option<String>,
    pub allow_web_tools: bool,
    #[serde(default)]
    pub capability_grants: Option<Vec<AutomationCapabilityGrant>>,
    #[serde(default)]
    pub delivery_targets: Option<Vec<AutomationDeliveryTarget>>,
    #[serde(default)]
    pub notify_only_on_actionable: Option<bool>,
    pub retention_days: Option<u32>,
    pub max_duration_seconds: Option<u32>,
    #[serde(default)]
    pub misfire_policy: Option<ScheduleMisfirePolicy>,
    #[serde(default)]
    pub misfire_window_seconds: Option<u32>,
    #[serde(default)]
    pub model_provider: Option<String>,
    #[serde(default)]
    pub model_id: Option<String>,
    #[serde(default)]
    pub credential_kind: Option<String>,
    #[serde(default)]
    pub credential_id: Option<String>,
    #[serde(default)]
    pub reasoning_effort: Option<String>,
    pub enabled: Option<bool>,
    #[specta(type = Option<Number>)]
    pub next_run_at_ms: Option<i64>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct UpdateScheduleInput {
    pub name: Option<String>,
    pub prompt: Option<String>,
    #[serde(default)]
    pub trigger_kind: Option<ScheduleTriggerKind>,
    #[serde(default)]
    pub trigger_config_json: Option<String>,
    pub target_kind: Option<ScheduleTargetKind>,
    pub reflex_id: Option<String>,
    #[serde(default)]
    pub reflex_params: Option<std::collections::BTreeMap<String, String>>,
    pub cadence_kind: Option<ScheduleCadenceKind>,
    pub cadence_value: Option<String>,
    pub timezone: Option<String>,
    pub allow_web_tools: Option<bool>,
    #[serde(default)]
    pub capability_grants: Option<Vec<AutomationCapabilityGrant>>,
    #[serde(default)]
    pub delivery_targets: Option<Vec<AutomationDeliveryTarget>>,
    #[serde(default)]
    pub notify_only_on_actionable: Option<bool>,
    pub retention_days: Option<u32>,
    pub max_duration_seconds: Option<u32>,
    #[serde(default)]
    pub misfire_policy: Option<ScheduleMisfirePolicy>,
    #[serde(default)]
    pub misfire_window_seconds: Option<u32>,
    #[serde(default)]
    pub model_provider: Option<String>,
    #[serde(default)]
    pub model_id: Option<String>,
    #[serde(default)]
    pub credential_kind: Option<String>,
    #[serde(default)]
    pub credential_id: Option<String>,
    #[serde(default)]
    pub reasoning_effort: Option<String>,
    #[serde(default)]
    pub clear_model_route: Option<bool>,
    pub enabled: Option<bool>,
    #[specta(type = Option<Number>)]
    pub next_run_at_ms: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScheduleRuntimeState {
    pub enabled: bool,
    pub phase: SchedulePhase,
    pub next_run_at_ms: Option<i64>,
    pub last_run_at_ms: Option<i64>,
    pub consecutive_failures: u32,
    pub backoff_until_ms: Option<i64>,
    pub pause_reason: Option<String>,
    pub updated_at_ms: i64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct ScheduleRunRecord {
    pub id: String,
    pub schedule_id: String,
    pub project_id: String,
    pub session_id: Option<String>,
    pub status: ScheduleRunStatus,
    #[serde(default)]
    pub trigger_reason: ScheduleRunTriggerReason,
    #[specta(type = Number)]
    pub started_at_ms: i64,
    #[specta(type = Option<Number>)]
    pub finished_at_ms: Option<i64>,
    pub summary: Option<String>,
    pub error: Option<String>,
    #[serde(default)]
    #[specta(type = Number)]
    pub input_tokens: u64,
    #[serde(default)]
    #[specta(type = Number)]
    pub output_tokens: u64,
    #[serde(default)]
    pub cost_usd: f64,
    #[serde(default)]
    #[specta(type = Option<Number>)]
    pub slot_scheduled_at_ms: Option<i64>,
    #[serde(default)]
    pub dedupe_hash: Option<String>,
    #[serde(default)]
    pub delivery_receipts: Vec<ScheduleDeliveryReceipt>,
    #[serde(default)]
    pub was_quiet: bool,
    #[specta(type = Number)]
    pub created_at_ms: i64,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct NewScheduleRunInput {
    pub schedule_id: String,
    pub project_id: String,
    pub session_id: Option<String>,
    pub status: ScheduleRunStatus,
    pub trigger_reason: ScheduleRunTriggerReason,
    pub started_at_ms: i64,
    pub finished_at_ms: Option<i64>,
    pub summary: Option<String>,
    pub error: Option<String>,
    pub input_tokens: u64,
    pub output_tokens: u64,
    pub cost_usd: f64,
    pub slot_scheduled_at_ms: Option<i64>,
    pub dedupe_hash: Option<String>,
    pub delivery_receipts: Vec<ScheduleDeliveryReceipt>,
    pub was_quiet: bool,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct UpdateScheduleRunInput {
    pub session_id: Option<Option<String>>,
    pub status: Option<ScheduleRunStatus>,
    pub finished_at_ms: Option<Option<i64>>,
    pub summary: Option<Option<String>>,
    pub error: Option<Option<String>>,
    pub input_tokens: Option<u64>,
    pub output_tokens: Option<u64>,
    pub cost_usd: Option<f64>,
    pub dedupe_hash: Option<Option<String>>,
    pub delivery_receipts: Option<Vec<ScheduleDeliveryReceipt>>,
    pub was_quiet: Option<bool>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct HooksTrustRecord {
    pub project_id: String,
    pub dir_path: String,
    pub sha256_manifest_json: String,
    pub aggregate_sha256: String,
    #[specta(type = Number)]
    pub approved_at_ms: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct UpsertHooksTrustInput {
    pub project_id: String,
    pub dir_path: String,
    pub sha256_manifest_json: String,
    pub aggregate_sha256: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "kebab-case")]
pub enum CredentialAccountKind {
    ApiKey,
    OauthSub,
}

impl CredentialAccountKind {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::ApiKey => "api-key",
            Self::OauthSub => "oauth-sub",
        }
    }

    pub fn from_db_str(value: &str) -> Option<Self> {
        match value {
            "api-key" => Some(Self::ApiKey),
            "oauth-sub" => Some(Self::OauthSub),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct CredentialAccountRecord {
    pub id: String,
    pub kind: CredentialAccountKind,
    pub provider_id: String,
    pub label: String,
    pub secret_id: String,
    pub masked_hint: Option<String>,
    pub is_default: bool,
    #[specta(type = Number)]
    pub created_at_ms: i64,
    #[specta(type = Number)]
    pub updated_at_ms: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct CreateCredentialAccountInput {
    #[serde(default)]
    pub id: Option<String>,
    pub kind: CredentialAccountKind,
    pub provider_id: String,
    pub label: String,
    pub secret_id: String,
    #[serde(default)]
    pub masked_hint: Option<String>,
    #[serde(default)]
    pub is_default: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct TrajectoryEventRecord {
    #[specta(type = Number)]
    pub id: i64,
    pub v: u32,
    pub session_id: String,
    pub project_id: String,
    pub seq: u32,
    pub kind: String,
    pub actor: String,
    pub provider_id: Option<String>,
    pub model_id: Option<String>,
    pub model_tier: Option<String>,
    pub credential_kind: Option<String>,
    pub payload_json: String,
    #[specta(type = Number)]
    pub created_at_ms: i64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewTrajectoryEventInput {
    pub v: u32,
    pub session_id: String,
    pub project_id: String,
    pub kind: String,
    pub actor: String,
    pub provider_id: Option<String>,
    pub model_id: Option<String>,
    pub model_tier: Option<String>,
    pub credential_kind: Option<String>,
    pub payload_json: String,
    pub created_at_ms: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct TrajectoryTierCount {
    pub tier: String,
    pub sessions: u32,
    pub events: u32,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct TrajectoryStats {
    #[specta(type = Number)]
    pub event_count: u64,
    #[specta(type = Number)]
    pub session_count: u64,
    #[specta(type = Option<Number>)]
    pub oldest_event_ms: Option<i64>,
    #[specta(type = Option<Number>)]
    pub newest_event_ms: Option<i64>,
    pub by_tier: Vec<TrajectoryTierCount>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct TrajectoryCompactionRecord {
    pub session_id: String,
    pub project_id: String,
    pub schema_version: u32,
    pub last_event_seq: u32,
    pub primary_model_id: Option<String>,
    pub primary_provider_id: Option<String>,
    pub effective_tier: String,
    pub tier_mixed: bool,
    pub metrics_json: String,
    pub narrative_json: String,
    #[specta(type = Number)]
    pub created_at_ms: i64,
    #[specta(type = Number)]
    pub updated_at_ms: i64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UpsertTrajectoryCompactionInput {
    pub session_id: String,
    pub project_id: String,
    pub schema_version: u32,
    pub last_event_seq: u32,
    pub primary_model_id: Option<String>,
    pub primary_provider_id: Option<String>,
    pub effective_tier: String,
    pub tier_mixed: bool,
    pub metrics_json: String,
    pub narrative_json: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UncompactedSessionCandidate {
    pub session_id: String,
    pub project_id: String,
    pub latest_event_seq: u32,
    pub latest_event_ms: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct PolicyVersionRecord {
    pub id: String,
    pub tier: String,
    pub version: u32,
    pub sha256: String,
    pub content: String,
    pub note: Option<String>,
    pub active: bool,
    #[specta(type = Number)]
    pub promoted_at_ms: i64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewPolicyVersionInput {
    pub tier: String,
    pub sha256: String,
    pub content: String,
    pub note: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "kebab-case")]
pub enum ReflexRunStatus {
    Running,
    Succeeded,
    Healed,
    Failed,
    Cancelled,
}

impl ReflexRunStatus {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Running => "running",
            Self::Succeeded => "succeeded",
            Self::Healed => "healed",
            Self::Failed => "failed",
            Self::Cancelled => "cancelled",
        }
    }

    pub fn from_db_str(value: &str) -> Option<Self> {
        match value {
            "running" => Some(Self::Running),
            "succeeded" => Some(Self::Succeeded),
            "healed" => Some(Self::Healed),
            "failed" => Some(Self::Failed),
            "cancelled" => Some(Self::Cancelled),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct ReflexParam {
    pub name: String,
    pub label: String,
    pub default_value: String,
    pub required: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "kebab-case")]
pub enum ReflexAssertionKind {
    ExitCodeZero,
    NonEmptyOutput,
    OutputContains,
    OutputNotContains,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct ReflexAssertion {
    pub kind: ReflexAssertionKind,
    pub value: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct ReflexStep {
    pub id: String,
    pub label: String,
    pub tool_name: String,
    pub arguments_json: String,
    pub assertions: Vec<ReflexAssertion>,
    pub continue_on_error: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct ReflexRecord {
    pub id: String,
    pub project_id: String,
    pub name: String,
    pub description: String,
    pub source_session_id: Option<String>,
    pub params: Vec<ReflexParam>,
    pub steps: Vec<ReflexStep>,
    pub allow_self_heal: bool,
    pub version: u32,
    pub run_count: u32,
    #[specta(type = Option<Number>)]
    pub last_run_at_ms: Option<i64>,
    pub last_status: Option<ReflexRunStatus>,
    #[specta(type = Number)]
    pub created_at_ms: i64,
    #[specta(type = Number)]
    pub updated_at_ms: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct SaveReflexInput {
    pub id: Option<String>,
    pub project_id: String,
    pub name: String,
    pub description: String,
    pub source_session_id: Option<String>,
    pub params: Vec<ReflexParam>,
    pub steps: Vec<ReflexStep>,
    pub allow_self_heal: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "kebab-case")]
pub enum ReflexStepStatus {
    Pending,
    Running,
    Passed,
    Healing,
    Healed,
    Failed,
    Skipped,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct ReflexStepResult {
    pub step_id: String,
    pub label: String,
    pub tool_name: String,
    pub status: ReflexStepStatus,
    #[specta(type = Number)]
    pub duration_ms: u64,
    pub tokens_used: u32,
    pub healed: bool,
    pub heal_reason: Option<String>,
    pub repaired_arguments_json: Option<String>,
    pub assertion_summary: String,
    pub output_preview: String,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "kebab-case")]
pub enum ReflexOverlayStatus {
    Pending,
    Applied,
    Discarded,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct ReflexOverlayFileDiff {
    pub path: String,
    pub additions: u32,
    pub deletions: u32,
    pub unified_diff: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct ReflexOverlaySummary {
    pub status: ReflexOverlayStatus,
    pub files_changed: u32,
    pub additions: u32,
    pub deletions: u32,
    pub files: Vec<ReflexOverlayFileDiff>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct ReflexRunRecord {
    pub id: String,
    pub reflex_id: String,
    pub project_id: String,
    pub status: ReflexRunStatus,
    pub param_values: BTreeMap<String, String>,
    pub step_results: Vec<ReflexStepResult>,
    #[specta(type = Number)]
    pub total_duration_ms: u64,
    pub total_tokens: u32,
    pub healed_steps: u32,
    pub patch_proposal_id: Option<String>,
    #[serde(default)]
    pub overlay: Option<ReflexOverlaySummary>,
    #[specta(type = Number)]
    pub started_at_ms: i64,
    #[specta(type = Option<Number>)]
    pub finished_at_ms: Option<i64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "kebab-case")]
pub enum PersistentRunStatus {
    Planning,
    Working,
    Verifying,
    Auditing,
    Resting,
    WaitingHuman,
    Paused,
    Completed,
    BudgetReached,
    Failed,
    Cancelled,
}

impl PersistentRunStatus {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Planning => "planning",
            Self::Working => "working",
            Self::Verifying => "verifying",
            Self::Auditing => "auditing",
            Self::Resting => "resting",
            Self::WaitingHuman => "waiting-human",
            Self::Paused => "paused",
            Self::Completed => "completed",
            Self::BudgetReached => "budget-reached",
            Self::Failed => "failed",
            Self::Cancelled => "cancelled",
        }
    }

    pub fn from_db_str(value: &str) -> Option<Self> {
        match value {
            "planning" => Some(Self::Planning),
            "working" => Some(Self::Working),
            "verifying" => Some(Self::Verifying),
            "auditing" => Some(Self::Auditing),
            "resting" => Some(Self::Resting),
            "waiting-human" => Some(Self::WaitingHuman),
            "paused" => Some(Self::Paused),
            "completed" => Some(Self::Completed),
            "budget-reached" => Some(Self::BudgetReached),
            "failed" => Some(Self::Failed),
            "cancelled" => Some(Self::Cancelled),
            _ => None,
        }
    }

    pub const fn is_active(self) -> bool {
        matches!(
            self,
            Self::Planning | Self::Working | Self::Verifying | Self::Auditing | Self::Resting
        )
    }

    pub const fn is_terminal(self) -> bool {
        matches!(
            self,
            Self::Completed | Self::BudgetReached | Self::Failed | Self::Cancelled
        )
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "kebab-case")]
pub enum PersistentAuditVerdict {
    Done,
    Continue,
    Pivot,
    AskHuman,
}

impl PersistentAuditVerdict {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Done => "done",
            Self::Continue => "continue",
            Self::Pivot => "pivot",
            Self::AskHuman => "ask-human",
        }
    }

    pub fn from_db_str(value: &str) -> Option<Self> {
        match value {
            "done" => Some(Self::Done),
            "continue" => Some(Self::Continue),
            "pivot" => Some(Self::Pivot),
            "ask-human" => Some(Self::AskHuman),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct PersistentHypothesisRecord {
    pub cycle: u32,
    pub approach: String,
    pub outcome: String,
    pub evidence: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct WorkingLedger {
    #[serde(default)]
    pub goal: String,
    #[serde(default)]
    pub done_criteria: Vec<String>,
    #[serde(default)]
    pub verified_facts: Vec<String>,
    #[serde(default)]
    pub hypotheses_tried: Vec<PersistentHypothesisRecord>,
    #[serde(default)]
    pub last_verify_summary: Option<String>,
    #[serde(default)]
    pub next_plan: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct PersistentCycleRecord {
    pub id: String,
    pub run_id: String,
    pub cycle_index: u32,
    pub phase_summary: String,
    pub verify_passed: Option<bool>,
    pub verify_exit_code: Option<i32>,
    pub lsp_errors: Option<u32>,
    pub files_touched: u32,
    pub added_lines: u32,
    pub removed_lines: u32,
    pub audit_verdict: Option<PersistentAuditVerdict>,
    pub audit_reason: Option<String>,
    #[specta(type = Number)]
    pub tokens_used: u64,
    #[specta(type = Number)]
    pub duration_ms: u64,
    #[specta(type = Number)]
    pub created_at_ms: i64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct PersistentRunRecord {
    pub id: String,
    pub project_id: String,
    pub session_id: String,
    pub goal: String,
    pub done_criteria: Vec<String>,
    pub status: PersistentRunStatus,
    pub isolation: String,
    pub model_provider: String,
    pub model_id: String,
    pub credential_kind: String,
    pub credential_id: Option<String>,
    pub verify_command: Option<String>,
    #[specta(type = Number)]
    pub deadline_secs: u64,
    pub max_cycles: u32,
    #[specta(type = Option<Number>)]
    pub token_budget: Option<u64>,
    pub cost_budget_usd: Option<f64>,
    pub current_cycle: u32,
    #[specta(type = Number)]
    pub total_input_tokens: u64,
    #[specta(type = Number)]
    pub total_output_tokens: u64,
    pub total_cost_usd: Option<f64>,
    pub stagnation_count: u32,
    pub working_ledger: WorkingLedger,
    pub pending_steer_note: Option<String>,
    pub applied: bool,
    #[specta(type = Number)]
    pub started_at_ms: i64,
    #[specta(type = Number)]
    pub elapsed_active_ms: u64,
    #[specta(type = Option<Number>)]
    pub finished_at_ms: Option<i64>,
    pub error: Option<String>,
    pub cycles: Vec<PersistentCycleRecord>,
}

#[derive(Debug, Clone)]
pub struct CreatePersistentRunInput {
    pub project_id: String,
    pub session_id: String,
    pub goal: String,
    pub done_criteria: Vec<String>,
    pub isolation: String,
    pub model_provider: String,
    pub model_id: String,
    pub credential_kind: String,
    pub credential_id: Option<String>,
    pub verify_command: Option<String>,
    pub deadline_secs: u64,
    pub max_cycles: u32,
    pub token_budget: Option<u64>,
    pub cost_budget_usd: Option<f64>,
    pub working_ledger: WorkingLedger,
}

#[derive(Debug, Clone, Default)]
pub struct UpdatePersistentRunPatch {
    pub status: Option<PersistentRunStatus>,
    pub current_cycle: Option<u32>,
    pub total_input_tokens: Option<u64>,
    pub total_output_tokens: Option<u64>,
    pub total_cost_usd: Option<Option<f64>>,
    pub stagnation_count: Option<u32>,
    pub working_ledger: Option<WorkingLedger>,
    pub applied: Option<bool>,
    pub elapsed_active_ms: Option<u64>,
    pub finished_at_ms: Option<Option<i64>>,
    pub error: Option<Option<String>>,
}

#[derive(Debug, Clone)]
pub struct RecordPersistentCycleInput {
    pub run_id: String,
    pub cycle_index: u32,
    pub phase_summary: String,
    pub verify_passed: Option<bool>,
    pub verify_exit_code: Option<i32>,
    pub lsp_errors: Option<u32>,
    pub files_touched: u32,
    pub added_lines: u32,
    pub removed_lines: u32,
    pub audit_verdict: Option<PersistentAuditVerdict>,
    pub audit_reason: Option<String>,
    pub tokens_used: u64,
    pub duration_ms: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "kebab-case")]
pub enum SwarmRunStatus {
    Planning,
    Running,
    Integrating,
    Verifying,
    Ready,
    Applied,
    Discarded,
    Failed,
    Cancelled,
}

impl SwarmRunStatus {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Planning => "planning",
            Self::Running => "running",
            Self::Integrating => "integrating",
            Self::Verifying => "verifying",
            Self::Ready => "ready",
            Self::Applied => "applied",
            Self::Discarded => "discarded",
            Self::Failed => "failed",
            Self::Cancelled => "cancelled",
        }
    }

    pub fn from_db_str(value: &str) -> Option<Self> {
        match value {
            "planning" => Some(Self::Planning),
            "running" => Some(Self::Running),
            "integrating" => Some(Self::Integrating),
            "verifying" => Some(Self::Verifying),
            "ready" => Some(Self::Ready),
            "applied" => Some(Self::Applied),
            "discarded" => Some(Self::Discarded),
            "failed" => Some(Self::Failed),
            "cancelled" => Some(Self::Cancelled),
            _ => None,
        }
    }

    pub const fn is_active(self) -> bool {
        matches!(
            self,
            Self::Planning | Self::Running | Self::Integrating | Self::Verifying
        )
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "kebab-case")]
pub enum SwarmWorkerStatus {
    Queued,
    Running,
    Succeeded,
    Failed,
    Cancelled,
}

impl SwarmWorkerStatus {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Queued => "queued",
            Self::Running => "running",
            Self::Succeeded => "succeeded",
            Self::Failed => "failed",
            Self::Cancelled => "cancelled",
        }
    }

    pub fn from_db_str(value: &str) -> Option<Self> {
        match value {
            "queued" => Some(Self::Queued),
            "running" => Some(Self::Running),
            "succeeded" => Some(Self::Succeeded),
            "failed" => Some(Self::Failed),
            "cancelled" => Some(Self::Cancelled),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct SwarmWorkerRecord {
    pub id: String,
    pub run_id: String,
    pub session_id: String,
    pub handle: String,
    pub role: String,
    pub brief: String,
    pub owned_paths: Vec<String>,
    pub depends_on: Vec<String>,
    pub provider_id: String,
    pub model_id: String,
    pub model_label: String,
    pub status: SwarmWorkerStatus,
    pub files_touched: u32,
    pub added_lines: u32,
    pub removed_lines: u32,
    #[specta(type = Number)]
    pub elapsed_ms: u64,
    #[specta(type = Number)]
    pub input_tokens: u64,
    #[specta(type = Number)]
    pub output_tokens: u64,
    pub cost_usd: Option<f64>,
    pub summary: Option<String>,
    pub error: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct SwarmRunRecord {
    pub id: String,
    pub project_id: String,
    pub session_id: String,
    pub prompt: String,
    pub status: SwarmRunStatus,
    pub isolation: String,
    pub coordinator_model_json: String,
    pub verify_command: Option<String>,
    pub plan_json: String,
    pub integration_summary: Option<String>,
    #[specta(type = Option<Number>)]
    pub applied_at_ms: Option<i64>,
    #[specta(type = Number)]
    pub created_at_ms: i64,
    #[specta(type = Option<Number>)]
    pub finished_at_ms: Option<i64>,
    pub workers: Vec<SwarmWorkerRecord>,
}

#[derive(Debug, Clone)]
pub struct CreateSwarmRunInput {
    pub project_id: String,
    pub session_id: String,
    pub prompt: String,
    pub isolation: String,
    pub coordinator_model_json: String,
    pub verify_command: Option<String>,
}

#[derive(Debug, Clone, Default)]
pub struct UpdateSwarmRunPatch {
    pub status: Option<SwarmRunStatus>,
    pub plan_json: Option<String>,
    pub integration_summary: Option<Option<String>>,
    pub applied_at_ms: Option<Option<i64>>,
    pub finished_at_ms: Option<Option<i64>>,
}

#[derive(Debug, Clone)]
pub struct CreateSwarmWorkerInput {
    pub run_id: String,
    pub session_id: String,
    pub handle: String,
    pub role: String,
    pub brief: String,
    pub owned_paths: Vec<String>,
    pub depends_on: Vec<String>,
    pub provider_id: String,
    pub model_id: String,
    pub model_label: String,
}

#[derive(Debug, Clone, Default)]
pub struct UpdateSwarmWorkerPatch {
    pub status: Option<SwarmWorkerStatus>,
    pub files_touched: Option<u32>,
    pub added_lines: Option<u32>,
    pub removed_lines: Option<u32>,
    pub elapsed_ms: Option<u64>,
    pub input_tokens: Option<u64>,
    pub output_tokens: Option<u64>,
    pub cost_usd: Option<Option<f64>>,
    pub summary: Option<Option<String>>,
    pub error: Option<Option<String>>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RawStoredMessage {
    pub seq: i64,
    pub role: String,
    pub json: String,
    pub created_at_ms: i64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RawToolTraceRow {
    pub session_id: String,
    pub seq: i64,
    pub role: String,
    pub json: String,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct PolicyWindowAggregate {
    pub turn_count: u32,
    pub tool_call_count: u32,
    pub tool_result_count: u32,
    pub tool_error_count: u32,
    pub retry_count: u32,
    pub usage_event_count: u32,
    pub usage_tokens: u64,
    pub done_tokens: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SessionRegressionSummaryRow {
    pub session_id: String,
    pub first_event_ms: i64,
    pub max_event_seq: u32,
    pub parent_tiers: Vec<String>,
    pub checkpoint_reverts: u32,
    pub user_aborts: u32,
    pub permission_denials: u32,
    pub tool_error_count: u32,
    pub compaction_last_event_seq: Option<u32>,
    pub compaction_metrics_json: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "kebab-case")]
pub enum ActiveTurnStatus {
    InFlight,
    NeedsConfirmation,
    Resuming,
}

impl ActiveTurnStatus {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::InFlight => "in_flight",
            Self::NeedsConfirmation => "needs_confirmation",
            Self::Resuming => "resuming",
        }
    }

    pub fn from_db(raw: &str) -> Result<Self, String> {
        match raw {
            "in_flight" => Ok(Self::InFlight),
            "needs_confirmation" => Ok(Self::NeedsConfirmation),
            "resuming" => Ok(Self::Resuming),
            other => Err(format!("unknown active turn status '{other}'")),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ActiveTurnRecord {
    pub session_id: String,
    pub project_id: String,
    pub provider_id: String,
    pub model_id: String,
    pub credential_kind: String,
    pub credential_id: Option<String>,
    pub reasoning_effort: Option<String>,
    pub speed_mode: Option<String>,
    pub plan_mode: bool,
    pub context_window: Option<u32>,
    pub max_duration_secs: Option<u32>,
    pub prompt_summary: String,
    pub last_tool_name: Option<String>,
    pub last_tool_mutating: bool,
    pub status: ActiveTurnStatus,
    pub started_at_ms: i64,
    pub updated_at_ms: i64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UpsertActiveTurnInput {
    pub session_id: String,
    pub project_id: String,
    pub provider_id: String,
    pub model_id: String,
    pub credential_kind: String,
    pub credential_id: Option<String>,
    pub reasoning_effort: Option<String>,
    pub speed_mode: Option<String>,
    pub plan_mode: bool,
    pub context_window: Option<u32>,
    pub max_duration_secs: Option<u32>,
    pub prompt_summary: String,
    pub status: ActiveTurnStatus,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "kebab-case")]
pub enum ConnectorBindingKind {
    Channel,
    Tools,
    Trigger,
}

impl ConnectorBindingKind {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Channel => "channel",
            Self::Tools => "tools",
            Self::Trigger => "trigger",
        }
    }

    pub fn from_db_str(raw: &str) -> Option<Self> {
        match raw {
            "channel" => Some(Self::Channel),
            "tools" => Some(Self::Tools),
            "trigger" => Some(Self::Trigger),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct ConnectorAccountRecord {
    pub id: String,
    pub connector_id: String,
    pub label: String,
    pub auth_kind: String,
    pub secret_id: String,
    pub masked_hint: Option<String>,
    pub external_identity_json: String,
    pub config_json: String,
    pub enabled: bool,
    pub status: String,
    pub last_error: Option<String>,
    #[specta(type = Number)]
    pub created_at_ms: i64,
    #[specta(type = Number)]
    pub updated_at_ms: i64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CreateConnectorAccountInput {
    pub id: Option<String>,
    pub connector_id: String,
    pub label: String,
    pub auth_kind: String,
    pub secret_id: String,
    pub masked_hint: Option<String>,
    pub external_identity_json: String,
    pub config_json: String,
    pub enabled: bool,
    pub status: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct UpdateConnectorAccountInput {
    pub label: Option<String>,
    pub masked_hint: Option<Option<String>>,
    pub external_identity_json: Option<String>,
    pub config_json: Option<String>,
    pub enabled: Option<bool>,
    pub status: Option<String>,
    pub last_error: Option<Option<String>>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct ConnectorBindingRecord {
    pub id: String,
    pub account_id: String,
    pub project_id: String,
    pub kind: ConnectorBindingKind,
    pub enabled: bool,
    pub external_scope_json: String,
    pub routing_policy_json: String,
    #[specta(type = Number)]
    pub created_at_ms: i64,
    #[specta(type = Number)]
    pub updated_at_ms: i64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DueIntegrationWatcher {
    pub session_id: String,
    pub project_id: String,
    pub connector_id: String,
    pub account_id: Option<String>,
    pub scope_label: String,
    pub read_only: bool,
    pub watch_interval_mins: u32,
    pub digest_summary: String,
    pub digest_updated_at_ms: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct UpsertConnectorBindingInput {
    pub id: Option<String>,
    pub account_id: String,
    pub project_id: String,
    pub kind: ConnectorBindingKind,
    pub enabled: bool,
    pub external_scope_json: String,
    pub routing_policy_json: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct ConnectorSessionLinkRecord {
    pub account_id: String,
    pub external_chat_id: String,
    pub external_thread_id: String,
    pub binding_id: String,
    pub session_id: String,
    pub last_inbound_msg_id: Option<String>,
    pub last_outbound_msg_id: Option<String>,
    #[specta(type = Number)]
    pub updated_at_ms: i64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UpsertConnectorSessionLinkInput {
    pub account_id: String,
    pub external_chat_id: String,
    pub external_thread_id: String,
    pub binding_id: String,
    pub session_id: String,
    pub last_inbound_msg_id: Option<String>,
    pub last_outbound_msg_id: Option<String>,
}

#[derive(
    Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize, specta::Type,
)]
#[serde(rename_all = "kebab-case")]
pub enum PairedDeviceRole {
    #[default]
    Companion,
    Desktop,
    Host,
}

impl PairedDeviceRole {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Companion => "companion",
            Self::Desktop => "desktop",
            Self::Host => "host",
        }
    }

    pub fn from_db_str(raw: &str) -> Option<Self> {
        match raw {
            "companion" => Some(Self::Companion),
            "desktop" => Some(Self::Desktop),
            "host" => Some(Self::Host),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct PairedDeviceRecord {
    pub id: String,
    pub name: String,
    pub platform: String,
    pub role: PairedDeviceRole,
    #[specta(type = Number)]
    pub created_at_ms: i64,
    #[specta(type = Option<Number>)]
    pub last_seen_ms: Option<i64>,
    #[specta(type = Option<Number>)]
    pub revoked_at_ms: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewPairedDeviceInput {
    pub id: Option<String>,
    pub name: String,
    pub platform: String,
    pub role: PairedDeviceRole,
    pub token_hash: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct SyncDeviceStateRecord {
    pub device_id: String,
    pub device_name: String,
    pub vault_id: Option<String>,
    pub protocol_version: u32,
    #[specta(type = Number)]
    pub hlc_last_ms: i64,
    pub hlc_last_counter: u32,
    #[specta(type = Number)]
    pub last_pushed_seq: i64,
    #[specta(type = Option<Number>)]
    pub last_sync_at_ms: Option<i64>,
    #[specta(type = Number)]
    pub created_at_ms: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct DeviceProjectRootsRecord {
    pub project_id: String,
    pub device_id: String,
    pub roots: Vec<String>,
    #[specta(type = Number)]
    pub updated_at_ms: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PortableMessageRecord {
    pub msg_uuid: String,
    pub parent_msg_uuid: Option<String>,
    pub origin_device_id: String,
    pub hlc: String,
    pub session_id: String,
    pub seq: u32,
    pub role: String,
    pub json: String,
    pub search_text: String,
    pub created_at_ms: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncOutboxRecord {
    pub local_seq: i64,
    pub op_id: String,
    pub hlc: String,
    pub entity_type: String,
    pub entity_id: String,
    pub op_kind: String,
    pub payload_json: String,
    pub segment_id: Option<String>,
    pub created_at_ms: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncAppliedSegmentRecord {
    pub origin_device_id: String,
    pub segment_seq: i64,
    pub blake3_hash: String,
    pub applied_at_ms: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncTombstoneRecord {
    pub entity_type: String,
    pub entity_id: String,
    pub deleted_hlc: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncedProjectPayload {
    pub id: String,
    pub name: String,
    pub kind: ProjectKind,
    pub archived: bool,
    pub pinned: bool,
    pub default_route: Option<ProjectDefaultRoute>,
    pub created_at_ms: i64,
    pub updated_at_ms: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncedSessionPayload {
    pub id: String,
    pub project_id: String,
    pub parent_session_id: Option<String>,
    pub fork_from_seq: Option<u32>,
    pub title: String,
    pub agent_name: Option<String>,
    pub system_prompt_override: Option<String>,
    pub model_provider: Option<String>,
    pub model_id: Option<String>,
    pub credential_kind: Option<String>,
    pub reasoning_effort: Option<String>,
    pub compact_window_start: u32,
    pub compact_recap_json: Option<String>,
    pub archivist_cursor: u32,
    pub pinned: bool,
    pub archived: bool,
    pub marked_unread: bool,
    pub sort_order: Option<i64>,
    #[serde(default)]
    pub execution_device_id: Option<String>,
    #[serde(default)]
    pub execution_ssh_host: Option<String>,
    #[serde(default)]
    pub isolation_mode: WorkspaceIsolationMode,
    pub created_at_ms: i64,
    pub updated_at_ms: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncedReviewProposalPayload {
    pub id: String,
    pub kind: ReviewProposalKind,
    pub scope: String,
    pub project_id: Option<String>,
    pub logical_target: String,
    pub title: String,
    pub proposed_content: String,
    pub status: ReviewProposalStatus,
    pub created_at_ms: i64,
    pub resolved_at_ms: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SyncMessageApplyOutcome {
    Appended(usize),
    NoOp,
    Diverged {
        common_prefix_len: usize,
        local_tip_hlc: String,
        remote_first_hlc: String,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct McpAppViewRecord {
    pub id: String,
    pub session_id: String,
    pub project_id: String,
    pub tool_call_id: String,
    pub source_kind: String,
    pub server_key: String,
    pub connector_id: Option<String>,
    pub account_id: Option<String>,
    pub tool_name: String,
    pub resource_uri: String,
    pub title: String,
    pub html_sha256: String,
    pub input_json: String,
    pub result_json: String,
    pub csp_json: String,
    pub permissions_json: String,
    pub prefers_border: bool,
    pub is_error: bool,
    pub created_at_ms: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpsertMcpAppViewInput {
    pub id: Option<String>,
    pub session_id: String,
    pub project_id: String,
    pub tool_call_id: String,
    pub source_kind: String,
    pub server_key: String,
    pub connector_id: Option<String>,
    pub account_id: Option<String>,
    pub tool_name: String,
    pub resource_uri: String,
    pub title: String,
    pub html_sha256: String,
    pub input_json: String,
    pub result_json: String,
    pub csp_json: String,
    pub permissions_json: String,
    pub prefers_border: bool,
    pub is_error: bool,
}
