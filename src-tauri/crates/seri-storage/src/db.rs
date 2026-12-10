use std::collections::{BTreeMap, HashSet};
use std::fmt;
use std::path::Path;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{SystemTime, UNIX_EPOCH};

use rusqlite::{params, Connection, OptionalExtension, Row};
use serde_json::Value;
use url::Url;
use uuid::Uuid;

use crate::error::StorageError;
use crate::models::{
    ArtifactRecord, CatalogCacheEntry, CheckpointEntryRecord, CheckpointEntryState, CheckpointKind,
    CheckpointRecord, CreateCredentialAccountInput, CreateLocalEndpointInput, CreatePlanInput,
    CreateProjectInput, CreateScheduleInput, CreateSessionInput, CredentialAccountKind,
    CredentialAccountRecord, DbIntegrityReport, HooksTrustRecord, LocalEndpointRecord,
    LocalModelOverrideRecord, LocalPreset, McpTrustRecord, MessageSearchHit, NewCheckpointInput,
    NewPolicyVersionInput, NewReviewProposalInput, NewScheduleRunInput, NewTrajectoryEventInput,
    PlanRecord, PlanStatus, PluginStateRecord, PolicyVersionRecord, Project, ProjectKind,
    ReviewProposalKind, ReviewProposalRecord, ReviewProposalStatus, ScheduleCadenceKind,
    SchedulePhase, ScheduleRecord, ScheduleRunRecord, ScheduleRunStatus, ScheduleRuntimeState,
    ScrubReport, SessionCompactState, SessionSummary, StoredMessage, TrajectoryCompactionRecord,
    TrajectoryEventRecord, TrajectoryStats, TrajectoryTierCount, UncompactedSessionCandidate,
    UpdateLocalEndpointInput, UpdateProjectInput, UpdateScheduleInput, UpdateScheduleRunInput,
    UpsertHooksTrustInput, UpsertLocalModelOverrideInput, UpsertMcpTrustInput,
    UpsertPluginStateInput, UpsertTrajectoryCompactionInput, GENERAL_PROJECT_ID,
};
use crate::redact::{redact_json, redact_text, SecretKind};
use crate::secrets::SecretId;

const LATEST_SCHEMA_VERSION: i64 = 9;
pub const DEFAULT_KEEP_CHECKPOINT_SESSIONS: usize = 30;
const BUSY_TIMEOUT_MS: i64 = 5_000;
const DEFAULT_SEARCH_LIMIT: u32 = 20;
const MAX_SEARCH_LIMIT: u32 = 200;
const DEFAULT_SESSION_TITLE: &str = "New session";
pub const MAX_CREDENTIAL_LABEL_CHARS: usize = 80;

