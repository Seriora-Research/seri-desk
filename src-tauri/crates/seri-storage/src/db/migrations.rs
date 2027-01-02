use rusqlite::{params, Connection};

use crate::error::StorageError;
use crate::models::GENERAL_PROJECT_ID;

use super::now_ms;

pub(super) const LATEST_SCHEMA_VERSION: i64 = 37;

pub(super) const MIGRATION_V1_SQL: &str = r#"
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

pub(super) const MIGRATION_V2_SQL: &str = r#"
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

pub(super) const MIGRATION_V3_SQL: &str = r#"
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

pub(super) const MIGRATION_V4_SQL: &str = r#"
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

pub(super) const MIGRATION_V5_SQL: &str = r#"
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

pub(super) const MIGRATION_V6_SQL: &str = r#"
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

pub(super) const MIGRATION_V7_SQL: &str = r#"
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

pub(super) const MIGRATION_V8_SQL: &str = r#"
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

pub(super) const MIGRATION_V9_SQL: &str = r#"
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

pub(super) const MIGRATION_V10_SQL: &str = r#"
ALTER TABLE sessions ADD COLUMN agent_name TEXT;
ALTER TABLE sessions ADD COLUMN system_prompt_override TEXT;
ALTER TABLE sessions ADD COLUMN credential_id TEXT;
ALTER TABLE sessions ADD COLUMN workspace_mode TEXT NOT NULL DEFAULT 'inherit'
    CHECK (workspace_mode IN ('inherit', 'worktree'));
ALTER TABLE sessions ADD COLUMN worktree_path TEXT;
ALTER TABLE sessions ADD COLUMN worktree_branch TEXT;
ALTER TABLE sessions ADD COLUMN agent_state TEXT NOT NULL DEFAULT 'idle'
    CHECK (agent_state IN ('idle', 'working', 'waiting-human', 'error'));

CREATE UNIQUE INDEX IF NOT EXISTS idx_sessions_project_agent_name
    ON sessions(project_id, LOWER(agent_name))
    WHERE agent_name IS NOT NULL;

CREATE TABLE IF NOT EXISTS session_mailbox (
    id TEXT PRIMARY KEY NOT NULL,
    project_id TEXT NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
    from_session_id TEXT REFERENCES sessions(id) ON DELETE SET NULL,
    to_session_id TEXT NOT NULL REFERENCES sessions(id) ON DELETE CASCADE,
    kind TEXT NOT NULL CHECK (kind IN ('task', 'reply', 'note', 'handoff')),
    hop_depth INTEGER NOT NULL DEFAULT 0,
    correlation_id TEXT,
    body TEXT NOT NULL,
    context_refs_json TEXT NOT NULL DEFAULT '[]',
    status TEXT NOT NULL DEFAULT 'unread'
        CHECK (status IN ('unread', 'delivered', 'processed', 'dropped')),
    created_at_ms INTEGER NOT NULL,
    delivered_at_ms INTEGER,
    processed_at_ms INTEGER
);

CREATE INDEX IF NOT EXISTS idx_mailbox_target_status
    ON session_mailbox(to_session_id, status, created_at_ms ASC);

CREATE INDEX IF NOT EXISTS idx_mailbox_project_recent
    ON session_mailbox(project_id, created_at_ms DESC);
"#;

pub(super) const MIGRATION_V11_SQL: &str = r#"
ALTER TABLE sessions ADD COLUMN runtime_kind TEXT NOT NULL DEFAULT 'native';
ALTER TABLE sessions ADD COLUMN acp_agent_id TEXT;
ALTER TABLE sessions ADD COLUMN acp_session_id TEXT;
"#;

