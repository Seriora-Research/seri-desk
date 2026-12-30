use serde::{Deserialize, Serialize};
use seri_storage::models::{
    PlanRecord, PortableMessageRecord, SyncedProjectPayload, SyncedReviewProposalPayload,
    SyncedSessionPayload, TreeBlueprint,
};
use specta_typescript::Number;

pub const SYNC_PROTOCOL_VERSION: u32 = 1;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncSegmentEnvelope {
    pub protocol_version: u32,
    pub vault_id: String,
    pub origin_device_id: String,
    pub origin_device_name: String,
    pub segment_seq: i64,
    pub created_at_ms: i64,
    #[serde(default)]
    pub ops: Vec<SyncOp>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "kebab-case")]
pub enum SyncOp {
    UpsertProject {
        hlc: String,
        project: SyncedProjectPayload,
    },
    DeleteProject {
        hlc: String,
        #[serde(rename = "projectId")]
        project_id: String,
    },
    UpsertSession {
        hlc: String,
        session: SyncedSessionPayload,
    },
    DeleteSession {
        hlc: String,
        #[serde(rename = "sessionId")]
        session_id: String,
    },
    SyncSessionMessages {
        hlc: String,
        #[serde(rename = "sessionId")]
        session_id: String,
        #[serde(rename = "originDeviceName")]
        origin_device_name: String,
        messages: Vec<PortableMessageRecord>,
    },
    ArtifactRef {
        hlc: String,
        #[serde(rename = "sessionId")]
        session_id: String,
        sha256: String,
        mime: String,
        bytes: i64,
    },
    UpsertPlan {
        hlc: String,
        plan: PlanRecord,
    },
    UpsertTreeBlueprint {
        hlc: String,
        blueprint: TreeBlueprint,
    },
    UpsertMemory {
        hlc: String,
        #[serde(rename = "scopeKey")]
        scope_key: String,
        #[serde(rename = "projectId")]
        project_id: Option<String>,
        content: String,
    },
    UpsertPolicy {
        hlc: String,
        tier: String,
        version: u32,
        content: String,
        note: Option<String>,
        active: bool,
    },
    UpsertGlobalSkill {
        hlc: String,
        #[serde(rename = "skillName")]
        skill_name: String,
        content: String,
    },
    UpsertReviewProposal {
        hlc: String,
        proposal: SyncedReviewProposalPayload,
    },
    ScheduleOwner {
        hlc: String,
        #[serde(rename = "scheduleId")]
        schedule_id: String,
        #[serde(rename = "ownerDeviceId")]
        owner_device_id: Option<String>,
    },
    ConnectorOwner {
        hlc: String,
        #[serde(rename = "accountId")]
        account_id: String,
        #[serde(rename = "ownerDeviceId")]
        owner_device_id: Option<String>,
    },
    #[serde(other)]
    Unknown,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct SyncRunReport {
    pub pushed_segment: bool,
    pub pushed_ops: u32,
    pub pushed_blobs: u32,
    pub pulled_segments: u32,
    pub applied_ops: u32,
    pub pulled_blobs: u32,
    pub auto_forked_sessions: u32,
    pub policy_conflicts_staged: u32,
    #[specta(type = Number)]
    pub synced_at_ms: i64,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "kebab-case")]
pub enum SyncTransportKind {
    #[default]
    None,
    Folder,
    GoogleDrive,
    S3,
    WebDav,
    IrohPeer,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct SyncStatusView {
    pub configured: bool,
    pub device_id: String,
    pub device_name: String,
    pub vault_id: Option<String>,
    pub transport_kind: SyncTransportKind,
    pub transport_label: Option<String>,
    #[specta(type = Option<Number>)]
    pub last_sync_at_ms: Option<i64>,
    pub last_error: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct InitSyncVaultResult {
    pub vault_id: String,
    pub recovery_code: String,
    pub device_id: String,
}