const MIGRATION_V1_SQL: &str = r#"
CREATE TABLE IF NOT EXISTS projects (
    id TEXT PRIMARY KEY NOT NULL,
    name TEXT NOT NULL,
    kind TEXT NOT NULL CHECK (kind IN ('general', 'workspace')),
    roots_json TEXT NOT NULL DEFAULT '[]',
    settings_json TEXT NOT NULL DEFAULT '{}',
    archived INTEGER NOT NULL DEFAULT 0,
    created_at_ms INTEGER NOT NULL,
    updated_at_ms INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS sessions (
    id TEXT PRIMARY KEY NOT NULL,
    project_id TEXT NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
    parent_session_id TEXT REFERENCES sessions(id) ON DELETE SET NULL,
    fork_from_seq INTEGER,
    title TEXT NOT NULL,
    model_provider TEXT,
    model_id TEXT,
    credential_kind TEXT,
    reasoning_effort TEXT,
    compact_window_start INTEGER NOT NULL DEFAULT 0,
    compact_recap_json TEXT,
    archivist_cursor INTEGER NOT NULL DEFAULT 0,
    created_at_ms INTEGER NOT NULL,
    updated_at_ms INTEGER NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_sessions_project_updated
    ON sessions(project_id, updated_at_ms DESC, created_at_ms DESC);

CREATE TABLE IF NOT EXISTS messages (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    session_id TEXT NOT NULL REFERENCES sessions(id) ON DELETE CASCADE,
    seq INTEGER NOT NULL,
    role TEXT NOT NULL,
    json TEXT NOT NULL,
    search_text TEXT NOT NULL DEFAULT '',
    created_at_ms INTEGER NOT NULL,
    UNIQUE(session_id, seq)
);

CREATE INDEX IF NOT EXISTS idx_messages_session_seq
    ON messages(session_id, seq ASC);

CREATE VIRTUAL TABLE IF NOT EXISTS messages_fts USING fts5(
    search_text,
    content='messages',
    content_rowid='id',
    tokenize='unicode61'
);

CREATE TRIGGER IF NOT EXISTS messages_ai AFTER INSERT ON messages BEGIN
    INSERT INTO messages_fts(rowid, search_text) VALUES (new.id, new.search_text);
END;

CREATE TRIGGER IF NOT EXISTS messages_ad AFTER DELETE ON messages BEGIN
    INSERT INTO messages_fts(messages_fts, rowid, search_text)
    VALUES ('delete', old.id, old.search_text);
END;

CREATE TRIGGER IF NOT EXISTS messages_au AFTER UPDATE OF search_text ON messages BEGIN
    INSERT INTO messages_fts(messages_fts, rowid, search_text)
    VALUES ('delete', old.id, old.search_text);
    INSERT INTO messages_fts(rowid, search_text) VALUES (new.id, new.search_text);
END;

CREATE TABLE IF NOT EXISTS app_settings (
    key TEXT PRIMARY KEY NOT NULL,
    value_json TEXT NOT NULL,
    updated_at_ms INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS artifacts (
    id TEXT PRIMARY KEY NOT NULL,
    session_id TEXT NOT NULL REFERENCES sessions(id) ON DELETE CASCADE,
    sha256 TEXT NOT NULL,
    mime TEXT NOT NULL,
    bytes INTEGER NOT NULL,
    rel_path TEXT NOT NULL,
    created_at_ms INTEGER NOT NULL,
    UNIQUE(session_id, sha256)
);

CREATE INDEX IF NOT EXISTS idx_artifacts_session
    ON artifacts(session_id);
"#;

const MIGRATION_V2_SQL: &str = r#"
CREATE TABLE IF NOT EXISTS provider_catalog_cache (
    source TEXT PRIMARY KEY NOT NULL,
    etag TEXT,
    payload_json TEXT NOT NULL,
    fetched_at_ms INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS local_endpoints (
    id TEXT PRIMARY KEY NOT NULL,
    name TEXT NOT NULL,
    preset TEXT NOT NULL,
    base_url TEXT NOT NULL,
    enabled INTEGER NOT NULL DEFAULT 1,
    created_at_ms INTEGER NOT NULL,
    updated_at_ms INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS local_model_overrides (
    endpoint_id TEXT NOT NULL,
    model_id TEXT NOT NULL,
    context_window INTEGER,
    max_output_tokens INTEGER,
    supports_tool_calling INTEGER,
    supports_vision INTEGER,
    reasoning_wire_format TEXT,
    updated_at_ms INTEGER NOT NULL,
    PRIMARY KEY (endpoint_id, model_id),
    FOREIGN KEY (endpoint_id) REFERENCES local_endpoints(id) ON DELETE CASCADE
);
"#;

const MIGRATION_V3_SQL: &str = r#"
CREATE TABLE IF NOT EXISTS checkpoints (
    id TEXT PRIMARY KEY NOT NULL,
    session_id TEXT NOT NULL,
    project_id TEXT NOT NULL,
    seq INTEGER NOT NULL,
    kind TEXT NOT NULL CHECK (kind IN ('mutation', 'pre-undo', 'barrier')),
    tool_name TEXT NOT NULL,
    summary TEXT NOT NULL,
    created_at_ms INTEGER NOT NULL,
    FOREIGN KEY (session_id) REFERENCES sessions(id) ON DELETE CASCADE
);

CREATE UNIQUE INDEX IF NOT EXISTS idx_checkpoints_session_seq
    ON checkpoints(session_id, seq);

CREATE INDEX IF NOT EXISTS idx_checkpoints_project_session
    ON checkpoints(project_id, session_id);

CREATE TABLE IF NOT EXISTS checkpoint_entries (
    checkpoint_id TEXT NOT NULL,
    path TEXT NOT NULL,
    state TEXT NOT NULL CHECK (state IN ('present', 'absent')),
    blake3_hash TEXT,
    bytes INTEGER,
    PRIMARY KEY (checkpoint_id, path),
    FOREIGN KEY (checkpoint_id) REFERENCES checkpoints(id) ON DELETE CASCADE
);

CREATE INDEX IF NOT EXISTS idx_checkpoint_entries_hash
    ON checkpoint_entries(blake3_hash)
    WHERE blake3_hash IS NOT NULL;

CREATE TABLE IF NOT EXISTS write_ledger (
    session_id TEXT NOT NULL,
    path TEXT NOT NULL,
    blake3_hash TEXT NOT NULL,
    recorded_at_ms INTEGER NOT NULL,
    PRIMARY KEY (session_id, path, blake3_hash),
    FOREIGN KEY (session_id) REFERENCES sessions(id) ON DELETE CASCADE
);

CREATE INDEX IF NOT EXISTS idx_write_ledger_session_recorded
    ON write_ledger(session_id, recorded_at_ms);
"#;

const MIGRATION_V4_SQL: &str = r#"
CREATE TABLE IF NOT EXISTS plans (
    id TEXT PRIMARY KEY NOT NULL,
    session_id TEXT NOT NULL,
    project_id TEXT NOT NULL,
    title TEXT NOT NULL,
    markdown TEXT NOT NULL,
    status TEXT NOT NULL CHECK (status IN ('pending', 'approved', 'declined', 'superseded')),
    feedback TEXT,
    created_at_ms INTEGER NOT NULL,
    updated_at_ms INTEGER NOT NULL,
    FOREIGN KEY (session_id) REFERENCES sessions(id) ON DELETE CASCADE
);

CREATE INDEX IF NOT EXISTS idx_plans_session_created
    ON plans(session_id, created_at_ms ASC);

CREATE INDEX IF NOT EXISTS idx_plans_project_session
    ON plans(project_id, session_id);

CREATE TABLE IF NOT EXISTS review_proposals (
    id TEXT PRIMARY KEY NOT NULL,
    kind TEXT NOT NULL CHECK (kind IN ('memory', 'skill')),
    scope TEXT NOT NULL,
    project_id TEXT,
    target_path TEXT NOT NULL,
    title TEXT NOT NULL,
    proposed_content TEXT NOT NULL,
    base_sha256 TEXT,
    status TEXT NOT NULL CHECK (status IN ('pending', 'approved', 'rejected')),
    created_at_ms INTEGER NOT NULL,
    resolved_at_ms INTEGER
);

CREATE INDEX IF NOT EXISTS idx_review_proposals_status
    ON review_proposals(status, created_at_ms DESC);

CREATE TABLE IF NOT EXISTS plugins_state (
    plugin_id TEXT NOT NULL,
    scope_key TEXT NOT NULL,
    enabled INTEGER NOT NULL DEFAULT 1,
    install_path TEXT NOT NULL,
    source_url TEXT,
    trusted_digest TEXT,
    updated_at_ms INTEGER NOT NULL,
    PRIMARY KEY (plugin_id, scope_key)
);

CREATE TABLE IF NOT EXISTS mcp_trust (
    server_key TEXT PRIMARY KEY NOT NULL,
    server_identity TEXT NOT NULL,
    transport TEXT NOT NULL,
    approved_stdio INTEGER NOT NULL DEFAULT 0,
    tool_fingerprints_json TEXT NOT NULL,
    catalog_json TEXT,
    updated_at_ms INTEGER NOT NULL
);
"#;

const MIGRATION_V5_SQL: &str = r#"
CREATE TABLE IF NOT EXISTS schedules (
    id TEXT PRIMARY KEY NOT NULL,
    project_id TEXT NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
    name TEXT NOT NULL,
    prompt TEXT NOT NULL,
    cadence_kind TEXT NOT NULL CHECK (cadence_kind IN ('once', 'interval', 'cron')),
    cadence_value TEXT NOT NULL,
    timezone TEXT NOT NULL DEFAULT 'local',
    allow_web_tools INTEGER NOT NULL DEFAULT 0,
    retention_days INTEGER NOT NULL DEFAULT 30,
    max_duration_seconds INTEGER NOT NULL DEFAULT 300,
    enabled INTEGER NOT NULL DEFAULT 1,
    phase TEXT NOT NULL DEFAULT 'idle' CHECK (phase IN ('idle', 'claimed', 'firing')),
    next_run_at_ms INTEGER,
    last_run_at_ms INTEGER,
    consecutive_failures INTEGER NOT NULL DEFAULT 0,
    backoff_until_ms INTEGER,
    pause_reason TEXT,
    created_at_ms INTEGER NOT NULL,
    updated_at_ms INTEGER NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_schedules_project_created
    ON schedules(project_id, created_at_ms DESC);

CREATE INDEX IF NOT EXISTS idx_schedules_due
    ON schedules(enabled, phase, next_run_at_ms);

CREATE TABLE IF NOT EXISTS schedule_runs (
    id TEXT PRIMARY KEY NOT NULL,
    schedule_id TEXT NOT NULL REFERENCES schedules(id) ON DELETE CASCADE,
    project_id TEXT NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
    session_id TEXT,
    status TEXT NOT NULL CHECK (status IN ('claimed', 'running', 'ok', 'timed-out', 'failed', 'paused')),
    started_at_ms INTEGER NOT NULL,
    finished_at_ms INTEGER,
    summary TEXT,
    error TEXT,
    created_at_ms INTEGER NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_schedule_runs_schedule_started
    ON schedule_runs(schedule_id, started_at_ms DESC);

CREATE INDEX IF NOT EXISTS idx_schedule_runs_status
    ON schedule_runs(status);

CREATE TABLE IF NOT EXISTS hooks_trust (
    project_id TEXT NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
    dir_path TEXT NOT NULL,
    sha256_manifest_json TEXT NOT NULL,
    aggregate_sha256 TEXT NOT NULL,
    approved_at_ms INTEGER NOT NULL,
    PRIMARY KEY (project_id, dir_path)
);
"#;

const MIGRATION_V6_SQL: &str = r#"
CREATE TABLE IF NOT EXISTS credential_accounts (
    id TEXT PRIMARY KEY NOT NULL,
    kind TEXT NOT NULL CHECK (kind IN ('api-key', 'oauth-sub')),
    provider_id TEXT NOT NULL,
    label TEXT NOT NULL,
    secret_id TEXT NOT NULL UNIQUE,
    masked_hint TEXT,
    is_default INTEGER NOT NULL DEFAULT 0,
    created_at_ms INTEGER NOT NULL,
    updated_at_ms INTEGER NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_credential_accounts_kind_provider
    ON credential_accounts(kind, provider_id, is_default DESC, created_at_ms ASC);
"#;

const MIGRATION_V7_SQL: &str = r#"
CREATE TABLE IF NOT EXISTS trajectory_events (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    v INTEGER NOT NULL DEFAULT 1,
    session_id TEXT NOT NULL REFERENCES sessions(id) ON DELETE CASCADE,
    project_id TEXT NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
    seq INTEGER NOT NULL,
    kind TEXT NOT NULL,
    actor TEXT NOT NULL DEFAULT 'parent',
    provider_id TEXT,
    model_id TEXT,
    model_tier TEXT,
    credential_kind TEXT,
    payload_json TEXT NOT NULL DEFAULT '{}',
    created_at_ms INTEGER NOT NULL,
    UNIQUE(session_id, seq)
);

CREATE INDEX IF NOT EXISTS idx_trajectory_events_session_seq
    ON trajectory_events(session_id, seq ASC);

CREATE INDEX IF NOT EXISTS idx_trajectory_events_tier_created
    ON trajectory_events(model_tier, created_at_ms DESC);

CREATE INDEX IF NOT EXISTS idx_trajectory_events_project_created
    ON trajectory_events(project_id, created_at_ms DESC);

CREATE INDEX IF NOT EXISTS idx_trajectory_events_created
    ON trajectory_events(created_at_ms ASC);
"#;

const MIGRATION_V8_SQL: &str = r#"
CREATE TABLE IF NOT EXISTS trajectory_compactions (
    session_id TEXT PRIMARY KEY NOT NULL REFERENCES sessions(id) ON DELETE CASCADE,
    project_id TEXT NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
    schema_version INTEGER NOT NULL DEFAULT 1,
    last_event_seq INTEGER NOT NULL,
    primary_model_id TEXT,
    primary_provider_id TEXT,
    effective_tier TEXT NOT NULL,
    tier_mixed INTEGER NOT NULL DEFAULT 0,
    metrics_json TEXT NOT NULL,
    narrative_json TEXT NOT NULL,
    created_at_ms INTEGER NOT NULL,
    updated_at_ms INTEGER NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_trajectory_compactions_tier_updated
    ON trajectory_compactions(effective_tier, updated_at_ms DESC);

CREATE INDEX IF NOT EXISTS idx_trajectory_compactions_project_updated
    ON trajectory_compactions(project_id, updated_at_ms DESC);
"#;

const MIGRATION_V9_SQL: &str = r#"
CREATE TABLE review_proposals_v9 (
    id TEXT PRIMARY KEY NOT NULL,
    kind TEXT NOT NULL CHECK (kind IN ('memory', 'skill', 'policy')),
    scope TEXT NOT NULL,
    project_id TEXT,
    target_path TEXT NOT NULL,
    title TEXT NOT NULL,
    proposed_content TEXT NOT NULL,
    base_sha256 TEXT,
    status TEXT NOT NULL CHECK (status IN ('pending', 'approved', 'rejected')),
    created_at_ms INTEGER NOT NULL,
    resolved_at_ms INTEGER
);

INSERT INTO review_proposals_v9 (
    id, kind, scope, project_id, target_path, title, proposed_content,
    base_sha256, status, created_at_ms, resolved_at_ms
)
SELECT
    id, kind, scope, project_id, target_path, title, proposed_content,
    base_sha256, status, created_at_ms, resolved_at_ms
FROM review_proposals;

DROP TABLE review_proposals;
ALTER TABLE review_proposals_v9 RENAME TO review_proposals;

CREATE INDEX IF NOT EXISTS idx_review_proposals_status
    ON review_proposals(status, created_at_ms DESC);

CREATE TABLE IF NOT EXISTS policy_versions (
    id TEXT PRIMARY KEY NOT NULL,
    tier TEXT NOT NULL,
    version INTEGER NOT NULL,
    sha256 TEXT NOT NULL,
    content TEXT NOT NULL,
    note TEXT,
    active INTEGER NOT NULL DEFAULT 0,
    promoted_at_ms INTEGER NOT NULL,
    UNIQUE(tier, version)
);

CREATE INDEX IF NOT EXISTS idx_policy_versions_tier_version
    ON policy_versions(tier, version DESC);
"#;

#[derive(Clone)]
pub struct Database {
    conn: Arc<Mutex<Connection>>,
    is_file_backed: bool,
}

impl fmt::Debug for Database {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Database")
            .field("is_file_backed", &self.is_file_backed)
            .finish_non_exhaustive()
    }
}

struct ExistingMessageRow {
    id: i64,
    seq: i64,
    role: String,
    json_str: String,
    search_text: String,
    created_at_ms: i64,
}

struct PreparedMessageRow {
    seq: i64,
    role: String,
    json_str: String,
    search_text: String,
    created_at_ms: i64,
}

struct PendingScrub {
    message_updates: Vec<(i64, String, String)>,
    recap_updates: Vec<(String, String)>,
    report: ScrubReport,
}

impl Database {
    pub fn open(path: &Path) -> Result<Self, StorageError> {
        if let Some(parent) = path.parent() {
            if !parent.as_os_str().is_empty() {
                std::fs::create_dir_all(parent)?;
            }
        }
        let conn = Connection::open(path)?;
        Self::initialize(conn, true)
    }

    pub fn open_in_memory() -> Result<Self, StorageError> {
        let conn = Connection::open_in_memory()?;
        Self::initialize(conn, false)
    }

    fn initialize(mut conn: Connection, is_file_backed: bool) -> Result<Self, StorageError> {
        if is_file_backed {
            let mode: String =
                conn.pragma_update_and_check(None, "journal_mode", "WAL", |row| row.get(0))?;
            if !mode.eq_ignore_ascii_case("wal") {
                return Err(StorageError::Migration(format!(
                    "expected SQLite WAL journal_mode, got '{mode}'"
                )));
            }
            conn.pragma_update(None, "synchronous", "NORMAL")?;
        }

        conn.pragma_update(None, "busy_timeout", BUSY_TIMEOUT_MS)?;
        conn.pragma_update(None, "foreign_keys", "ON")?;

        verify_fts5_available(&conn)?;
        run_migrations(&mut conn)?;
        verify_foreign_keys(&conn)?;
        ensure_general_project(&conn)?;

        Ok(Self {
            conn: Arc::new(Mutex::new(conn)),
            is_file_backed,
        })
    }

    fn lock(&self) -> Result<MutexGuard<'_, Connection>, StorageError> {
        self.conn
            .lock()
            .map_err(|_| StorageError::Io(std::io::Error::other("database mutex poisoned")))
    }

    pub fn list_projects(&self, include_archived: bool) -> Result<Vec<Project>, StorageError> {
        let conn = self.lock()?;
        let sql = if include_archived {
            "SELECT id, name, kind, roots_json, archived, created_at_ms, updated_at_ms
             FROM projects
             ORDER BY CASE WHEN kind = 'general' THEN 0 ELSE 1 END,
                      updated_at_ms DESC,
                      created_at_ms DESC"
        } else {
            "SELECT id, name, kind, roots_json, archived, created_at_ms, updated_at_ms
             FROM projects
             WHERE archived = 0
             ORDER BY CASE WHEN kind = 'general' THEN 0 ELSE 1 END,
                      updated_at_ms DESC,
                      created_at_ms DESC"
        };

        let mut stmt = conn.prepare(sql)?;
        let rows = stmt.query_map([], map_project_row)?;
        let mut projects = Vec::new();
        for row in rows {
            projects.push(row?);
        }
        Ok(projects)
    }

    pub fn get_project(&self, id: &str) -> Result<Option<Project>, StorageError> {
        let conn = self.lock()?;
        get_project_tx(&conn, id)
    }

    pub fn create_project(&self, input: CreateProjectInput) -> Result<Project, StorageError> {
        let name = validate_project_name(&input.name)?;
        let roots = normalize_roots(input.roots);
        let roots_json = serde_json::to_string(&roots)?;
        let id = Uuid::new_v4().to_string();
        let now = now_ms();

        let conn = self.lock()?;
        conn.execute(
            "INSERT INTO projects (id, name, kind, roots_json, settings_json, archived, created_at_ms, updated_at_ms)
             VALUES (?1, ?2, ?3, ?4, '{}', 0, ?5, ?5)",
            params![id, name, ProjectKind::Workspace.as_str(), roots_json, now],
        )?;

        Ok(Project {
            id,
            name,
            kind: ProjectKind::Workspace,
            roots,
            archived: false,
            created_at_ms: now,
            updated_at_ms: now,
        })
    }

    pub fn update_project(
        &self,
        id: &str,
        input: UpdateProjectInput,
    ) -> Result<Project, StorageError> {
        let conn = self.lock()?;
        let mut project = get_project_tx(&conn, id)?
            .ok_or_else(|| StorageError::NotFound(format!("project '{id}'")))?;

        if id == GENERAL_PROJECT_ID || project.kind == ProjectKind::General {
            if input.archived == Some(true) {
                return Err(StorageError::ProtectedResource(
                    "the default General project cannot be archived".to_string(),
                ));
            }
            if let Some(ref roots) = input.roots {
                if !normalize_roots(roots.clone()).is_empty() {
                    return Err(StorageError::ProtectedResource(
                        "the default General project cannot bind workspace roots".to_string(),
                    ));
                }
            }
        }

        if let Some(name) = input.name {
            project.name = validate_project_name(&name)?;
        }
        if let Some(roots) = input.roots {
            project.roots = normalize_roots(roots);
        }
        if let Some(archived) = input.archived {
            project.archived = archived;
        }
        project.updated_at_ms = now_ms();

        let roots_json = serde_json::to_string(&project.roots)?;
        conn.execute(
            "UPDATE projects
             SET name = ?1, roots_json = ?2, archived = ?3, updated_at_ms = ?4
             WHERE id = ?5",
            params![
                project.name,
                roots_json,
                i64::from(project.archived),
                project.updated_at_ms,
                project.id
            ],
        )?;

        Ok(project)
    }

    pub fn delete_project(&self, id: &str) -> Result<Vec<String>, StorageError> {
        if id == GENERAL_PROJECT_ID {
            return Err(StorageError::ProtectedResource(
                "the default General project cannot be deleted".to_string(),
            ));
        }

        let mut conn = self.lock()?;
        let tx = conn.transaction()?;

        let project = get_project_tx(&tx, id)?
            .ok_or_else(|| StorageError::NotFound(format!("project '{id}'")))?;
        if project.kind == ProjectKind::General {
            return Err(StorageError::ProtectedResource(
                "the default General project cannot be deleted".to_string(),
            ));
        }

        let session_ids: Vec<String> = {
            let mut stmt = tx.prepare("SELECT id FROM sessions WHERE project_id = ?1")?;
            let rows = stmt.query_map(params![id], |row| row.get::<_, String>(0))?;
            let mut ids = Vec::new();
            for row in rows {
                ids.push(row?);
            }
            ids
        };

        tx.execute("DELETE FROM projects WHERE id = ?1", params![id])?;
        tx.commit()?;

        Ok(session_ids)
    }

    pub fn list_sessions(&self, project_id: &str) -> Result<Vec<SessionSummary>, StorageError> {
        let conn = self.lock()?;
        let mut stmt = conn.prepare(
            "SELECT id, project_id, parent_session_id, fork_from_seq, title,
                    model_provider, model_id, credential_kind, reasoning_effort,
                    created_at_ms, updated_at_ms
             FROM sessions
             WHERE project_id = ?1
             ORDER BY updated_at_ms DESC, created_at_ms DESC",
        )?;
        let rows = stmt.query_map(params![project_id], map_session_row)?;
        let mut sessions = Vec::new();
        for row in rows {
            sessions.push(row?);
        }
        Ok(sessions)
    }

    pub fn get_session(&self, id: &str) -> Result<Option<SessionSummary>, StorageError> {
        let conn = self.lock()?;
        conn.query_row(
            "SELECT id, project_id, parent_session_id, fork_from_seq, title,
                    model_provider, model_id, credential_kind, reasoning_effort,
                    created_at_ms, updated_at_ms
             FROM sessions
             WHERE id = ?1",
            params![id],
            map_session_row,
        )
        .optional()
        .map_err(StorageError::from)
    }

    pub fn session_exists(&self, session_id: &str) -> Result<bool, StorageError> {
        let conn = self.lock()?;
        let exists: Option<i64> = conn
            .query_row(
                "SELECT 1 FROM sessions WHERE id = ?1",
                params![session_id],
                |row| row.get(0),
            )
            .optional()?;
        Ok(exists.is_some())
    }

    pub fn create_session(
        &self,
        input: CreateSessionInput,
    ) -> Result<SessionSummary, StorageError> {
        let conn = self.lock()?;
        if get_project_tx(&conn, &input.project_id)?.is_none() {
            return Err(StorageError::NotFound(format!(
                "project '{}'",
                input.project_id
            )));
        }

        let title = input
            .title
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .unwrap_or(DEFAULT_SESSION_TITLE)
            .to_string();
        let id = Uuid::new_v4().to_string();
        let now = now_ms();

        conn.execute(
            "INSERT INTO sessions (id, project_id, title, created_at_ms, updated_at_ms)
             VALUES (?1, ?2, ?3, ?4, ?4)",
            params![id, input.project_id, title, now],
        )?;

        Ok(SessionSummary {
            id,
            project_id: input.project_id,
            parent_session_id: None,
            fork_from_seq: None,
            title,
            model_provider: None,
            model_id: None,
            credential_kind: None,
            reasoning_effort: None,
            created_at_ms: now,
            updated_at_ms: now,
        })
    }

    pub fn delete_session(&self, id: &str) -> Result<bool, StorageError> {
        let conn = self.lock()?;
        let changed = conn.execute("DELETE FROM sessions WHERE id = ?1", params![id])?;
        Ok(changed > 0)
    }

    pub fn update_session_title(
        &self,
        session_id: &str,
        title: &str,
    ) -> Result<SessionSummary, StorageError> {
        let trimmed = title.trim();
        if trimmed.is_empty() {
            return Err(StorageError::InvalidInput(
                "session title must not be empty".to_string(),
            ));
        }

        let conn = self.lock()?;
        let changed = conn.execute(
            "UPDATE sessions SET title = ?1, updated_at_ms = ?2 WHERE id = ?3",
            params![trimmed, now_ms(), session_id],
        )?;
        if changed == 0 {
            return Err(StorageError::NotFound(format!("session '{session_id}'")));
        }

        get_session_tx(&conn, session_id)?
            .ok_or_else(|| StorageError::NotFound(format!("session '{session_id}'")))
    }

    pub fn update_session_route(
        &self,
        session_id: &str,
        provider_id: &str,
        model_id: &str,
        credential_kind: &str,
        reasoning_effort: Option<&str>,
    ) -> Result<SessionSummary, StorageError> {
        let provider_id = provider_id.trim();
        if provider_id.is_empty() {
            return Err(StorageError::InvalidInput(
                "session route provider_id must not be empty".to_string(),
            ));
        }
        let model_id = model_id.trim();
        if model_id.is_empty() {
            return Err(StorageError::InvalidInput(
                "session route model_id must not be empty".to_string(),
            ));
        }
        let credential_kind = credential_kind.trim();
        if credential_kind.is_empty() {
            return Err(StorageError::InvalidInput(
                "session route credential_kind must not be empty".to_string(),
            ));
        }
        let reasoning_effort = reasoning_effort
            .map(str::trim)
            .filter(|value| !value.is_empty());

        let conn = self.lock()?;
        let changed = conn.execute(
            "UPDATE sessions
             SET model_provider = ?1,
                 model_id = ?2,
                 credential_kind = ?3,
                 reasoning_effort = ?4,
                 updated_at_ms = ?5
             WHERE id = ?6",
            params![
                provider_id,
                model_id,
                credential_kind,
                reasoning_effort,
                now_ms(),
                session_id
            ],
        )?;
        if changed == 0 {
            return Err(StorageError::NotFound(format!("session '{session_id}'")));
        }

        get_session_tx(&conn, session_id)?
            .ok_or_else(|| StorageError::NotFound(format!("session '{session_id}'")))
    }

    pub fn fork_session(
        &self,
        source_session_id: &str,
        up_to_seq: i64,
        new_title: Option<String>,
    ) -> Result<SessionSummary, StorageError> {
        if up_to_seq < 0 {
            return Err(StorageError::InvalidInput(format!(
                "fork up_to_seq must be non-negative, got {up_to_seq}"
            )));
        }

        let mut conn = self.lock()?;
        let tx = conn.transaction()?;

        let source = get_session_tx(&tx, source_session_id)?
            .ok_or_else(|| StorageError::NotFound(format!("session '{source_session_id}'")))?;

        let (source_compact_start, source_compact_recap): (i64, Option<String>) = tx.query_row(
            "SELECT compact_window_start, compact_recap_json
             FROM sessions
             WHERE id = ?1",
            params![source_session_id],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )?;

        let copied_messages: Vec<(i64, String, String, String, i64)> = {
            let mut stmt = tx.prepare(
                "SELECT seq, role, json, search_text, created_at_ms
                 FROM messages
                 WHERE session_id = ?1 AND seq <= ?2
                 ORDER BY seq ASC",
            )?;
            let rows = stmt.query_map(params![source_session_id, up_to_seq], |row| {
                Ok((
                    row.get::<_, i64>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, String>(2)?,
                    row.get::<_, String>(3)?,
                    row.get::<_, i64>(4)?,
                ))
            })?;
            let mut out = Vec::new();
            for row in rows {
                out.push(row?);
            }
            out
        };

        let copied_count_i64 = i64::try_from(copied_messages.len()).unwrap_or(i64::MAX);
        let max_valid_window = up_to_seq.saturating_add(1).min(copied_count_i64);
        let (child_compact_start, child_compact_recap) = if source_compact_start > 0
            && source_compact_start <= max_valid_window
            && source_compact_recap.is_some()
        {
            let redacted = match source_compact_recap.as_deref() {
                Some(raw) => Some(redact_serialized_json(raw)?.0),
                None => None,
            };
            (source_compact_start, redacted)
        } else {
            (0i64, None)
        };

        let child_id = Uuid::new_v4().to_string();
        let now = now_ms();
        let child_title = new_title
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(ToOwned::to_owned)
            .unwrap_or_else(|| format!("{} (fork)", source.title));

        tx.execute(
            "INSERT INTO sessions (
                 id, project_id, parent_session_id, fork_from_seq, title,
                 model_provider, model_id, credential_kind, reasoning_effort,
                 compact_window_start, compact_recap_json, created_at_ms, updated_at_ms
             )
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?12)",
            params![
                child_id,
                source.project_id,
                source_session_id,
                up_to_seq,
                child_title,
                source.model_provider,
                source.model_id,
                source.credential_kind,
                source.reasoning_effort,
                child_compact_start,
                child_compact_recap,
                now
            ],
        )?;

        let mut referenced_shas = HashSet::new();
        if !copied_messages.is_empty() {
            let mut insert_msg = tx.prepare(
                "INSERT INTO messages (session_id, seq, role, json, search_text, created_at_ms)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            )?;
            for (seq, role, raw_json, raw_search, created_at_ms) in &copied_messages {
                let (redacted_json, _) = redact_serialized_json(raw_json)?;
                if let Ok(parsed) = serde_json::from_str::<Value>(&redacted_json) {
                    collect_artifact_shas(&parsed, &mut referenced_shas);
                }
                let redacted_search = redact_text(raw_search).text;
                insert_msg.execute(params![
                    child_id,
                    seq,
                    role,
                    redacted_json,
                    redacted_search,
                    created_at_ms
                ])?;
            }
        }

        if !referenced_shas.is_empty() {
            let source_artifacts: Vec<ArtifactRecord> = {
                let mut stmt = tx.prepare(
                    "SELECT id, session_id, sha256, mime, bytes, rel_path, created_at_ms
                     FROM artifacts
                     WHERE session_id = ?1",
                )?;
                let rows = stmt.query_map(params![source_session_id], map_artifact_row)?;
                let mut out = Vec::new();
                for row in rows {
                    out.push(row?);
                }
                out
            };

            let mut insert_art = tx.prepare(
                "INSERT OR IGNORE INTO artifacts (id, session_id, sha256, mime, bytes, rel_path, created_at_ms)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            )?;
            for art in source_artifacts {
                if !referenced_shas.contains(&art.sha256) {
                    continue;
                }
                let filename = art
                    .rel_path
                    .rsplit_once('/')
                    .map(|(_, file)| file)
                    .unwrap_or(&art.rel_path);
                let child_rel_path = format!("{child_id}/{filename}");
                insert_art.execute(params![
                    Uuid::new_v4().to_string(),
                    child_id,
                    art.sha256,
                    art.mime,
                    art.bytes,
                    child_rel_path,
                    now
                ])?;
            }
        }

        let created = get_session_tx(&tx, &child_id)?
            .ok_or_else(|| StorageError::NotFound(format!("session '{child_id}'")))?;
        tx.commit()?;

        Ok(created)
    }

    pub fn export_session_markdown(&self, session_id: &str) -> Result<String, StorageError> {
        let session = self
            .get_session(session_id)?
            .ok_or_else(|| StorageError::NotFound(format!("session '{session_id}'")))?;
        let messages = self.load_session_messages(session_id)?;
        Ok(render_session_markdown(&session, &messages))
    }

    pub fn load_session_compact_state(
        &self,
        session_id: &str,
    ) -> Result<SessionCompactState, StorageError> {
        let conn = self.lock()?;
        let row: Option<(i64, Option<String>)> = conn
            .query_row(
                "SELECT compact_window_start, compact_recap_json
                 FROM sessions
                 WHERE id = ?1",
                params![session_id],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .optional()?;
        let Some((raw_start, raw_recap)) = row else {
            return Err(StorageError::NotFound(format!("session '{session_id}'")));
        };
        let window_start = usize::try_from(raw_start).map_err(|_| {
            StorageError::InvalidInput(format!(
                "invalid compact_window_start {raw_start} for session '{session_id}'"
            ))
        })?;
        let recap_json = match raw_recap {
            Some(raw) => Some(serde_json::from_str(&raw)?),
            None => None,
        };
        Ok(SessionCompactState {
            window_start,
            recap_json,
        })
    }

    pub fn save_session_compact_state(
        &self,
        session_id: &str,
        window_start: usize,
        recap: Option<&Value>,
    ) -> Result<(), StorageError> {
        let window_start_i64 = i64::try_from(window_start).map_err(|_| {
            StorageError::InvalidInput(format!(
                "compact_window_start {window_start} exceeds SQLite integer range"
            ))
        })?;
        let redacted_json = serialize_redacted_recap(recap)?;
        let conn = self.lock()?;
        let changed = conn.execute(
            "UPDATE sessions
             SET compact_window_start = ?1, compact_recap_json = ?2, updated_at_ms = ?3
             WHERE id = ?4",
            params![window_start_i64, redacted_json, now_ms(), session_id],
        )?;
        if changed == 0 {
            return Err(StorageError::NotFound(format!("session '{session_id}'")));
        }
        Ok(())
    }

    pub fn set_session_compact_recap(
        &self,
        session_id: &str,
        recap: Option<&Value>,
    ) -> Result<(), StorageError> {
        let redacted_json = serialize_redacted_recap(recap)?;

        let conn = self.lock()?;
        let changed = conn.execute(
            "UPDATE sessions SET compact_recap_json = ?1, updated_at_ms = ?2 WHERE id = ?3",
            params![redacted_json, now_ms(), session_id],
        )?;
        if changed == 0 {
            return Err(StorageError::NotFound(format!("session '{session_id}'")));
        }
        Ok(())
    }

    pub fn load_session_messages(
        &self,
        session_id: &str,
    ) -> Result<Vec<StoredMessage>, StorageError> {
        let conn = self.lock()?;
        let mut stmt = conn.prepare(
            "SELECT seq, role, json, search_text, created_at_ms
             FROM messages
             WHERE session_id = ?1
             ORDER BY seq ASC",
        )?;
        let rows = stmt.query_map(params![session_id], |row| {
            let json_str: String = row.get(2)?;
            Ok((
                row.get::<_, i64>(0)?,
                row.get::<_, String>(1)?,
                json_str,
                row.get::<_, String>(3)?,
                row.get::<_, i64>(4)?,
            ))
        })?;

        let mut messages = Vec::new();
        for row in rows {
            let (seq, role, json_str, search_text, created_at_ms) = row?;
            let json: Value = serde_json::from_str(&json_str)?;
            messages.push(StoredMessage {
                seq,
                role,
                json,
                search_text,
                created_at_ms,
            });
        }
        Ok(messages)
    }

    pub fn replace_session_messages(
        &self,
        session_id: &str,
        messages: &[StoredMessage],
        withheld_tool_call_ids: &HashSet<String>,
    ) -> Result<(), StorageError> {
        let prepared = prepare_message_rows(messages, withheld_tool_call_ids)?;

        let mut conn = self.lock()?;
        let tx = conn.transaction()?;

        let changed = replace_session_messages_tx(&tx, session_id, &prepared)?;
        if changed {
            tx.execute(
                "UPDATE sessions SET updated_at_ms = ?1 WHERE id = ?2",
                params![now_ms(), session_id],
            )?;
        }

        tx.commit()?;
        Ok(())
    }

    pub fn save_session_turn_state(
        &self,
        session_id: &str,
        messages: &[StoredMessage],
        compact_window_start: usize,
        compact_recap: Option<&Value>,
        withheld_tool_call_ids: &HashSet<String>,
    ) -> Result<(), StorageError> {
        let window_start_i64 = i64::try_from(compact_window_start).map_err(|_| {
            StorageError::InvalidInput(format!(
                "compact_window_start {compact_window_start} exceeds SQLite integer range"
            ))
        })?;
        let prepared = prepare_message_rows(messages, withheld_tool_call_ids)?;
        let redacted_recap = serialize_redacted_recap(compact_recap)?;

        let mut conn = self.lock()?;
        let tx = conn.transaction()?;

        replace_session_messages_tx(&tx, session_id, &prepared)?;
        tx.execute(
            "UPDATE sessions
             SET compact_window_start = ?1, compact_recap_json = ?2, updated_at_ms = ?3
             WHERE id = ?4",
            params![window_start_i64, redacted_recap, now_ms(), session_id],
        )?;

        tx.commit()?;
        Ok(())
    }

    pub fn search_messages(
        &self,
        project_id: Option<&str>,
        query: &str,
        limit: u32,
    ) -> Result<Vec<MessageSearchHit>, StorageError> {
        let Some(fts_query) = build_fts5_query(query) else {
            return Ok(Vec::new());
        };
        let clamped_limit = if limit == 0 {
            DEFAULT_SEARCH_LIMIT
        } else {
            limit.min(MAX_SEARCH_LIMIT)
        };

        let conn = self.lock()?;
        let mut stmt = conn.prepare(
            "SELECT m.session_id,
                    s.project_id,
                    s.title,
                    m.seq,
                    snippet(messages_fts, 0, '[', ']', '...', 16) AS snippet,
                    m.created_at_ms
             FROM messages_fts
             JOIN messages m ON m.id = messages_fts.rowid
             JOIN sessions s ON s.id = m.session_id
             WHERE messages_fts MATCH ?1
               AND (?2 IS NULL OR s.project_id = ?2)
             ORDER BY bm25(messages_fts), m.created_at_ms DESC
             LIMIT ?3",
        )?;

        let rows = stmt.query_map(
            params![fts_query, project_id, i64::from(clamped_limit)],
            |row| {
                Ok(MessageSearchHit {
                    session_id: row.get(0)?,
                    project_id: row.get(1)?,
                    session_title: row.get(2)?,
                    seq: row.get(3)?,
                    snippet: row.get(4)?,
                    created_at_ms: row.get(5)?,
                })
            },
        )?;

        let mut hits = Vec::new();
        for row in rows {
            hits.push(row?);
        }
        Ok(hits)
    }

    pub fn get_setting(&self, key: &str) -> Result<Option<Value>, StorageError> {
        let conn = self.lock()?;
        let raw: Option<String> = conn
            .query_row(
                "SELECT value_json FROM app_settings WHERE key = ?1",
                params![key],
                |row| row.get(0),
            )
            .optional()?;
        match raw {
            Some(json) => Ok(Some(serde_json::from_str(&json)?)),
            None => Ok(None),
        }
    }

    pub fn set_setting(&self, key: &str, value: &Value) -> Result<(), StorageError> {
        let key = key.trim();
        if key.is_empty() {
            return Err(StorageError::InvalidInput(
                "setting key must not be empty".to_string(),
            ));
        }
        let value_json = serde_json::to_string(value)?;
        let conn = self.lock()?;
        conn.execute(
            "INSERT INTO app_settings (key, value_json, updated_at_ms)
             VALUES (?1, ?2, ?3)
             ON CONFLICT(key) DO UPDATE SET
                 value_json = excluded.value_json,
                 updated_at_ms = excluded.updated_at_ms",
            params![key, value_json, now_ms()],
        )?;
        Ok(())
    }

    pub fn delete_setting(&self, key: &str) -> Result<bool, StorageError> {
        let key = key.trim();
        if key.is_empty() {
            return Ok(false);
        }
        let conn = self.lock()?;
        let affected = conn.execute("DELETE FROM app_settings WHERE key = ?1", params![key])?;
        Ok(affected > 0)
    }

    pub fn scan_secrets(&self) -> Result<ScrubReport, StorageError> {
        let conn = self.lock()?;
        Ok(collect_pending_scrub(&conn)?.report)
    }

    pub fn check_integrity(&self) -> Result<DbIntegrityReport, StorageError> {
        let conn = self.lock()?;
        let mut foreign_key_errors = Vec::new();
        {
            let mut stmt = conn.prepare("PRAGMA foreign_key_check")?;
            let mut rows = stmt.query([])?;
            while let Some(row) = rows.next()? {
                let table: String = row.get(0)?;
                let rowid: i64 = row.get(1)?;
                let parent: String = row.get(2)?;
                foreign_key_errors.push(format!(
                    "table '{table}' rowid {rowid} references missing parent in '{parent}'"
                ));
            }
        }

        let (fts5_ok, fts5_error) = match conn.execute(
            "INSERT INTO messages_fts(messages_fts) VALUES('integrity-check')",
            [],
        ) {
            Ok(_) => (true, None),
            Err(err) => (false, Some(err.to_string())),
        };

        Ok(DbIntegrityReport {
            foreign_keys_ok: foreign_key_errors.is_empty(),
            foreign_key_errors,
            fts5_ok,
            fts5_error,
        })
    }

    pub fn vacuum_and_checkpoint(&self) -> Result<(), StorageError> {
        let conn = self.lock()?;
        if self.is_file_backed {
            conn.execute_batch("PRAGMA wal_checkpoint(TRUNCATE);")?;
        }
        conn.execute_batch("VACUUM;")?;
        if self.is_file_backed {
            conn.execute_batch("PRAGMA wal_checkpoint(TRUNCATE);")?;
        }
        Ok(())
    }

    pub fn scrub_secrets(&self) -> Result<ScrubReport, StorageError> {
        let mut conn = self.lock()?;
        let pending = collect_pending_scrub(&conn)?;

        if !pending.message_updates.is_empty() || !pending.recap_updates.is_empty() {
            let tx = conn.transaction()?;

            if !pending.message_updates.is_empty() {
                let mut stmt =
                    tx.prepare("UPDATE messages SET json = ?1, search_text = ?2 WHERE id = ?3")?;
                for (row_id, json_str, search_text) in &pending.message_updates {
                    stmt.execute(params![json_str, search_text, row_id])?;
                }
            }

            if !pending.recap_updates.is_empty() {
                let mut stmt =
                    tx.prepare("UPDATE sessions SET compact_recap_json = ?1 WHERE id = ?2")?;
                for (session_id, recap_json) in &pending.recap_updates {
                    stmt.execute(params![recap_json, session_id])?;
                }
            }

            tx.commit()?;
        }

        conn.execute_batch("VACUUM;")?;
        if self.is_file_backed {
            conn.execute_batch("PRAGMA wal_checkpoint(TRUNCATE);")?;
        }

        Ok(pending.report)
    }

    pub fn insert_or_get_artifact(
        &self,
        record: &ArtifactRecord,
    ) -> Result<ArtifactRecord, StorageError> {
        let mut conn = self.lock()?;
        let tx = conn.transaction()?;

        let exists: Option<i64> = tx
            .query_row(
                "SELECT 1 FROM sessions WHERE id = ?1",
                params![record.session_id],
                |row| row.get(0),
            )
            .optional()?;
        if exists.is_none() {
            return Err(StorageError::NotFound(format!(
                "session '{}'",
                record.session_id
            )));
        }

        tx.execute(
            "INSERT OR IGNORE INTO artifacts (id, session_id, sha256, mime, bytes, rel_path, created_at_ms)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![
                record.id,
                record.session_id,
                record.sha256,
                record.mime,
                record.bytes,
                record.rel_path,
                record.created_at_ms
            ],
        )?;

        let stored = tx.query_row(
            "SELECT id, session_id, sha256, mime, bytes, rel_path, created_at_ms
             FROM artifacts
             WHERE session_id = ?1 AND sha256 = ?2",
            params![record.session_id, record.sha256],
            map_artifact_row,
        )?;

        tx.commit()?;
        Ok(stored)
    }

    pub fn get_artifact(
        &self,
        session_id: &str,
        sha256: &str,
    ) -> Result<Option<ArtifactRecord>, StorageError> {
        let conn = self.lock()?;
        conn.query_row(
            "SELECT id, session_id, sha256, mime, bytes, rel_path, created_at_ms
             FROM artifacts
             WHERE session_id = ?1 AND sha256 = ?2",
            params![session_id, sha256],
            map_artifact_row,
        )
        .optional()
        .map_err(StorageError::from)
    }

    pub fn list_session_artifacts(
        &self,
        session_id: &str,
    ) -> Result<Vec<ArtifactRecord>, StorageError> {
        let conn = self.lock()?;
        let mut stmt = conn.prepare(
            "SELECT id, session_id, sha256, mime, bytes, rel_path, created_at_ms
             FROM artifacts
             WHERE session_id = ?1
             ORDER BY created_at_ms ASC, id ASC",
        )?;
        let rows = stmt.query_map(params![session_id], map_artifact_row)?;
        let mut records = Vec::new();
        for row in rows {
            records.push(row?);
        }
        Ok(records)
    }

    pub fn list_all_artifact_rel_paths(&self) -> Result<HashSet<String>, StorageError> {
        let conn = self.lock()?;
        let mut stmt = conn.prepare("SELECT rel_path FROM artifacts")?;
        let rows = stmt.query_map([], |row| row.get::<_, String>(0))?;
        let mut rel_paths = HashSet::new();
        for row in rows {
            rel_paths.insert(row?);
        }
        Ok(rel_paths)
    }

    pub fn get_catalog_cache(
        &self,
        source: &str,
    ) -> Result<Option<CatalogCacheEntry>, StorageError> {
        let source = source.trim();
        if source.is_empty() {
            return Err(StorageError::InvalidInput(
                "catalog cache source must not be empty".to_string(),
            ));
        }
        let conn = self.lock()?;
        conn.query_row(
            "SELECT source, etag, payload_json, fetched_at_ms
             FROM provider_catalog_cache
             WHERE source = ?1",
            params![source],
            |row| {
                Ok(CatalogCacheEntry {
                    source: row.get(0)?,
                    etag: row.get(1)?,
                    payload_json: row.get(2)?,
                    fetched_at_ms: row.get(3)?,
                })
            },
        )
        .optional()
        .map_err(StorageError::from)
    }

    pub fn put_catalog_cache(
        &self,
        source: &str,
        etag: Option<&str>,
        payload_json: &str,
        fetched_at_ms: i64,
    ) -> Result<(), StorageError> {
        let source = source.trim();
        if source.is_empty() {
            return Err(StorageError::InvalidInput(
                "catalog cache source must not be empty".to_string(),
            ));
        }
        let conn = self.lock()?;
        conn.execute(
            "INSERT INTO provider_catalog_cache (source, etag, payload_json, fetched_at_ms)
             VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT(source) DO UPDATE SET
                 etag = excluded.etag,
                 payload_json = excluded.payload_json,
                 fetched_at_ms = excluded.fetched_at_ms",
            params![source, etag, payload_json, fetched_at_ms],
        )?;
        Ok(())
    }

    pub fn touch_catalog_cache(
        &self,
        source: &str,
        etag: Option<&str>,
        fetched_at_ms: i64,
    ) -> Result<bool, StorageError> {
        let source = source.trim();
        if source.is_empty() {
            return Err(StorageError::InvalidInput(
                "catalog cache source must not be empty".to_string(),
            ));
        }
        let conn = self.lock()?;
        let updated = conn.execute(
            "UPDATE provider_catalog_cache
             SET etag = COALESCE(?2, etag),
                 fetched_at_ms = ?3
             WHERE source = ?1",
            params![source, etag, fetched_at_ms],
        )?;
        Ok(updated > 0)
    }

    pub fn list_local_endpoints(&self) -> Result<Vec<LocalEndpointRecord>, StorageError> {
        let conn = self.lock()?;
        let mut stmt = conn.prepare(
            "SELECT id, name, preset, base_url, enabled, created_at_ms, updated_at_ms
             FROM local_endpoints
             ORDER BY created_at_ms ASC, id ASC",
        )?;
        let rows = stmt.query_map([], map_local_endpoint_row)?;
        let mut endpoints = Vec::new();
        for row in rows {
            endpoints.push(row?);
        }
        Ok(endpoints)
    }

    pub fn get_local_endpoint(
        &self,
        id: &str,
    ) -> Result<Option<LocalEndpointRecord>, StorageError> {
        let conn = self.lock()?;
        get_local_endpoint_tx(&conn, id)
    }

    pub fn create_local_endpoint(
        &self,
        input: CreateLocalEndpointInput,
    ) -> Result<LocalEndpointRecord, StorageError> {
        let name = validate_local_endpoint_name(&input.name)?;
        let base_url = validate_local_endpoint_url(&input.base_url)?;
        let id = format!("local-{}-{}", input.preset.as_str(), Uuid::new_v4());
        let now = now_ms();

        let conn = self.lock()?;
        conn.execute(
            "INSERT INTO local_endpoints (id, name, preset, base_url, enabled, created_at_ms, updated_at_ms)
             VALUES (?1, ?2, ?3, ?4, 1, ?5, ?5)",
            params![id, name, input.preset.as_str(), base_url, now],
        )?;

        Ok(LocalEndpointRecord {
            id,
            name,
            preset: input.preset,
            base_url,
            enabled: true,
            created_at_ms: now,
            updated_at_ms: now,
        })
    }

    pub fn update_local_endpoint(
        &self,
        id: &str,
        input: UpdateLocalEndpointInput,
    ) -> Result<LocalEndpointRecord, StorageError> {
        let conn = self.lock()?;
        let mut endpoint = get_local_endpoint_tx(&conn, id)?
            .ok_or_else(|| StorageError::NotFound(format!("local endpoint '{id}'")))?;

        if let Some(name) = input.name {
            endpoint.name = validate_local_endpoint_name(&name)?;
        }
        if let Some(base_url) = input.base_url {
            endpoint.base_url = validate_local_endpoint_url(&base_url)?;
        }
        if let Some(enabled) = input.enabled {
            endpoint.enabled = enabled;
        }
        endpoint.updated_at_ms = now_ms();

        conn.execute(
            "UPDATE local_endpoints
             SET name = ?1, base_url = ?2, enabled = ?3, updated_at_ms = ?4
             WHERE id = ?5",
            params![
                endpoint.name,
                endpoint.base_url,
                i64::from(endpoint.enabled),
                endpoint.updated_at_ms,
                endpoint.id
            ],
        )?;

        Ok(endpoint)
    }

    pub fn delete_local_endpoint(&self, id: &str) -> Result<bool, StorageError> {
        let conn = self.lock()?;
        let changed = conn.execute("DELETE FROM local_endpoints WHERE id = ?1", params![id])?;
        Ok(changed > 0)
    }

    pub fn list_local_model_overrides(
        &self,
        endpoint_id: &str,
    ) -> Result<Vec<LocalModelOverrideRecord>, StorageError> {
        let conn = self.lock()?;
        let mut stmt = conn.prepare(
            "SELECT endpoint_id, model_id, context_window, max_output_tokens,
                    supports_tool_calling, supports_vision, reasoning_wire_format, updated_at_ms
             FROM local_model_overrides
             WHERE endpoint_id = ?1
             ORDER BY model_id ASC",
        )?;
        let rows = stmt.query_map(params![endpoint_id], map_local_model_override_row)?;
        let mut overrides = Vec::new();
        for row in rows {
            overrides.push(row?);
        }
        Ok(overrides)
    }

    pub fn upsert_local_model_override(
        &self,
        input: UpsertLocalModelOverrideInput,
    ) -> Result<LocalModelOverrideRecord, StorageError> {
        let model_id = input.model_id.trim();
        if model_id.is_empty() {
            return Err(StorageError::InvalidInput(
                "local model override model_id must not be empty".to_string(),
            ));
        }
        if input.context_window == Some(0) {
            return Err(StorageError::InvalidInput(
                "context_window must be greater than 0".to_string(),
            ));
        }
        if input.max_output_tokens == Some(0) {
            return Err(StorageError::InvalidInput(
                "max_output_tokens must be greater than 0".to_string(),
            ));
        }
        let reasoning_wire_format = input
            .reasoning_wire_format
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(ToOwned::to_owned);

        let conn = self.lock()?;
        if get_local_endpoint_tx(&conn, &input.endpoint_id)?.is_none() {
            return Err(StorageError::NotFound(format!(
                "local endpoint '{}'",
                input.endpoint_id
            )));
        }

        let now = now_ms();
        conn.execute(
            "INSERT INTO local_model_overrides (
                 endpoint_id, model_id, context_window, max_output_tokens,
                 supports_tool_calling, supports_vision, reasoning_wire_format, updated_at_ms
             )
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
             ON CONFLICT(endpoint_id, model_id) DO UPDATE SET
                 context_window = excluded.context_window,
                 max_output_tokens = excluded.max_output_tokens,
                 supports_tool_calling = excluded.supports_tool_calling,
                 supports_vision = excluded.supports_vision,
                 reasoning_wire_format = excluded.reasoning_wire_format,
                 updated_at_ms = excluded.updated_at_ms",
            params![
                input.endpoint_id,
                model_id,
                input.context_window.map(i64::from),
                input.max_output_tokens.map(i64::from),
                input.supports_tool_calling.map(i64::from),
                input.supports_vision.map(i64::from),
                reasoning_wire_format,
                now
            ],
        )?;

        Ok(LocalModelOverrideRecord {
            endpoint_id: input.endpoint_id,
            model_id: model_id.to_string(),
            context_window: input.context_window,
            max_output_tokens: input.max_output_tokens,
            supports_tool_calling: input.supports_tool_calling,
            supports_vision: input.supports_vision,
            reasoning_wire_format,
            updated_at_ms: now,
        })
    }

    pub fn delete_local_model_override(
        &self,
        endpoint_id: &str,
        model_id: &str,
    ) -> Result<bool, StorageError> {
        let conn = self.lock()?;
        let changed = conn.execute(
            "DELETE FROM local_model_overrides WHERE endpoint_id = ?1 AND model_id = ?2",
            params![endpoint_id, model_id],
        )?;
        Ok(changed > 0)
    }

    pub fn insert_checkpoint(
        &self,
        input: NewCheckpointInput,
    ) -> Result<CheckpointRecord, StorageError> {
        let session_id = input.session_id.trim();
        if session_id.is_empty() {
            return Err(StorageError::InvalidInput(
                "checkpoint session_id must not be empty".to_string(),
            ));
        }
        let project_id = input.project_id.trim();
        if project_id.is_empty() {
            return Err(StorageError::InvalidInput(
                "checkpoint project_id must not be empty".to_string(),
            ));
        }
        let tool_name = input.tool_name.trim();
        if tool_name.is_empty() {
            return Err(StorageError::InvalidInput(
                "checkpoint tool_name must not be empty".to_string(),
            ));
        }
        for entry in &input.entries {
            if entry.path.trim().is_empty() {
                return Err(StorageError::InvalidInput(
                    "checkpoint entry path must not be empty".to_string(),
                ));
            }
            match entry.state {
                CheckpointEntryState::Present => {
                    if entry
                        .blake3_hash
                        .as_deref()
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                        .is_none()
                    {
                        return Err(StorageError::InvalidInput(format!(
                            "present checkpoint entry '{}' requires blake3_hash",
                            entry.path
                        )));
                    }
                    if entry.bytes.is_some_and(|b| b < 0) {
                        return Err(StorageError::InvalidInput(format!(
                            "present checkpoint entry '{}' bytes must be non-negative",
                            entry.path
                        )));
                    }
                }
                CheckpointEntryState::Absent => {
                    if entry.blake3_hash.is_some() || entry.bytes.is_some() {
                        return Err(StorageError::InvalidInput(format!(
                            "absent checkpoint entry '{}' must not carry blake3_hash or bytes",
                            entry.path
                        )));
                    }
                }
            }
        }

        let mut conn = self.lock()?;
        let tx = conn.transaction()?;

        if get_session_tx(&tx, session_id)?.is_none() {
            return Err(StorageError::NotFound(format!("session '{session_id}'")));
        }

        let seq: i64 = tx.query_row(
            "SELECT COALESCE(MAX(seq), 0) + 1 FROM checkpoints WHERE session_id = ?1",
            params![session_id],
            |row| row.get(0),
        )?;
        let created_at_ms = next_checkpoint_timestamp_ms(&tx, session_id)?;
        let id = Uuid::new_v4().to_string();
        let summary = redact_text(&input.summary).text;

        tx.execute(
            "INSERT INTO checkpoints (id, session_id, project_id, seq, kind, tool_name, summary, created_at_ms)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            params![
                id,
                session_id,
                project_id,
                seq,
                input.kind.as_str(),
                tool_name,
                summary,
                created_at_ms,
            ],
        )?;

        {
            let mut stmt = tx.prepare(
                "INSERT OR REPLACE INTO checkpoint_entries (checkpoint_id, path, state, blake3_hash, bytes)
                 VALUES (?1, ?2, ?3, ?4, ?5)",
            )?;
            for entry in &input.entries {
                stmt.execute(params![
                    id,
                    entry.path,
                    entry.state.as_str(),
                    entry.blake3_hash,
                    entry.bytes,
                ])?;
            }
        }

        tx.commit()?;

        Ok(CheckpointRecord {
            id,
            session_id: session_id.to_string(),
            project_id: project_id.to_string(),
            seq,
            kind: input.kind,
            tool_name: tool_name.to_string(),
            summary,
            created_at_ms,
        })
    }

    pub fn list_checkpoints(
        &self,
        session_id: &str,
    ) -> Result<Vec<CheckpointRecord>, StorageError> {
        let conn = self.lock()?;
        let mut stmt = conn.prepare(
            "SELECT id, session_id, project_id, seq, kind, tool_name, summary, created_at_ms
             FROM checkpoints
             WHERE session_id = ?1
             ORDER BY seq ASC",
        )?;
        let rows = stmt.query_map(params![session_id], map_checkpoint_row)?;
        let mut records = Vec::new();
        for row in rows {
            records.push(row?);
        }
        Ok(records)
    }

    pub fn get_checkpoint(&self, id: &str) -> Result<Option<CheckpointRecord>, StorageError> {
        let conn = self.lock()?;
        conn.query_row(
            "SELECT id, session_id, project_id, seq, kind, tool_name, summary, created_at_ms
             FROM checkpoints
             WHERE id = ?1",
            params![id],
            map_checkpoint_row,
        )
        .optional()
        .map_err(StorageError::from)
    }

    pub fn get_checkpoint_entries(
        &self,
        checkpoint_id: &str,
    ) -> Result<Vec<CheckpointEntryRecord>, StorageError> {
        let conn = self.lock()?;
        let mut stmt = conn.prepare(
            "SELECT checkpoint_id, path, state, blake3_hash, bytes
             FROM checkpoint_entries
             WHERE checkpoint_id = ?1
             ORDER BY path ASC",
        )?;
        let rows = stmt.query_map(params![checkpoint_id], map_checkpoint_entry_row)?;
        let mut entries = Vec::new();
        for row in rows {
            entries.push(row?);
        }
        Ok(entries)
    }

    pub fn record_write_ledger(
        &self,
        session_id: &str,
        path: &str,
        blake3_hash: &str,
    ) -> Result<(), StorageError> {
        if session_id.trim().is_empty() || path.trim().is_empty() || blake3_hash.trim().is_empty() {
            return Err(StorageError::InvalidInput(
                "write_ledger session_id, path, and blake3_hash must not be empty".to_string(),
            ));
        }

        let mut conn = self.lock()?;
        let tx = conn.transaction()?;

        if get_session_tx(&tx, session_id)?.is_none() {
            return Err(StorageError::NotFound(format!("session '{session_id}'")));
        }

        let recorded_at_ms = next_checkpoint_timestamp_ms(&tx, session_id)?;
        tx.execute(
            "INSERT INTO write_ledger (session_id, path, blake3_hash, recorded_at_ms)
             VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT(session_id, path, blake3_hash) DO UPDATE SET
                 recorded_at_ms = excluded.recorded_at_ms",
            params![session_id, path, blake3_hash, recorded_at_ms],
        )?;
        tx.commit()?;
        Ok(())
    }

    pub fn is_hash_in_write_ledger(
        &self,
        session_id: &str,
        path: &str,
        blake3_hash: &str,
    ) -> Result<bool, StorageError> {
        let conn = self.lock()?;
        #[cfg(any(target_os = "windows", target_os = "macos"))]
        let sql = "SELECT 1 FROM write_ledger
                   WHERE session_id = ?1 AND LOWER(path) = LOWER(?2) AND blake3_hash = ?3
                   LIMIT 1";
        #[cfg(not(any(target_os = "windows", target_os = "macos")))]
        let sql = "SELECT 1 FROM write_ledger
                   WHERE session_id = ?1 AND path = ?2 AND blake3_hash = ?3
                   LIMIT 1";

        let found: Option<i64> = conn
            .query_row(sql, params![session_id, path, blake3_hash], |row| {
                row.get(0)
            })
            .optional()?;
        Ok(found.is_some())
    }

    pub fn list_ledger_paths_after(
        &self,
        session_id: &str,
        after_seq: i64,
    ) -> Result<Vec<String>, StorageError> {
        let conn = self.lock()?;
        let anchor_ms: Option<i64> = conn
            .query_row(
                "SELECT MAX(created_at_ms)
                 FROM checkpoints
                 WHERE session_id = ?1 AND seq <= ?2",
                params![session_id, after_seq],
                |row| row.get(0),
            )
            .optional()?
            .flatten();

        let mut paths = Vec::new();
        if let Some(ts) = anchor_ms {
            let mut stmt = conn.prepare(
                "SELECT DISTINCT path
                 FROM write_ledger
                 WHERE session_id = ?1 AND recorded_at_ms > ?2
                 ORDER BY path ASC",
            )?;
            let rows = stmt.query_map(params![session_id, ts], |row| row.get::<_, String>(0))?;
            for row in rows {
                paths.push(row?);
            }
        } else {
            let mut stmt = conn.prepare(
                "SELECT DISTINCT path
                 FROM write_ledger
                 WHERE session_id = ?1
                 ORDER BY path ASC",
            )?;
            let rows = stmt.query_map(params![session_id], |row| row.get::<_, String>(0))?;
            for row in rows {
                paths.push(row?);
            }
        }
        Ok(paths)
    }

    pub fn list_referenced_checkpoint_blobs(&self) -> Result<HashSet<String>, StorageError> {
        let conn = self.lock()?;
        let mut stmt = conn.prepare(
            "SELECT DISTINCT blake3_hash
             FROM checkpoint_entries
             WHERE blake3_hash IS NOT NULL AND blake3_hash != ''",
        )?;
        let rows = stmt.query_map([], |row| row.get::<_, String>(0))?;
        let mut hashes = HashSet::new();
        for row in rows {
            hashes.insert(row?);
        }
        Ok(hashes)
    }

    pub fn prune_old_checkpoints(
        &self,
        project_id: &str,
        keep_sessions: usize,
    ) -> Result<usize, StorageError> {
        let mut conn = self.lock()?;
        let tx = conn.transaction()?;

        let session_ids: Vec<String> = {
            let mut stmt = tx.prepare(
                "SELECT session_id
                 FROM checkpoints
                 WHERE project_id = ?1
                 GROUP BY session_id
                 ORDER BY MAX(created_at_ms) DESC, session_id ASC",
            )?;
            let rows = stmt.query_map(params![project_id], |row| row.get::<_, String>(0))?;
            let mut ids = Vec::new();
            for row in rows {
                ids.push(row?);
            }
            ids
        };

        if session_ids.len() <= keep_sessions {
            tx.commit()?;
            return Ok(0);
        }

        let mut deleted_checkpoints = 0usize;
        for stale_session in &session_ids[keep_sessions..] {
            deleted_checkpoints += tx.execute(
                "DELETE FROM checkpoints WHERE project_id = ?1 AND session_id = ?2",
                params![project_id, stale_session],
            )?;
            tx.execute(
                "DELETE FROM write_ledger WHERE session_id = ?1",
                params![stale_session],
            )?;
        }

        tx.commit()?;
        Ok(deleted_checkpoints)
    }

    pub fn insert_plan(&self, input: CreatePlanInput) -> Result<PlanRecord, StorageError> {
        let session_id = input.session_id.trim();
        if session_id.is_empty() {
            return Err(StorageError::InvalidInput(
                "plan session_id must not be empty".to_string(),
            ));
        }
        let project_id = input.project_id.trim();
        if project_id.is_empty() {
            return Err(StorageError::InvalidInput(
                "plan project_id must not be empty".to_string(),
            ));
        }
        let title = input.title.trim();
        if title.is_empty() {
            return Err(StorageError::InvalidInput(
                "plan title must not be empty".to_string(),
            ));
        }
        let markdown = input.markdown.trim();
        if markdown.is_empty() {
            return Err(StorageError::InvalidInput(
                "plan markdown must not be empty".to_string(),
            ));
        }

        let conn = self.lock()?;
        if get_session_tx(&conn, session_id)?.is_none() {
            return Err(StorageError::NotFound(format!("session '{session_id}'")));
        }

        let id = Uuid::new_v4().to_string();
        let redacted_title = redact_text(title).text;
        let redacted_markdown = redact_text(markdown).text;
        let now = now_ms();

        conn.execute(
            "INSERT INTO plans (
                 id, session_id, project_id, title, markdown, status, feedback,
                 created_at_ms, updated_at_ms
             )
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, NULL, ?7, ?7)",
            params![
                id,
                session_id,
                project_id,
                redacted_title,
                redacted_markdown,
                PlanStatus::Pending.as_str(),
                now
            ],
        )?;

        Ok(PlanRecord {
            id,
            session_id: session_id.to_string(),
            project_id: project_id.to_string(),
            title: redacted_title,
            markdown: redacted_markdown,
            status: PlanStatus::Pending,
            feedback: None,
            created_at_ms: now,
            updated_at_ms: now,
        })
    }

    pub fn get_plan(&self, plan_id: &str) -> Result<Option<PlanRecord>, StorageError> {
        let conn = self.lock()?;
        get_plan_tx(&conn, plan_id)
    }

    pub fn list_session_plans(&self, session_id: &str) -> Result<Vec<PlanRecord>, StorageError> {
        let conn = self.lock()?;
        let mut stmt = conn.prepare(
            "SELECT id, session_id, project_id, title, markdown, status, feedback,
                    created_at_ms, updated_at_ms
             FROM plans
             WHERE session_id = ?1
             ORDER BY created_at_ms ASC, rowid ASC",
        )?;
        let rows = stmt.query_map(params![session_id], map_plan_row)?;
        let mut plans = Vec::new();
        for row in rows {
            plans.push(row?);
        }
        Ok(plans)
    }

    pub fn update_plan_status(
        &self,
        plan_id: &str,
        status: PlanStatus,
        feedback: Option<&str>,
    ) -> Result<PlanRecord, StorageError> {
        let redacted_feedback = feedback
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(|value| redact_text(value).text);
        let now = now_ms();

        let conn = self.lock()?;
        let changed = conn.execute(
            "UPDATE plans
             SET status = ?1, feedback = ?2, updated_at_ms = ?3
             WHERE id = ?4",
            params![status.as_str(), redacted_feedback, now, plan_id],
        )?;
        if changed == 0 {
            return Err(StorageError::NotFound(format!("plan '{plan_id}'")));
        }

        get_plan_tx(&conn, plan_id)?
            .ok_or_else(|| StorageError::NotFound(format!("plan '{plan_id}'")))
    }

    pub fn insert_review_proposal(
        &self,
        input: NewReviewProposalInput,
    ) -> Result<ReviewProposalRecord, StorageError> {
        let scope = input.scope.trim();
        if scope.is_empty() {
            return Err(StorageError::InvalidInput(
                "review proposal scope must not be empty".to_string(),
            ));
        }
        let target_path = input.target_path.trim();
        if target_path.is_empty() {
            return Err(StorageError::InvalidInput(
                "review proposal target_path must not be empty".to_string(),
            ));
        }
        let title = input.title.trim();
        if title.is_empty() {
            return Err(StorageError::InvalidInput(
                "review proposal title must not be empty".to_string(),
            ));
        }

        let project_id = input
            .project_id
            .as_deref()
            .map(str::trim)
            .filter(|v| !v.is_empty())
            .map(ToOwned::to_owned);
        let base_sha256 = input
            .base_sha256
            .as_deref()
            .map(str::trim)
            .filter(|v| !v.is_empty())
            .map(ToOwned::to_owned);

        let id = Uuid::new_v4().to_string();
        let redacted_title = redact_text(title).text;
        let redacted_content = redact_text(&input.proposed_content).text;
        let now = now_ms();

        let conn = self.lock()?;
        conn.execute(
            "INSERT INTO review_proposals (
                 id, kind, scope, project_id, target_path, title, proposed_content,
                 base_sha256, status, created_at_ms, resolved_at_ms
             )
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, NULL)",
            params![
                id,
                input.kind.as_str(),
                scope,
                project_id,
                target_path,
                redacted_title,
                redacted_content,
                base_sha256,
                ReviewProposalStatus::Pending.as_str(),
                now
            ],
        )?;

        Ok(ReviewProposalRecord {
            id,
            kind: input.kind,
            scope: scope.to_string(),
            project_id,
            target_path: target_path.to_string(),
            title: redacted_title,
            proposed_content: redacted_content,
            base_sha256,
            status: ReviewProposalStatus::Pending,
            created_at_ms: now,
            resolved_at_ms: None,
        })
    }

    pub fn list_review_proposals(
        &self,
        status_filter: Option<ReviewProposalStatus>,
    ) -> Result<Vec<ReviewProposalRecord>, StorageError> {
        let conn = self.lock()?;
        let mut proposals = Vec::new();
        match status_filter {
            Some(status) => {
                let mut stmt = conn.prepare(
                    "SELECT id, kind, scope, project_id, target_path, title, proposed_content,
                            base_sha256, status, created_at_ms, resolved_at_ms
                     FROM review_proposals
                     WHERE status = ?1
                     ORDER BY created_at_ms DESC, rowid DESC",
                )?;
                let rows = stmt.query_map(params![status.as_str()], map_review_proposal_row)?;
                for row in rows {
                    proposals.push(row?);
                }
            }
            None => {
                let mut stmt = conn.prepare(
                    "SELECT id, kind, scope, project_id, target_path, title, proposed_content,
                            base_sha256, status, created_at_ms, resolved_at_ms
                     FROM review_proposals
                     ORDER BY created_at_ms DESC, rowid DESC",
                )?;
                let rows = stmt.query_map([], map_review_proposal_row)?;
                for row in rows {
                    proposals.push(row?);
                }
            }
        }
        Ok(proposals)
    }

    pub fn get_review_proposal(
        &self,
        id: &str,
    ) -> Result<Option<ReviewProposalRecord>, StorageError> {
        let conn = self.lock()?;
        get_review_proposal_tx(&conn, id)
    }

    pub fn resolve_review_proposal(
        &self,
        id: &str,
        status: ReviewProposalStatus,
    ) -> Result<ReviewProposalRecord, StorageError> {
        if status == ReviewProposalStatus::Pending {
            return Err(StorageError::InvalidInput(
                "resolve_review_proposal requires approved or rejected status".to_string(),
            ));
        }

        let now = now_ms();
        let conn = self.lock()?;
        let changed = conn.execute(
            "UPDATE review_proposals
             SET status = ?1, resolved_at_ms = ?2
             WHERE id = ?3",
            params![status.as_str(), now, id],
        )?;
        if changed == 0 {
            return Err(StorageError::NotFound(format!("review proposal '{id}'")));
        }

        get_review_proposal_tx(&conn, id)?
            .ok_or_else(|| StorageError::NotFound(format!("review proposal '{id}'")))
    }

    pub fn list_plugin_states(
        &self,
        plugin_id: Option<&str>,
    ) -> Result<Vec<PluginStateRecord>, StorageError> {
        let conn = self.lock()?;
        let mut records = Vec::new();
        match plugin_id {
            Some(id) => {
                let mut stmt = conn.prepare(
                    "SELECT plugin_id, scope_key, enabled, install_path, source_url,
                            trusted_digest, updated_at_ms
                     FROM plugins_state
                     WHERE plugin_id = ?1
                     ORDER BY plugin_id ASC, scope_key ASC",
                )?;
                let rows = stmt.query_map(params![id], map_plugin_state_row)?;
                for row in rows {
                    records.push(row?);
                }
            }
            None => {
                let mut stmt = conn.prepare(
                    "SELECT plugin_id, scope_key, enabled, install_path, source_url,
                            trusted_digest, updated_at_ms
                     FROM plugins_state
                     ORDER BY plugin_id ASC, scope_key ASC",
                )?;
                let rows = stmt.query_map([], map_plugin_state_row)?;
                for row in rows {
                    records.push(row?);
                }
            }
        }
        Ok(records)
    }

    pub fn upsert_plugin_state(
        &self,
        input: UpsertPluginStateInput,
    ) -> Result<PluginStateRecord, StorageError> {
        let plugin_id = input.plugin_id.trim();
        if plugin_id.is_empty() {
            return Err(StorageError::InvalidInput(
                "plugin_id must not be empty".to_string(),
            ));
        }
        let scope_key = input.scope_key.trim();
        if scope_key.is_empty() {
            return Err(StorageError::InvalidInput(
                "plugin scope_key must not be empty".to_string(),
            ));
        }
        let install_path = input.install_path.trim();
        if install_path.is_empty() {
            return Err(StorageError::InvalidInput(
                "plugin install_path must not be empty".to_string(),
            ));
        }
        let source_url = input
            .source_url
            .as_deref()
            .map(str::trim)
            .filter(|v| !v.is_empty())
            .map(ToOwned::to_owned);
        let trusted_digest = input
            .trusted_digest
            .as_deref()
            .map(str::trim)
            .filter(|v| !v.is_empty())
            .map(ToOwned::to_owned);

        let now = now_ms();
        let conn = self.lock()?;
        conn.execute(
            "INSERT INTO plugins_state (
                 plugin_id, scope_key, enabled, install_path, source_url,
                 trusted_digest, updated_at_ms
             )
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
             ON CONFLICT(plugin_id, scope_key) DO UPDATE SET
                 enabled = excluded.enabled,
                 install_path = excluded.install_path,
                 source_url = excluded.source_url,
                 trusted_digest = excluded.trusted_digest,
                 updated_at_ms = excluded.updated_at_ms",
            params![
                plugin_id,
                scope_key,
                i64::from(input.enabled),
                install_path,
                source_url,
                trusted_digest,
                now,
            ],
        )?;

        Ok(PluginStateRecord {
            plugin_id: plugin_id.to_string(),
            scope_key: scope_key.to_string(),
            enabled: input.enabled,
            install_path: install_path.to_string(),
            source_url,
            trusted_digest,
            updated_at_ms: now,
        })
    }

    pub fn delete_plugin_state(
        &self,
        plugin_id: &str,
        scope_key: Option<&str>,
    ) -> Result<usize, StorageError> {
        let conn = self.lock()?;
        let changed = match scope_key {
            Some(scope) => conn.execute(
                "DELETE FROM plugins_state WHERE plugin_id = ?1 AND scope_key = ?2",
                params![plugin_id, scope],
            )?,
            None => conn.execute(
                "DELETE FROM plugins_state WHERE plugin_id = ?1",
                params![plugin_id],
            )?,
        };
        Ok(changed)
    }

    pub fn get_mcp_trust(&self, server_key: &str) -> Result<Option<McpTrustRecord>, StorageError> {
        let conn = self.lock()?;
        conn.query_row(
            "SELECT server_key, server_identity, transport, approved_stdio,
                    tool_fingerprints_json, catalog_json, updated_at_ms
             FROM mcp_trust
             WHERE server_key = ?1",
            params![server_key],
            map_mcp_trust_row,
        )
        .optional()
        .map_err(StorageError::from)
    }

    pub fn list_mcp_trust(&self) -> Result<Vec<McpTrustRecord>, StorageError> {
        let conn = self.lock()?;
        let mut stmt = conn.prepare(
            "SELECT server_key, server_identity, transport, approved_stdio,
                    tool_fingerprints_json, catalog_json, updated_at_ms
             FROM mcp_trust
             ORDER BY server_key ASC",
        )?;
        let rows = stmt.query_map([], map_mcp_trust_row)?;
        let mut records = Vec::new();
        for row in rows {
            records.push(row?);
        }
        Ok(records)
    }

    pub fn upsert_mcp_trust(
        &self,
        input: UpsertMcpTrustInput,
    ) -> Result<McpTrustRecord, StorageError> {
        let server_key = input.server_key.trim();
        if server_key.is_empty() {
            return Err(StorageError::InvalidInput(
                "mcp_trust server_key must not be empty".to_string(),
            ));
        }
        let server_identity = input.server_identity.trim();
        if server_identity.is_empty() {
            return Err(StorageError::InvalidInput(
                "mcp_trust server_identity must not be empty".to_string(),
            ));
        }
        let transport = input.transport.trim();
        if transport.is_empty() {
            return Err(StorageError::InvalidInput(
                "mcp_trust transport must not be empty".to_string(),
            ));
        }
        let tool_fingerprints_json = input.tool_fingerprints_json.trim();
        if tool_fingerprints_json.is_empty() {
            return Err(StorageError::InvalidInput(
                "mcp_trust tool_fingerprints_json must not be empty".to_string(),
            ));
        }
        serde_json::from_str::<Value>(tool_fingerprints_json).map_err(|err| {
            StorageError::InvalidInput(format!(
                "mcp_trust tool_fingerprints_json is not valid JSON: {err}"
            ))
        })?;
        if let Some(ref catalog) = input.catalog_json {
            serde_json::from_str::<Value>(catalog).map_err(|err| {
                StorageError::InvalidInput(format!(
                    "mcp_trust catalog_json is not valid JSON: {err}"
                ))
            })?;
        }

        let now = now_ms();
        let conn = self.lock()?;
        conn.execute(
            "INSERT INTO mcp_trust (
                 server_key, server_identity, transport, approved_stdio,
                 tool_fingerprints_json, catalog_json, updated_at_ms
             )
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
             ON CONFLICT(server_key) DO UPDATE SET
                 server_identity = excluded.server_identity,
                 transport = excluded.transport,
                 approved_stdio = excluded.approved_stdio,
                 tool_fingerprints_json = excluded.tool_fingerprints_json,
                 catalog_json = excluded.catalog_json,
                 updated_at_ms = excluded.updated_at_ms",
            params![
                server_key,
                server_identity,
                transport,
                i64::from(input.approved_stdio),
                tool_fingerprints_json,
                input.catalog_json,
                now,
            ],
        )?;

        Ok(McpTrustRecord {
            server_key: server_key.to_string(),
            server_identity: server_identity.to_string(),
            transport: transport.to_string(),
            approved_stdio: input.approved_stdio,
            tool_fingerprints_json: tool_fingerprints_json.to_string(),
            catalog_json: input.catalog_json,
            updated_at_ms: now,
        })
    }

    pub fn delete_mcp_trust(&self, server_key: &str) -> Result<bool, StorageError> {
        let conn = self.lock()?;
        let changed = conn.execute(
            "DELETE FROM mcp_trust WHERE server_key = ?1",
            params![server_key],
        )?;
        Ok(changed > 0)
    }

    pub fn list_schedules(
        &self,
        project_id: Option<&str>,
    ) -> Result<Vec<ScheduleRecord>, StorageError> {
        let conn = self.lock()?;
        let mut records = Vec::new();
        match project_id {
            Some(pid) => {
                let mut stmt = conn.prepare(
                    "SELECT id, project_id, name, prompt, cadence_kind, cadence_value, timezone,
                            allow_web_tools, retention_days, max_duration_seconds, enabled, phase,
                            next_run_at_ms, last_run_at_ms, consecutive_failures, backoff_until_ms,
                            pause_reason, created_at_ms, updated_at_ms
                     FROM schedules
                     WHERE project_id = ?1
                     ORDER BY created_at_ms DESC, rowid DESC",
                )?;
                let rows = stmt.query_map(params![pid], map_schedule_row)?;
                for row in rows {
                    records.push(row?);
                }
            }
            None => {
                let mut stmt = conn.prepare(
                    "SELECT id, project_id, name, prompt, cadence_kind, cadence_value, timezone,
                            allow_web_tools, retention_days, max_duration_seconds, enabled, phase,
                            next_run_at_ms, last_run_at_ms, consecutive_failures, backoff_until_ms,
                            pause_reason, created_at_ms, updated_at_ms
                     FROM schedules
                     ORDER BY created_at_ms DESC, rowid DESC",
                )?;
                let rows = stmt.query_map([], map_schedule_row)?;
                for row in rows {
                    records.push(row?);
                }
            }
        }
        Ok(records)
    }

    pub fn get_schedule(&self, id: &str) -> Result<Option<ScheduleRecord>, StorageError> {
        let conn = self.lock()?;
        get_schedule_tx(&conn, id)
    }

    pub fn create_schedule(
        &self,
        input: CreateScheduleInput,
    ) -> Result<ScheduleRecord, StorageError> {
        let project_id = input.project_id.trim();
        if project_id.is_empty() {
            return Err(StorageError::InvalidInput(
                "schedule project_id must not be empty".to_string(),
            ));
        }
        let name = input.name.trim();
        if name.is_empty() {
            return Err(StorageError::InvalidInput(
                "schedule name must not be empty".to_string(),
            ));
        }
        let prompt = input.prompt.trim();
        if prompt.is_empty() {
            return Err(StorageError::InvalidInput(
                "schedule prompt must not be empty".to_string(),
            ));
        }
        let cadence_value = input.cadence_value.trim();
        if cadence_value.is_empty() {
            return Err(StorageError::InvalidInput(
                "schedule cadence_value must not be empty".to_string(),
            ));
        }
        let timezone = input
            .timezone
            .as_deref()
            .map(str::trim)
            .filter(|v| !v.is_empty())
            .unwrap_or("local")
            .to_string();
        let retention_days = input.retention_days.unwrap_or(30);
        if retention_days == 0 {
            return Err(StorageError::InvalidInput(
                "schedule retention_days must be >= 1".to_string(),
            ));
        }
        let max_duration_seconds = input.max_duration_seconds.unwrap_or(300);
        if max_duration_seconds == 0 {
            return Err(StorageError::InvalidInput(
                "schedule max_duration_seconds must be >= 1".to_string(),
            ));
        }
        let enabled = input.enabled.unwrap_or(true);
        let redacted_name = redact_text(name).text;
        let redacted_prompt = redact_text(prompt).text;

        let conn = self.lock()?;
        if get_project_tx(&conn, project_id)?.is_none() {
            return Err(StorageError::NotFound(format!("project '{project_id}'")));
        }

        let id = Uuid::new_v4().to_string();
        let now = now_ms();
        conn.execute(
            "INSERT INTO schedules (
                 id, project_id, name, prompt, cadence_kind, cadence_value, timezone,
                 allow_web_tools, retention_days, max_duration_seconds, enabled, phase,
                 next_run_at_ms, last_run_at_ms, consecutive_failures, backoff_until_ms,
                 pause_reason, created_at_ms, updated_at_ms
             )
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, NULL, 0, NULL, NULL, ?14, ?14)",
            params![
                id,
                project_id,
                redacted_name,
                redacted_prompt,
                input.cadence_kind.as_str(),
                cadence_value,
                timezone,
                i64::from(input.allow_web_tools),
                i64::from(retention_days),
                i64::from(max_duration_seconds),
                i64::from(enabled),
                SchedulePhase::Idle.as_str(),
                input.next_run_at_ms,
                now,
            ],
        )?;

        Ok(ScheduleRecord {
            id,
            project_id: project_id.to_string(),
            name: redacted_name,
            prompt: redacted_prompt,
            cadence_kind: input.cadence_kind,
            cadence_value: cadence_value.to_string(),
            timezone,
            allow_web_tools: input.allow_web_tools,
            retention_days,
            max_duration_seconds,
            enabled,
            phase: SchedulePhase::Idle,
            next_run_at_ms: input.next_run_at_ms,
            last_run_at_ms: None,
            consecutive_failures: 0,
            backoff_until_ms: None,
            pause_reason: None,
            created_at_ms: now,
            updated_at_ms: now,
        })
    }

    pub fn update_schedule(
        &self,
        id: &str,
        input: UpdateScheduleInput,
    ) -> Result<ScheduleRecord, StorageError> {
        let conn = self.lock()?;
        let existing = get_schedule_tx(&conn, id)?
            .ok_or_else(|| StorageError::NotFound(format!("schedule '{id}'")))?;

        let name = match input.name {
            Some(raw) => {
                let trimmed = raw.trim();
                if trimmed.is_empty() {
                    return Err(StorageError::InvalidInput(
                        "schedule name must not be empty".to_string(),
                    ));
                }
                redact_text(trimmed).text
            }
            None => existing.name,
        };
        let prompt = match input.prompt {
            Some(raw) => {
                let trimmed = raw.trim();
                if trimmed.is_empty() {
                    return Err(StorageError::InvalidInput(
                        "schedule prompt must not be empty".to_string(),
                    ));
                }
                redact_text(trimmed).text
            }
            None => existing.prompt,
        };
        let cadence_kind = input.cadence_kind.unwrap_or(existing.cadence_kind);
        let cadence_value = match input.cadence_value {
            Some(raw) => {
                let trimmed = raw.trim();
                if trimmed.is_empty() {
                    return Err(StorageError::InvalidInput(
                        "schedule cadence_value must not be empty".to_string(),
                    ));
                }
                trimmed.to_string()
            }
            None => existing.cadence_value,
        };
        let timezone = match input.timezone {
            Some(raw) => {
                let trimmed = raw.trim();
                if trimmed.is_empty() {
                    return Err(StorageError::InvalidInput(
                        "schedule timezone must not be empty".to_string(),
                    ));
                }
                trimmed.to_string()
            }
            None => existing.timezone,
        };
        let allow_web_tools = input.allow_web_tools.unwrap_or(existing.allow_web_tools);
        let retention_days = input.retention_days.unwrap_or(existing.retention_days);
        if retention_days == 0 {
            return Err(StorageError::InvalidInput(
                "schedule retention_days must be >= 1".to_string(),
            ));
        }
        let max_duration_seconds = input
            .max_duration_seconds
            .unwrap_or(existing.max_duration_seconds);
        if max_duration_seconds == 0 {
            return Err(StorageError::InvalidInput(
                "schedule max_duration_seconds must be >= 1".to_string(),
            ));
        }
        let enabled = input.enabled.unwrap_or(existing.enabled);
        let next_run_at_ms = input.next_run_at_ms.or(existing.next_run_at_ms);
        let now = now_ms();

        conn.execute(
            "UPDATE schedules
             SET name = ?1,
                 prompt = ?2,
                 cadence_kind = ?3,
                 cadence_value = ?4,
                 timezone = ?5,
                 allow_web_tools = ?6,
                 retention_days = ?7,
                 max_duration_seconds = ?8,
                 enabled = ?9,
                 next_run_at_ms = ?10,
                 updated_at_ms = ?11
             WHERE id = ?12",
            params![
                name,
                prompt,
                cadence_kind.as_str(),
                cadence_value,
                timezone,
                i64::from(allow_web_tools),
                i64::from(retention_days),
                i64::from(max_duration_seconds),
                i64::from(enabled),
                next_run_at_ms,
                now,
                id,
            ],
        )?;

        get_schedule_tx(&conn, id)?
            .ok_or_else(|| StorageError::NotFound(format!("schedule '{id}'")))
    }

    pub fn update_schedule_runtime_state(
        &self,
        id: &str,
        state: ScheduleRuntimeState,
    ) -> Result<ScheduleRecord, StorageError> {
        let pause_reason = state
            .pause_reason
            .as_deref()
            .map(str::trim)
            .filter(|v| !v.is_empty())
            .map(|v| redact_text(v).text);

        let conn = self.lock()?;
        let changed = conn.execute(
            "UPDATE schedules
             SET enabled = ?1,
                 phase = ?2,
                 next_run_at_ms = ?3,
                 last_run_at_ms = ?4,
                 consecutive_failures = ?5,
                 backoff_until_ms = ?6,
                 pause_reason = ?7,
                 updated_at_ms = ?8
             WHERE id = ?9",
            params![
                i64::from(state.enabled),
                state.phase.as_str(),
                state.next_run_at_ms,
                state.last_run_at_ms,
                i64::from(state.consecutive_failures),
                state.backoff_until_ms,
                pause_reason,
                state.updated_at_ms,
                id,
            ],
        )?;
        if changed == 0 {
            return Err(StorageError::NotFound(format!("schedule '{id}'")));
        }

        get_schedule_tx(&conn, id)?
            .ok_or_else(|| StorageError::NotFound(format!("schedule '{id}'")))
    }

    pub fn claim_due_schedules_atomic(
        &self,
        now_ms: i64,
    ) -> Result<Vec<(ScheduleRecord, ScheduleRunRecord)>, StorageError> {
        let mut conn = self.lock()?;
        let tx = conn.transaction()?;

        let due: Vec<ScheduleRecord> = {
            let mut stmt = tx.prepare(
                "SELECT id, project_id, name, prompt, cadence_kind, cadence_value, timezone,
                        allow_web_tools, retention_days, max_duration_seconds, enabled, phase,
                        next_run_at_ms, last_run_at_ms, consecutive_failures, backoff_until_ms,
                        pause_reason, created_at_ms, updated_at_ms
                 FROM schedules
                 WHERE enabled = 1
                   AND pause_reason IS NULL
                   AND phase = 'idle'
                   AND next_run_at_ms IS NOT NULL
                   AND next_run_at_ms <= ?1
                   AND (backoff_until_ms IS NULL OR backoff_until_ms <= ?1)
                 ORDER BY next_run_at_ms ASC, created_at_ms ASC",
            )?;
            let rows = stmt.query_map(params![now_ms], map_schedule_row)?;
            let mut out = Vec::new();
            for row in rows {
                out.push(row?);
            }
            out
        };

        let mut claimed = Vec::with_capacity(due.len());
        for schedule in due {
            let changed = tx.execute(
                "UPDATE schedules
                 SET phase = 'claimed', updated_at_ms = ?1
                 WHERE id = ?2 AND phase = 'idle' AND enabled = 1 AND pause_reason IS NULL",
                params![now_ms, schedule.id],
            )?;
            if changed == 0 {
                continue;
            }
            let run_id = Uuid::new_v4().to_string();
            tx.execute(
                "INSERT INTO schedule_runs (
                     id, schedule_id, project_id, session_id, status,
                     started_at_ms, finished_at_ms, summary, error, created_at_ms
                 )
                 VALUES (?1, ?2, ?3, NULL, 'claimed', ?4, NULL, NULL, NULL, ?4)",
                params![run_id, schedule.id, schedule.project_id, now_ms],
            )?;

            let updated_schedule = get_schedule_tx(&tx, &schedule.id)?
                .ok_or_else(|| StorageError::NotFound(format!("schedule '{}'", schedule.id)))?;
            let run = ScheduleRunRecord {
                id: run_id,
                schedule_id: schedule.id,
                project_id: schedule.project_id,
                session_id: None,
                status: ScheduleRunStatus::Claimed,
                started_at_ms: now_ms,
                finished_at_ms: None,
                summary: None,
                error: None,
                created_at_ms: now_ms,
            };
            claimed.push((updated_schedule, run));
        }

        tx.commit()?;
        Ok(claimed)
    }

    pub fn claim_schedule_now_atomic(
        &self,
        schedule_id: &str,
        now_ms: i64,
    ) -> Result<(ScheduleRecord, ScheduleRunRecord), StorageError> {
        let mut conn = self.lock()?;
        let tx = conn.transaction()?;

        let existing = get_schedule_tx(&tx, schedule_id)?
            .ok_or_else(|| StorageError::NotFound(format!("schedule '{schedule_id}'")))?;
        if existing.phase != SchedulePhase::Idle {
            return Err(StorageError::InvalidInput(format!(
                "schedule '{schedule_id}' is currently '{}' and cannot be triggered",
                existing.phase.as_str()
            )));
        }

        tx.execute(
            "UPDATE schedules
             SET phase = 'claimed', updated_at_ms = ?1
             WHERE id = ?2 AND phase = 'idle'",
            params![now_ms, schedule_id],
        )?;

        let run_id = Uuid::new_v4().to_string();
        tx.execute(
            "INSERT INTO schedule_runs (
                 id, schedule_id, project_id, session_id, status,
                 started_at_ms, finished_at_ms, summary, error, created_at_ms
             )
             VALUES (?1, ?2, ?3, NULL, 'claimed', ?4, NULL, NULL, NULL, ?4)",
            params![run_id, existing.id, existing.project_id, now_ms],
        )?;

        let updated_schedule = get_schedule_tx(&tx, schedule_id)?
            .ok_or_else(|| StorageError::NotFound(format!("schedule '{schedule_id}'")))?;
        let run = ScheduleRunRecord {
            id: run_id,
            schedule_id: existing.id,
            project_id: existing.project_id,
            session_id: None,
            status: ScheduleRunStatus::Claimed,
            started_at_ms: now_ms,
            finished_at_ms: None,
            summary: None,
            error: None,
            created_at_ms: now_ms,
        };

        tx.commit()?;
        Ok((updated_schedule, run))
    }

    pub fn delete_schedule(&self, id: &str) -> Result<bool, StorageError> {
        let conn = self.lock()?;
        let changed = conn.execute("DELETE FROM schedules WHERE id = ?1", params![id])?;
        Ok(changed > 0)
    }

    pub fn list_schedule_runs(
        &self,
        schedule_id: &str,
        limit: Option<u32>,
    ) -> Result<Vec<ScheduleRunRecord>, StorageError> {
        let conn = self.lock()?;
        let effective_limit = i64::from(limit.unwrap_or(100).clamp(1, 500));
        let mut stmt = conn.prepare(
            "SELECT id, schedule_id, project_id, session_id, status,
                    started_at_ms, finished_at_ms, summary, error, created_at_ms
             FROM schedule_runs
             WHERE schedule_id = ?1
             ORDER BY started_at_ms DESC, rowid DESC
             LIMIT ?2",
        )?;
        let rows = stmt.query_map(params![schedule_id, effective_limit], map_schedule_run_row)?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row?);
        }
        Ok(out)
    }

    pub fn list_schedule_runs_by_status(
        &self,
        status: ScheduleRunStatus,
    ) -> Result<Vec<ScheduleRunRecord>, StorageError> {
        let conn = self.lock()?;
        let mut stmt = conn.prepare(
            "SELECT id, schedule_id, project_id, session_id, status,
                    started_at_ms, finished_at_ms, summary, error, created_at_ms
             FROM schedule_runs
             WHERE status = ?1
             ORDER BY started_at_ms ASC, rowid ASC",
        )?;
        let rows = stmt.query_map(params![status.as_str()], map_schedule_run_row)?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row?);
        }
        Ok(out)
    }

    pub fn get_schedule_run(
        &self,
        run_id: &str,
    ) -> Result<Option<ScheduleRunRecord>, StorageError> {
        let conn = self.lock()?;
        get_schedule_run_tx(&conn, run_id)
    }

    pub fn insert_schedule_run(
        &self,
        input: NewScheduleRunInput,
    ) -> Result<ScheduleRunRecord, StorageError> {
        let conn = self.lock()?;
        if get_schedule_tx(&conn, &input.schedule_id)?.is_none() {
            return Err(StorageError::NotFound(format!(
                "schedule '{}'",
                input.schedule_id
            )));
        }

        let id = Uuid::new_v4().to_string();
        let created_at_ms = input.started_at_ms;
        let summary = input
            .summary
            .as_deref()
            .map(str::trim)
            .filter(|v| !v.is_empty())
            .map(|v| redact_text(v).text);
        let error = input
            .error
            .as_deref()
            .map(str::trim)
            .filter(|v| !v.is_empty())
            .map(|v| redact_text(v).text);

        conn.execute(
            "INSERT INTO schedule_runs (
                 id, schedule_id, project_id, session_id, status,
                 started_at_ms, finished_at_ms, summary, error, created_at_ms
             )
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
            params![
                id,
                input.schedule_id,
                input.project_id,
                input.session_id,
                input.status.as_str(),
                input.started_at_ms,
                input.finished_at_ms,
                summary,
                error,
                created_at_ms,
            ],
        )?;

        Ok(ScheduleRunRecord {
            id,
            schedule_id: input.schedule_id,
            project_id: input.project_id,
            session_id: input.session_id,
            status: input.status,
            started_at_ms: input.started_at_ms,
            finished_at_ms: input.finished_at_ms,
            summary,
            error,
            created_at_ms,
        })
    }

    pub fn update_schedule_run(
        &self,
        run_id: &str,
        update: UpdateScheduleRunInput,
    ) -> Result<ScheduleRunRecord, StorageError> {
        let conn = self.lock()?;
        let existing = get_schedule_run_tx(&conn, run_id)?
            .ok_or_else(|| StorageError::NotFound(format!("schedule run '{run_id}'")))?;

        let session_id = match update.session_id {
            Some(v) => v,
            None => existing.session_id,
        };
        let status = update.status.unwrap_or(existing.status);
        let finished_at_ms = match update.finished_at_ms {
            Some(v) => v,
            None => existing.finished_at_ms,
        };
        let summary = match update.summary {
            Some(opt) => opt
                .as_deref()
                .map(str::trim)
                .filter(|v| !v.is_empty())
                .map(|v| redact_text(v).text),
            None => existing.summary,
        };
        let error = match update.error {
            Some(opt) => opt
                .as_deref()
                .map(str::trim)
                .filter(|v| !v.is_empty())
                .map(|v| redact_text(v).text),
            None => existing.error,
        };

        conn.execute(
            "UPDATE schedule_runs
             SET session_id = ?1,
                 status = ?2,
                 finished_at_ms = ?3,
                 summary = ?4,
                 error = ?5
             WHERE id = ?6",
            params![
                session_id,
                status.as_str(),
                finished_at_ms,
                summary,
                error,
                run_id,
            ],
        )?;

        get_schedule_run_tx(&conn, run_id)?
            .ok_or_else(|| StorageError::NotFound(format!("schedule run '{run_id}'")))
    }

    pub fn prune_schedule_runs(
        &self,
        schedule_id: &str,
        cutoff_ms: i64,
    ) -> Result<usize, StorageError> {
        let conn = self.lock()?;
        let deleted = conn.execute(
            "DELETE FROM schedule_runs
             WHERE schedule_id = ?1
               AND status NOT IN ('claimed', 'running')
               AND COALESCE(finished_at_ms, started_at_ms) < ?2",
            params![schedule_id, cutoff_ms],
        )?;
        Ok(deleted)
    }

    pub fn get_hooks_trust(
        &self,
        project_id: &str,
        dir_path: &str,
    ) -> Result<Option<HooksTrustRecord>, StorageError> {
        let conn = self.lock()?;
        conn.query_row(
            "SELECT project_id, dir_path, sha256_manifest_json, aggregate_sha256, approved_at_ms
             FROM hooks_trust
             WHERE project_id = ?1 AND dir_path = ?2",
            params![project_id, dir_path],
            map_hooks_trust_row,
        )
        .optional()
        .map_err(StorageError::from)
    }

    pub fn list_hooks_trust(
        &self,
        project_id: Option<&str>,
    ) -> Result<Vec<HooksTrustRecord>, StorageError> {
        let conn = self.lock()?;
        let mut records = Vec::new();
        match project_id {
            Some(pid) => {
                let mut stmt = conn.prepare(
                    "SELECT project_id, dir_path, sha256_manifest_json, aggregate_sha256, approved_at_ms
                     FROM hooks_trust
                     WHERE project_id = ?1
                     ORDER BY dir_path ASC",
                )?;
                let rows = stmt.query_map(params![pid], map_hooks_trust_row)?;
                for row in rows {
                    records.push(row?);
                }
            }
            None => {
                let mut stmt = conn.prepare(
                    "SELECT project_id, dir_path, sha256_manifest_json, aggregate_sha256, approved_at_ms
                     FROM hooks_trust
                     ORDER BY project_id ASC, dir_path ASC",
                )?;
                let rows = stmt.query_map([], map_hooks_trust_row)?;
                for row in rows {
                    records.push(row?);
                }
            }
        }
        Ok(records)
    }

    pub fn upsert_hooks_trust(
        &self,
        input: UpsertHooksTrustInput,
    ) -> Result<HooksTrustRecord, StorageError> {
        let project_id = input.project_id.trim();
        if project_id.is_empty() {
            return Err(StorageError::InvalidInput(
                "hooks_trust project_id must not be empty".to_string(),
            ));
        }
        let dir_path = input.dir_path.trim();
        if dir_path.is_empty() {
            return Err(StorageError::InvalidInput(
                "hooks_trust dir_path must not be empty".to_string(),
            ));
        }
        let sha256_manifest_json = input.sha256_manifest_json.trim();
        if sha256_manifest_json.is_empty() {
            return Err(StorageError::InvalidInput(
                "hooks_trust sha256_manifest_json must not be empty".to_string(),
            ));
        }
        serde_json::from_str::<Value>(sha256_manifest_json).map_err(|err| {
            StorageError::InvalidInput(format!(
                "hooks_trust sha256_manifest_json is not valid JSON: {err}"
            ))
        })?;
        let aggregate_sha256 = input.aggregate_sha256.trim();
        if aggregate_sha256.is_empty() {
            return Err(StorageError::InvalidInput(
                "hooks_trust aggregate_sha256 must not be empty".to_string(),
            ));
        }

        let conn = self.lock()?;
        if get_project_tx(&conn, project_id)?.is_none() {
            return Err(StorageError::NotFound(format!("project '{project_id}'")));
        }

        let now = now_ms();
        conn.execute(
            "INSERT INTO hooks_trust (
                 project_id, dir_path, sha256_manifest_json, aggregate_sha256, approved_at_ms
             )
             VALUES (?1, ?2, ?3, ?4, ?5)
             ON CONFLICT(project_id, dir_path) DO UPDATE SET
                 sha256_manifest_json = excluded.sha256_manifest_json,
                 aggregate_sha256 = excluded.aggregate_sha256,
                 approved_at_ms = excluded.approved_at_ms",
            params![
                project_id,
                dir_path,
                sha256_manifest_json,
                aggregate_sha256,
                now,
            ],
        )?;

        Ok(HooksTrustRecord {
            project_id: project_id.to_string(),
            dir_path: dir_path.to_string(),
            sha256_manifest_json: sha256_manifest_json.to_string(),
            aggregate_sha256: aggregate_sha256.to_string(),
            approved_at_ms: now,
        })
    }

    pub fn delete_hooks_trust(
        &self,
        project_id: &str,
        dir_path: &str,
    ) -> Result<bool, StorageError> {
        let conn = self.lock()?;
        let changed = conn.execute(
            "DELETE FROM hooks_trust WHERE project_id = ?1 AND dir_path = ?2",
            params![project_id, dir_path],
        )?;
        Ok(changed > 0)
    }

    pub fn list_credential_accounts(
        &self,
        kind: Option<CredentialAccountKind>,
        provider_id: Option<&str>,
    ) -> Result<Vec<CredentialAccountRecord>, StorageError> {
        let conn = self.lock()?;
        let normalized_provider = provider_id
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_ascii_lowercase);
        let mut records = Vec::new();
        match (kind, normalized_provider.as_deref()) {
            (Some(kind), Some(provider)) => {
                let mut stmt = conn.prepare(
                    "SELECT id, kind, provider_id, label, secret_id, masked_hint,
                            is_default, created_at_ms, updated_at_ms
                     FROM credential_accounts
                     WHERE kind = ?1 AND provider_id = ?2
                     ORDER BY provider_id ASC, is_default DESC, created_at_ms ASC, rowid ASC",
                )?;
                let rows =
                    stmt.query_map(params![kind.as_str(), provider], map_credential_account_row)?;
                for row in rows {
                    records.push(row?);
                }
            }
            (Some(kind), None) => {
                let mut stmt = conn.prepare(
                    "SELECT id, kind, provider_id, label, secret_id, masked_hint,
                            is_default, created_at_ms, updated_at_ms
                     FROM credential_accounts
                     WHERE kind = ?1
                     ORDER BY provider_id ASC, is_default DESC, created_at_ms ASC, rowid ASC",
                )?;
                let rows = stmt.query_map(params![kind.as_str()], map_credential_account_row)?;
                for row in rows {
                    records.push(row?);
                }
            }
            (None, Some(provider)) => {
                let mut stmt = conn.prepare(
                    "SELECT id, kind, provider_id, label, secret_id, masked_hint,
                            is_default, created_at_ms, updated_at_ms
                     FROM credential_accounts
                     WHERE provider_id = ?1
                     ORDER BY provider_id ASC, is_default DESC, created_at_ms ASC, rowid ASC",
                )?;
                let rows = stmt.query_map(params![provider], map_credential_account_row)?;
                for row in rows {
                    records.push(row?);
                }
            }
            (None, None) => {
                let mut stmt = conn.prepare(
                    "SELECT id, kind, provider_id, label, secret_id, masked_hint,
                            is_default, created_at_ms, updated_at_ms
                     FROM credential_accounts
                     ORDER BY provider_id ASC, is_default DESC, created_at_ms ASC, rowid ASC",
                )?;
                let rows = stmt.query_map([], map_credential_account_row)?;
                for row in rows {
                    records.push(row?);
                }
            }
        }
        Ok(records)
    }

    pub fn get_credential_account(
        &self,
        id: &str,
    ) -> Result<Option<CredentialAccountRecord>, StorageError> {
        let conn = self.lock()?;
        get_credential_account_tx(&conn, id)
    }

    pub fn get_credential_account_by_secret_id(
        &self,
        secret_id: &str,
    ) -> Result<Option<CredentialAccountRecord>, StorageError> {
        let conn = self.lock()?;
        conn.query_row(
            "SELECT id, kind, provider_id, label, secret_id, masked_hint,
                    is_default, created_at_ms, updated_at_ms
             FROM credential_accounts
             WHERE secret_id = ?1",
            params![secret_id],
            map_credential_account_row,
        )
        .optional()
        .map_err(StorageError::from)
    }

    pub fn get_default_credential_account(
        &self,
        kind: CredentialAccountKind,
        provider_id: &str,
    ) -> Result<Option<CredentialAccountRecord>, StorageError> {
        let provider_id = validate_credential_provider_id(provider_id)?;
        let conn = self.lock()?;
        conn.query_row(
            "SELECT id, kind, provider_id, label, secret_id, masked_hint,
                    is_default, created_at_ms, updated_at_ms
             FROM credential_accounts
             WHERE kind = ?1 AND provider_id = ?2
             ORDER BY is_default DESC, created_at_ms ASC, rowid ASC
             LIMIT 1",
            params![kind.as_str(), provider_id],
            map_credential_account_row,
        )
        .optional()
        .map_err(StorageError::from)
    }

    pub fn create_credential_account(
        &self,
        input: CreateCredentialAccountInput,
    ) -> Result<CredentialAccountRecord, StorageError> {
        let provider_id = validate_credential_provider_id(&input.provider_id)?;
        let label = validate_credential_label(&input.label)?;
        let secret_id = SecretId::new(input.secret_id.trim())?;
        let masked_hint = normalize_credential_hint(input.masked_hint.as_deref());
        let id = match input.id {
            Some(raw) => {
                let trimmed = raw.trim();
                if trimmed.is_empty() {
                    return Err(StorageError::InvalidInput(
                        "credential account id must not be empty".to_string(),
                    ));
                }
                trimmed.to_string()
            }
            None => Uuid::new_v4().to_string(),
        };

        let now = now_ms();
        let mut conn = self.lock()?;
        let tx = conn.transaction()?;

        let sibling_count: i64 = tx.query_row(
            "SELECT COUNT(*) FROM credential_accounts WHERE kind = ?1 AND provider_id = ?2",
            params![input.kind.as_str(), provider_id],
            |row| row.get(0),
        )?;
        let is_default = sibling_count == 0 || input.is_default;
        if is_default {
            tx.execute(
                "UPDATE credential_accounts
                 SET is_default = 0, updated_at_ms = ?1
                 WHERE kind = ?2 AND provider_id = ?3 AND is_default != 0",
                params![now, input.kind.as_str(), provider_id],
            )?;
        }

        tx.execute(
            "INSERT INTO credential_accounts (
                 id, kind, provider_id, label, secret_id, masked_hint,
                 is_default, created_at_ms, updated_at_ms
             )
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?8)",
            params![
                id,
                input.kind.as_str(),
                provider_id,
                label,
                secret_id.as_str(),
                masked_hint,
                i64::from(is_default),
                now,
            ],
        )?;
        tx.commit()?;

        Ok(CredentialAccountRecord {
            id,
            kind: input.kind,
            provider_id,
            label,
            secret_id: secret_id.as_str().to_string(),
            masked_hint,
            is_default,
            created_at_ms: now,
            updated_at_ms: now,
        })
    }

    pub fn rename_credential_account(
        &self,
        id: &str,
        label: &str,
    ) -> Result<CredentialAccountRecord, StorageError> {
        let label = validate_credential_label(label)?;
        let now = now_ms();
        let conn = self.lock()?;
        let changed = conn.execute(
            "UPDATE credential_accounts
             SET label = ?1, updated_at_ms = ?2
             WHERE id = ?3",
            params![label, now, id],
        )?;
        if changed == 0 {
            return Err(StorageError::NotFound(format!("credential account '{id}'")));
        }
        get_credential_account_tx(&conn, id)?
            .ok_or_else(|| StorageError::NotFound(format!("credential account '{id}'")))
    }

    pub fn update_credential_account_hint(
        &self,
        id: &str,
        masked_hint: Option<&str>,
    ) -> Result<CredentialAccountRecord, StorageError> {
        let normalized_hint = normalize_credential_hint(masked_hint);
        let now = now_ms();
        let conn = self.lock()?;
        let changed = conn.execute(
            "UPDATE credential_accounts
             SET masked_hint = ?1, updated_at_ms = ?2
             WHERE id = ?3",
            params![normalized_hint, now, id],
        )?;
        if changed == 0 {
            return Err(StorageError::NotFound(format!("credential account '{id}'")));
        }
        get_credential_account_tx(&conn, id)?
            .ok_or_else(|| StorageError::NotFound(format!("credential account '{id}'")))
    }

    pub fn set_default_credential_account(
        &self,
        id: &str,
    ) -> Result<CredentialAccountRecord, StorageError> {
        let now = now_ms();
        let mut conn = self.lock()?;
        let tx = conn.transaction()?;

        let target = get_credential_account_tx(&tx, id)?
            .ok_or_else(|| StorageError::NotFound(format!("credential account '{id}'")))?;

        tx.execute(
            "UPDATE credential_accounts
             SET is_default = 0, updated_at_ms = ?1
             WHERE kind = ?2 AND provider_id = ?3 AND id != ?4 AND is_default != 0",
            params![now, target.kind.as_str(), target.provider_id, id],
        )?;
        tx.execute(
            "UPDATE credential_accounts
             SET is_default = 1, updated_at_ms = ?1
             WHERE id = ?2",
            params![now, id],
        )?;

        let updated = get_credential_account_tx(&tx, id)?
            .ok_or_else(|| StorageError::NotFound(format!("credential account '{id}'")))?;
        tx.commit()?;
        Ok(updated)
    }

    pub fn delete_credential_account(
        &self,
        id: &str,
    ) -> Result<Option<CredentialAccountRecord>, StorageError> {
        let now = now_ms();
        let mut conn = self.lock()?;
        let tx = conn.transaction()?;

        let Some(existing) = get_credential_account_tx(&tx, id)? else {
            return Ok(None);
        };

        tx.execute("DELETE FROM credential_accounts WHERE id = ?1", params![id])?;

        if existing.is_default {
            let next_default_id: Option<String> = tx
                .query_row(
                    "SELECT id
                     FROM credential_accounts
                     WHERE kind = ?1 AND provider_id = ?2
                     ORDER BY created_at_ms ASC, rowid ASC
                     LIMIT 1",
                    params![existing.kind.as_str(), existing.provider_id],
                    |row| row.get(0),
                )
                .optional()?;
            if let Some(next_id) = next_default_id {
                tx.execute(
                    "UPDATE credential_accounts
                     SET is_default = 1, updated_at_ms = ?1
                     WHERE id = ?2",
                    params![now, next_id],
                )?;
            }
        }

        tx.commit()?;
        Ok(Some(existing))
    }

    pub fn insert_trajectory_event(
        &self,
        input: NewTrajectoryEventInput,
    ) -> Result<TrajectoryEventRecord, StorageError> {
        let session_id = input.session_id.trim();
        let project_id = input.project_id.trim();
        let kind = input.kind.trim();
        if session_id.is_empty() || project_id.is_empty() || kind.is_empty() {
            return Err(StorageError::InvalidInput(
                "trajectory event requires non-empty session_id, project_id, and kind".to_string(),
            ));
        }

        let actor = {
            let trimmed = input.actor.trim();
            if trimmed.is_empty() {
                "parent".to_string()
            } else {
                trimmed.to_string()
            }
        };

        let parsed_payload: Value = serde_json::from_str(&input.payload_json)
            .unwrap_or_else(|_| Value::String(input.payload_json.clone()));
        let (redacted_payload, _) = redact_json(&parsed_payload, &HashSet::new());
        let payload_json = serde_json::to_string(&redacted_payload)?;
        let created_at_ms = input.created_at_ms.unwrap_or_else(now_ms);
        let v = input.v.max(1);

        let mut conn = self.lock()?;
        let tx = conn.transaction()?;
        let next_seq: i64 = tx.query_row(
            "SELECT COALESCE(MAX(seq), 0) + 1 FROM trajectory_events WHERE session_id = ?1",
            params![session_id],
            |row| row.get(0),
        )?;

        tx.execute(
            "INSERT INTO trajectory_events (
                v, session_id, project_id, seq, kind, actor,
                provider_id, model_id, model_tier, credential_kind,
                payload_json, created_at_ms
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)",
            params![
                i64::from(v),
                session_id,
                project_id,
                next_seq,
                kind,
                actor,
                input.provider_id,
                input.model_id,
                input.model_tier,
                input.credential_kind,
                payload_json,
                created_at_ms,
            ],
        )?;
        let id = tx.last_insert_rowid();
        let record = tx.query_row(
            "SELECT id, v, session_id, project_id, seq, kind, actor,
                    provider_id, model_id, model_tier, credential_kind,
                    payload_json, created_at_ms
             FROM trajectory_events
             WHERE id = ?1",
            params![id],
            row_to_trajectory_event,
        )?;
        tx.commit()?;
        Ok(record)
    }

    pub fn list_trajectory_events(
        &self,
        session_id: &str,
    ) -> Result<Vec<TrajectoryEventRecord>, StorageError> {
        let conn = self.lock()?;
        let mut stmt = conn.prepare(
            "SELECT id, v, session_id, project_id, seq, kind, actor,
                    provider_id, model_id, model_tier, credential_kind,
                    payload_json, created_at_ms
             FROM trajectory_events
             WHERE session_id = ?1
             ORDER BY seq ASC",
        )?;
        let rows = stmt.query_map(params![session_id.trim()], row_to_trajectory_event)?;
        let mut events = Vec::new();
        for row in rows {
            events.push(row?);
        }
        Ok(events)
    }

    pub fn list_trajectory_session_ids(
        &self,
        since_ms: Option<i64>,
        project_id: Option<&str>,
        model_tier: Option<&str>,
    ) -> Result<Vec<String>, StorageError> {
        let conn = self.lock()?;
        let mut stmt = conn.prepare(
            "SELECT session_id
             FROM trajectory_events
             WHERE (?1 IS NULL OR created_at_ms >= ?1)
               AND (?2 IS NULL OR project_id = ?2)
               AND (?3 IS NULL OR model_tier = ?3)
             GROUP BY session_id
             ORDER BY MAX(created_at_ms) DESC",
        )?;
        let rows = stmt.query_map(
            params![
                since_ms,
                project_id.map(str::trim).filter(|s| !s.is_empty()),
                model_tier.map(str::trim).filter(|s| !s.is_empty()),
            ],
            |row| row.get::<_, String>(0),
        )?;
        let mut ids = Vec::new();
        for row in rows {
            ids.push(row?);
        }
        Ok(ids)
    }

    pub fn prune_trajectory_events(
        &self,
        cutoff_ms: i64,
        keep_session_id: Option<&str>,
    ) -> Result<u64, StorageError> {
        let conn = self.lock()?;
        let keep = keep_session_id.map(str::trim).filter(|s| !s.is_empty());
        let deleted = conn.execute(
            "DELETE FROM trajectory_events
             WHERE session_id IN (
                 SELECT session_id
                 FROM trajectory_events
                 GROUP BY session_id
                 HAVING MAX(created_at_ms) < ?1
             )
               AND (?2 IS NULL OR session_id != ?2)",
            params![cutoff_ms, keep],
        )?;
        Ok(deleted as u64)
    }

    pub fn clear_trajectory_events(&self) -> Result<u64, StorageError> {
        let mut conn = self.lock()?;
        let tx = conn.transaction()?;
        let deleted = tx.execute("DELETE FROM trajectory_events", [])?;
        let _ = tx.execute("DELETE FROM trajectory_compactions", [])?;
        tx.commit()?;
        Ok(deleted as u64)
    }

    pub fn upsert_trajectory_compaction(
        &self,
        input: UpsertTrajectoryCompactionInput,
    ) -> Result<TrajectoryCompactionRecord, StorageError> {
        let session_id = input.session_id.trim();
        let project_id = input.project_id.trim();
        let effective_tier = input.effective_tier.trim();
        if session_id.is_empty() || project_id.is_empty() || effective_tier.is_empty() {
            return Err(StorageError::InvalidInput(
                "trajectory compaction requires non-empty session_id, project_id, and effective_tier"
                    .to_string(),
            ));
        }

        let parsed_narrative: Value = serde_json::from_str(&input.narrative_json)
            .unwrap_or_else(|_| Value::String(input.narrative_json.clone()));
        let (redacted_narrative, _) = redact_json(&parsed_narrative, &HashSet::new());
        let narrative_json = serde_json::to_string(&redacted_narrative)?;
        let now = now_ms();
        let schema_version = input.schema_version.max(1);

        let conn = self.lock()?;
        conn.execute(
            "INSERT INTO trajectory_compactions (
                session_id, project_id, schema_version, last_event_seq,
                primary_model_id, primary_provider_id, effective_tier, tier_mixed,
                metrics_json, narrative_json, created_at_ms, updated_at_ms
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?11)
             ON CONFLICT(session_id) DO UPDATE SET
                project_id = excluded.project_id,
                schema_version = excluded.schema_version,
                last_event_seq = excluded.last_event_seq,
                primary_model_id = excluded.primary_model_id,
                primary_provider_id = excluded.primary_provider_id,
                effective_tier = excluded.effective_tier,
                tier_mixed = excluded.tier_mixed,
                metrics_json = excluded.metrics_json,
                narrative_json = excluded.narrative_json,
                updated_at_ms = excluded.updated_at_ms",
            params![
                session_id,
                project_id,
                i64::from(schema_version),
                i64::from(input.last_event_seq),
                input.primary_model_id,
                input.primary_provider_id,
                effective_tier,
                i64::from(input.tier_mixed),
                input.metrics_json,
                narrative_json,
                now,
            ],
        )?;

        conn.query_row(
            "SELECT session_id, project_id, schema_version, last_event_seq,
                    primary_model_id, primary_provider_id, effective_tier, tier_mixed,
                    metrics_json, narrative_json, created_at_ms, updated_at_ms
             FROM trajectory_compactions
             WHERE session_id = ?1",
            params![session_id],
            row_to_trajectory_compaction,
        )
        .map_err(StorageError::from)
    }

    pub fn get_trajectory_compaction(
        &self,
        session_id: &str,
    ) -> Result<Option<TrajectoryCompactionRecord>, StorageError> {
        let conn = self.lock()?;
        conn.query_row(
            "SELECT session_id, project_id, schema_version, last_event_seq,
                    primary_model_id, primary_provider_id, effective_tier, tier_mixed,
                    metrics_json, narrative_json, created_at_ms, updated_at_ms
             FROM trajectory_compactions
             WHERE session_id = ?1",
            params![session_id.trim()],
            row_to_trajectory_compaction,
        )
        .optional()
        .map_err(StorageError::from)
    }

    pub fn list_trajectory_compactions(
        &self,
        allowed_tiers: Option<&[&str]>,
        limit: u32,
    ) -> Result<Vec<TrajectoryCompactionRecord>, StorageError> {
        let conn = self.lock()?;
        let capped = i64::from(limit.clamp(1, 500));
        let mut stmt = conn.prepare(
            "SELECT session_id, project_id, schema_version, last_event_seq,
                    primary_model_id, primary_provider_id, effective_tier, tier_mixed,
                    metrics_json, narrative_json, created_at_ms, updated_at_ms
             FROM trajectory_compactions
             ORDER BY updated_at_ms DESC
             LIMIT ?1",
        )?;
        let rows = stmt.query_map(params![capped], row_to_trajectory_compaction)?;
        let mut results = Vec::new();
        for row in rows {
            let record = row?;
            if let Some(tiers) = allowed_tiers {
                if !tiers.iter().any(|t| *t == record.effective_tier) {
                    continue;
                }
            }
            results.push(record);
        }
        Ok(results)
    }

    pub fn list_uncompacted_trajectory_sessions(
        &self,
        since_ms: Option<i64>,
        limit: u32,
    ) -> Result<Vec<UncompactedSessionCandidate>, StorageError> {
        let conn = self.lock()?;
        let capped = i64::from(limit.clamp(1, 500));
        let mut stmt = conn.prepare(
            "SELECT te.session_id,
                    te.project_id,
                    MAX(te.seq) AS latest_seq,
                    MAX(te.created_at_ms) AS latest_ms
             FROM trajectory_events te
             LEFT JOIN trajectory_compactions tc ON tc.session_id = te.session_id
             WHERE (?1 IS NULL OR te.created_at_ms >= ?1)
             GROUP BY te.session_id, te.project_id
             HAVING tc.session_id IS NULL OR MAX(te.seq) > tc.last_event_seq
             ORDER BY latest_ms DESC
             LIMIT ?2",
        )?;
        let rows = stmt.query_map(params![since_ms, capped], |row| {
            let latest_seq: i64 = row.get(2)?;
            Ok(UncompactedSessionCandidate {
                session_id: row.get(0)?,
                project_id: row.get(1)?,
                latest_event_seq: u32::try_from(latest_seq.max(0)).unwrap_or(u32::MAX),
                latest_event_ms: row.get(3)?,
            })
        })?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row?);
        }
        Ok(out)
    }

    pub fn insert_policy_version(
        &self,
        input: NewPolicyVersionInput,
    ) -> Result<PolicyVersionRecord, StorageError> {
        let tier = input.tier.trim();
        if tier.is_empty() {
            return Err(StorageError::InvalidInput(
                "policy version requires a non-empty tier".to_string(),
            ));
        }
        let redacted_content = redact_text(&input.content).text;
        let redacted_note = input
            .note
            .as_deref()
            .map(|n| redact_text(n.trim()).text)
            .filter(|n| !n.is_empty());
        let id = Uuid::new_v4().to_string();
        let now = now_ms();

        let mut conn = self.lock()?;
        let tx = conn.transaction()?;
        let next_version: i64 = tx.query_row(
            "SELECT COALESCE(MAX(version), 0) + 1 FROM policy_versions WHERE tier = ?1",
            params![tier],
            |row| row.get(0),
        )?;
        tx.execute(
            "UPDATE policy_versions SET active = 0 WHERE tier = ?1 AND active = 1",
            params![tier],
        )?;
        tx.execute(
            "INSERT INTO policy_versions (
                id, tier, version, sha256, content, note, active, promoted_at_ms
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, 1, ?7)",
            params![
                id,
                tier,
                next_version,
                input.sha256,
                redacted_content,
                redacted_note,
                now,
            ],
        )?;
        let record = tx.query_row(
            "SELECT id, tier, version, sha256, content, note, active, promoted_at_ms
             FROM policy_versions
             WHERE id = ?1",
            params![id],
            row_to_policy_version,
        )?;
        tx.commit()?;
        Ok(record)
    }

    pub fn list_policy_versions(
        &self,
        tier: &str,
        limit: u32,
    ) -> Result<Vec<PolicyVersionRecord>, StorageError> {
        let conn = self.lock()?;
        let capped = i64::from(limit.clamp(1, 100));
        let mut stmt = conn.prepare(
            "SELECT id, tier, version, sha256, content, note, active, promoted_at_ms
             FROM policy_versions
             WHERE tier = ?1
             ORDER BY version DESC
             LIMIT ?2",
        )?;
        let rows = stmt.query_map(params![tier.trim(), capped], row_to_policy_version)?;
        let mut versions = Vec::new();
        for row in rows {
            versions.push(row?);
        }
        Ok(versions)
    }

    pub fn get_policy_version(
        &self,
        tier: &str,
        version: u32,
    ) -> Result<Option<PolicyVersionRecord>, StorageError> {
        let conn = self.lock()?;
        conn.query_row(
            "SELECT id, tier, version, sha256, content, note, active, promoted_at_ms
             FROM policy_versions
             WHERE tier = ?1 AND version = ?2",
            params![tier.trim(), i64::from(version)],
            row_to_policy_version,
        )
        .optional()
        .map_err(StorageError::from)
    }

    pub fn get_active_policy_version(
        &self,
        tier: &str,
    ) -> Result<Option<PolicyVersionRecord>, StorageError> {
        let conn = self.lock()?;
        conn.query_row(
            "SELECT id, tier, version, sha256, content, note, active, promoted_at_ms
             FROM policy_versions
             WHERE tier = ?1 AND active = 1
             ORDER BY version DESC
             LIMIT 1",
            params![tier.trim()],
            row_to_policy_version,
        )
        .optional()
        .map_err(StorageError::from)
    }

    pub fn set_active_policy_version(
        &self,
        tier: &str,
        version: u32,
    ) -> Result<PolicyVersionRecord, StorageError> {
        let tier = tier.trim();
        let mut conn = self.lock()?;
        let tx = conn.transaction()?;
        let exists: Option<String> = tx
            .query_row(
                "SELECT id FROM policy_versions WHERE tier = ?1 AND version = ?2",
                params![tier, i64::from(version)],
                |row| row.get(0),
            )
            .optional()?;
        let Some(id) = exists else {
            return Err(StorageError::NotFound(format!(
                "policy version {version} for tier '{tier}'"
            )));
        };
        tx.execute(
            "UPDATE policy_versions SET active = 0 WHERE tier = ?1 AND active = 1",
            params![tier],
        )?;
        tx.execute(
            "UPDATE policy_versions SET active = 1, promoted_at_ms = ?1 WHERE id = ?2",
            params![now_ms(), id],
        )?;
        let record = tx.query_row(
            "SELECT id, tier, version, sha256, content, note, active, promoted_at_ms
             FROM policy_versions
             WHERE id = ?1",
            params![id],
            row_to_policy_version,
        )?;
        tx.commit()?;
        Ok(record)
    }

    pub fn trajectory_stats(&self) -> Result<TrajectoryStats, StorageError> {
        let conn = self.lock()?;
        let (event_count, session_count, oldest_event_ms, newest_event_ms): (
            i64,
            i64,
            Option<i64>,
            Option<i64>,
        ) = conn.query_row(
            "SELECT COUNT(*), COUNT(DISTINCT session_id), MIN(created_at_ms), MAX(created_at_ms)
             FROM trajectory_events",
            [],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
        )?;

        let mut stmt = conn.prepare(
            "SELECT COALESCE(model_tier, 'unknown') AS tier,
                    COUNT(DISTINCT session_id) AS sessions,
                    COUNT(*) AS events
             FROM trajectory_events
             WHERE model_tier IS NOT NULL
             GROUP BY tier
             ORDER BY events DESC, tier ASC",
        )?;
        let rows = stmt.query_map([], |row| {
            let tier: String = row.get(0)?;
            let sessions: i64 = row.get(1)?;
            let events: i64 = row.get(2)?;
            Ok(TrajectoryTierCount {
                tier,
                sessions: u32::try_from(sessions.max(0)).unwrap_or(u32::MAX),
                events: u32::try_from(events.max(0)).unwrap_or(u32::MAX),
            })
        })?;
        let mut by_tier = Vec::new();
        for row in rows {
            by_tier.push(row?);
        }

        Ok(TrajectoryStats {
            event_count: u64::try_from(event_count.max(0)).unwrap_or(0),
            session_count: u64::try_from(session_count.max(0)).unwrap_or(0),
            oldest_event_ms,
            newest_event_ms,
            by_tier,
        })
    }

    pub fn export_trajectory_events_jsonl(
        &self,
        project_id: Option<&str>,
        since_ms: Option<i64>,
    ) -> Result<String, StorageError> {
        let conn = self.lock()?;
        let mut stmt = conn.prepare(
            "SELECT id, v, session_id, project_id, seq, kind, actor,
                    provider_id, model_id, model_tier, credential_kind,
                    payload_json, created_at_ms
             FROM trajectory_events
             WHERE (?1 IS NULL OR project_id = ?1)
               AND (?2 IS NULL OR created_at_ms >= ?2)
             ORDER BY created_at_ms ASC, session_id ASC, seq ASC",
        )?;
        let rows = stmt.query_map(
            params![
                project_id.map(str::trim).filter(|s| !s.is_empty()),
                since_ms,
            ],
            row_to_trajectory_event,
        )?;

        let mut out = String::new();
        for row in rows {
            let ev = row?;
            let payload: Value =
                serde_json::from_str(&ev.payload_json).unwrap_or(Value::Object(Default::default()));
            let line = serde_json::json!({
                "v": ev.v,
                "sessionId": ev.session_id,
                "projectId": ev.project_id,
                "seq": ev.seq,
                "kind": ev.kind,
                "actor": ev.actor,
                "providerId": ev.provider_id,
                "modelId": ev.model_id,
                "modelTier": ev.model_tier,
                "credentialKind": ev.credential_kind,
                "payload": payload,
                "createdAtMs": ev.created_at_ms,
            });
            out.push_str(&serde_json::to_string(&line)?);
            out.push('\n');
        }
        Ok(out)
    }
}