pub(super) const MIGRATION_V12_SQL: &str = r#"
CREATE TABLE review_proposals_v12 (
    id TEXT PRIMARY KEY NOT NULL,
    kind TEXT NOT NULL CHECK (kind IN ('memory', 'skill', 'policy', 'reflex-patch')),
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

INSERT INTO review_proposals_v12 (
    id, kind, scope, project_id, target_path, title, proposed_content,
    base_sha256, status, created_at_ms, resolved_at_ms
)
SELECT
    id, kind, scope, project_id, target_path, title, proposed_content,
    base_sha256, status, created_at_ms, resolved_at_ms
FROM review_proposals;

DROP TABLE review_proposals;
ALTER TABLE review_proposals_v12 RENAME TO review_proposals;

CREATE INDEX IF NOT EXISTS idx_review_proposals_status
    ON review_proposals(status, created_at_ms DESC);

CREATE TABLE IF NOT EXISTS reflexes (
    id TEXT PRIMARY KEY NOT NULL,
    project_id TEXT NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
    name TEXT NOT NULL,
    description TEXT NOT NULL DEFAULT '',
    source_session_id TEXT REFERENCES sessions(id) ON DELETE SET NULL,
    params_json TEXT NOT NULL DEFAULT '[]',
    steps_json TEXT NOT NULL DEFAULT '[]',
    allow_self_heal INTEGER NOT NULL DEFAULT 1,
    version INTEGER NOT NULL DEFAULT 1,
    run_count INTEGER NOT NULL DEFAULT 0,
    last_run_at_ms INTEGER,
    last_status TEXT CHECK (last_status IS NULL OR last_status IN ('running', 'succeeded', 'healed', 'failed', 'cancelled')),
    created_at_ms INTEGER NOT NULL,
    updated_at_ms INTEGER NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_reflexes_project_updated
    ON reflexes(project_id, updated_at_ms DESC);

CREATE TABLE IF NOT EXISTS reflex_runs (
    id TEXT PRIMARY KEY NOT NULL,
    reflex_id TEXT NOT NULL REFERENCES reflexes(id) ON DELETE CASCADE,
    project_id TEXT NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
    status TEXT NOT NULL CHECK (status IN ('running', 'succeeded', 'healed', 'failed', 'cancelled')),
    param_values_json TEXT NOT NULL DEFAULT '{}',
    step_results_json TEXT NOT NULL DEFAULT '[]',
    total_duration_ms INTEGER NOT NULL DEFAULT 0,
    total_tokens INTEGER NOT NULL DEFAULT 0,
    healed_steps INTEGER NOT NULL DEFAULT 0,
    patch_proposal_id TEXT,
    started_at_ms INTEGER NOT NULL,
    finished_at_ms INTEGER
);

CREATE INDEX IF NOT EXISTS idx_reflex_runs_reflex_recent
    ON reflex_runs(reflex_id, started_at_ms DESC);
"#;

pub(super) const MIGRATION_V13_SQL: &str = r#"
CREATE TABLE IF NOT EXISTS persistent_runs (
    id TEXT PRIMARY KEY NOT NULL,
    project_id TEXT NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
    session_id TEXT NOT NULL REFERENCES sessions(id) ON DELETE CASCADE,
    goal TEXT NOT NULL,
    done_criteria_json TEXT NOT NULL DEFAULT '[]',
    status TEXT NOT NULL CHECK (status IN (
        'planning', 'working', 'verifying', 'auditing', 'resting',
        'waiting-human', 'paused', 'completed', 'budget-reached',
        'failed', 'cancelled'
    )),
    isolation TEXT NOT NULL DEFAULT 'overlay-cow',
    model_provider TEXT NOT NULL,
    model_id TEXT NOT NULL,
    credential_kind TEXT NOT NULL,
    credential_id TEXT,
    verify_command TEXT,
    deadline_secs INTEGER NOT NULL DEFAULT 3600,
    max_cycles INTEGER NOT NULL DEFAULT 12,
    token_budget INTEGER,
    cost_budget_usd REAL,
    current_cycle INTEGER NOT NULL DEFAULT 0,
    total_input_tokens INTEGER NOT NULL DEFAULT 0,
    total_output_tokens INTEGER NOT NULL DEFAULT 0,
    total_cost_usd REAL,
    stagnation_count INTEGER NOT NULL DEFAULT 0,
    working_ledger_json TEXT NOT NULL DEFAULT '{}',
    pending_steer_note TEXT,
    applied INTEGER NOT NULL DEFAULT 0,
    started_at_ms INTEGER NOT NULL,
    elapsed_active_ms INTEGER NOT NULL DEFAULT 0,
    finished_at_ms INTEGER,
    error TEXT
);

CREATE INDEX IF NOT EXISTS idx_persistent_runs_session_recent
    ON persistent_runs(session_id, started_at_ms DESC);

CREATE INDEX IF NOT EXISTS idx_persistent_runs_project_recent
    ON persistent_runs(project_id, started_at_ms DESC);

CREATE TABLE IF NOT EXISTS persistent_cycles (
    id TEXT PRIMARY KEY NOT NULL,
    run_id TEXT NOT NULL REFERENCES persistent_runs(id) ON DELETE CASCADE,
    cycle_index INTEGER NOT NULL,
    phase_summary TEXT NOT NULL DEFAULT '',
    verify_passed INTEGER,
    verify_exit_code INTEGER,
    lsp_errors INTEGER,
    files_touched INTEGER NOT NULL DEFAULT 0,
    added_lines INTEGER NOT NULL DEFAULT 0,
    removed_lines INTEGER NOT NULL DEFAULT 0,
    audit_verdict TEXT CHECK (audit_verdict IS NULL OR audit_verdict IN ('done', 'continue', 'pivot', 'ask-human')),
    audit_reason TEXT,
    tokens_used INTEGER NOT NULL DEFAULT 0,
    duration_ms INTEGER NOT NULL DEFAULT 0,
    created_at_ms INTEGER NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_persistent_cycles_run_order
    ON persistent_cycles(run_id, cycle_index ASC);
"#;

pub(super) const MIGRATION_V14_SQL: &str = r#"
CREATE TABLE IF NOT EXISTS swarm_runs (
    id TEXT PRIMARY KEY NOT NULL,
    project_id TEXT NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
    session_id TEXT NOT NULL REFERENCES sessions(id) ON DELETE CASCADE,
    prompt TEXT NOT NULL,
    status TEXT NOT NULL CHECK (status IN (
        'planning', 'running', 'integrating', 'verifying',
        'ready', 'applied', 'discarded', 'failed', 'cancelled'
    )),
    isolation TEXT NOT NULL DEFAULT 'overlay-cow',
    coordinator_model_json TEXT NOT NULL DEFAULT '{}',
    verify_command TEXT,
    plan_json TEXT NOT NULL DEFAULT '{}',
    integration_summary TEXT,
    applied_at_ms INTEGER,
    created_at_ms INTEGER NOT NULL,
    finished_at_ms INTEGER
);

CREATE INDEX IF NOT EXISTS idx_swarm_runs_session_recent
    ON swarm_runs(session_id, created_at_ms DESC);

CREATE INDEX IF NOT EXISTS idx_swarm_runs_project_recent
    ON swarm_runs(project_id, created_at_ms DESC);

CREATE TABLE IF NOT EXISTS swarm_workers (
    id TEXT PRIMARY KEY NOT NULL,
    run_id TEXT NOT NULL REFERENCES swarm_runs(id) ON DELETE CASCADE,
    session_id TEXT NOT NULL REFERENCES sessions(id) ON DELETE CASCADE,
    handle TEXT NOT NULL,
    role TEXT NOT NULL,
    brief TEXT NOT NULL,
    owned_paths_json TEXT NOT NULL DEFAULT '[]',
    depends_on_json TEXT NOT NULL DEFAULT '[]',
    provider_id TEXT NOT NULL,
    model_id TEXT NOT NULL,
    model_label TEXT NOT NULL DEFAULT '',
    status TEXT NOT NULL CHECK (status IN (
        'queued', 'running', 'succeeded', 'failed', 'cancelled'
    )),
    files_touched INTEGER NOT NULL DEFAULT 0,
    added_lines INTEGER NOT NULL DEFAULT 0,
    removed_lines INTEGER NOT NULL DEFAULT 0,
    elapsed_ms INTEGER NOT NULL DEFAULT 0,
    input_tokens INTEGER NOT NULL DEFAULT 0,
    output_tokens INTEGER NOT NULL DEFAULT 0,
    cost_usd REAL,
    summary TEXT,
    error TEXT
);

CREATE INDEX IF NOT EXISTS idx_swarm_workers_run
    ON swarm_workers(run_id);
"#;

pub(super) const MIGRATION_V15_SQL: &str = r#"
CREATE INDEX IF NOT EXISTS idx_session_mailbox_correlation
    ON session_mailbox(correlation_id, created_at_ms);

CREATE INDEX IF NOT EXISTS idx_persistent_runs_status
    ON persistent_runs(status);

CREATE INDEX IF NOT EXISTS idx_sessions_parent
    ON sessions(parent_session_id);

CREATE INDEX IF NOT EXISTS idx_swarm_workers_session
    ON swarm_workers(session_id);
"#;

pub(super) const MIGRATION_V16_SQL: &str = r#"
ALTER TABLE schedules
    ADD COLUMN target_kind TEXT NOT NULL DEFAULT 'prompt'
    CHECK (target_kind IN ('prompt', 'reflex'));

ALTER TABLE schedules
    ADD COLUMN reflex_id TEXT;
"#;

pub(super) const MIGRATION_V17_SQL: &str = r#"
ALTER TABLE reflex_runs
    ADD COLUMN overlay_json TEXT;
"#;

pub(super) const MIGRATION_V18_SQL: &str = r#"
CREATE INDEX IF NOT EXISTS idx_mailbox_from_created
    ON session_mailbox(from_session_id, created_at_ms ASC);

CREATE INDEX IF NOT EXISTS idx_mailbox_to_created
    ON session_mailbox(to_session_id, created_at_ms ASC);

CREATE INDEX IF NOT EXISTS idx_trajectory_events_tier_actor_created
    ON trajectory_events(model_tier, actor, created_at_ms);

CREATE INDEX IF NOT EXISTS idx_trajectory_compactions_tier_updated
    ON trajectory_compactions(effective_tier, updated_at_ms DESC);

CREATE INDEX IF NOT EXISTS idx_trajectory_compactions_updated
    ON trajectory_compactions(updated_at_ms DESC);
"#;

pub(super) const MIGRATION_V19_SQL: &str = r#"
CREATE TABLE IF NOT EXISTS active_turns (
    session_id TEXT PRIMARY KEY NOT NULL REFERENCES sessions(id) ON DELETE CASCADE,
    project_id TEXT NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
    provider_id TEXT NOT NULL,
    model_id TEXT NOT NULL,
    credential_kind TEXT NOT NULL,
    credential_id TEXT,
    reasoning_effort TEXT,
    speed_mode TEXT,
    plan_mode INTEGER NOT NULL DEFAULT 0,
    context_window INTEGER,
    max_duration_secs INTEGER,
    prompt_summary TEXT NOT NULL,
    last_tool_name TEXT,
    last_tool_mutating INTEGER NOT NULL DEFAULT 0,
    status TEXT NOT NULL CHECK (status IN ('in_flight', 'needs_confirmation', 'resuming')),
    started_at_ms INTEGER NOT NULL,
    updated_at_ms INTEGER NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_active_turns_updated
    ON active_turns(updated_at_ms DESC);
"#;

pub(super) const MIGRATION_V20_SQL: &str = r#"
CREATE TABLE IF NOT EXISTS connector_accounts (
    id TEXT PRIMARY KEY NOT NULL,
    connector_id TEXT NOT NULL,
    label TEXT NOT NULL,
    auth_kind TEXT NOT NULL,
    secret_id TEXT NOT NULL UNIQUE,
    masked_hint TEXT,
    external_identity_json TEXT NOT NULL DEFAULT '{}',
    config_json TEXT NOT NULL DEFAULT '{}',
    enabled INTEGER NOT NULL DEFAULT 1,
    status TEXT NOT NULL DEFAULT 'disconnected',
    last_error TEXT,
    created_at_ms INTEGER NOT NULL,
    updated_at_ms INTEGER NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_connector_accounts_connector
    ON connector_accounts(connector_id, created_at_ms);

CREATE TABLE IF NOT EXISTS connector_bindings (
    id TEXT PRIMARY KEY NOT NULL,
    account_id TEXT NOT NULL REFERENCES connector_accounts(id) ON DELETE CASCADE,
    project_id TEXT NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
    kind TEXT NOT NULL CHECK (kind IN ('channel', 'tools', 'trigger')),
    enabled INTEGER NOT NULL DEFAULT 1,
    external_scope_json TEXT NOT NULL DEFAULT '{}',
    routing_policy_json TEXT NOT NULL DEFAULT '{}',
    created_at_ms INTEGER NOT NULL,
    updated_at_ms INTEGER NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_connector_bindings_account
    ON connector_bindings(account_id, kind);

CREATE INDEX IF NOT EXISTS idx_connector_bindings_project
    ON connector_bindings(project_id, enabled);

CREATE TABLE IF NOT EXISTS connector_session_links (
    account_id TEXT NOT NULL REFERENCES connector_accounts(id) ON DELETE CASCADE,
    external_chat_id TEXT NOT NULL,
    external_thread_id TEXT NOT NULL DEFAULT '',
    binding_id TEXT NOT NULL REFERENCES connector_bindings(id) ON DELETE CASCADE,
    session_id TEXT NOT NULL REFERENCES sessions(id) ON DELETE CASCADE,
    last_inbound_msg_id TEXT,
    last_outbound_msg_id TEXT,
    updated_at_ms INTEGER NOT NULL,
    PRIMARY KEY (account_id, external_chat_id, external_thread_id)
);

CREATE INDEX IF NOT EXISTS idx_connector_session_links_session
    ON connector_session_links(session_id);

CREATE TABLE IF NOT EXISTS connector_cursors (
    account_id TEXT NOT NULL REFERENCES connector_accounts(id) ON DELETE CASCADE,
    cursor_key TEXT NOT NULL,
    cursor_value TEXT NOT NULL,
    updated_at_ms INTEGER NOT NULL,
    PRIMARY KEY (account_id, cursor_key)
);

CREATE TABLE IF NOT EXISTS connector_dedupe (
    account_id TEXT NOT NULL REFERENCES connector_accounts(id) ON DELETE CASCADE,
    external_event_id TEXT NOT NULL,
    received_at_ms INTEGER NOT NULL,
    expires_at_ms INTEGER NOT NULL,
    PRIMARY KEY (account_id, external_event_id)
);

CREATE INDEX IF NOT EXISTS idx_connector_dedupe_expires
    ON connector_dedupe(expires_at_ms);
"#;

pub(super) const MIGRATION_V21_SQL: &str = r#"
CREATE TABLE IF NOT EXISTS session_integration_threads (
    session_id TEXT PRIMARY KEY NOT NULL REFERENCES sessions(id) ON DELETE CASCADE,
    connector_id TEXT NOT NULL,
    account_id TEXT REFERENCES connector_accounts(id) ON DELETE SET NULL,
    kind TEXT NOT NULL CHECK (kind IN ('bridge', 'mcp-thread')),
    scope_label TEXT NOT NULL DEFAULT '',
    scoped_tools_only INTEGER NOT NULL DEFAULT 1,
    read_only INTEGER NOT NULL DEFAULT 0,
    watch_interval_mins INTEGER,
    unread_count INTEGER NOT NULL DEFAULT 0,
    digest_summary TEXT NOT NULL DEFAULT '',
    digest_updated_at_ms INTEGER NOT NULL DEFAULT 0,
    created_at_ms INTEGER NOT NULL,
    updated_at_ms INTEGER NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_session_integration_threads_connector
    ON session_integration_threads(connector_id, account_id);
"#;

pub(super) const MIGRATION_V22_SQL: &str = r#"
ALTER TABLE projects ADD COLUMN pinned INTEGER NOT NULL DEFAULT 0;
ALTER TABLE sessions ADD COLUMN pinned INTEGER NOT NULL DEFAULT 0;
ALTER TABLE sessions ADD COLUMN archived INTEGER NOT NULL DEFAULT 0;
ALTER TABLE sessions ADD COLUMN marked_unread INTEGER NOT NULL DEFAULT 0;
ALTER TABLE sessions ADD COLUMN sort_order INTEGER;

CREATE INDEX IF NOT EXISTS idx_sessions_project_archived
    ON sessions(project_id, archived, pinned DESC, updated_at_ms DESC);
"#;

pub(super) const MIGRATION_V23_SQL: &str = r#"
ALTER TABLE schedules ADD COLUMN misfire_policy TEXT NOT NULL DEFAULT 'catch-up-once'
    CHECK (misfire_policy IN ('catch-up-once', 'skip-missed'));
ALTER TABLE schedules ADD COLUMN misfire_window_seconds INTEGER NOT NULL DEFAULT 43200;
ALTER TABLE schedules ADD COLUMN model_provider TEXT;
ALTER TABLE schedules ADD COLUMN model_id TEXT;
ALTER TABLE schedules ADD COLUMN credential_kind TEXT;
ALTER TABLE schedules ADD COLUMN credential_id TEXT;
ALTER TABLE schedules ADD COLUMN reasoning_effort TEXT;

CREATE TABLE schedule_runs_v23 (
    id TEXT PRIMARY KEY NOT NULL,
    schedule_id TEXT NOT NULL REFERENCES schedules(id) ON DELETE CASCADE,
    project_id TEXT NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
    session_id TEXT,
    status TEXT NOT NULL CHECK (status IN ('claimed', 'running', 'ok', 'timed-out', 'failed', 'paused', 'skipped')),
    trigger_reason TEXT NOT NULL DEFAULT 'scheduled' CHECK (trigger_reason IN ('scheduled', 'catch-up', 'manual')),
    started_at_ms INTEGER NOT NULL,
    finished_at_ms INTEGER,
    summary TEXT,
    error TEXT,
    input_tokens INTEGER NOT NULL DEFAULT 0,
    output_tokens INTEGER NOT NULL DEFAULT 0,
    cost_usd REAL NOT NULL DEFAULT 0.0,
    slot_scheduled_at_ms INTEGER,
    dedupe_hash TEXT,
    created_at_ms INTEGER NOT NULL
);

INSERT INTO schedule_runs_v23 (
    id, schedule_id, project_id, session_id, status, trigger_reason,
    started_at_ms, finished_at_ms, summary, error,
    input_tokens, output_tokens, cost_usd, slot_scheduled_at_ms, dedupe_hash, created_at_ms
)
SELECT
    id, schedule_id, project_id, session_id, status, 'scheduled',
    started_at_ms, finished_at_ms, summary, error,
    0, 0, 0.0, NULL, NULL, created_at_ms
FROM schedule_runs;

DROP TABLE schedule_runs;
ALTER TABLE schedule_runs_v23 RENAME TO schedule_runs;

CREATE INDEX IF NOT EXISTS idx_schedule_runs_schedule_started
    ON schedule_runs(schedule_id, started_at_ms DESC);

CREATE INDEX IF NOT EXISTS idx_schedule_runs_status
    ON schedule_runs(status);

ALTER TABLE sessions ADD COLUMN session_origin TEXT NOT NULL DEFAULT 'user'
    CHECK (session_origin IN ('user', 'automation'));

CREATE INDEX IF NOT EXISTS idx_sessions_project_origin_archived
    ON sessions(project_id, session_origin, archived, pinned DESC, updated_at_ms DESC);
"#;

pub(super) const MIGRATION_V24_SQL: &str = r#"
ALTER TABLE schedules ADD COLUMN capability_grants_json TEXT NOT NULL DEFAULT '[]';
ALTER TABLE schedules ADD COLUMN delivery_targets_json TEXT NOT NULL DEFAULT '[]';
ALTER TABLE schedules ADD COLUMN notify_only_on_actionable INTEGER NOT NULL DEFAULT 0;

ALTER TABLE schedule_runs ADD COLUMN delivery_receipts_json TEXT NOT NULL DEFAULT '[]';
ALTER TABLE schedule_runs ADD COLUMN was_quiet INTEGER NOT NULL DEFAULT 0;
"#;

pub(super) const MIGRATION_V25_SQL: &str = r#"
CREATE TABLE review_proposals_v25 (
    id TEXT PRIMARY KEY NOT NULL,
    kind TEXT NOT NULL CHECK (kind IN ('memory', 'skill', 'policy', 'reflex-patch', 'connector-action')),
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

INSERT INTO review_proposals_v25 (
    id, kind, scope, project_id, target_path, title, proposed_content,
    base_sha256, status, created_at_ms, resolved_at_ms
)
SELECT
    id, kind, scope, project_id, target_path, title, proposed_content,
    base_sha256, status, created_at_ms, resolved_at_ms
FROM review_proposals;

DROP TABLE review_proposals;
ALTER TABLE review_proposals_v25 RENAME TO review_proposals;

CREATE INDEX IF NOT EXISTS idx_review_proposals_status
    ON review_proposals(status, created_at_ms DESC);
"#;

pub(super) const MIGRATION_V26_SQL: &str = r#"
ALTER TABLE schedules ADD COLUMN reflex_params_json TEXT NOT NULL DEFAULT '{}';
"#;

pub(super) const MIGRATION_V27_SQL: &str = r#"
ALTER TABLE session_integration_threads
    ADD COLUMN route_inherited INTEGER NOT NULL DEFAULT 1;
"#;

pub(super) const MIGRATION_V28_SQL: &str = r#"
ALTER TABLE schedules
    ADD COLUMN target_session_id TEXT REFERENCES sessions(id) ON DELETE CASCADE;

CREATE INDEX IF NOT EXISTS idx_schedules_target_session
    ON schedules(target_session_id);
"#;

pub(super) const MIGRATION_V29_SQL: &str = r#"
CREATE TABLE IF NOT EXISTS tree_blueprints (
    id TEXT PRIMARY KEY NOT NULL,
    name TEXT NOT NULL,
    description TEXT NOT NULL DEFAULT '',
    agent_name TEXT,
    system_prompt_override TEXT,
    workspace_mode TEXT NOT NULL DEFAULT 'inherit',
    model_provider TEXT,
    model_id TEXT,
    credential_kind TEXT,
    credential_id TEXT,
    reasoning_effort TEXT,
    children_json TEXT NOT NULL DEFAULT '[]',
    created_at_ms INTEGER NOT NULL,
    updated_at_ms INTEGER NOT NULL
);
"#;

pub(super) const MIGRATION_V30_SQL: &str = r#"
CREATE TABLE IF NOT EXISTS paired_devices (
    id TEXT PRIMARY KEY NOT NULL,
    name TEXT NOT NULL,
    platform TEXT NOT NULL DEFAULT 'mobile',
    role TEXT NOT NULL DEFAULT 'companion' CHECK (role IN ('companion', 'desktop', 'host')),
    token_hash TEXT NOT NULL UNIQUE,
    created_at_ms INTEGER NOT NULL,
    last_seen_ms INTEGER,
    revoked_at_ms INTEGER
);

CREATE INDEX IF NOT EXISTS idx_paired_devices_active
    ON paired_devices(revoked_at_ms, created_at_ms DESC);
"#;

pub(super) const MIGRATION_V31_SQL: &str = r#"
CREATE TABLE IF NOT EXISTS sync_device_state (
    singleton INTEGER PRIMARY KEY CHECK (singleton = 1),
    device_id TEXT NOT NULL,
    device_name TEXT NOT NULL,
    vault_id TEXT,
    protocol_version INTEGER NOT NULL DEFAULT 1,
    hlc_last_ms INTEGER NOT NULL DEFAULT 0,
    hlc_last_counter INTEGER NOT NULL DEFAULT 0,
    last_pushed_seq INTEGER NOT NULL DEFAULT 0,
    last_sync_at_ms INTEGER,
    created_at_ms INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS device_project_roots (
    project_id TEXT NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
    device_id TEXT NOT NULL,
    roots_json TEXT NOT NULL DEFAULT '[]',
    updated_at_ms INTEGER NOT NULL,
    PRIMARY KEY (project_id, device_id)
);

ALTER TABLE messages ADD COLUMN msg_uuid TEXT;
ALTER TABLE messages ADD COLUMN parent_msg_uuid TEXT;
ALTER TABLE messages ADD COLUMN origin_device_id TEXT;
ALTER TABLE messages ADD COLUMN hlc TEXT;

CREATE UNIQUE INDEX IF NOT EXISTS idx_messages_msg_uuid
    ON messages(msg_uuid)
    WHERE msg_uuid IS NOT NULL;

ALTER TABLE review_proposals ADD COLUMN logical_target TEXT;
ALTER TABLE schedules ADD COLUMN owner_device_id TEXT;
ALTER TABLE connector_accounts ADD COLUMN owner_device_id TEXT;

CREATE TABLE IF NOT EXISTS sync_outbox (
    local_seq INTEGER PRIMARY KEY AUTOINCREMENT,
    op_id TEXT NOT NULL UNIQUE,
    hlc TEXT NOT NULL,
    entity_type TEXT NOT NULL,
    entity_id TEXT NOT NULL,
    op_kind TEXT NOT NULL,
    payload_json TEXT NOT NULL,
    segment_id TEXT,
    created_at_ms INTEGER NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_sync_outbox_pending
    ON sync_outbox(segment_id, local_seq);

CREATE TABLE IF NOT EXISTS sync_applied_segments (
    origin_device_id TEXT NOT NULL,
    segment_seq INTEGER NOT NULL,
    blake3_hash TEXT NOT NULL,
    applied_at_ms INTEGER NOT NULL,
    PRIMARY KEY (origin_device_id, segment_seq)
);

CREATE TABLE IF NOT EXISTS sync_field_clocks (
    entity_type TEXT NOT NULL,
    entity_id TEXT NOT NULL,
    field_name TEXT NOT NULL,
    hlc TEXT NOT NULL,
    PRIMARY KEY (entity_type, entity_id, field_name)
);

CREATE TABLE IF NOT EXISTS sync_tombstones (
    entity_type TEXT NOT NULL,
    entity_id TEXT NOT NULL,
    deleted_hlc TEXT NOT NULL,
    PRIMARY KEY (entity_type, entity_id)
);

CREATE TABLE IF NOT EXISTS sync_protected_blobs (
    sha256 TEXT PRIMARY KEY NOT NULL,
    expires_at_ms INTEGER NOT NULL
);
"#;

pub(super) const MIGRATION_V32_SQL: &str = r#"
ALTER TABLE session_mailbox ADD COLUMN is_tainted INTEGER NOT NULL DEFAULT 0;
"#;

pub(super) const MIGRATION_V33_SQL: &str = r#"
CREATE TABLE IF NOT EXISTS mcp_app_views (
    id TEXT PRIMARY KEY NOT NULL,
    session_id TEXT NOT NULL REFERENCES sessions(id) ON DELETE CASCADE,
    project_id TEXT NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
    tool_call_id TEXT NOT NULL,
    source_kind TEXT NOT NULL CHECK (source_kind IN ('mcp', 'connector')),
    server_key TEXT NOT NULL,
    connector_id TEXT,
    account_id TEXT,
    tool_name TEXT NOT NULL,
    resource_uri TEXT NOT NULL,
    title TEXT NOT NULL,
    html_sha256 TEXT NOT NULL,
    input_json TEXT NOT NULL DEFAULT '{}',
    result_json TEXT NOT NULL DEFAULT '{}',
    csp_json TEXT NOT NULL DEFAULT '{}',
    permissions_json TEXT NOT NULL DEFAULT '{}',
    prefers_border INTEGER NOT NULL DEFAULT 1,
    is_error INTEGER NOT NULL DEFAULT 0,
    created_at_ms INTEGER NOT NULL
);

CREATE UNIQUE INDEX IF NOT EXISTS idx_mcp_app_views_session_call
    ON mcp_app_views(session_id, tool_call_id);

CREATE INDEX IF NOT EXISTS idx_mcp_app_views_session_recent
    ON mcp_app_views(session_id, created_at_ms DESC);
"#;

pub(super) const MIGRATION_V34_SQL: &str = r#"
ALTER TABLE sessions ADD COLUMN execution_device_id TEXT;
ALTER TABLE sessions ADD COLUMN isolation_mode TEXT NOT NULL DEFAULT 'local-checkout'
    CHECK (isolation_mode IN ('local-checkout', 'git-worktree', 'overlay-sandbox'));

CREATE TABLE IF NOT EXISTS device_capabilities_cache (
    device_id TEXT PRIMARY KEY NOT NULL,
    capabilities_json TEXT NOT NULL,
    updated_at_ms INTEGER NOT NULL
);
"#;

pub(super) const MIGRATION_V35_SQL: &str = r#"
ALTER TABLE sessions ADD COLUMN execution_ssh_host TEXT;

CREATE TABLE IF NOT EXISTS ssh_host_profiles (
    host_alias TEXT PRIMARY KEY NOT NULL,
    daemon_port INTEGER NOT NULL DEFAULT 47892,
    last_used_at_ms INTEGER
);
"#;

pub(super) const MIGRATION_V36_SQL: &str = r#"
CREATE TABLE IF NOT EXISTS preview_tunnels (
    id TEXT PRIMARY KEY NOT NULL,
    session_id TEXT,
    target_port INTEGER NOT NULL,
    listen_port INTEGER NOT NULL,
    label TEXT,
    created_at_ms INTEGER NOT NULL,
    expires_at_ms INTEGER NOT NULL,
    revoked_at_ms INTEGER
);

CREATE TABLE IF NOT EXISTS webauthn_credentials (
    device_id TEXT PRIMARY KEY NOT NULL REFERENCES paired_devices(id) ON DELETE CASCADE,
    credential_id_b64 TEXT NOT NULL,
    public_key_cose BLOB NOT NULL,
    sign_count INTEGER NOT NULL DEFAULT 0,
    created_at_ms INTEGER NOT NULL
);
"#;

pub(super) const MIGRATION_V37_SQL: &str = r#"
ALTER TABLE schedules ADD COLUMN trigger_kind TEXT NOT NULL DEFAULT 'cron';
ALTER TABLE schedules ADD COLUMN trigger_config_json TEXT;
"#;

pub(super) fn verify_fts5_available(conn: &Connection) -> Result<(), StorageError> {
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

pub(super) fn run_migrations(conn: &mut Connection) -> Result<bool, StorageError> {
    let current_version: i64 = conn.pragma_query_value(None, "user_version", |row| row.get(0))?;
    if current_version > LATEST_SCHEMA_VERSION {
        return Err(StorageError::Migration(format!(
            "database schema version {current_version} is newer than supported version {LATEST_SCHEMA_VERSION}"
        )));
    }
    let mut migrated = false;

    if current_version < 1 {
        let tx = conn.transaction()?;
        tx.execute_batch(MIGRATION_V1_SQL)?;
        tx.pragma_update(None, "user_version", 1i64)?;
        tx.commit()?;
        migrated = true;
    }

    if current_version < 2 {
        let tx = conn.transaction()?;
        tx.execute_batch(MIGRATION_V2_SQL)?;
        tx.pragma_update(None, "user_version", 2i64)?;
        tx.commit()?;
        migrated = true;
    }

    if current_version < 3 {
        let tx = conn.transaction()?;
        tx.execute_batch(MIGRATION_V3_SQL)?;
        tx.pragma_update(None, "user_version", 3i64)?;
        tx.commit()?;
        migrated = true;
    }

    if current_version < 4 {
        let tx = conn.transaction()?;
        tx.execute_batch(MIGRATION_V4_SQL)?;
        tx.pragma_update(None, "user_version", 4i64)?;
        tx.commit()?;
        migrated = true;
    }

    if current_version < 5 {
        let tx = conn.transaction()?;
        tx.execute_batch(MIGRATION_V5_SQL)?;
        tx.pragma_update(None, "user_version", 5i64)?;
        tx.commit()?;
        migrated = true;
    }

    if current_version < 6 {
        let tx = conn.transaction()?;
        tx.execute_batch(MIGRATION_V6_SQL)?;
        tx.pragma_update(None, "user_version", 6i64)?;
        tx.commit()?;
        migrated = true;
    }

    if current_version < 7 {
        let tx = conn.transaction()?;
        tx.execute_batch(MIGRATION_V7_SQL)?;
        tx.pragma_update(None, "user_version", 7i64)?;
        tx.commit()?;
        migrated = true;
    }

    if current_version < 8 {
        let tx = conn.transaction()?;
        tx.execute_batch(MIGRATION_V8_SQL)?;
        tx.pragma_update(None, "user_version", 8i64)?;
        tx.commit()?;
        migrated = true;
    }

    if current_version < 9 {
        let tx = conn.transaction()?;
        tx.execute_batch(MIGRATION_V9_SQL)?;
        tx.pragma_update(None, "user_version", 9i64)?;
        tx.commit()?;
        migrated = true;
    }

    if current_version < 10 {
        let tx = conn.transaction()?;
        tx.execute_batch(MIGRATION_V10_SQL)?;
        tx.pragma_update(None, "user_version", 10i64)?;
        tx.commit()?;
        migrated = true;
    }

    if current_version < 11 {
        let tx = conn.transaction()?;
        tx.execute_batch(MIGRATION_V11_SQL)?;
        tx.pragma_update(None, "user_version", 11i64)?;
        tx.commit()?;
        migrated = true;
    }

    if current_version < 12 {
        let tx = conn.transaction()?;
        tx.execute_batch(MIGRATION_V12_SQL)?;
        tx.pragma_update(None, "user_version", 12i64)?;
        tx.commit()?;
        migrated = true;
    }

    if current_version < 13 {
        let tx = conn.transaction()?;
        tx.execute_batch(MIGRATION_V13_SQL)?;
        tx.pragma_update(None, "user_version", 13i64)?;
        tx.commit()?;
        migrated = true;
    }

    if current_version < 14 {
        let tx = conn.transaction()?;
        tx.execute_batch(MIGRATION_V14_SQL)?;
        tx.pragma_update(None, "user_version", 14i64)?;
        tx.commit()?;
        migrated = true;
    }

    if current_version < 15 {
        let tx = conn.transaction()?;
        tx.execute_batch(MIGRATION_V15_SQL)?;
        tx.pragma_update(None, "user_version", 15i64)?;
        tx.commit()?;
        migrated = true;
    }

    if current_version < 16 {
        let tx = conn.transaction()?;
        tx.execute_batch(MIGRATION_V16_SQL)?;
        tx.pragma_update(None, "user_version", 16i64)?;
        tx.commit()?;
        migrated = true;
    }

    if current_version < 17 {
        let tx = conn.transaction()?;
        tx.execute_batch(MIGRATION_V17_SQL)?;
        tx.pragma_update(None, "user_version", 17i64)?;
        tx.commit()?;
        migrated = true;
    }

    if current_version < 18 {
        let tx = conn.transaction()?;
        tx.execute_batch(MIGRATION_V18_SQL)?;
        tx.pragma_update(None, "user_version", 18i64)?;
        tx.commit()?;
        migrated = true;
    }

    if current_version < 19 {
        let tx = conn.transaction()?;
        tx.execute_batch(MIGRATION_V19_SQL)?;
        tx.pragma_update(None, "user_version", 19i64)?;
        tx.commit()?;
        migrated = true;
    }

    if current_version < 20 {
        let tx = conn.transaction()?;
        tx.execute_batch(MIGRATION_V20_SQL)?;
        tx.pragma_update(None, "user_version", 20i64)?;
        tx.commit()?;
        migrated = true;
    }

    if current_version < 21 {
        let tx = conn.transaction()?;
        tx.execute_batch(MIGRATION_V21_SQL)?;
        tx.pragma_update(None, "user_version", 21i64)?;
        tx.commit()?;
        migrated = true;
    }

    if current_version < 22 {
        let tx = conn.transaction()?;
        tx.execute_batch(MIGRATION_V22_SQL)?;
        tx.pragma_update(None, "user_version", 22i64)?;
        tx.commit()?;
        migrated = true;
    }

    if current_version < 23 {
        let tx = conn.transaction()?;
        tx.execute_batch(MIGRATION_V23_SQL)?;
        tx.pragma_update(None, "user_version", 23i64)?;
        tx.commit()?;
        migrated = true;
    }

    if current_version < 24 {
        let tx = conn.transaction()?;
        tx.execute_batch(MIGRATION_V24_SQL)?;
        tx.pragma_update(None, "user_version", 24i64)?;
        tx.commit()?;
        migrated = true;
    }

    if current_version < 25 {
        let tx = conn.transaction()?;
        tx.execute_batch(MIGRATION_V25_SQL)?;
        tx.pragma_update(None, "user_version", 25i64)?;
        tx.commit()?;
        migrated = true;
    }

    if current_version < 26 {
        let tx = conn.transaction()?;
        tx.execute_batch(MIGRATION_V26_SQL)?;
        tx.pragma_update(None, "user_version", 26i64)?;
        tx.commit()?;
        migrated = true;
    }

    if current_version < 27 {
        let tx = conn.transaction()?;
        tx.execute_batch(MIGRATION_V27_SQL)?;
        tx.pragma_update(None, "user_version", 27i64)?;
        tx.commit()?;
        migrated = true;
    }

    if current_version < 28 {
        let tx = conn.transaction()?;
        tx.execute_batch(MIGRATION_V28_SQL)?;
        tx.pragma_update(None, "user_version", 28i64)?;
        tx.commit()?;
        migrated = true;
    }

    if current_version < 29 {
        let tx = conn.transaction()?;
        tx.execute_batch(MIGRATION_V29_SQL)?;
        tx.pragma_update(None, "user_version", 29i64)?;
        tx.commit()?;
        migrated = true;
    }

    if current_version < 30 {
        let tx = conn.transaction()?;
        tx.execute_batch(MIGRATION_V30_SQL)?;
        tx.pragma_update(None, "user_version", 30i64)?;
        tx.commit()?;
        migrated = true;
    }

    if current_version < 31 {
        let tx = conn.transaction()?;
        tx.execute_batch(MIGRATION_V31_SQL)?;
        tx.pragma_update(None, "user_version", 31i64)?;
        tx.commit()?;
        migrated = true;
    }

    if current_version < 32 {
        let tx = conn.transaction()?;
        tx.execute_batch(MIGRATION_V32_SQL)?;
        tx.pragma_update(None, "user_version", 32i64)?;
        tx.commit()?;
        migrated = true;
    }

    if current_version < 33 {
        let tx = conn.transaction()?;
        tx.execute_batch(MIGRATION_V33_SQL)?;
        tx.pragma_update(None, "user_version", 33i64)?;
        tx.commit()?;
        migrated = true;
    }

    if current_version < 34 {
        let tx = conn.transaction()?;
        tx.execute_batch(MIGRATION_V34_SQL)?;
        tx.pragma_update(None, "user_version", 34i64)?;
        tx.commit()?;
        migrated = true;
    }

    if current_version < 35 {
        let tx = conn.transaction()?;
        tx.execute_batch(MIGRATION_V35_SQL)?;
        tx.pragma_update(None, "user_version", 35i64)?;
        tx.commit()?;
        migrated = true;
    }

    if current_version < 36 {
        let tx = conn.transaction()?;
        tx.execute_batch(MIGRATION_V36_SQL)?;
        tx.pragma_update(None, "user_version", 36i64)?;
        tx.commit()?;
        migrated = true;
    }

    if current_version < 37 {
        let tx = conn.transaction()?;
        tx.execute_batch(MIGRATION_V37_SQL)?;
        tx.pragma_update(None, "user_version", 37i64)?;
        tx.commit()?;
        migrated = true;
    }
    Ok(migrated)
}

pub(super) fn verify_foreign_keys(conn: &Connection) -> Result<(), StorageError> {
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

pub(super) fn ensure_general_project(conn: &Connection) -> Result<(), StorageError> {
    let now = now_ms();
    conn.execute(
        "INSERT OR IGNORE INTO projects
            (id, name, kind, roots_json, settings_json, archived, created_at_ms, updated_at_ms)
         VALUES (?1, 'General', 'general', '[]', '{}', 0, ?2, ?2)",
        params![GENERAL_PROJECT_ID, now],
    )?;
    Ok(())
}