fn row_to_policy_version(row: &Row<'_>) -> rusqlite::Result<PolicyVersionRecord> {
    let version: i64 = row.get(2)?;
    let active: i64 = row.get(6)?;
    Ok(PolicyVersionRecord {
        id: row.get(0)?,
        tier: row.get(1)?,
        version: u32::try_from(version.max(0)).unwrap_or(0),
        sha256: row.get(3)?,
        content: row.get(4)?,
        note: row.get(5)?,
        active: active != 0,
        promoted_at_ms: row.get(7)?,
    })
}

fn row_to_trajectory_compaction(row: &Row<'_>) -> rusqlite::Result<TrajectoryCompactionRecord> {
    let schema_version: i64 = row.get(2)?;
    let last_event_seq: i64 = row.get(3)?;
    let tier_mixed: i64 = row.get(7)?;
    Ok(TrajectoryCompactionRecord {
        session_id: row.get(0)?,
        project_id: row.get(1)?,
        schema_version: u32::try_from(schema_version.max(1)).unwrap_or(1),
        last_event_seq: u32::try_from(last_event_seq.max(0)).unwrap_or(0),
        primary_model_id: row.get(4)?,
        primary_provider_id: row.get(5)?,
        effective_tier: row.get(6)?,
        tier_mixed: tier_mixed != 0,
        metrics_json: row.get(8)?,
        narrative_json: row.get(9)?,
        created_at_ms: row.get(10)?,
        updated_at_ms: row.get(11)?,
    })
}

fn row_to_trajectory_event(row: &Row<'_>) -> rusqlite::Result<TrajectoryEventRecord> {
    let v: i64 = row.get(1)?;
    let seq: i64 = row.get(4)?;
    Ok(TrajectoryEventRecord {
        id: row.get(0)?,
        v: u32::try_from(v.max(1)).unwrap_or(1),
        session_id: row.get(2)?,
        project_id: row.get(3)?,
        seq: u32::try_from(seq.max(0)).unwrap_or(0),
        kind: row.get(5)?,
        actor: row.get(6)?,
        provider_id: row.get(7)?,
        model_id: row.get(8)?,
        model_tier: row.get(9)?,
        credential_kind: row.get(10)?,
        payload_json: row.get(11)?,
        created_at_ms: row.get(12)?,
    })
}

pub fn build_fts5_query(raw: &str) -> Option<String> {
    let mut terms = Vec::new();
    let mut current = String::new();

    for ch in raw.chars() {
        if ch.is_alphanumeric() {
            current.push(ch);
        } else if !current.is_empty() {
            terms.push(format!("\"{current}\"*"));
            current.clear();
        }
    }
    if !current.is_empty() {
        terms.push(format!("\"{current}\"*"));
    }

    if terms.is_empty() {
        None
    } else {
        Some(terms.join(" "))
    }
}

fn verify_fts5_available(conn: &Connection) -> Result<(), StorageError> {
    let enabled: i64 = conn.query_row(
        "SELECT sqlite_compileoption_used('ENABLE_FTS5')",
        [],
        |row| row.get(0),
    )?;
    if enabled == 0 {
        return Err(StorageError::Migration(
            "SQLite FTS5 extension is not enabled".to_string(),
        ));
    }
    Ok(())
}

fn run_migrations(conn: &mut Connection) -> Result<(), StorageError> {
    let current_version: i64 = conn.pragma_query_value(None, "user_version", |row| row.get(0))?;
    if current_version > LATEST_SCHEMA_VERSION {
        return Err(StorageError::Migration(format!(
            "database schema version {current_version} is newer than supported version {LATEST_SCHEMA_VERSION}"
        )));
    }

    if current_version < 1 {
        let tx = conn.transaction()?;
        tx.execute_batch(MIGRATION_V1_SQL)?;
        tx.pragma_update(None, "user_version", 1i64)?;
        tx.commit()?;
    }

    if current_version < 2 {
        let tx = conn.transaction()?;
        tx.execute_batch(MIGRATION_V2_SQL)?;
        tx.pragma_update(None, "user_version", 2i64)?;
        tx.commit()?;
    }

    if current_version < 3 {
        let tx = conn.transaction()?;
        tx.execute_batch(MIGRATION_V3_SQL)?;
        tx.pragma_update(None, "user_version", 3i64)?;
        tx.commit()?;
    }

    if current_version < 4 {
        let tx = conn.transaction()?;
        tx.execute_batch(MIGRATION_V4_SQL)?;
        tx.pragma_update(None, "user_version", 4i64)?;
        tx.commit()?;
    }

    if current_version < 5 {
        let tx = conn.transaction()?;
        tx.execute_batch(MIGRATION_V5_SQL)?;
        tx.pragma_update(None, "user_version", 5i64)?;
        tx.commit()?;
    }

    if current_version < 6 {
        let tx = conn.transaction()?;
        tx.execute_batch(MIGRATION_V6_SQL)?;
        tx.pragma_update(None, "user_version", 6i64)?;
        tx.commit()?;
    }

    if current_version < 7 {
        let tx = conn.transaction()?;
        tx.execute_batch(MIGRATION_V7_SQL)?;
        tx.pragma_update(None, "user_version", 7i64)?;
        tx.commit()?;
    }

    if current_version < 8 {
        let tx = conn.transaction()?;
        tx.execute_batch(MIGRATION_V8_SQL)?;
        tx.pragma_update(None, "user_version", 8i64)?;
        tx.commit()?;
    }

    if current_version < 9 {
        let tx = conn.transaction()?;
        tx.execute_batch(MIGRATION_V9_SQL)?;
        tx.pragma_update(None, "user_version", 9i64)?;
        tx.commit()?;
    }

    Ok(())
}

fn verify_foreign_keys(conn: &Connection) -> Result<(), StorageError> {
    let mut stmt = conn.prepare("PRAGMA foreign_key_check")?;
    let mut rows = stmt.query([])?;
    if let Some(row) = rows.next()? {
        let table: String = row.get(0)?;
        let rowid: i64 = row.get(1)?;
        return Err(StorageError::Migration(format!(
            "foreign key check failed on table '{table}' rowid {rowid}"
        )));
    }
    Ok(())
}

fn ensure_general_project(conn: &Connection) -> Result<(), StorageError> {
    let now = now_ms();
    conn.execute(
        "INSERT OR IGNORE INTO projects
            (id, name, kind, roots_json, settings_json, archived, created_at_ms, updated_at_ms)
         VALUES (?1, 'General', 'general', '[]', '{}', 0, ?2, ?2)",
        params![GENERAL_PROJECT_ID, now],
    )?;
    Ok(())
}

fn get_project_tx(conn: &Connection, id: &str) -> Result<Option<Project>, StorageError> {
    conn.query_row(
        "SELECT id, name, kind, roots_json, archived, created_at_ms, updated_at_ms
         FROM projects
         WHERE id = ?1",
        params![id],
        map_project_row,
    )
    .optional()
    .map_err(StorageError::from)
}

fn get_session_tx(conn: &Connection, id: &str) -> Result<Option<SessionSummary>, StorageError> {
    conn.query_row(
        "SELECT id, project_id, parent_session_id, fork_from_seq, title,
                model_provider, model_id, credential_kind, reasoning_effort,
                created_at_ms, updated_at_ms
         FROM sessions
         WHERE id = ?1",
        params![id],
        map_session_row,
    )
    .optional()
    .map_err(StorageError::from)
}

fn collect_artifact_shas(value: &Value, out: &mut HashSet<String>) {
    match value {
        Value::Object(map) => {
            let is_artifact_part = map
                .get("type")
                .and_then(Value::as_str)
                .is_some_and(|kind| matches!(kind, "artifact" | "artifactImage"));
            if is_artifact_part {
                if let Some(sha) = map.get("sha256").and_then(Value::as_str) {
                    if !sha.is_empty() {
                        out.insert(sha.to_string());
                    }
                }
            }
            for child in map.values() {
                collect_artifact_shas(child, out);
            }
        }
        Value::Array(items) => {
            for item in items {
                collect_artifact_shas(item, out);
            }
        }
        _ => {}
    }
}

pub fn render_session_markdown(session: &SessionSummary, messages: &[StoredMessage]) -> String {
    let mut out = String::new();
    out.push_str("# ");
    out.push_str(&session.title);
    out.push('\n');

    let mut meta = Vec::new();
    if let (Some(provider), Some(model)) = (&session.model_provider, &session.model_id) {
        meta.push(format!("- **Model:** `{provider}/{model}`"));
    }
    if let Some(cred) = &session.credential_kind {
        meta.push(format!("- **Route:** `{cred}`"));
    }
    if let (Some(parent), Some(seq)) = (&session.parent_session_id, session.fork_from_seq) {
        meta.push(format!("- **Forked from:** `{parent}` at message `{seq}`"));
    }
    if !meta.is_empty() {
        out.push('\n');
        for line in meta {
            out.push_str(&line);
            out.push('\n');
        }
    }

    for msg in messages {
        out.push_str("\n## ");
        out.push_str(match msg.role.as_str() {
            "user" => "User",
            "assistant" => "Assistant",
            "tool" => "Tool",
            "system" => "System",
            other => other,
        });
        out.push_str("\n\n");

        let mut rendered_any = false;
        if let Some(parts) = msg.json.get("parts").and_then(Value::as_array) {
            for part in parts {
                let kind = part.get("type").and_then(Value::as_str).unwrap_or("");
                match kind {
                    "text" => {
                        if let Some(text) = part.get("text").and_then(Value::as_str) {
                            if !text.is_empty() {
                                if rendered_any {
                                    out.push_str("\n\n");
                                }
                                out.push_str(text);
                                rendered_any = true;
                            }
                        }
                    }
                    "artifact" | "artifactImage" => {
                        let mime = part
                            .get("mime")
                            .and_then(Value::as_str)
                            .unwrap_or("application/octet-stream");
                        let sha = part.get("sha256").and_then(Value::as_str).unwrap_or("");
                        let short_sha: String = sha.chars().take(12).collect();
                        if rendered_any {
                            out.push_str("\n\n");
                        }
                        out.push_str(&format!("_[Image attachment: `{mime}` (`{short_sha}`)]_"));
                        rendered_any = true;
                    }
                    "image" => {
                        let mime = part
                            .get("media_type")
                            .or_else(|| part.get("mediaType"))
                            .and_then(Value::as_str)
                            .unwrap_or("image");
                        if rendered_any {
                            out.push_str("\n\n");
                        }
                        out.push_str(&format!("_[Image attachment: `{mime}`]_"));
                        rendered_any = true;
                    }
                    "toolCall" => {
                        let name = part
                            .get("name")
                            .and_then(Value::as_str)
                            .unwrap_or("unknown");
                        let args = part
                            .get("arguments")
                            .map(|val| serde_json::to_string_pretty(val).unwrap_or_default())
                            .unwrap_or_else(|| "{}".to_string());
                        if rendered_any {
                            out.push_str("\n\n");
                        }
                        out.push_str(&format!("**Tool call:** `{name}`\n```json\n{args}\n```"));
                        rendered_any = true;
                    }
                    "toolResult" => {
                        let call_id = part
                            .get("tool_call_id")
                            .or_else(|| part.get("toolCallId"))
                            .and_then(Value::as_str)
                            .unwrap_or("");
                        let is_error = part
                            .get("is_error")
                            .or_else(|| part.get("isError"))
                            .and_then(Value::as_bool)
                            .unwrap_or(false);
                        let content = part.get("content").and_then(Value::as_str).unwrap_or("");
                        let label = if is_error {
                            "Tool error"
                        } else {
                            "Tool result"
                        };
                        if rendered_any {
                            out.push_str("\n\n");
                        }
                        out.push_str(&format!("**{label}** (`{call_id}`):\n```\n{content}\n```"));
                        rendered_any = true;
                    }
                    _ => {}
                }
            }
        }

        if !rendered_any && !msg.search_text.is_empty() {
            out.push_str(&msg.search_text);
        }
        out.push('\n');
    }

    out
}

fn map_project_row(row: &Row<'_>) -> rusqlite::Result<Project> {
    let kind_str: String = row.get(2)?;
    let kind = ProjectKind::from_db_str(&kind_str).ok_or_else(|| {
        rusqlite::Error::FromSqlConversionFailure(
            2,
            rusqlite::types::Type::Text,
            Box::new(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                format!("unknown project kind '{kind_str}'"),
            )),
        )
    })?;

    let roots_json: String = row.get(3)?;
    let roots: Vec<String> = serde_json::from_str(&roots_json).map_err(|err| {
        rusqlite::Error::FromSqlConversionFailure(3, rusqlite::types::Type::Text, Box::new(err))
    })?;

    let archived_int: i64 = row.get(4)?;

    Ok(Project {
        id: row.get(0)?,
        name: row.get(1)?,
        kind,
        roots,
        archived: archived_int != 0,
        created_at_ms: row.get(5)?,
        updated_at_ms: row.get(6)?,
    })
}

fn map_session_row(row: &Row<'_>) -> rusqlite::Result<SessionSummary> {
    Ok(SessionSummary {
        id: row.get(0)?,
        project_id: row.get(1)?,
        parent_session_id: row.get(2)?,
        fork_from_seq: row.get(3)?,
        title: row.get(4)?,
        model_provider: row.get(5)?,
        model_id: row.get(6)?,
        credential_kind: row.get(7)?,
        reasoning_effort: row.get(8)?,
        created_at_ms: row.get(9)?,
        updated_at_ms: row.get(10)?,
    })
}

fn map_artifact_row(row: &Row<'_>) -> rusqlite::Result<ArtifactRecord> {
    Ok(ArtifactRecord {
        id: row.get(0)?,
        session_id: row.get(1)?,
        sha256: row.get(2)?,
        mime: row.get(3)?,
        bytes: row.get(4)?,
        rel_path: row.get(5)?,
        created_at_ms: row.get(6)?,
    })
}

fn get_local_endpoint_tx(
    conn: &Connection,
    id: &str,
) -> Result<Option<LocalEndpointRecord>, StorageError> {
    conn.query_row(
        "SELECT id, name, preset, base_url, enabled, created_at_ms, updated_at_ms
         FROM local_endpoints
         WHERE id = ?1",
        params![id],
        map_local_endpoint_row,
    )
    .optional()
    .map_err(StorageError::from)
}

fn map_local_endpoint_row(row: &Row<'_>) -> rusqlite::Result<LocalEndpointRecord> {
    let preset_str: String = row.get(2)?;
    let preset = LocalPreset::from_db_str(&preset_str).ok_or_else(|| {
        rusqlite::Error::FromSqlConversionFailure(
            2,
            rusqlite::types::Type::Text,
            Box::new(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                format!("unknown local preset '{preset_str}'"),
            )),
        )
    })?;
    let enabled_int: i64 = row.get(4)?;

    Ok(LocalEndpointRecord {
        id: row.get(0)?,
        name: row.get(1)?,
        preset,
        base_url: row.get(3)?,
        enabled: enabled_int != 0,
        created_at_ms: row.get(5)?,
        updated_at_ms: row.get(6)?,
    })
}

fn get_plan_tx(conn: &Connection, plan_id: &str) -> Result<Option<PlanRecord>, StorageError> {
    conn.query_row(
        "SELECT id, session_id, project_id, title, markdown, status, feedback,
                created_at_ms, updated_at_ms
         FROM plans
         WHERE id = ?1",
        params![plan_id],
        map_plan_row,
    )
    .optional()
    .map_err(StorageError::from)
}

fn map_plan_row(row: &Row<'_>) -> rusqlite::Result<PlanRecord> {
    let status_str: String = row.get(5)?;
    let status = PlanStatus::from_db_str(&status_str).ok_or_else(|| {
        rusqlite::Error::FromSqlConversionFailure(
            5,
            rusqlite::types::Type::Text,
            Box::new(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                format!("unknown plan status '{status_str}'"),
            )),
        )
    })?;

    Ok(PlanRecord {
        id: row.get(0)?,
        session_id: row.get(1)?,
        project_id: row.get(2)?,
        title: row.get(3)?,
        markdown: row.get(4)?,
        status,
        feedback: row.get(6)?,
        created_at_ms: row.get(7)?,
        updated_at_ms: row.get(8)?,
    })
}

fn get_review_proposal_tx(
    conn: &Connection,
    id: &str,
) -> Result<Option<ReviewProposalRecord>, StorageError> {
    conn.query_row(
        "SELECT id, kind, scope, project_id, target_path, title, proposed_content,
                base_sha256, status, created_at_ms, resolved_at_ms
         FROM review_proposals
         WHERE id = ?1",
        params![id],
        map_review_proposal_row,
    )
    .optional()
    .map_err(StorageError::from)
}

fn map_review_proposal_row(row: &Row<'_>) -> rusqlite::Result<ReviewProposalRecord> {
    let kind_str: String = row.get(1)?;
    let kind = ReviewProposalKind::from_db_str(&kind_str).ok_or_else(|| {
        rusqlite::Error::FromSqlConversionFailure(
            1,
            rusqlite::types::Type::Text,
            Box::new(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                format!("unknown review proposal kind '{kind_str}'"),
            )),
        )
    })?;

    let status_str: String = row.get(8)?;
    let status = ReviewProposalStatus::from_db_str(&status_str).ok_or_else(|| {
        rusqlite::Error::FromSqlConversionFailure(
            8,
            rusqlite::types::Type::Text,
            Box::new(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                format!("unknown review proposal status '{status_str}'"),
            )),
        )
    })?;

    Ok(ReviewProposalRecord {
        id: row.get(0)?,
        kind,
        scope: row.get(2)?,
        project_id: row.get(3)?,
        target_path: row.get(4)?,
        title: row.get(5)?,
        proposed_content: row.get(6)?,
        base_sha256: row.get(7)?,
        status,
        created_at_ms: row.get(9)?,
        resolved_at_ms: row.get(10)?,
    })
}

fn map_plugin_state_row(row: &Row<'_>) -> rusqlite::Result<PluginStateRecord> {
    let enabled_int: i64 = row.get(2)?;
    Ok(PluginStateRecord {
        plugin_id: row.get(0)?,
        scope_key: row.get(1)?,
        enabled: enabled_int != 0,
        install_path: row.get(3)?,
        source_url: row.get(4)?,
        trusted_digest: row.get(5)?,
        updated_at_ms: row.get(6)?,
    })
}

fn map_mcp_trust_row(row: &Row<'_>) -> rusqlite::Result<McpTrustRecord> {
    let approved_int: i64 = row.get(3)?;
    Ok(McpTrustRecord {
        server_key: row.get(0)?,
        server_identity: row.get(1)?,
        transport: row.get(2)?,
        approved_stdio: approved_int != 0,
        tool_fingerprints_json: row.get(4)?,
        catalog_json: row.get(5)?,
        updated_at_ms: row.get(6)?,
    })
}

fn get_schedule_tx(conn: &Connection, id: &str) -> Result<Option<ScheduleRecord>, StorageError> {
    conn.query_row(
        "SELECT id, project_id, name, prompt, cadence_kind, cadence_value, timezone,
                allow_web_tools, retention_days, max_duration_seconds, enabled, phase,
                next_run_at_ms, last_run_at_ms, consecutive_failures, backoff_until_ms,
                pause_reason, created_at_ms, updated_at_ms
         FROM schedules
         WHERE id = ?1",
        params![id],
        map_schedule_row,
    )
    .optional()
    .map_err(StorageError::from)
}

fn map_required_u32(row: &Row<'_>, index: usize) -> rusqlite::Result<u32> {
    let raw: i64 = row.get(index)?;
    u32::try_from(raw).map_err(|err| {
        rusqlite::Error::FromSqlConversionFailure(
            index,
            rusqlite::types::Type::Integer,
            Box::new(err),
        )
    })
}

fn map_schedule_row(row: &Row<'_>) -> rusqlite::Result<ScheduleRecord> {
    let cadence_str: String = row.get(4)?;
    let cadence_kind = ScheduleCadenceKind::from_db_str(&cadence_str).ok_or_else(|| {
        rusqlite::Error::FromSqlConversionFailure(
            4,
            rusqlite::types::Type::Text,
            Box::new(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                format!("unknown schedule cadence_kind '{cadence_str}'"),
            )),
        )
    })?;

    let phase_str: String = row.get(11)?;
    let phase = SchedulePhase::from_db_str(&phase_str).ok_or_else(|| {
        rusqlite::Error::FromSqlConversionFailure(
            11,
            rusqlite::types::Type::Text,
            Box::new(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                format!("unknown schedule phase '{phase_str}'"),
            )),
        )
    })?;

    let allow_web_int: i64 = row.get(7)?;
    let enabled_int: i64 = row.get(10)?;

    Ok(ScheduleRecord {
        id: row.get(0)?,
        project_id: row.get(1)?,
        name: row.get(2)?,
        prompt: row.get(3)?,
        cadence_kind,
        cadence_value: row.get(5)?,
        timezone: row.get(6)?,
        allow_web_tools: allow_web_int != 0,
        retention_days: map_required_u32(row, 8)?,
        max_duration_seconds: map_required_u32(row, 9)?,
        enabled: enabled_int != 0,
        phase,
        next_run_at_ms: row.get(12)?,
        last_run_at_ms: row.get(13)?,
        consecutive_failures: map_required_u32(row, 14)?,
        backoff_until_ms: row.get(15)?,
        pause_reason: row.get(16)?,
        created_at_ms: row.get(17)?,
        updated_at_ms: row.get(18)?,
    })
}

fn get_schedule_run_tx(
    conn: &Connection,
    id: &str,
) -> Result<Option<ScheduleRunRecord>, StorageError> {
    conn.query_row(
        "SELECT id, schedule_id, project_id, session_id, status,
                started_at_ms, finished_at_ms, summary, error, created_at_ms
         FROM schedule_runs
         WHERE id = ?1",
        params![id],
        map_schedule_run_row,
    )
    .optional()
    .map_err(StorageError::from)
}

fn map_schedule_run_row(row: &Row<'_>) -> rusqlite::Result<ScheduleRunRecord> {
    let status_str: String = row.get(4)?;
    let status = ScheduleRunStatus::from_db_str(&status_str).ok_or_else(|| {
        rusqlite::Error::FromSqlConversionFailure(
            4,
            rusqlite::types::Type::Text,
            Box::new(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                format!("unknown schedule run status '{status_str}'"),
            )),
        )
    })?;

    Ok(ScheduleRunRecord {
        id: row.get(0)?,
        schedule_id: row.get(1)?,
        project_id: row.get(2)?,
        session_id: row.get(3)?,
        status,
        started_at_ms: row.get(5)?,
        finished_at_ms: row.get(6)?,
        summary: row.get(7)?,
        error: row.get(8)?,
        created_at_ms: row.get(9)?,
    })
}

fn map_hooks_trust_row(row: &Row<'_>) -> rusqlite::Result<HooksTrustRecord> {
    Ok(HooksTrustRecord {
        project_id: row.get(0)?,
        dir_path: row.get(1)?,
        sha256_manifest_json: row.get(2)?,
        aggregate_sha256: row.get(3)?,
        approved_at_ms: row.get(4)?,
    })
}

fn validate_credential_provider_id(raw: &str) -> Result<String, StorageError> {
    let normalized = raw.trim().to_ascii_lowercase();
    if normalized.is_empty() {
        return Err(StorageError::InvalidInput(
            "credential account provider_id must not be empty".to_string(),
        ));
    }
    Ok(normalized)
}

fn validate_credential_label(raw: &str) -> Result<String, StorageError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(StorageError::InvalidInput(
            "credential account label must not be empty".to_string(),
        ));
    }
    if trimmed.chars().count() > MAX_CREDENTIAL_LABEL_CHARS {
        return Err(StorageError::InvalidInput(format!(
            "credential account label exceeds {MAX_CREDENTIAL_LABEL_CHARS} characters"
        )));
    }
    Ok(redact_text(trimmed).text)
}

fn normalize_credential_hint(raw: Option<&str>) -> Option<String> {
    raw.map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| redact_text(s).text)
}

fn get_credential_account_tx(
    conn: &Connection,
    id: &str,
) -> Result<Option<CredentialAccountRecord>, StorageError> {
    conn.query_row(
        "SELECT id, kind, provider_id, label, secret_id, masked_hint,
                is_default, created_at_ms, updated_at_ms
         FROM credential_accounts
         WHERE id = ?1",
        params![id],
        map_credential_account_row,
    )
    .optional()
    .map_err(StorageError::from)
}

fn map_credential_account_row(row: &Row<'_>) -> rusqlite::Result<CredentialAccountRecord> {
    let kind_str: String = row.get(1)?;
    let kind = CredentialAccountKind::from_db_str(&kind_str).ok_or_else(|| {
        rusqlite::Error::FromSqlConversionFailure(
            1,
            rusqlite::types::Type::Text,
            Box::new(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                format!("unknown credential account kind '{kind_str}'"),
            )),
        )
    })?;
    let is_default_int: i64 = row.get(6)?;

    Ok(CredentialAccountRecord {
        id: row.get(0)?,
        kind,
        provider_id: row.get(2)?,
        label: row.get(3)?,
        secret_id: row.get(4)?,
        masked_hint: row.get(5)?,
        is_default: is_default_int != 0,
        created_at_ms: row.get(7)?,
        updated_at_ms: row.get(8)?,
    })
}

fn map_optional_u32(row: &Row<'_>, index: usize) -> rusqlite::Result<Option<u32>> {
    let raw: Option<i64> = row.get(index)?;
    raw.map(|value| {
        u32::try_from(value).map_err(|err| {
            rusqlite::Error::FromSqlConversionFailure(
                index,
                rusqlite::types::Type::Integer,
                Box::new(err),
            )
        })
    })
    .transpose()
}

fn map_local_model_override_row(row: &Row<'_>) -> rusqlite::Result<LocalModelOverrideRecord> {
    let supports_tool_calling: Option<i64> = row.get(4)?;
    let supports_vision: Option<i64> = row.get(5)?;

    Ok(LocalModelOverrideRecord {
        endpoint_id: row.get(0)?,
        model_id: row.get(1)?,
        context_window: map_optional_u32(row, 2)?,
        max_output_tokens: map_optional_u32(row, 3)?,
        supports_tool_calling: supports_tool_calling.map(|v| v != 0),
        supports_vision: supports_vision.map(|v| v != 0),
        reasoning_wire_format: row.get(6)?,
        updated_at_ms: row.get(7)?,
    })
}

fn next_checkpoint_timestamp_ms(conn: &Connection, session_id: &str) -> Result<i64, StorageError> {
    let max_checkpoint: Option<i64> = conn
        .query_row(
            "SELECT MAX(created_at_ms) FROM checkpoints WHERE session_id = ?1",
            params![session_id],
            |row| row.get(0),
        )
        .optional()?
        .flatten();
    let max_ledger: Option<i64> = conn
        .query_row(
            "SELECT MAX(recorded_at_ms) FROM write_ledger WHERE session_id = ?1",
            params![session_id],
            |row| row.get(0),
        )
        .optional()?
        .flatten();
    let max_existing = match (max_checkpoint, max_ledger) {
        (Some(a), Some(b)) => Some(a.max(b)),
        (Some(a), None) | (None, Some(a)) => Some(a),
        (None, None) => None,
    };
    let now = now_ms();
    Ok(match max_existing {
        Some(prev) if prev >= now => prev + 1,
        _ => now,
    })
}

fn map_checkpoint_row(row: &Row<'_>) -> rusqlite::Result<CheckpointRecord> {
    let kind_str: String = row.get(4)?;
    let kind = CheckpointKind::from_db_str(&kind_str).ok_or_else(|| {
        rusqlite::Error::FromSqlConversionFailure(
            4,
            rusqlite::types::Type::Text,
            Box::new(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                format!("unknown checkpoint kind '{kind_str}'"),
            )),
        )
    })?;

    Ok(CheckpointRecord {
        id: row.get(0)?,
        session_id: row.get(1)?,
        project_id: row.get(2)?,
        seq: row.get(3)?,
        kind,
        tool_name: row.get(5)?,
        summary: row.get(6)?,
        created_at_ms: row.get(7)?,
    })
}

fn map_checkpoint_entry_row(row: &Row<'_>) -> rusqlite::Result<CheckpointEntryRecord> {
    let state_str: String = row.get(2)?;
    let state = CheckpointEntryState::from_db_str(&state_str).ok_or_else(|| {
        rusqlite::Error::FromSqlConversionFailure(
            2,
            rusqlite::types::Type::Text,
            Box::new(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                format!("unknown checkpoint entry state '{state_str}'"),
            )),
        )
    })?;

    Ok(CheckpointEntryRecord {
        checkpoint_id: row.get(0)?,
        path: row.get(1)?,
        state,
        blake3_hash: row.get(3)?,
        bytes: row.get(4)?,
    })
}

fn validate_local_endpoint_name(raw: &str) -> Result<String, StorageError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(StorageError::InvalidInput(
            "local endpoint name must not be empty".to_string(),
        ));
    }
    Ok(trimmed.to_string())
}

fn validate_local_endpoint_url(raw: &str) -> Result<String, StorageError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(StorageError::InvalidInput(
            "local endpoint base_url must not be empty".to_string(),
        ));
    }
    let parsed = Url::parse(trimmed).map_err(|err| {
        StorageError::InvalidInput(format!(
            "invalid local endpoint base_url '{trimmed}': {err}"
        ))
    })?;
    if !matches!(parsed.scheme(), "http" | "https") {
        return Err(StorageError::InvalidInput(format!(
            "local endpoint base_url must use http:// or https://, got '{}'",
            parsed.scheme()
        )));
    }
    let after_scheme = trimmed
        .split_once("://")
        .map(|(_, rest)| rest)
        .unwrap_or("");
    if !parsed.has_host() || after_scheme.is_empty() || after_scheme.starts_with('/') {
        return Err(StorageError::InvalidInput(
            "local endpoint base_url must include a host".to_string(),
        ));
    }
    Ok(trimmed.trim_end_matches('/').to_string())
}

fn validate_project_name(raw: &str) -> Result<String, StorageError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(StorageError::InvalidInput(
            "project name must not be empty".to_string(),
        ));
    }
    Ok(trimmed.to_string())
}

fn normalize_roots(roots: Vec<String>) -> Vec<String> {
    let mut seen = HashSet::new();
    let mut normalized = Vec::with_capacity(roots.len());
    for root in roots {
        let trimmed = root.trim();
        if !trimmed.is_empty() && seen.insert(trimmed.to_string()) {
            normalized.push(trimmed.to_string());
        }
    }
    normalized
}

fn serialize_redacted_recap(recap: Option<&Value>) -> Result<Option<String>, StorageError> {
    match recap {
        Some(value) => {
            let (redacted, _) = redact_json(value, &HashSet::new());
            Ok(Some(serde_json::to_string(&redacted)?))
        }
        None => Ok(None),
    }
}

fn prepare_message_rows(
    messages: &[StoredMessage],
    withheld_tool_call_ids: &HashSet<String>,
) -> Result<Vec<PreparedMessageRow>, StorageError> {
    let mut prepared = Vec::with_capacity(messages.len());
    let mut seen_seqs = HashSet::with_capacity(messages.len());

    for msg in messages {
        if msg.seq < 0 {
            return Err(StorageError::InvalidInput(format!(
                "message seq must be non-negative, got {}",
                msg.seq
            )));
        }
        if !seen_seqs.insert(msg.seq) {
            return Err(StorageError::InvalidInput(format!(
                "duplicate message seq {}",
                msg.seq
            )));
        }

        let (redacted_json, _) = redact_json(&msg.json, withheld_tool_call_ids);
        let json_str = serde_json::to_string(&redacted_json)?;
        let search_text = redact_text(&msg.search_text).text;
        prepared.push(PreparedMessageRow {
            seq: msg.seq,
            role: msg.role.clone(),
            json_str,
            search_text,
            created_at_ms: msg.created_at_ms,
        });
    }
    prepared.sort_by_key(|row| row.seq);
    Ok(prepared)
}

fn replace_session_messages_tx(
    tx: &rusqlite::Transaction<'_>,
    session_id: &str,
    prepared: &[PreparedMessageRow],
) -> Result<bool, StorageError> {
    let exists: Option<i64> = tx
        .query_row(
            "SELECT 1 FROM sessions WHERE id = ?1",
            params![session_id],
            |row| row.get(0),
        )
        .optional()?;
    if exists.is_none() {
        return Err(StorageError::NotFound(format!("session '{session_id}'")));
    }

    let existing: Vec<ExistingMessageRow> = {
        let mut stmt = tx.prepare(
            "SELECT id, seq, role, json, search_text, created_at_ms
             FROM messages
             WHERE session_id = ?1
             ORDER BY seq ASC",
        )?;
        let rows = stmt.query_map(params![session_id], |row| {
            Ok(ExistingMessageRow {
                id: row.get(0)?,
                seq: row.get(1)?,
                role: row.get(2)?,
                json_str: row.get(3)?,
                search_text: row.get(4)?,
                created_at_ms: row.get(5)?,
            })
        })?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row?);
        }
        out
    };

    let mut prefix_len = 0;
    let min_len = existing.len().min(prepared.len());
    while prefix_len < min_len
        && existing[prefix_len].seq == prepared[prefix_len].seq
        && message_content_eq(&existing[prefix_len], &prepared[prefix_len])
    {
        prefix_len += 1;
    }

    let max_suffix = (existing.len() - prefix_len).min(prepared.len() - prefix_len);
    let mut suffix_len = 0;
    while suffix_len < max_suffix
        && message_content_eq(
            &existing[existing.len() - 1 - suffix_len],
            &prepared[prepared.len() - 1 - suffix_len],
        )
    {
        suffix_len += 1;
    }

    if prefix_len == existing.len() && prefix_len == prepared.len() {
        return Ok(false);
    }

    let old_mid_end = existing.len() - suffix_len;
    let new_mid_end = prepared.len() - suffix_len;

    if prefix_len < old_mid_end {
        let mut delete_stmt = tx.prepare("DELETE FROM messages WHERE id = ?1")?;
        for row in &existing[prefix_len..old_mid_end] {
            delete_stmt.execute(params![row.id])?;
        }
    }

    if suffix_len > 0 {
        let shifted: Vec<(i64, i64)> = existing[old_mid_end..]
            .iter()
            .zip(&prepared[new_mid_end..])
            .filter(|(old_row, new_row)| old_row.seq != new_row.seq)
            .map(|(old_row, new_row)| (old_row.id, new_row.seq))
            .collect();

        if !shifted.is_empty() {
            let mut temp_shift_stmt = tx.prepare("UPDATE messages SET seq = -id WHERE id = ?1")?;
            for &(row_id, _) in &shifted {
                temp_shift_stmt.execute(params![row_id])?;
            }

            let mut final_shift_stmt = tx.prepare("UPDATE messages SET seq = ?1 WHERE id = ?2")?;
            for &(row_id, target_seq) in &shifted {
                final_shift_stmt.execute(params![target_seq, row_id])?;
            }
        }
    }

    if prefix_len < new_mid_end {
        let mut insert_stmt = tx.prepare(
            "INSERT INTO messages (session_id, seq, role, json, search_text, created_at_ms)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        )?;
        for row in &prepared[prefix_len..new_mid_end] {
            insert_stmt.execute(params![
                session_id,
                row.seq,
                row.role,
                row.json_str,
                row.search_text,
                row.created_at_ms
            ])?;
        }
    }

    Ok(true)
}

fn message_content_eq(existing: &ExistingMessageRow, prepared: &PreparedMessageRow) -> bool {
    existing.role == prepared.role
        && existing.json_str == prepared.json_str
        && existing.search_text == prepared.search_text
        && existing.created_at_ms == prepared.created_at_ms
}

fn merge_findings(target: &mut BTreeMap<SecretKind, usize>, counts: BTreeMap<SecretKind, usize>) {
    for (kind, count) in counts {
        if count > 0 {
            *target.entry(kind).or_insert(0) += count;
        }
    }
}

fn redact_serialized_json(
    raw: &str,
) -> Result<(String, BTreeMap<SecretKind, usize>), StorageError> {
    match serde_json::from_str::<Value>(raw) {
        Ok(value) => {
            let (redacted, counts) = redact_json(&value, &HashSet::new());
            if counts.is_empty() {
                Ok((raw.to_string(), counts))
            } else {
                Ok((serde_json::to_string(&redacted)?, counts))
            }
        }
        Err(_) => {
            let outcome = redact_text(raw);
            Ok((outcome.text, outcome.counts))
        }
    }
}

fn collect_pending_scrub(conn: &Connection) -> Result<PendingScrub, StorageError> {
    let mut message_updates = Vec::new();
    let mut recap_updates = Vec::new();
    let mut report = ScrubReport::default();

    {
        let mut stmt = conn.prepare("SELECT id, json, search_text FROM messages")?;
        let rows = stmt.query_map([], |row| {
            Ok((
                row.get::<_, i64>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
            ))
        })?;

        for row in rows {
            let (row_id, json_raw, search_raw) = row?;
            let (redacted_json, json_counts) = redact_serialized_json(&json_raw)?;
            let search_outcome = redact_text(&search_raw);

            if !json_counts.is_empty() || !search_outcome.counts.is_empty() {
                report.messages_scrubbed += 1;
                merge_findings(&mut report.findings_by_kind, json_counts);
                merge_findings(&mut report.findings_by_kind, search_outcome.counts);
                message_updates.push((row_id, redacted_json, search_outcome.text));
            }
        }
    }

    {
        let mut stmt = conn.prepare(
            "SELECT id, compact_recap_json FROM sessions WHERE compact_recap_json IS NOT NULL",
        )?;
        let rows = stmt.query_map([], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
        })?;

        for row in rows {
            let (session_id, recap_raw) = row?;
            let (redacted_recap, recap_counts) = redact_serialized_json(&recap_raw)?;
            if !recap_counts.is_empty() {
                report.recaps_scrubbed += 1;
                merge_findings(&mut report.findings_by_kind, recap_counts);
                recap_updates.push((session_id, redacted_recap));
            }
        }
    }

    Ok(PendingScrub {
        message_updates,
        recap_updates,
        report,
    })
}

pub(crate) fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| i64::try_from(duration.as_millis()).unwrap_or(i64::MAX))
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use tempfile::tempdir;

    fn sample_message(seq: i64, role: &str, text: &str, created_at_ms: i64) -> StoredMessage {
        StoredMessage {
            seq,
            role: role.to_string(),
            json: json!({
                "role": role,
                "content": [{ "type": "text", "text": text }]
            }),
            search_text: text.to_string(),
            created_at_ms,
        }
    }

    #[test]
    fn file_db_enables_wal_fts5_foreign_keys_and_idempotent_migrations() {
        let dir = tempdir().unwrap();
        let db_path = dir.path().join("nested").join("seri.db");

        let db = Database::open(&db_path).unwrap();
        {
            let conn = db.lock().unwrap();
            let journal_mode: String = conn
                .pragma_query_value(None, "journal_mode", |r| r.get(0))
                .unwrap();
            let busy_timeout: i64 = conn
                .pragma_query_value(None, "busy_timeout", |r| r.get(0))
                .unwrap();
            let foreign_keys: i64 = conn
                .pragma_query_value(None, "foreign_keys", |r| r.get(0))
                .unwrap();
            let user_version: i64 = conn
                .pragma_query_value(None, "user_version", |r| r.get(0))
                .unwrap();

            assert_eq!(journal_mode.to_ascii_lowercase(), "wal");
            assert_eq!(busy_timeout, BUSY_TIMEOUT_MS);
            assert_eq!(foreign_keys, 1);
            assert_eq!(user_version, LATEST_SCHEMA_VERSION);
        }

        let projects = db.list_projects(true).unwrap();
        assert_eq!(projects.len(), 1);
        assert_eq!(projects[0].id, GENERAL_PROJECT_ID);
        assert_eq!(projects[0].kind, ProjectKind::General);
        assert!(projects[0].roots.is_empty());

        drop(db);

        // Re-opening is idempotent and does not duplicate General.
        let reopened = Database::open(&db_path).unwrap();
        let reopened_projects = reopened.list_projects(true).unwrap();
        assert_eq!(reopened_projects.len(), 1);
        assert_eq!(reopened_projects[0].id, GENERAL_PROJECT_ID);
    }

    #[test]
    fn project_crud_protects_general_and_cascades_sessions_on_delete() {
        let db = Database::open_in_memory().unwrap();

        assert!(matches!(
            db.delete_project(GENERAL_PROJECT_ID),
            Err(StorageError::ProtectedResource(_))
        ));
        assert!(matches!(
            db.update_project(
                GENERAL_PROJECT_ID,
                UpdateProjectInput {
                    archived: Some(true),
                    ..Default::default()
                }
            ),
            Err(StorageError::ProtectedResource(_))
        ));
        assert!(matches!(
            db.update_project(
                GENERAL_PROJECT_ID,
                UpdateProjectInput {
                    roots: Some(vec!["/tmp/not-allowed".to_string()]),
                    ..Default::default()
                }
            ),
            Err(StorageError::ProtectedResource(_))
        ));
        assert!(matches!(
            db.create_project(CreateProjectInput {
                name: "   ".to_string(),
                roots: vec![],
            }),
            Err(StorageError::InvalidInput(_))
        ));

        let created = db
            .create_project(CreateProjectInput {
                name: "  Seri Core  ".to_string(),
                roots: vec![
                    "/repo/seri".to_string(),
                    " ".to_string(),
                    "/repo/seri".to_string(),
                    "/repo/docs".to_string(),
                ],
            })
            .unwrap();
        assert_eq!(created.name, "Seri Core");
        assert_eq!(created.kind, ProjectKind::Workspace);
        assert_eq!(created.roots, vec!["/repo/seri", "/repo/docs"]);
        assert!(!created.archived);

        let all_active = db.list_projects(false).unwrap();
        assert_eq!(all_active.len(), 2);
        assert_eq!(all_active[0].id, GENERAL_PROJECT_ID);
        assert_eq!(all_active[1].id, created.id);

        let updated = db
            .update_project(
                &created.id,
                UpdateProjectInput {
                    name: Some("Seri Desktop".to_string()),
                    roots: Some(vec!["/repo/seri-desk".to_string()]),
                    archived: Some(true),
                },
            )
            .unwrap();
        assert_eq!(updated.name, "Seri Desktop");
        assert_eq!(updated.roots, vec!["/repo/seri-desk"]);
        assert!(updated.archived);

        assert_eq!(db.list_projects(false).unwrap().len(), 1);
        assert_eq!(db.list_projects(true).unwrap().len(), 2);

        let s1 = db
            .create_session(CreateSessionInput {
                project_id: created.id.clone(),
                title: Some("Alpha".to_string()),
            })
            .unwrap();
        let s2 = db
            .create_session(CreateSessionInput {
                project_id: created.id.clone(),
                title: None,
            })
            .unwrap();
        assert_eq!(s2.title, DEFAULT_SESSION_TITLE);

        let deleted_sessions = db.delete_project(&created.id).unwrap();
        assert_eq!(deleted_sessions.len(), 2);
        assert!(deleted_sessions.contains(&s1.id));
        assert!(deleted_sessions.contains(&s2.id));
        assert!(db.get_project(&created.id).unwrap().is_none());
        assert!(db.get_session(&s1.id).unwrap().is_none());
        assert!(db.list_sessions(&created.id).unwrap().is_empty());
    }

    #[test]
    fn session_crud_validates_project_and_deletes_idempotently() {
        let db = Database::open_in_memory().unwrap();

        assert!(matches!(
            db.create_session(CreateSessionInput {
                project_id: "nonexistent".to_string(),
                title: Some("Orphan".to_string()),
            }),
            Err(StorageError::NotFound(_))
        ));

        let session = db
            .create_session(CreateSessionInput {
                project_id: GENERAL_PROJECT_ID.to_string(),
                title: Some("  Brainstorm  ".to_string()),
            })
            .unwrap();
        assert_eq!(session.title, "Brainstorm");
        assert_eq!(db.list_sessions(GENERAL_PROJECT_ID).unwrap().len(), 1);
        assert!(db.session_exists(&session.id).unwrap());

        assert!(db.delete_session(&session.id).unwrap());
        assert!(!db.delete_session(&session.id).unwrap());
        assert!(!db.session_exists(&session.id).unwrap());
    }

    #[test]
    fn diff_based_message_writes_preserve_unchanged_rowids_and_redact_secrets() {
        let db = Database::open_in_memory().unwrap();
        let session = db
            .create_session(CreateSessionInput {
                project_id: GENERAL_PROJECT_ID.to_string(),
                title: Some("Diff test".to_string()),
            })
            .unwrap();

        let rowids_for = |session_id: &str| -> Vec<(i64, i64)> {
            let conn = db.lock().unwrap();
            let mut stmt = conn
                .prepare("SELECT id, seq FROM messages WHERE session_id = ?1 ORDER BY seq ASC")
                .unwrap();
            stmt.query_map(params![session_id], |r| Ok((r.get(0)?, r.get(1)?)))
                .unwrap()
                .map(|r| r.unwrap())
                .collect()
        };

        let m0 = sample_message(0, "user", "prefix message", 1000);
        let m1 = sample_message(1, "assistant", "middle message", 1001);
        let m2 = sample_message(2, "user", "suffix message alpha", 1002);
        let m3 = sample_message(3, "assistant", "suffix message beta", 1003);

        db.replace_session_messages(
            &session.id,
            &[m0.clone(), m1.clone(), m2.clone(), m3.clone()],
            &HashSet::new(),
        )
        .unwrap();
        let initial_ids = rowids_for(&session.id);
        assert_eq!(initial_ids.len(), 4);

        // No-op write preserves every rowid.
        db.replace_session_messages(
            &session.id,
            &[m0.clone(), m1.clone(), m2.clone(), m3.clone()],
            &HashSet::new(),
        )
        .unwrap();
        assert_eq!(rowids_for(&session.id), initial_ids);

        // Insert a message in the middle (between seq 0 and seq 2) shifting suffix seqs up.
        let inserted_a = sample_message(1, "assistant", "inserted one", 1010);
        let inserted_b = sample_message(2, "user", "inserted two", 1011);
        let mut shifted_m2 = m2.clone();
        shifted_m2.seq = 3;
        let mut shifted_m3 = m3.clone();
        shifted_m3.seq = 4;

        db.replace_session_messages(
            &session.id,
            &[
                m0.clone(),
                inserted_a.clone(),
                inserted_b.clone(),
                shifted_m2.clone(),
                shifted_m3.clone(),
            ],
            &HashSet::new(),
        )
        .unwrap();

        let after_insert_ids = rowids_for(&session.id);
        assert_eq!(after_insert_ids.len(), 5);
        assert_eq!(
            after_insert_ids[0],
            (initial_ids[0].0, 0),
            "prefix rowid preserved"
        );
        assert_eq!(
            after_insert_ids[3],
            (initial_ids[2].0, 3),
            "suffix[0] rowid preserved & shifted"
        );
        assert_eq!(
            after_insert_ids[4],
            (initial_ids[3].0, 4),
            "suffix[1] rowid preserved & shifted"
        );

        // FTS5 still finds the preserved suffix message with its updated seq.
        let hits = db
            .search_messages(Some(GENERAL_PROJECT_ID), "suffix alpha", 10)
            .unwrap();
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].seq, 3);

        // Secrets and withheld tool-call args are redacted before persisting.
        let secret_msg = StoredMessage {
            seq: 5,
            role: "assistant".to_string(),
            json: json!({
                "role": "assistant",
                "content": [
                    { "type": "text", "text": "Use key sk-ant-api03-1234567890abcdefghij4321" },
                    {
                        "type": "tool-call",
                        "toolCallId": "denied-1",
                        "toolName": "shell",
                        "input": { "command": "cat ~/.ssh/id_rsa" }
                    }
                ]
            }),
            search_text: "Use key sk-ant-api03-1234567890abcdefghij4321".to_string(),
            created_at_ms: 1020,
        };
        let withheld = HashSet::from(["denied-1".to_string()]);

        db.replace_session_messages(
            &session.id,
            &[
                m0, inserted_a, inserted_b, shifted_m2, shifted_m3, secret_msg,
            ],
            &withheld,
        )
        .unwrap();

        let loaded = db.load_session_messages(&session.id).unwrap();
        assert_eq!(loaded.len(), 6);
        assert_eq!(
            loaded[5].json["content"][0]["text"],
            "Use key [redacted:anthropic-key:4321]"
        );
        assert_eq!(
            loaded[5].json["content"][1]["input"]["command"],
            "[redacted:withheld]"
        );
        assert_eq!(
            loaded[5].search_text,
            "Use key [redacted:anthropic-key:4321]"
        );
        assert_eq!(db.scan_secrets().unwrap().messages_scrubbed, 0);
    }

    #[test]
    fn fts5_search_scopes_by_project_and_handles_special_characters() {
        let db = Database::open_in_memory().unwrap();
        let proj_a = db
            .create_project(CreateProjectInput {
                name: "Alpha".to_string(),
                roots: vec!["/a".to_string()],
            })
            .unwrap();
        let proj_b = db
            .create_project(CreateProjectInput {
                name: "Beta".to_string(),
                roots: vec!["/b".to_string()],
            })
            .unwrap();

        let s_a = db
            .create_session(CreateSessionInput {
                project_id: proj_a.id.clone(),
                title: Some("Auth debug".to_string()),
            })
            .unwrap();
        let s_b = db
            .create_session(CreateSessionInput {
                project_id: proj_b.id.clone(),
                title: Some("Other debug".to_string()),
            })
            .unwrap();

        db.replace_session_messages(
            &s_a.id,
            &[sample_message(
                0,
                "user",
                "Investigate foo-bar authentication OR timeout in seri-desk",
                2000,
            )],
            &HashSet::new(),
        )
        .unwrap();
        db.replace_session_messages(
            &s_b.id,
            &[sample_message(
                0,
                "user",
                "Investigate foo-bar deployment pipeline",
                2001,
            )],
            &HashSet::new(),
        )
        .unwrap();

        // Hyphenated, unclosed quotes, boolean operators, wildcards never error.
        let all_hits = db.search_messages(None, "foo-bar", 10).unwrap();
        assert_eq!(all_hits.len(), 2);

        let scoped = db
            .search_messages(Some(&proj_a.id), "\"foo-bar\" OR", 10)
            .unwrap();
        assert_eq!(scoped.len(), 1);
        assert_eq!(scoped[0].session_id, s_a.id);
        assert_eq!(scoped[0].project_id, proj_a.id);
        assert_eq!(scoped[0].session_title, "Auth debug");

        assert!(db
            .search_messages(None, "\"unclosed", 10)
            .unwrap()
            .is_empty());
        assert!(db
            .search_messages(None, "---\"\"\"***()", 10)
            .unwrap()
            .is_empty());
        assert!(db.search_messages(None, "   ", 10).unwrap().is_empty());
        assert_eq!(
            build_fts5_query("foo-bar \"unclosed"),
            Some("\"foo\"* \"bar\"* \"unclosed\"*".to_string())
        );
    }

    #[test]
    fn settings_roundtrip_and_overwrite() {
        let db = Database::open_in_memory().unwrap();
        assert_eq!(db.get_setting("theme").unwrap(), None);

        db.set_setting("theme", &json!({"mode": "dark", "density": "compact"}))
            .unwrap();
        assert_eq!(
            db.get_setting("theme").unwrap(),
            Some(json!({"mode": "dark", "density": "compact"}))
        );

        db.set_setting("theme", &json!({"mode": "dark", "density": "comfortable"}))
            .unwrap();
        assert_eq!(
            db.get_setting("theme").unwrap(),
            Some(json!({"mode": "dark", "density": "comfortable"}))
        );
    }

    #[test]
    fn scan_and_scrub_secrets_cleans_messages_fts_recaps_and_vacuums_file_db() {
        let dir = tempdir().unwrap();
        let db_path = dir.path().join("scrub.db");
        let db = Database::open(&db_path).unwrap();

        let session = db
            .create_session(CreateSessionInput {
                project_id: GENERAL_PROJECT_ID.to_string(),
                title: Some("Legacy session".to_string()),
            })
            .unwrap();

        let raw_ghp = "ghp_1234567890abcdefghijWXYZ";
        let raw_xai = "xai-1234567890abcdefghij9012";

        // Simulate legacy unredacted rows inserted prior to a new redaction rule.
        {
            let conn = db.lock().unwrap();
            conn.execute(
                "INSERT INTO messages (session_id, seq, role, json, search_text, created_at_ms)
                 VALUES (?1, 0, 'user', ?2, ?3, 5000)",
                params![
                    session.id,
                    json!({"text": format!("token {raw_ghp}")}).to_string(),
                    format!("token {raw_ghp}")
                ],
            )
            .unwrap();
            conn.execute(
                "UPDATE sessions SET compact_recap_json = ?1 WHERE id = ?2",
                params![
                    json!({"summary": format!("used {raw_xai}")}).to_string(),
                    session.id
                ],
            )
            .unwrap();
        }

        let scan = db.scan_secrets().unwrap();
        assert_eq!(scan.messages_scrubbed, 1);
        assert_eq!(scan.recaps_scrubbed, 1);
        assert_eq!(scan.findings_by_kind.get(&SecretKind::GithubPat), Some(&2));
        assert_eq!(scan.findings_by_kind.get(&SecretKind::XaiKey), Some(&1));

        let scrub = db.scrub_secrets().unwrap();
        assert_eq!(scrub, scan);

        let after_scan = db.scan_secrets().unwrap();
        assert_eq!(after_scan.messages_scrubbed, 0);
        assert_eq!(after_scan.recaps_scrubbed, 0);
        assert!(after_scan.findings_by_kind.is_empty());

        let loaded = db.load_session_messages(&session.id).unwrap();
        assert_eq!(loaded[0].json["text"], "token [redacted:github-pat:WXYZ]");
        assert_eq!(loaded[0].search_text, "token [redacted:github-pat:WXYZ]");

        // FTS5 index no longer matches the raw leaked secret.
        assert!(db.search_messages(None, raw_ghp, 10).unwrap().is_empty());

        let recap_str: String = db
            .lock()
            .unwrap()
            .query_row(
                "SELECT compact_recap_json FROM sessions WHERE id = ?1",
                params![session.id],
                |r| r.get(0),
            )
            .unwrap();
        assert!(!recap_str.contains(raw_xai));
        assert!(recap_str.contains("[redacted:xai-key:9012]"));
    }

    #[test]
    fn migration_v1_to_v2_preserves_existing_data_and_creates_provider_tables() {
        let dir = tempdir().unwrap();
        let db_path = dir.path().join("upgrade.db");

        {
            let conn = Connection::open(&db_path).unwrap();
            conn.pragma_update(None, "journal_mode", "WAL").unwrap();
            conn.pragma_update(None, "foreign_keys", "ON").unwrap();
            conn.execute_batch(MIGRATION_V1_SQL).unwrap();
            conn.pragma_update(None, "user_version", 1i64).unwrap();
            conn.execute(
                "INSERT INTO projects (id, name, kind, roots_json, settings_json, archived, created_at_ms, updated_at_ms)
                 VALUES ('general', 'General', 'general', '[]', '{}', 0, 1000, 1000)",
                [],
            )
            .unwrap();
            conn.execute(
                "INSERT INTO sessions (id, project_id, title, created_at_ms, updated_at_ms)
                 VALUES ('s-1', 'general', 'Existing v1 session', 1000, 1000)",
                [],
            )
            .unwrap();
        }

        let db = Database::open(&db_path).unwrap();
        {
            let conn = db.lock().unwrap();
            let user_version: i64 = conn
                .pragma_query_value(None, "user_version", |r| r.get(0))
                .unwrap();
            assert_eq!(user_version, LATEST_SCHEMA_VERSION);

            conn.execute(
                "INSERT INTO local_endpoints (id, name, preset, base_url, enabled, created_at_ms, updated_at_ms)
                 VALUES ('ep-ollama', 'Ollama', 'ollama', 'http://127.0.0.1:11434', 1, 2000, 2000)",
                [],
            )
            .unwrap();
            conn.execute(
                "INSERT INTO local_model_overrides
                    (endpoint_id, model_id, context_window, max_output_tokens, supports_tool_calling, supports_vision, reasoning_wire_format, updated_at_ms)
                 VALUES ('ep-ollama', 'qwen2.5-coder', 32768, 8192, 1, 0, 'none', 2000)",
                [],
            )
            .unwrap();

            conn.execute("DELETE FROM local_endpoints WHERE id = 'ep-ollama'", [])
                .unwrap();
            let remaining_overrides: i64 = conn
                .query_row(
                    "SELECT COUNT(*) FROM local_model_overrides WHERE endpoint_id = 'ep-ollama'",
                    [],
                    |r| r.get(0),
                )
                .unwrap();
            assert_eq!(remaining_overrides, 0);
        }

        let existing = db.get_session("s-1").unwrap().unwrap();
        assert_eq!(existing.title, "Existing v1 session");
    }

    #[test]
    fn catalog_cache_roundtrip_overwrite_and_validation() {
        let db = Database::open_in_memory().unwrap();
        assert_eq!(db.get_catalog_cache("models.dev").unwrap(), None);

        assert!(matches!(
            db.get_catalog_cache("   "),
            Err(StorageError::InvalidInput(_))
        ));
        assert!(matches!(
            db.put_catalog_cache("", None, "{}", 1000),
            Err(StorageError::InvalidInput(_))
        ));

        db.put_catalog_cache("models.dev", Some("etag-v1"), r#"{"ok":true}"#, 12_345)
            .unwrap();
        let entry = db.get_catalog_cache("models.dev").unwrap().unwrap();
        assert_eq!(entry.source, "models.dev");
        assert_eq!(entry.etag.as_deref(), Some("etag-v1"));
        assert_eq!(entry.payload_json, r#"{"ok":true}"#);
        assert_eq!(entry.fetched_at_ms, 12_345);

        db.put_catalog_cache("models.dev", None, r#"{"ok":2}"#, 99_999)
            .unwrap();
        let updated = db.get_catalog_cache("models.dev").unwrap().unwrap();
        assert_eq!(updated.etag, None);
        assert_eq!(updated.payload_json, r#"{"ok":2}"#);
        assert_eq!(updated.fetched_at_ms, 99_999);
    }

    #[test]
    fn local_endpoints_crud_validation_and_fk_cascade_delete() {
        let db = Database::open_in_memory().unwrap();
        assert!(db.list_local_endpoints().unwrap().is_empty());

        for bad in [
            CreateLocalEndpointInput {
                name: "   ".to_string(),
                preset: LocalPreset::Ollama,
                base_url: "http://127.0.0.1:11434".to_string(),
            },
            CreateLocalEndpointInput {
                name: "Bad Scheme".to_string(),
                preset: LocalPreset::Custom,
                base_url: "ftp://127.0.0.1:8000/v1".to_string(),
            },
            CreateLocalEndpointInput {
                name: "Not a URL".to_string(),
                preset: LocalPreset::Custom,
                base_url: "localhost:8000".to_string(),
            },
            CreateLocalEndpointInput {
                name: "Missing Host".to_string(),
                preset: LocalPreset::Custom,
                base_url: "http:///v1".to_string(),
            },
        ] {
            assert!(matches!(
                db.create_local_endpoint(bad),
                Err(StorageError::InvalidInput(_))
            ));
        }

        let ollama = db
            .create_local_endpoint(CreateLocalEndpointInput {
                name: "  Ollama Local  ".to_string(),
                preset: LocalPreset::Ollama,
                base_url: "http://127.0.0.1:11434/".to_string(),
            })
            .unwrap();
        assert!(ollama.id.starts_with("local-ollama-"));
        assert_eq!(ollama.name, "Ollama Local");
        assert_eq!(ollama.preset, LocalPreset::Ollama);
        assert_eq!(ollama.base_url, "http://127.0.0.1:11434");
        assert!(ollama.enabled);
        assert!(crate::secrets::SecretKey::provider_api_key(&ollama.id).is_ok());

        let lm_studio = db
            .create_local_endpoint(CreateLocalEndpointInput {
                name: "LM Studio".to_string(),
                preset: LocalPreset::LmStudio,
                base_url: "https://lan.example.local:1234/v1/".to_string(),
            })
            .unwrap();
        assert!(lm_studio.id.starts_with("local-lm-studio-"));
        assert_eq!(lm_studio.base_url, "https://lan.example.local:1234/v1");

        let listed = db.list_local_endpoints().unwrap();
        assert_eq!(listed.len(), 2);
        assert_eq!(
            db.get_local_endpoint(&ollama.id).unwrap(),
            Some(ollama.clone())
        );

        let updated = db
            .update_local_endpoint(
                &ollama.id,
                UpdateLocalEndpointInput {
                    name: Some("Ollama Box".to_string()),
                    base_url: Some("http://127.0.0.1:11435/".to_string()),
                    enabled: Some(false),
                },
            )
            .unwrap();
        assert_eq!(updated.name, "Ollama Box");
        assert_eq!(updated.base_url, "http://127.0.0.1:11435");
        assert!(!updated.enabled);
        assert!(updated.updated_at_ms >= ollama.created_at_ms);

        assert!(matches!(
            db.update_local_endpoint("missing-id", UpdateLocalEndpointInput::default()),
            Err(StorageError::NotFound(_))
        ));
        assert!(matches!(
            db.update_local_endpoint(
                &ollama.id,
                UpdateLocalEndpointInput {
                    base_url: Some("file:///etc/passwd".to_string()),
                    ..Default::default()
                }
            ),
            Err(StorageError::InvalidInput(_))
        ));

        let ov = db
            .upsert_local_model_override(UpsertLocalModelOverrideInput {
                endpoint_id: ollama.id.clone(),
                model_id: " qwen2.5-coder:32b ".to_string(),
                context_window: Some(65_536),
                max_output_tokens: Some(16_384),
                supports_tool_calling: Some(true),
                supports_vision: Some(false),
                reasoning_wire_format: Some("openAiReasoningEffort".to_string()),
            })
            .unwrap();
        assert_eq!(ov.model_id, "qwen2.5-coder:32b");
        assert_eq!(ov.context_window, Some(65_536));
        assert_eq!(ov.max_output_tokens, Some(16_384));
        assert_eq!(ov.supports_tool_calling, Some(true));
        assert_eq!(ov.supports_vision, Some(false));
        assert_eq!(
            ov.reasoning_wire_format.as_deref(),
            Some("openAiReasoningEffort")
        );

        let ov_updated = db
            .upsert_local_model_override(UpsertLocalModelOverrideInput {
                endpoint_id: ollama.id.clone(),
                model_id: "qwen2.5-coder:32b".to_string(),
                context_window: Some(131_072),
                max_output_tokens: None,
                supports_tool_calling: Some(false),
                supports_vision: Some(true),
                reasoning_wire_format: Some("   ".to_string()),
            })
            .unwrap();
        assert_eq!(ov_updated.context_window, Some(131_072));
        assert_eq!(ov_updated.max_output_tokens, None);
        assert_eq!(ov_updated.supports_tool_calling, Some(false));
        assert_eq!(ov_updated.supports_vision, Some(true));
        assert_eq!(ov_updated.reasoning_wire_format, None);

        let overrides = db.list_local_model_overrides(&ollama.id).unwrap();
        assert_eq!(overrides.len(), 1);
        assert_eq!(overrides[0], ov_updated);

        assert!(matches!(
            db.upsert_local_model_override(UpsertLocalModelOverrideInput {
                endpoint_id: "nonexistent".to_string(),
                model_id: "m".to_string(),
                ..Default::default()
            }),
            Err(StorageError::NotFound(_))
        ));
        assert!(matches!(
            db.upsert_local_model_override(UpsertLocalModelOverrideInput {
                endpoint_id: ollama.id.clone(),
                model_id: "  ".to_string(),
                ..Default::default()
            }),
            Err(StorageError::InvalidInput(_))
        ));
        assert!(matches!(
            db.upsert_local_model_override(UpsertLocalModelOverrideInput {
                endpoint_id: ollama.id.clone(),
                model_id: "m".to_string(),
                context_window: Some(0),
                ..Default::default()
            }),
            Err(StorageError::InvalidInput(_))
        ));

        db.upsert_local_model_override(UpsertLocalModelOverrideInput {
            endpoint_id: ollama.id.clone(),
            model_id: "llama3.2:latest".to_string(),
            context_window: Some(8_192),
            ..Default::default()
        })
        .unwrap();
        assert_eq!(db.list_local_model_overrides(&ollama.id).unwrap().len(), 2);

        assert!(db
            .delete_local_model_override(&ollama.id, "llama3.2:latest")
            .unwrap());
        assert!(!db
            .delete_local_model_override(&ollama.id, "llama3.2:latest")
            .unwrap());
        assert_eq!(db.list_local_model_overrides(&ollama.id).unwrap().len(), 1);

        assert!(db.delete_local_endpoint(&ollama.id).unwrap());
        assert!(!db.delete_local_endpoint(&ollama.id).unwrap());
        assert_eq!(db.get_local_endpoint(&ollama.id).unwrap(), None);
        assert!(db
            .list_local_model_overrides(&ollama.id)
            .unwrap()
            .is_empty());
        assert_eq!(db.list_local_endpoints().unwrap().len(), 1);
    }

    #[test]
    fn session_compact_state_and_atomic_turn_persistence_redact_and_roundtrip() {
        let db = Database::open_in_memory().unwrap();
        let session = db
            .create_session(CreateSessionInput {
                project_id: GENERAL_PROJECT_ID.to_string(),
                title: Some("Turn persistence".to_string()),
            })
            .unwrap();

        let initial = db.load_session_compact_state(&session.id).unwrap();
        assert_eq!(initial.window_start, 0);
        assert_eq!(initial.recap_json, None);

        let messages = vec![
            StoredMessage {
                seq: 0,
                role: "user".to_string(),
                json: json!({
                    "role": "user",
                    "parts": [{"type": "text", "text": "Use ghp_1234567890abcdefghijWXYZ"}]
                }),
                search_text: "Use ghp_1234567890abcdefghijWXYZ".to_string(),
                created_at_ms: 100,
            },
            StoredMessage {
                seq: 1,
                role: "assistant".to_string(),
                json: json!({
                    "role": "assistant",
                    "parts": [{
                        "type": "toolCall",
                        "id": "call-denied",
                        "name": "bash",
                        "arguments": {"command": "cat /etc/shadow"}
                    }]
                }),
                search_text: String::new(),
                created_at_ms: 101,
            },
        ];
        let recap = json!({
            "role": "user",
            "parts": [{"type": "text", "text": "[Compacted history — 1 earlier messages condensed]\nGoal: rotate ghp_1234567890abcdefghijWXYZ"}]
        });
        let withheld = HashSet::from(["call-denied".to_string()]);

        db.save_session_turn_state(&session.id, &messages, 1, Some(&recap), &withheld)
            .unwrap();

        let loaded_msgs = db.load_session_messages(&session.id).unwrap();
        assert_eq!(loaded_msgs.len(), 2);
        assert_eq!(
            loaded_msgs[0].json["parts"][0]["text"],
            "Use [redacted:github-pat:WXYZ]"
        );
        assert_eq!(
            loaded_msgs[1].json["parts"][0]["arguments"]["command"],
            "[redacted:withheld]"
        );

        let compact = db.load_session_compact_state(&session.id).unwrap();
        assert_eq!(compact.window_start, 1);
        assert_eq!(
            compact.recap_json.as_ref().unwrap()["parts"][0]["text"],
            "[Compacted history — 1 earlier messages condensed]\nGoal: rotate [redacted:github-pat:WXYZ]"
        );

        db.save_session_compact_state(&session.id, 0, None).unwrap();
        let reset = db.load_session_compact_state(&session.id).unwrap();
        assert_eq!(reset.window_start, 0);
        assert_eq!(reset.recap_json, None);

        assert!(matches!(
            db.load_session_compact_state("missing"),
            Err(StorageError::NotFound(_))
        ));
    }

    #[test]
    fn update_session_title_and_route_validate_and_persist() {
        let db = Database::open_in_memory().unwrap();
        let session = db
            .create_session(CreateSessionInput {
                project_id: GENERAL_PROJECT_ID.to_string(),
                title: None,
            })
            .unwrap();
        assert_eq!(session.title, "New session");

        let renamed = db
            .update_session_title(&session.id, "  Debug Rust borrow checker  ")
            .unwrap();
        assert_eq!(renamed.title, "Debug Rust borrow checker");

        assert!(matches!(
            db.update_session_title(&session.id, "   "),
            Err(StorageError::InvalidInput(_))
        ));
        assert!(matches!(
            db.update_session_title("missing", "Valid"),
            Err(StorageError::NotFound(_))
        ));

        let routed = db
            .update_session_route(&session.id, "openai", "gpt-5", "subscription", Some("high"))
            .unwrap();
        assert_eq!(routed.model_provider.as_deref(), Some("openai"));
        assert_eq!(routed.model_id.as_deref(), Some("gpt-5"));
        assert_eq!(routed.credential_kind.as_deref(), Some("subscription"));
        assert_eq!(routed.reasoning_effort.as_deref(), Some("high"));

        let cleared_effort = db
            .update_session_route(
                &session.id,
                "anthropic",
                "claude-sonnet-4-5",
                "apiKey",
                None,
            )
            .unwrap();
        assert_eq!(cleared_effort.model_provider.as_deref(), Some("anthropic"));
        assert_eq!(cleared_effort.reasoning_effort, None);

        assert!(matches!(
            db.update_session_route(&session.id, "", "m", "apiKey", None),
            Err(StorageError::InvalidInput(_))
        ));
        assert!(matches!(
            db.update_session_route("missing", "openai", "gpt-5", "apiKey", None),
            Err(StorageError::NotFound(_))
        ));
    }

    #[test]
    fn fork_session_copies_prefix_redaction_valid_compact_cursor_and_referenced_artifacts() {
        let db = Database::open_in_memory().unwrap();
        let parent = db
            .create_session(CreateSessionInput {
                project_id: GENERAL_PROJECT_ID.to_string(),
                title: Some("Original".to_string()),
            })
            .unwrap();
        db.update_session_route(&parent.id, "openai", "gpt-5", "apiKey", Some("medium"))
            .unwrap();

        let sha_keep = "a".repeat(64);
        let sha_drop = "b".repeat(64);
        db.insert_or_get_artifact(&ArtifactRecord {
            id: "art-keep".to_string(),
            session_id: parent.id.clone(),
            sha256: sha_keep.clone(),
            mime: "image/png".to_string(),
            bytes: 42,
            rel_path: format!("{}/{sha_keep}.png", parent.id),
            created_at_ms: 100,
        })
        .unwrap();
        db.insert_or_get_artifact(&ArtifactRecord {
            id: "art-drop".to_string(),
            session_id: parent.id.clone(),
            sha256: sha_drop.clone(),
            mime: "image/jpeg".to_string(),
            bytes: 99,
            rel_path: format!("{}/{sha_drop}.jpg", parent.id),
            created_at_ms: 101,
        })
        .unwrap();

        let messages = vec![
            StoredMessage {
                seq: 0,
                role: "user".to_string(),
                json: json!({
                    "role": "user",
                    "parts": [
                        {"type": "text", "text": "Token ghp_1234567890abcdefghijWXYZ"},
                        {"type": "artifact", "sha256": sha_keep, "mime": "image/png", "bytes": 42}
                    ]
                }),
                search_text: "Token ghp_1234567890abcdefghijWXYZ".to_string(),
                created_at_ms: 100,
            },
            StoredMessage {
                seq: 1,
                role: "assistant".to_string(),
                json: json!({
                    "role": "assistant",
                    "parts": [{"type": "text", "text": "First reply"}]
                }),
                search_text: "First reply".to_string(),
                created_at_ms: 101,
            },
            StoredMessage {
                seq: 2,
                role: "user".to_string(),
                json: json!({
                    "role": "user",
                    "parts": [
                        {"type": "text", "text": "Later turn"},
                        {"type": "artifact", "sha256": sha_drop, "mime": "image/jpeg", "bytes": 99}
                    ]
                }),
                search_text: "Later turn".to_string(),
                created_at_ms: 102,
            },
            StoredMessage {
                seq: 3,
                role: "assistant".to_string(),
                json: json!({
                    "role": "assistant",
                    "parts": [{"type": "text", "text": "Later reply"}]
                }),
                search_text: "Later reply".to_string(),
                created_at_ms: 103,
            },
        ];
        let recap = json!({
            "role": "user",
            "parts": [{"type": "text", "text": "[Compacted history — 2 earlier messages condensed]\nSummary"}]
        });
        db.save_session_turn_state(&parent.id, &messages, 2, Some(&recap), &HashSet::new())
            .unwrap();

        // Fork at up_to_seq = 1: compact_window_start (2) <= 1 + 1, so cursor IS preserved.
        let child_with_cursor = db
            .fork_session(&parent.id, 1, Some("Branch A".to_string()))
            .unwrap();
        assert_eq!(
            child_with_cursor.parent_session_id.as_deref(),
            Some(parent.id.as_str())
        );
        assert_eq!(child_with_cursor.fork_from_seq, Some(1));
        assert_eq!(child_with_cursor.title, "Branch A");
        assert_eq!(child_with_cursor.model_id.as_deref(), Some("gpt-5"));

        let child_msgs = db.load_session_messages(&child_with_cursor.id).unwrap();
        assert_eq!(child_msgs.len(), 2);
        assert_eq!(
            child_msgs[0].json["parts"][0]["text"],
            "Token [redacted:github-pat:WXYZ]"
        );

        let child_compact = db
            .load_session_compact_state(&child_with_cursor.id)
            .unwrap();
        assert_eq!(child_compact.window_start, 2);
        assert!(child_compact.recap_json.is_some());

        let child_arts = db.list_session_artifacts(&child_with_cursor.id).unwrap();
        assert_eq!(child_arts.len(), 1);
        assert_eq!(child_arts[0].sha256, sha_keep);
        assert_eq!(
            child_arts[0].rel_path,
            format!("{}/{sha_keep}.png", child_with_cursor.id)
        );

        // Fork at up_to_seq = 0: compact_window_start (2) > 0 + 1, so cursor is NOT copied.
        let child_no_cursor = db.fork_session(&parent.id, 0, None).unwrap();
        assert_eq!(child_no_cursor.title, "Original (fork)");
        assert_eq!(
            db.load_session_messages(&child_no_cursor.id).unwrap().len(),
            1
        );
        let no_cursor_compact = db.load_session_compact_state(&child_no_cursor.id).unwrap();
        assert_eq!(no_cursor_compact.window_start, 0);
        assert_eq!(no_cursor_compact.recap_json, None);

        assert!(matches!(
            db.fork_session(&parent.id, -1, None),
            Err(StorageError::InvalidInput(_))
        ));
        assert!(matches!(
            db.fork_session("missing", 0, None),
            Err(StorageError::NotFound(_))
        ));
    }

    #[test]
    fn export_session_markdown_renders_redacted_transcript_with_parts() {
        let db = Database::open_in_memory().unwrap();
        let session = db
            .create_session(CreateSessionInput {
                project_id: GENERAL_PROJECT_ID.to_string(),
                title: Some("Export Test".to_string()),
            })
            .unwrap();
        db.update_session_route(
            &session.id,
            "anthropic",
            "claude-sonnet-4-5",
            "apiKey",
            None,
        )
        .unwrap();

        let sha = "c".repeat(64);
        db.replace_session_messages(
            &session.id,
            &[
                StoredMessage {
                    seq: 0,
                    role: "user".to_string(),
                    json: json!({
                        "role": "user",
                        "parts": [
                            {"type": "text", "text": "Inspect this screenshot"},
                            {"type": "artifact", "sha256": sha, "mime": "image/png", "bytes": 128}
                        ]
                    }),
                    search_text: "Inspect this screenshot".to_string(),
                    created_at_ms: 100,
                },
                StoredMessage {
                    seq: 1,
                    role: "assistant".to_string(),
                    json: json!({
                        "role": "assistant",
                        "parts": [{"type": "text", "text": "Looks clean!"}]
                    }),
                    search_text: "Looks clean!".to_string(),
                    created_at_ms: 101,
                },
            ],
            &HashSet::new(),
        )
        .unwrap();

        let md = db.export_session_markdown(&session.id).unwrap();
        assert!(md.starts_with("# Export Test\n"));
        assert!(md.contains("`anthropic/claude-sonnet-4-5`"));
        assert!(md.contains("## User\n\nInspect this screenshot"));
        assert!(md.contains("_[Image attachment: `image/png` (`cccccccccccc`)]_"));
        assert!(md.contains("## Assistant\n\nLooks clean!"));
        assert!(matches!(
            db.export_session_markdown("missing"),
            Err(StorageError::NotFound(_))
        ));
    }

    #[test]
    fn migration_v2_to_v3_preserves_existing_data_and_creates_checkpoint_tables() {
        let dir = tempdir().unwrap();
        let db_path = dir.path().join("upgrade_v2_v3.db");

        {
            let conn = Connection::open(&db_path).unwrap();
            conn.pragma_update(None, "journal_mode", "WAL").unwrap();
            conn.pragma_update(None, "foreign_keys", "ON").unwrap();
            conn.execute_batch(MIGRATION_V1_SQL).unwrap();
            conn.execute_batch(MIGRATION_V2_SQL).unwrap();
            conn.pragma_update(None, "user_version", 2i64).unwrap();
            conn.execute(
                "INSERT INTO projects (id, name, kind, roots_json, settings_json, archived, created_at_ms, updated_at_ms)
                 VALUES ('general', 'General', 'general', '[]', '{}', 0, 1000, 1000)",
                [],
            )
            .unwrap();
            conn.execute(
                "INSERT INTO sessions (id, project_id, title, created_at_ms, updated_at_ms)
                 VALUES ('s-v2', 'general', 'Existing v2 session', 1000, 1000)",
                [],
            )
            .unwrap();
        }

        let db = Database::open(&db_path).unwrap();
        {
            let conn = db.lock().unwrap();
            let user_version: i64 = conn
                .pragma_query_value(None, "user_version", |r| r.get(0))
                .unwrap();
            assert_eq!(user_version, LATEST_SCHEMA_VERSION);
        }

        let existing = db.get_session("s-v2").unwrap().unwrap();
        assert_eq!(existing.title, "Existing v2 session");

        let cp = db
            .insert_checkpoint(NewCheckpointInput {
                session_id: "s-v2".to_string(),
                project_id: GENERAL_PROJECT_ID.to_string(),
                kind: CheckpointKind::Mutation,
                tool_name: "write_file".to_string(),
                summary: "write README.md".to_string(),
                entries: vec![crate::models::NewCheckpointEntry {
                    path: "README.md".to_string(),
                    state: CheckpointEntryState::Present,
                    blake3_hash: Some("a".repeat(64)),
                    bytes: Some(42),
                }],
            })
            .unwrap();
        db.record_write_ledger("s-v2", "README.md", &"b".repeat(64))
            .unwrap();

        assert!(db.delete_session("s-v2").unwrap());
        assert_eq!(db.get_checkpoint(&cp.id).unwrap(), None);
        assert!(db.get_checkpoint_entries(&cp.id).unwrap().is_empty());
        assert!(!db
            .is_hash_in_write_ledger("s-v2", "README.md", &"b".repeat(64))
            .unwrap());
    }

    #[test]
    fn checkpoints_write_ledger_blob_refs_and_pruning_behave_deterministically() {
        use crate::models::NewCheckpointEntry;

        let db = Database::open_in_memory().unwrap();
        let project = db
            .create_project(CreateProjectInput {
                name: "Repo".to_string(),
                roots: vec!["/repo".to_string()],
            })
            .unwrap();

        let s1 = db
            .create_session(CreateSessionInput {
                project_id: project.id.clone(),
                title: Some("S1".to_string()),
            })
            .unwrap();
        let s2 = db
            .create_session(CreateSessionInput {
                project_id: project.id.clone(),
                title: Some("S2".to_string()),
            })
            .unwrap();
        let s3 = db
            .create_session(CreateSessionInput {
                project_id: project.id.clone(),
                title: Some("S3".to_string()),
            })
            .unwrap();

        let h1 = "1".repeat(64);
        let h2 = "2".repeat(64);
        let h3 = "3".repeat(64);
        let h4 = "4".repeat(64);

        let c1 = db
            .insert_checkpoint(NewCheckpointInput {
                session_id: s1.id.clone(),
                project_id: project.id.clone(),
                kind: CheckpointKind::Mutation,
                tool_name: "write_file".to_string(),
                summary: "token ghp_1234567890abcdefghijWXYZ".to_string(),
                entries: vec![NewCheckpointEntry {
                    path: "/repo/a.txt".to_string(),
                    state: CheckpointEntryState::Absent,
                    blake3_hash: None,
                    bytes: None,
                }],
            })
            .unwrap();
        assert_eq!(c1.seq, 1);
        assert!(c1.summary.contains("[redacted:github-pat:WXYZ]"));

        db.record_write_ledger(&s1.id, "/repo/a.txt", &h1).unwrap();

        let c2 = db
            .insert_checkpoint(NewCheckpointInput {
                session_id: s1.id.clone(),
                project_id: project.id.clone(),
                kind: CheckpointKind::Mutation,
                tool_name: "edit".to_string(),
                summary: "edit a.txt".to_string(),
                entries: vec![
                    NewCheckpointEntry {
                        path: "/repo/a.txt".to_string(),
                        state: CheckpointEntryState::Present,
                        blake3_hash: Some(h1.clone()),
                        bytes: Some(12),
                    },
                    NewCheckpointEntry {
                        path: "/repo/b.txt".to_string(),
                        state: CheckpointEntryState::Absent,
                        blake3_hash: None,
                        bytes: None,
                    },
                ],
            })
            .unwrap();
        assert_eq!(c2.seq, 2);
        db.record_write_ledger(&s1.id, "/repo/b.txt", &h2).unwrap();

        assert_eq!(
            db.list_checkpoints(&s1.id).unwrap(),
            vec![c1.clone(), c2.clone()]
        );
        assert_eq!(db.get_checkpoint(&c2.id).unwrap(), Some(c2.clone()));
        assert_eq!(db.get_checkpoint_entries(&c2.id).unwrap().len(), 2);

        assert!(db
            .is_hash_in_write_ledger(&s1.id, "/repo/a.txt", &h1)
            .unwrap());
        assert!(!db
            .is_hash_in_write_ledger(&s1.id, "/repo/a.txt", &h2)
            .unwrap());

        assert_eq!(
            db.list_ledger_paths_after(&s1.id, 1).unwrap(),
            vec!["/repo/a.txt".to_string(), "/repo/b.txt".to_string()]
        );
        assert_eq!(
            db.list_ledger_paths_after(&s1.id, 2).unwrap(),
            vec!["/repo/b.txt".to_string()]
        );

        let _c_s2 = db
            .insert_checkpoint(NewCheckpointInput {
                session_id: s2.id.clone(),
                project_id: project.id.clone(),
                kind: CheckpointKind::Mutation,
                tool_name: "write_file".to_string(),
                summary: "s2 write".to_string(),
                entries: vec![NewCheckpointEntry {
                    path: "/repo/s2.txt".to_string(),
                    state: CheckpointEntryState::Present,
                    blake3_hash: Some(h3.clone()),
                    bytes: Some(5),
                }],
            })
            .unwrap();

        let _c_s3 = db
            .insert_checkpoint(NewCheckpointInput {
                session_id: s3.id.clone(),
                project_id: project.id.clone(),
                kind: CheckpointKind::PreUndo,
                tool_name: "restore".to_string(),
                summary: "s3 pre-undo".to_string(),
                entries: vec![NewCheckpointEntry {
                    path: "/repo/s3.txt".to_string(),
                    state: CheckpointEntryState::Present,
                    blake3_hash: Some(h4.clone()),
                    bytes: Some(7),
                }],
            })
            .unwrap();

        let refs_before = db.list_referenced_checkpoint_blobs().unwrap();
        assert!(refs_before.contains(&h1));
        assert!(refs_before.contains(&h3));
        assert!(refs_before.contains(&h4));

        // Force deterministic ordering across the three sessions before pruning to keep 2.
        {
            let conn = db.lock().unwrap();
            conn.execute(
                "UPDATE checkpoints SET created_at_ms = 1000 WHERE session_id = ?1",
                params![s1.id],
            )
            .unwrap();
            conn.execute(
                "UPDATE checkpoints SET created_at_ms = 2000 WHERE session_id = ?1",
                params![s2.id],
            )
            .unwrap();
            conn.execute(
                "UPDATE checkpoints SET created_at_ms = 3000 WHERE session_id = ?1",
                params![s3.id],
            )
            .unwrap();
        }

        let deleted = db.prune_old_checkpoints(&project.id, 2).unwrap();
        assert_eq!(deleted, 2);
        assert!(db.list_checkpoints(&s1.id).unwrap().is_empty());
        assert!(!db
            .is_hash_in_write_ledger(&s1.id, "/repo/a.txt", &h1)
            .unwrap());
        assert_eq!(db.list_checkpoints(&s2.id).unwrap().len(), 1);
        assert_eq!(db.list_checkpoints(&s3.id).unwrap().len(), 1);

        let refs_after = db.list_referenced_checkpoint_blobs().unwrap();
        assert!(!refs_after.contains(&h1));
        assert!(refs_after.contains(&h3));
        assert!(refs_after.contains(&h4));

        assert!(matches!(
            db.insert_checkpoint(NewCheckpointInput {
                session_id: s2.id.clone(),
                project_id: project.id.clone(),
                kind: CheckpointKind::Mutation,
                tool_name: "write_file".to_string(),
                summary: "invalid".to_string(),
                entries: vec![NewCheckpointEntry {
                    path: "/repo/bad.txt".to_string(),
                    state: CheckpointEntryState::Present,
                    blake3_hash: None,
                    bytes: Some(1),
                }],
            }),
            Err(StorageError::InvalidInput(_))
        ));
    }

    #[test]
    fn migrates_v3_database_to_v4_creates_phase5_tables_and_runs_plan_crud() {
        let dir = tempdir().unwrap();
        let db_path = dir.path().join("upgrade_v3_v4.db");

        {
            let conn = Connection::open(&db_path).unwrap();
            conn.pragma_update(None, "journal_mode", "WAL").unwrap();
            conn.pragma_update(None, "foreign_keys", "ON").unwrap();
            conn.execute_batch(MIGRATION_V1_SQL).unwrap();
            conn.execute_batch(MIGRATION_V2_SQL).unwrap();
            conn.execute_batch(MIGRATION_V3_SQL).unwrap();
            conn.pragma_update(None, "user_version", 3i64).unwrap();
            conn.execute(
                "INSERT INTO projects (id, name, kind, roots_json, settings_json, archived, created_at_ms, updated_at_ms)
                 VALUES ('general', 'General', 'general', '[]', '{}', 0, 1000, 1000)",
                [],
            )
            .unwrap();
            conn.execute(
                "INSERT INTO sessions (id, project_id, title, created_at_ms, updated_at_ms)
                 VALUES ('s-v3', 'general', 'Existing v3 session', 1000, 1000)",
                [],
            )
            .unwrap();
        }

        let db = Database::open(&db_path).unwrap();
        {
            let conn = db.lock().unwrap();
            let user_version: i64 = conn
                .pragma_query_value(None, "user_version", |r| r.get(0))
                .unwrap();
            assert_eq!(user_version, LATEST_SCHEMA_VERSION);

            for table in ["plans", "review_proposals", "plugins_state", "mcp_trust"] {
                let exists: Option<String> = conn
                    .query_row(
                        "SELECT name FROM sqlite_master WHERE type = 'table' AND name = ?1",
                        params![table],
                        |r| r.get(0),
                    )
                    .optional()
                    .unwrap();
                assert_eq!(exists.as_deref(), Some(table), "missing table {table}");
            }
        }

        let plan1 = db
            .insert_plan(CreatePlanInput {
                session_id: "s-v3".to_string(),
                project_id: GENERAL_PROJECT_ID.to_string(),
                title: "Refactor auth with ghp_1234567890abcdefghijWXYZ".to_string(),
                markdown:
                    "## Steps\n1. Remove secret sk-ant-api03-abcdefghijklmnopqrstuvwxyz123456"
                        .to_string(),
            })
            .unwrap();
        assert_eq!(plan1.status, PlanStatus::Pending);
        assert!(plan1.title.contains("[redacted:github-pat:WXYZ]"));
        assert!(plan1.markdown.contains("[redacted:anthropic-key:"));
        assert_eq!(plan1.feedback, None);

        let plan2 = db
            .insert_plan(CreatePlanInput {
                session_id: "s-v3".to_string(),
                project_id: GENERAL_PROJECT_ID.to_string(),
                title: "Revised plan".to_string(),
                markdown: "## Steps\n1. Keep it minimal.".to_string(),
            })
            .unwrap();

        let listed = db.list_session_plans("s-v3").unwrap();
        assert_eq!(listed, vec![plan1.clone(), plan2.clone()]);

        let superseded = db
            .update_plan_status(&plan1.id, PlanStatus::Superseded, None)
            .unwrap();
        assert_eq!(superseded.status, PlanStatus::Superseded);

        let approved = db
            .update_plan_status(
                &plan2.id,
                PlanStatus::Approved,
                Some("Looks great, avoid ghp_9876543210abcdefghijQRST"),
            )
            .unwrap();
        assert_eq!(approved.status, PlanStatus::Approved);
        assert!(approved
            .feedback
            .as_deref()
            .unwrap()
            .contains("[redacted:github-pat:QRST]"));

        assert_eq!(db.get_plan(&plan2.id).unwrap(), Some(approved));

        assert!(matches!(
            db.insert_plan(CreatePlanInput {
                session_id: "missing-session".to_string(),
                project_id: GENERAL_PROJECT_ID.to_string(),
                title: "Plan".to_string(),
                markdown: "Body".to_string(),
            }),
            Err(StorageError::NotFound(_))
        ));
        assert!(matches!(
            db.insert_plan(CreatePlanInput {
                session_id: "s-v3".to_string(),
                project_id: GENERAL_PROJECT_ID.to_string(),
                title: "   ".to_string(),
                markdown: "Body".to_string(),
            }),
            Err(StorageError::InvalidInput(_))
        ));
        assert!(matches!(
            db.update_plan_status("missing-plan", PlanStatus::Declined, None),
            Err(StorageError::NotFound(_))
        ));

        assert!(db.delete_session("s-v3").unwrap());
        assert!(db.list_session_plans("s-v3").unwrap().is_empty());
        assert_eq!(db.get_plan(&plan1.id).unwrap(), None);
    }

    #[test]
    fn review_proposals_crud_redacts_filters_and_resolves() {
        let db = Database::open_in_memory().unwrap();

        let p1 = db
            .insert_review_proposal(NewReviewProposalInput {
                kind: ReviewProposalKind::Memory,
                scope: "user".to_string(),
                project_id: None,
                target_path: "/data/memories/USER.md".to_string(),
                title: "Add user preference with ghp_1234567890abcdefghijWXYZ".to_string(),
                proposed_content: "- [2026-01-01] Prefers pnpm, token sk-ant-api03-abcdefghijklmnopqrstuvwxyz123456".to_string(),
                base_sha256: Some("abc123".to_string()),
            })
            .unwrap();
        assert_eq!(p1.kind, ReviewProposalKind::Memory);
        assert_eq!(p1.status, ReviewProposalStatus::Pending);
        assert_eq!(p1.resolved_at_ms, None);
        assert!(p1.title.contains("[redacted:github-pat:WXYZ]"));
        assert!(p1.proposed_content.contains("[redacted:anthropic-key:"));

        let p2 = db
            .insert_review_proposal(NewReviewProposalInput {
                kind: ReviewProposalKind::Skill,
                scope: "project".to_string(),
                project_id: Some("proj-1".to_string()),
                target_path: "/repo/.seri/skills/deploy/SKILL.md".to_string(),
                title: "Add deploy skill".to_string(),
                proposed_content: "---\nname: deploy\n---\nRun deploy.".to_string(),
                base_sha256: None,
            })
            .unwrap();
        assert_eq!(p2.kind, ReviewProposalKind::Skill);
        assert_eq!(p2.project_id.as_deref(), Some("proj-1"));

        let all = db.list_review_proposals(None).unwrap();
        assert_eq!(all.len(), 2);
        assert_eq!(all[0].id, p2.id);
        assert_eq!(all[1].id, p1.id);

        let pending = db
            .list_review_proposals(Some(ReviewProposalStatus::Pending))
            .unwrap();
        assert_eq!(pending.len(), 2);

        let approved = db
            .resolve_review_proposal(&p1.id, ReviewProposalStatus::Approved)
            .unwrap();
        assert_eq!(approved.status, ReviewProposalStatus::Approved);
        assert!(approved.resolved_at_ms.is_some());
        assert_eq!(db.get_review_proposal(&p1.id).unwrap(), Some(approved));

        let rejected = db
            .resolve_review_proposal(&p2.id, ReviewProposalStatus::Rejected)
            .unwrap();
        assert_eq!(rejected.status, ReviewProposalStatus::Rejected);
        assert!(rejected.resolved_at_ms.is_some());

        assert!(db
            .list_review_proposals(Some(ReviewProposalStatus::Pending))
            .unwrap()
            .is_empty());
        assert_eq!(
            db.list_review_proposals(Some(ReviewProposalStatus::Approved))
                .unwrap()
                .len(),
            1
        );
        assert_eq!(
            db.list_review_proposals(Some(ReviewProposalStatus::Rejected))
                .unwrap()
                .len(),
            1
        );

        assert!(matches!(
            db.resolve_review_proposal(&p1.id, ReviewProposalStatus::Pending),
            Err(StorageError::InvalidInput(_))
        ));
        assert!(matches!(
            db.resolve_review_proposal("missing", ReviewProposalStatus::Approved),
            Err(StorageError::NotFound(_))
        ));
        assert!(matches!(
            db.insert_review_proposal(NewReviewProposalInput {
                kind: ReviewProposalKind::Memory,
                scope: "  ".to_string(),
                project_id: None,
                target_path: "/tmp/USER.md".to_string(),
                title: "bad".to_string(),
                proposed_content: "body".to_string(),
                base_sha256: None,
            }),
            Err(StorageError::InvalidInput(_))
        ));
    }

    #[test]
    fn plugins_state_crud_lists_upserts_and_deletes_by_scope() {
        let db = Database::open_in_memory().unwrap();

        let global = db
            .upsert_plugin_state(UpsertPluginStateInput {
                plugin_id: "acme/postgres-kit".to_string(),
                scope_key: "global".to_string(),
                enabled: true,
                install_path: "/data/plugins/acme__postgres-kit".to_string(),
                source_url: Some("https://example.com/postgres-kit.git".to_string()),
                trusted_digest: Some("deadbeef".to_string()),
            })
            .unwrap();
        assert!(global.enabled);
        assert_eq!(global.scope_key, "global");

        let proj = db
            .upsert_plugin_state(UpsertPluginStateInput {
                plugin_id: "acme/postgres-kit".to_string(),
                scope_key: "project:p1".to_string(),
                enabled: false,
                install_path: "/data/plugins/acme__postgres-kit".to_string(),
                source_url: None,
                trusted_digest: Some("deadbeef".to_string()),
            })
            .unwrap();
        assert!(!proj.enabled);

        let updated = db
            .upsert_plugin_state(UpsertPluginStateInput {
                plugin_id: "acme/postgres-kit".to_string(),
                scope_key: "project:p1".to_string(),
                enabled: true,
                install_path: "/data/plugins/acme__postgres-kit".to_string(),
                source_url: None,
                trusted_digest: Some("cafebabe".to_string()),
            })
            .unwrap();
        assert!(updated.enabled);
        assert_eq!(updated.trusted_digest.as_deref(), Some("cafebabe"));

        let filtered = db.list_plugin_states(Some("acme/postgres-kit")).unwrap();
        assert_eq!(filtered.len(), 2);
        assert_eq!(db.list_plugin_states(None).unwrap().len(), 2);

        assert_eq!(
            db.delete_plugin_state("acme/postgres-kit", Some("project:p1"))
                .unwrap(),
            1
        );
        assert_eq!(
            db.list_plugin_states(Some("acme/postgres-kit"))
                .unwrap()
                .len(),
            1
        );

        assert_eq!(
            db.delete_plugin_state("acme/postgres-kit", None).unwrap(),
            1
        );
        assert!(db.list_plugin_states(None).unwrap().is_empty());

        assert!(matches!(
            db.upsert_plugin_state(UpsertPluginStateInput {
                plugin_id: "  ".to_string(),
                scope_key: "global".to_string(),
                enabled: true,
                install_path: "/data/plugins/x".to_string(),
                source_url: None,
                trusted_digest: None,
            }),
            Err(StorageError::InvalidInput(_))
        ));
    }

    #[test]
    fn mcp_trust_crud_validates_json_upserts_and_deletes() {
        let db = Database::open_in_memory().unwrap();

        let rec = db
            .upsert_mcp_trust(UpsertMcpTrustInput {
                server_key: "github".to_string(),
                server_identity: "id-hash-1".to_string(),
                transport: "http".to_string(),
                approved_stdio: false,
                tool_fingerprints_json: r#"{"mcp_github_search":"0123456789ab"}"#.to_string(),
                catalog_json: Some(r#"[{"name":"search"}]"#.to_string()),
            })
            .unwrap();
        assert_eq!(db.get_mcp_trust("github").unwrap(), Some(rec));
        assert_eq!(db.list_mcp_trust().unwrap().len(), 1);

        let updated = db
            .upsert_mcp_trust(UpsertMcpTrustInput {
                server_key: "github".to_string(),
                server_identity: "id-hash-2".to_string(),
                transport: "stdio".to_string(),
                approved_stdio: true,
                tool_fingerprints_json: "{}".to_string(),
                catalog_json: None,
            })
            .unwrap();
        assert!(updated.approved_stdio);
        assert_eq!(updated.server_identity, "id-hash-2");
        assert_eq!(updated.catalog_json, None);

        assert!(db.delete_mcp_trust("github").unwrap());
        assert!(!db.delete_mcp_trust("github").unwrap());
        assert_eq!(db.get_mcp_trust("github").unwrap(), None);

        assert!(matches!(
            db.upsert_mcp_trust(UpsertMcpTrustInput {
                server_key: "bad".to_string(),
                server_identity: "id".to_string(),
                transport: "http".to_string(),
                approved_stdio: false,
                tool_fingerprints_json: "not-json".to_string(),
                catalog_json: None,
            }),
            Err(StorageError::InvalidInput(_))
        ));
    }

    #[test]
    fn migrates_v4_to_v5_and_exercises_schedules_runs_hooks_trust_and_cascades() {
        let dir = tempfile::tempdir().unwrap();
        let db_path = dir.path().join("v4-upgrade.db");

        {
            let conn = Connection::open(&db_path).unwrap();
            conn.pragma_update(None, "journal_mode", "WAL").unwrap();
            conn.pragma_update(None, "foreign_keys", "ON").unwrap();
            conn.execute_batch(MIGRATION_V1_SQL).unwrap();
            conn.execute_batch(MIGRATION_V2_SQL).unwrap();
            conn.execute_batch(MIGRATION_V3_SQL).unwrap();
            conn.execute_batch(MIGRATION_V4_SQL).unwrap();
            conn.pragma_update(None, "user_version", 4i64).unwrap();
            conn.execute(
                "INSERT INTO projects (id, name, kind, roots_json, settings_json, archived, created_at_ms, updated_at_ms)
                 VALUES ('general', 'General', 'general', '[]', '{}', 0, 1000, 1000)",
                [],
            )
            .unwrap();
        }

        let db = Database::open(&db_path).unwrap();
        {
            let conn = db.lock().unwrap();
            let user_version: i64 = conn
                .pragma_query_value(None, "user_version", |r| r.get(0))
                .unwrap();
            assert_eq!(user_version, LATEST_SCHEMA_VERSION);

            for table in ["schedules", "schedule_runs", "hooks_trust"] {
                let exists: Option<String> = conn
                    .query_row(
                        "SELECT name FROM sqlite_master WHERE type = 'table' AND name = ?1",
                        params![table],
                        |r| r.get(0),
                    )
                    .optional()
                    .unwrap();
                assert_eq!(exists.as_deref(), Some(table), "missing table {table}");
            }
        }

        let proj = db
            .create_project(CreateProjectInput {
                name: "Automation Project".to_string(),
                roots: vec!["/workspace/auto".to_string()],
            })
            .unwrap();

        let sched = db
            .create_schedule(CreateScheduleInput {
                project_id: proj.id.clone(),
                name: "Nightly audit ghp_1234567890abcdefghijWXYZ".to_string(),
                prompt: "Check repo with sk-ant-api03-abcdefghijklmnopqrstuvwxyz123456".to_string(),
                cadence_kind: ScheduleCadenceKind::Cron,
                cadence_value: "0 9 * * 1-5".to_string(),
                timezone: Some("UTC".to_string()),
                allow_web_tools: false,
                retention_days: Some(14),
                max_duration_seconds: Some(180),
                enabled: Some(true),
                next_run_at_ms: Some(5_000),
            })
            .unwrap();
        assert!(sched.name.contains("[redacted:github-pat:WXYZ]"));
        assert!(sched.prompt.contains("[redacted:anthropic-key:"));
        assert_eq!(sched.phase, SchedulePhase::Idle);
        assert_eq!(sched.retention_days, 14);
        assert_eq!(sched.max_duration_seconds, 180);
        assert_eq!(db.list_schedules(Some(&proj.id)).unwrap().len(), 1);
        assert_eq!(db.list_schedules(None).unwrap().len(), 1);

        let updated = db
            .update_schedule(
                &sched.id,
                UpdateScheduleInput {
                    name: Some("Morning audit".to_string()),
                    allow_web_tools: Some(true),
                    ..Default::default()
                },
            )
            .unwrap();
        assert_eq!(updated.name, "Morning audit");
        assert!(updated.allow_web_tools);

        let claimed = db.claim_due_schedules_atomic(6_000).unwrap();
        assert_eq!(claimed.len(), 1);
        assert_eq!(claimed[0].0.phase, SchedulePhase::Claimed);
        assert_eq!(claimed[0].1.status, ScheduleRunStatus::Claimed);
        assert!(db.claim_due_schedules_atomic(6_000).unwrap().is_empty());

        let run_id = claimed[0].1.id.clone();
        let finished_run = db
            .update_schedule_run(
                &run_id,
                UpdateScheduleRunInput {
                    session_id: Some(Some("sess-1".to_string())),
                    status: Some(ScheduleRunStatus::Ok),
                    finished_at_ms: Some(Some(6_500)),
                    summary: Some(Some(
                        "Done, redacted ghp_1234567890abcdefghijWXYZ".to_string(),
                    )),
                    error: Some(None),
                },
            )
            .unwrap();
        assert_eq!(finished_run.status, ScheduleRunStatus::Ok);
        assert!(finished_run
            .summary
            .as_deref()
            .unwrap()
            .contains("[redacted:github-pat:WXYZ]"));
        assert_eq!(db.list_schedule_runs(&sched.id, Some(10)).unwrap().len(), 1);

        let pruned = db.prune_schedule_runs(&sched.id, 7_000).unwrap();
        assert_eq!(pruned, 1);
        assert!(db.list_schedule_runs(&sched.id, None).unwrap().is_empty());

        let trust = db
            .upsert_hooks_trust(UpsertHooksTrustInput {
                project_id: proj.id.clone(),
                dir_path: "/workspace/auto/.seri/hooks".to_string(),
                sha256_manifest_json: r#"{"hooks.yaml":"abc123"}"#.to_string(),
                aggregate_sha256: "deadbeef".to_string(),
            })
            .unwrap();
        assert_eq!(
            db.get_hooks_trust(&proj.id, "/workspace/auto/.seri/hooks")
                .unwrap(),
            Some(trust)
        );
        assert_eq!(db.list_hooks_trust(Some(&proj.id)).unwrap().len(), 1);

        db.delete_project(&proj.id).unwrap();
        assert_eq!(db.get_schedule(&sched.id).unwrap(), None);
        assert!(db.list_schedule_runs(&sched.id, None).unwrap().is_empty());
        assert!(db.list_hooks_trust(Some(&proj.id)).unwrap().is_empty());
    }

    #[test]
    fn integrity_check_and_vacuum_succeed_on_populated_file_db() {
        let dir = tempdir().unwrap();
        let db_path = dir.path().join("seri.db");
        let db = Database::open(&db_path).unwrap();

        let session = db
            .create_session(CreateSessionInput {
                project_id: GENERAL_PROJECT_ID.to_string(),
                title: Some("Integrity test".to_string()),
            })
            .unwrap();
        db.replace_session_messages(
            &session.id,
            &[StoredMessage {
                seq: 0,
                role: "user".to_string(),
                json: serde_json::json!({ "role": "user", "parts": [{ "type": "text", "text": "hello fts5" }] }),
                search_text: "hello fts5".to_string(),
                created_at_ms: 1_000,
            }],
            &HashSet::new(),
        )
        .unwrap();

        let integrity = db.check_integrity().unwrap();
        assert!(integrity.foreign_keys_ok);
        assert!(integrity.foreign_key_errors.is_empty());
        assert!(integrity.fts5_ok);
        assert!(integrity.fts5_error.is_none());

        db.vacuum_and_checkpoint().unwrap();

        let integrity_after = db.check_integrity().unwrap();
        assert!(integrity_after.foreign_keys_ok);
        assert!(integrity_after.fts5_ok);
    }

    #[test]
    fn migrates_v5_to_v6_and_exercises_credential_accounts_crud_defaults_and_redaction() {
        let dir = tempfile::tempdir().unwrap();
        let db_path = dir.path().join("v5-upgrade.db");

        {
            let conn = Connection::open(&db_path).unwrap();
            conn.pragma_update(None, "journal_mode", "WAL").unwrap();
            conn.pragma_update(None, "foreign_keys", "ON").unwrap();
            conn.execute_batch(MIGRATION_V1_SQL).unwrap();
            conn.execute_batch(MIGRATION_V2_SQL).unwrap();
            conn.execute_batch(MIGRATION_V3_SQL).unwrap();
            conn.execute_batch(MIGRATION_V4_SQL).unwrap();
            conn.execute_batch(MIGRATION_V5_SQL).unwrap();
            conn.pragma_update(None, "user_version", 5i64).unwrap();
            conn.execute(
                "INSERT INTO projects (id, name, kind, roots_json, settings_json, archived, created_at_ms, updated_at_ms)
                 VALUES ('general', 'General', 'general', '[]', '{}', 0, 1000, 1000)",
                [],
            )
            .unwrap();
        }

        let db = Database::open(&db_path).unwrap();
        {
            let conn = db.lock().unwrap();
            let user_version: i64 = conn
                .pragma_query_value(None, "user_version", |r| r.get(0))
                .unwrap();
            assert_eq!(user_version, LATEST_SCHEMA_VERSION);
        }

        let first = db
            .create_credential_account(CreateCredentialAccountInput {
                id: None,
                kind: CredentialAccountKind::ApiKey,
                provider_id: "OpenRouter".to_string(),
                label: "Personal".to_string(),
                secret_id: "openrouter.acc_1".to_string(),
                masked_hint: Some("sk-o...1111".to_string()),
                is_default: false,
            })
            .unwrap();
        assert_eq!(first.provider_id, "openrouter");
        assert!(
            first.is_default,
            "first account must auto-promote to default"
        );

        let second = db
            .create_credential_account(CreateCredentialAccountInput {
                id: None,
                kind: CredentialAccountKind::ApiKey,
                provider_id: "openrouter".to_string(),
                label: "Work".to_string(),
                secret_id: "openrouter.acc_2".to_string(),
                masked_hint: Some("sk-o...2222".to_string()),
                is_default: false,
            })
            .unwrap();
        assert!(!second.is_default);

        let third = db
            .create_credential_account(CreateCredentialAccountInput {
                id: None,
                kind: CredentialAccountKind::ApiKey,
                provider_id: "openrouter".to_string(),
                label: "Team".to_string(),
                secret_id: "openrouter.acc_3".to_string(),
                masked_hint: Some("sk-o...3333".to_string()),
                is_default: true,
            })
            .unwrap();
        assert!(third.is_default);
        assert!(
            !db.get_credential_account(&first.id)
                .unwrap()
                .unwrap()
                .is_default
        );
        assert_eq!(
            db.get_default_credential_account(CredentialAccountKind::ApiKey, "openrouter")
                .unwrap()
                .unwrap()
                .id,
            third.id
        );

        let sub = db
            .create_credential_account(CreateCredentialAccountInput {
                id: None,
                kind: CredentialAccountKind::OauthSub,
                provider_id: "openai".to_string(),
                label: "ChatGPT #1".to_string(),
                secret_id: "openai.sub_1".to_string(),
                masked_hint: Some("acct_1".to_string()),
                is_default: false,
            })
            .unwrap();
        assert!(sub.is_default);

        let api_list = db
            .list_credential_accounts(Some(CredentialAccountKind::ApiKey), Some("openrouter"))
            .unwrap();
        assert_eq!(api_list.len(), 3);
        assert_eq!(api_list[0].id, third.id, "default sorts first");

        let renamed = db
            .rename_credential_account(&second.id, "Work ghp_1234567890abcdefghijWXYZ")
            .unwrap();
        assert!(renamed.label.contains("[redacted:github-pat:WXYZ]"));
        assert!(!renamed.label.contains("ghp_1234567890"));

        let hint_updated = db
            .update_credential_account_hint(&second.id, Some("sk-o...9999"))
            .unwrap();
        assert_eq!(hint_updated.masked_hint.as_deref(), Some("sk-o...9999"));

        let promoted = db.set_default_credential_account(&second.id).unwrap();
        assert!(promoted.is_default);
        assert!(
            !db.get_credential_account(&third.id)
                .unwrap()
                .unwrap()
                .is_default
        );

        let deleted = db.delete_credential_account(&second.id).unwrap().unwrap();
        assert_eq!(deleted.id, second.id);
        let new_default = db
            .get_default_credential_account(CredentialAccountKind::ApiKey, "openrouter")
            .unwrap()
            .unwrap();
        assert_eq!(
            new_default.id, first.id,
            "deleting default must promote oldest remaining sibling"
        );
        assert!(new_default.is_default);

        let dup_err = db.create_credential_account(CreateCredentialAccountInput {
            id: None,
            kind: CredentialAccountKind::ApiKey,
            provider_id: "openrouter".to_string(),
            label: "Dup".to_string(),
            secret_id: "openrouter.acc_1".to_string(),
            masked_hint: None,
            is_default: false,
        });
        assert!(dup_err.is_err());

        let too_long = "a".repeat(MAX_CREDENTIAL_LABEL_CHARS + 1);
        assert!(matches!(
            db.rename_credential_account(&first.id, &too_long),
            Err(StorageError::InvalidInput(_))
        ));

        let bad_secret = db.create_credential_account(CreateCredentialAccountInput {
            id: None,
            kind: CredentialAccountKind::ApiKey,
            provider_id: "openrouter".to_string(),
            label: "Bad".to_string(),
            secret_id: "bad/secret:id".to_string(),
            masked_hint: None,
            is_default: false,
        });
        assert!(matches!(bad_secret, Err(StorageError::InvalidSecretKey(_))));
    }

    #[test]
    fn migration_v7_trajectory_events_redacts_prunes_and_exports_jsonl() {
        let db = Database::open_in_memory().unwrap();
        let proj = db
            .create_project(CreateProjectInput {
                name: "Demo".to_string(),
                roots: Vec::new(),
            })
            .unwrap();
        let old_session = db
            .create_session(CreateSessionInput {
                project_id: proj.id.clone(),
                title: Some("Old".to_string()),
            })
            .unwrap();
        let new_session = db
            .create_session(CreateSessionInput {
                project_id: proj.id.clone(),
                title: Some("New".to_string()),
            })
            .unwrap();

        let e1 = db
            .insert_trajectory_event(NewTrajectoryEventInput {
                v: 1,
                session_id: old_session.id.clone(),
                project_id: proj.id.clone(),
                kind: "tool_call".to_string(),
                actor: "parent".to_string(),
                provider_id: Some("openrouter".to_string()),
                model_id: Some("anthropic/claude-opus-4-6".to_string()),
                model_tier: Some("frontier".to_string()),
                credential_kind: Some("api_key".to_string()),
                payload_json: serde_json::json!({
                    "name": "shell",
                    "command": "echo ghp_1234567890abcdefghijWXYZ"
                })
                .to_string(),
                created_at_ms: Some(1_000),
            })
            .unwrap();
        assert_eq!(e1.seq, 1);
        assert!(e1.payload_json.contains("[redacted:github-pat:WXYZ]"));
        assert!(!e1.payload_json.contains("ghp_1234567890"));

        let e2 = db
            .insert_trajectory_event(NewTrajectoryEventInput {
                v: 1,
                session_id: new_session.id.clone(),
                project_id: proj.id.clone(),
                kind: "done".to_string(),
                actor: "parent".to_string(),
                provider_id: Some("xai".to_string()),
                model_id: Some("grok-4.7-fast".to_string()),
                model_tier: Some("standard".to_string()),
                credential_kind: Some("subscription".to_string()),
                payload_json: serde_json::json!({ "reason": "no-tool-call" }).to_string(),
                created_at_ms: Some(10_000),
            })
            .unwrap();
        assert_eq!(e2.seq, 1);

        let stats = db.trajectory_stats().unwrap();
        assert_eq!(stats.event_count, 2);
        assert_eq!(stats.session_count, 2);
        assert_eq!(stats.by_tier.len(), 2);

        let jsonl = db
            .export_trajectory_events_jsonl(Some(&proj.id), None)
            .unwrap();
        let lines: Vec<&str> = jsonl.lines().collect();
        assert_eq!(lines.len(), 2);
        let parsed0: Value = serde_json::from_str(lines[0]).unwrap();
        assert_eq!(parsed0["modelTier"], "frontier");
        assert_eq!(parsed0["v"], 1);

        let deleted = db
            .prune_trajectory_events(5_000, Some(&new_session.id))
            .unwrap();
        assert_eq!(deleted, 1);
        assert!(db
            .list_trajectory_events(&old_session.id)
            .unwrap()
            .is_empty());
        assert_eq!(db.list_trajectory_events(&new_session.id).unwrap().len(), 1);
    }

    #[test]
    fn migration_v8_trajectory_compactions_is_incremental_and_redacts_narrative() {
        let db = Database::open_in_memory().unwrap();
        let proj = db
            .create_project(CreateProjectInput {
                name: "Demo".to_string(),
                roots: Vec::new(),
            })
            .unwrap();
        let session = db
            .create_session(CreateSessionInput {
                project_id: proj.id.clone(),
                title: Some("S1".to_string()),
            })
            .unwrap();

        db.insert_trajectory_event(NewTrajectoryEventInput {
            v: 1,
            session_id: session.id.clone(),
            project_id: proj.id.clone(),
            kind: "turn_start".to_string(),
            actor: "parent".to_string(),
            provider_id: Some("openai".to_string()),
            model_id: Some("gpt-5.4".to_string()),
            model_tier: Some("frontier".to_string()),
            credential_kind: Some("subscription".to_string()),
            payload_json: "{}".to_string(),
            created_at_ms: Some(1_000),
        })
        .unwrap();

        let pending = db.list_uncompacted_trajectory_sessions(None, 50).unwrap();
        assert_eq!(pending.len(), 1);
        assert_eq!(pending[0].session_id, session.id);
        assert_eq!(pending[0].latest_event_seq, 1);

        let saved = db
            .upsert_trajectory_compaction(UpsertTrajectoryCompactionInput {
                session_id: session.id.clone(),
                project_id: proj.id.clone(),
                schema_version: 1,
                last_event_seq: 1,
                primary_model_id: Some("gpt-5.4".to_string()),
                primary_provider_id: Some("openai".to_string()),
                effective_tier: "frontier".to_string(),
                tier_mixed: false,
                metrics_json: r#"{"toolCallsTotal":0}"#.to_string(),
                narrative_json: serde_json::json!({
                    "summary": "Used key ghp_1234567890abcdefghijWXYZ in output"
                })
                .to_string(),
            })
            .unwrap();
        assert!(saved.narrative_json.contains("[redacted:github-pat:WXYZ]"));
        assert!(!saved.narrative_json.contains("ghp_1234567890"));

        assert!(db
            .list_uncompacted_trajectory_sessions(None, 50)
            .unwrap()
            .is_empty());

        // Appending a new event marks the session stale for incremental recompaction.
        db.insert_trajectory_event(NewTrajectoryEventInput {
            v: 1,
            session_id: session.id.clone(),
            project_id: proj.id.clone(),
            kind: "done".to_string(),
            actor: "parent".to_string(),
            provider_id: Some("openai".to_string()),
            model_id: Some("gpt-5.4".to_string()),
            model_tier: Some("frontier".to_string()),
            credential_kind: Some("subscription".to_string()),
            payload_json: r#"{"reason":"no-tool-call"}"#.to_string(),
            created_at_ms: Some(2_000),
        })
        .unwrap();
        let stale = db.list_uncompacted_trajectory_sessions(None, 50).unwrap();
        assert_eq!(stale.len(), 1);
        assert_eq!(stale[0].latest_event_seq, 2);

        let frontier_only = db
            .list_trajectory_compactions(Some(&["frontier"]), 20)
            .unwrap();
        assert_eq!(frontier_only.len(), 1);
        assert!(db
            .list_trajectory_compactions(Some(&["local-small"]), 20)
            .unwrap()
            .is_empty());
    }
}
