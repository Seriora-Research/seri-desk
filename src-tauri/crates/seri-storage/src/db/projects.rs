use std::collections::{BTreeMap, HashSet};

use rusqlite::{params, Connection, OptionalExtension, Row};
use serde_json::Value;
use uuid::Uuid;

use crate::error::StorageError;
use crate::models::{
    ArtifactRecord, CreateProjectInput, CreateSessionInput, DbIntegrityReport,
    IntegrationThreadKind, IntegrationThreadMeta, MarkReadOutcome, MessageSearchHit, Project,
    ProjectDefaultRoute, ProjectKind, RawStoredMessage, RawToolTraceRow, ScrubReport,
    SessionAgentState, SessionCompactState, SessionRuntimeKind, SessionSummary,
    SessionWorkspaceMode, StoredMessage, UpdateProjectInput, UpdateSessionExecutionTargetInput,
    UpdateSessionMetadataInput, UpdateSessionRouteResult, WorkspaceIsolationMode,
    GENERAL_PROJECT_ID,
};
use crate::redact::{
    redact_json_cow, redact_text, redact_text_cow, redact_value_in_place, SecretKind,
};

use super::{now_ms, Database};

const DEFAULT_SEARCH_LIMIT: u32 = 20;
const MAX_SEARCH_LIMIT: u32 = 200;

macro_rules! session_select_sql {
    () => {
        "SELECT s.id, s.project_id, s.parent_session_id, s.fork_from_seq, s.title,
                s.model_provider, s.model_id, s.credential_kind, s.reasoning_effort,
                s.agent_name, s.system_prompt_override, s.credential_id,
                s.workspace_mode, s.worktree_path, s.worktree_branch, s.agent_state,
                COALESCE((SELECT COUNT(*) FROM session_mailbox m WHERE m.to_session_id = s.id AND m.status = 'unread'), 0) AS unread_mail_count,
                s.created_at_ms, s.updated_at_ms,
                s.runtime_kind, s.acp_agent_id, s.acp_session_id,
                sit.connector_id, sit.account_id, sit.kind, sit.scope_label,
                sit.scoped_tools_only, sit.read_only, sit.watch_interval_mins,
                sit.unread_count, sit.digest_summary, sit.digest_updated_at_ms,
                s.pinned, s.archived, s.marked_unread, s.sort_order,
                (SELECT MAX(m.created_at_ms) FROM messages m WHERE m.session_id = s.id) AS last_message_at_ms,
                COALESCE(sit.route_inherited, 1) AS route_inherited,
                (SELECT csl.external_chat_id
                 FROM connector_session_links csl
                 WHERE csl.session_id = s.id
                 ORDER BY csl.updated_at_ms DESC
                 LIMIT 1) AS linked_external_chat_id,
                s.execution_device_id,
                s.isolation_mode,
                s.execution_ssh_host
         FROM sessions s
         LEFT JOIN session_integration_threads sit ON sit.session_id = s.id"
    };
}

const LIST_SESSIONS_SQL: &str = concat!(
    session_select_sql!(),
    " WHERE s.project_id = ?1 AND s.session_origin = 'user'
      ORDER BY s.pinned DESC, s.updated_at_ms DESC, s.created_at_ms DESC"
);

pub(super) const LIST_CHILD_INTEGRATION_SESSIONS_SQL: &str = concat!(
    session_select_sql!(),
    " WHERE s.parent_session_id = ?1 AND sit.session_id IS NOT NULL AND s.archived = 0
      ORDER BY COALESCE(NULLIF(sit.digest_updated_at_ms, 0), s.updated_at_ms) DESC, s.created_at_ms ASC"
);

pub(super) const FIND_UNLINKED_BRIDGE_SESSION_SQL: &str = concat!(
    session_select_sql!(),
    " WHERE s.archived = 0
        AND sit.kind = 'bridge'
        AND sit.connector_id = ?1
        AND (sit.account_id = ?2 OR sit.account_id IS NULL)
        AND NOT EXISTS (
            SELECT 1 FROM connector_session_links csl WHERE csl.session_id = s.id
        )
        AND (?5 = 0 OR sit.digest_updated_at_ms = 0)
      ORDER BY
        CASE WHEN sit.account_id = ?2 THEN 0 ELSE 1 END,
        CASE WHEN ?4 IS NOT NULL AND s.parent_session_id = ?4 THEN 0 ELSE 1 END,
        CASE WHEN s.project_id = ?3 THEN 0 ELSE 1 END,
        s.updated_at_ms DESC
      LIMIT 1"
);

pub(super) const GET_SESSION_BY_ID_SQL: &str = concat!(session_select_sql!(), " WHERE s.id = ?1");

pub(super) const FIND_SESSION_BY_REF_SQL: &str = concat!(
    session_select_sql!(),
    " WHERE s.project_id = ?1
        AND (
            s.id = ?2
            OR LOWER(s.agent_name) = ?3
            OR LOWER(sit.scope_label) = ?3
            OR LOWER(s.title) = ?3
        )
      ORDER BY CASE
            WHEN s.id = ?2 THEN 0
            WHEN LOWER(s.agent_name) = ?3 THEN 1
            WHEN LOWER(sit.scope_label) = ?3 THEN 2
            ELSE 3
        END,
        s.updated_at_ms DESC
      LIMIT 1"
);

pub(super) const DEFAULT_SESSION_TITLE: &str = "New session";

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
    mailbox_updates: Vec<(String, String)>,
    plan_updates: Vec<(String, String, String, Option<String>)>,
    proposal_updates: Vec<(String, String, String)>,
    schedule_updates: Vec<(String, String)>,
    schedule_run_updates: Vec<(String, Option<String>, Option<String>)>,
    trajectory_updates: Vec<(i64, String)>,
    report: ScrubReport,
}

impl Database {
    pub fn list_projects(&self, include_archived: bool) -> Result<Vec<Project>, StorageError> {
        let conn = self.read_lock()?;
        let sql = if include_archived {
            "SELECT id, name, kind, roots_json, archived, pinned, created_at_ms, updated_at_ms, settings_json
             FROM projects
             ORDER BY CASE WHEN kind = 'general' THEN 0 ELSE 1 END,
                      pinned DESC,
                      updated_at_ms DESC,
                      created_at_ms DESC"
        } else {
            "SELECT id, name, kind, roots_json, archived, pinned, created_at_ms, updated_at_ms, settings_json
             FROM projects
             WHERE archived = 0
             ORDER BY CASE WHEN kind = 'general' THEN 0 ELSE 1 END,
                      pinned DESC,
                      updated_at_ms DESC,
                      created_at_ms DESC"
        };

        let mut stmt = conn.prepare_cached(sql)?;
        let rows = stmt.query_map([], map_project_row)?;
        let mut projects = Vec::new();
        for row in rows {
            projects.push(row?);
        }
        Ok(projects)
    }

    pub fn get_project(&self, id: &str) -> Result<Option<Project>, StorageError> {
        let conn = self.read_lock()?;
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
            "INSERT INTO projects (id, name, kind, roots_json, settings_json, archived, pinned, created_at_ms, updated_at_ms)
             VALUES (?1, ?2, ?3, ?4, '{}', 0, 0, ?5, ?5)",
            params![id, name, ProjectKind::Workspace.as_str(), roots_json, now],
        )?;

        Ok(Project {
            id,
            name,
            kind: ProjectKind::Workspace,
            roots,
            archived: false,
            pinned: false,
            default_route: None,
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
            if input.pinned == Some(true) {
                return Err(StorageError::ProtectedResource(
                    "the default General project cannot be pinned".to_string(),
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

        let existing_settings_json: String = conn.query_row(
            "SELECT settings_json FROM projects WHERE id = ?1",
            params![id],
            |row| row.get(0),
        )?;
        let mut settings_obj =
            serde_json::from_str::<serde_json::Map<String, Value>>(&existing_settings_json)
                .unwrap_or_default();

        let mut touch_updated_at = false;
        if let Some(name) = input.name {
            project.name = validate_project_name(&name)?;
            touch_updated_at = true;
        }
        if let Some(roots) = input.roots {
            project.roots = normalize_roots(roots);
            touch_updated_at = true;
        }
        if let Some(archived) = input.archived {
            project.archived = archived;
            touch_updated_at = true;
        }
        if let Some(pinned) = input.pinned {
            project.pinned = pinned;
        }
        if let Some(default_route_opt) = input.default_route {
            let normalized_route = match default_route_opt {
                Some(route) => Some(validate_project_default_route(route)?),
                None => None,
            };
            match &normalized_route {
                Some(route) => {
                    settings_obj.insert("defaultRoute".to_string(), serde_json::to_value(route)?);
                }
                None => {
                    settings_obj.remove("defaultRoute");
                }
            }
            project.default_route = normalized_route;
            touch_updated_at = true;
        }
        if touch_updated_at {
            project.updated_at_ms = now_ms();
        }

        let roots_json = serde_json::to_string(&project.roots)?;
        let next_settings_json = serde_json::to_string(&Value::Object(settings_obj))?;
        conn.execute(
            "UPDATE projects
             SET name = ?1, roots_json = ?2, archived = ?3, pinned = ?4, settings_json = ?5, updated_at_ms = ?6
             WHERE id = ?7",
            params![
                project.name,
                roots_json,
                i64::from(project.archived),
                i64::from(project.pinned),
                next_settings_json,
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
        let conn = self.read_lock()?;
        let mut stmt = conn.prepare_cached(LIST_SESSIONS_SQL)?;
        let rows = stmt.query_map(params![project_id], map_session_row)?;
        let mut sessions = Vec::new();
        for row in rows {
            sessions.push(row?);
        }
        Ok(sessions)
    }

    pub fn list_switchboard_parent_sessions(
        &self,
        preferred_project_id: &str,
        limit: usize,
    ) -> Result<Vec<SessionSummary>, StorageError> {
        let conn = self.read_lock()?;
        let sql = concat!(
            session_select_sql!(),
            " INNER JOIN projects p ON p.id = s.project_id
              WHERE s.archived = 0
                AND p.archived = 0
                AND sit.session_id IS NULL
              ORDER BY CASE WHEN s.project_id = ?1 THEN 0 ELSE 1 END,
                       s.pinned DESC,
                       s.updated_at_ms DESC,
                       s.created_at_ms DESC
              LIMIT ?2"
        );
        let capped = i64::try_from(limit.clamp(1, 50)).unwrap_or(15);
        let mut stmt = conn.prepare_cached(sql)?;
        let rows = stmt.query_map(params![preferred_project_id, capped], map_session_row)?;
        let mut sessions = Vec::new();
        for row in rows {
            sessions.push(row?);
        }
        Ok(sessions)
    }

    pub fn find_parent_session_by_handle(
        &self,
        preferred_project_id: &str,
        raw_handle: &str,
    ) -> Result<Option<SessionSummary>, StorageError> {
        let normalized = raw_handle
            .trim()
            .trim_start_matches('@')
            .to_ascii_lowercase();
        if normalized.is_empty() {
            return Ok(None);
        }
        let conn = self.read_lock()?;
        let sql = concat!(
            session_select_sql!(),
            " INNER JOIN projects p ON p.id = s.project_id
              WHERE s.archived = 0
                AND p.archived = 0
                AND sit.session_id IS NULL
                AND LOWER(s.agent_name) = ?1
              ORDER BY CASE WHEN s.project_id = ?2 THEN 0 ELSE 1 END,
                       s.updated_at_ms DESC
              LIMIT 1"
        );
        let found = conn
            .prepare_cached(sql)?
            .query_row(params![normalized, preferred_project_id], map_session_row)
            .optional()
            .map_err(StorageError::from);
        found
    }

    pub fn get_session(&self, id: &str) -> Result<Option<SessionSummary>, StorageError> {
        let conn = self.read_lock()?;
        get_session_tx(&conn, id)
    }

    pub fn session_exists(&self, session_id: &str) -> Result<bool, StorageError> {
        let conn = self.read_lock()?;
        session_exists_tx(&conn, session_id)
    }

    pub fn create_session(
        &self,
        input: CreateSessionInput,
    ) -> Result<SessionSummary, StorageError> {
        let conn = self.lock()?;
        let project = get_project_tx(&conn, &input.project_id)?
            .ok_or_else(|| StorageError::NotFound(format!("project '{}'", input.project_id)))?;

        let title = input
            .title
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .unwrap_or(DEFAULT_SESSION_TITLE)
            .to_string();
        let id = Uuid::new_v4().to_string();
        let now = now_ms();
        let default_route = project.default_route;
        let model_provider = default_route.as_ref().map(|r| r.provider_id.clone());
        let model_id = default_route.as_ref().map(|r| r.model_id.clone());
        let credential_kind = default_route.as_ref().map(|r| r.credential_kind.clone());
        let credential_id = default_route.as_ref().and_then(|r| r.credential_id.clone());
        let reasoning_effort = default_route
            .as_ref()
            .and_then(|r| r.reasoning_effort.clone());

        conn.execute(
            "INSERT INTO sessions (
                 id, project_id, title,
                 model_provider, model_id, credential_kind, credential_id, reasoning_effort,
                 created_at_ms, updated_at_ms
             )
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?9)",
            params![
                id,
                input.project_id,
                title,
                model_provider,
                model_id,
                credential_kind,
                credential_id,
                reasoning_effort,
                now
            ],
        )?;

        Ok(SessionSummary {
            id,
            project_id: input.project_id,
            parent_session_id: None,
            fork_from_seq: None,
            title,
            model_provider,
            model_id,
            credential_kind,
            reasoning_effort,
            agent_name: None,
            system_prompt_override: None,
            credential_id,
            workspace_mode: SessionWorkspaceMode::Inherit,
            worktree_path: None,
            worktree_branch: None,
            execution_device_id: None,
            execution_ssh_host: None,
            isolation_mode: WorkspaceIsolationMode::LocalCheckout,
            agent_state: SessionAgentState::Idle,
            unread_mail_count: 0,
            runtime_kind: SessionRuntimeKind::Native,
            acp_agent_id: None,
            acp_session_id: None,
            integration_thread: None,
            pinned: false,
            archived: false,
            marked_unread: false,
            sort_order: None,
            last_message_at_ms: None,
            created_at_ms: now,
            updated_at_ms: now,
        })
    }

    pub fn create_automation_session(
        &self,
        project_id: &str,
        title: Option<&str>,
    ) -> Result<SessionSummary, StorageError> {
        let conn = self.lock()?;
        if get_project_tx(&conn, project_id)?.is_none() {
            return Err(StorageError::NotFound(format!("project '{project_id}'")));
        }

        let resolved_title = title
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .unwrap_or(DEFAULT_SESSION_TITLE)
            .to_string();
        let id = Uuid::new_v4().to_string();
        let now = now_ms();

        conn.execute(
            "INSERT INTO sessions (id, project_id, title, session_origin, created_at_ms, updated_at_ms)
             VALUES (?1, ?2, ?3, 'automation', ?4, ?4)",
            params![id, project_id, resolved_title, now],
        )?;

        Ok(SessionSummary {
            id,
            project_id: project_id.to_string(),
            parent_session_id: None,
            fork_from_seq: None,
            title: resolved_title,
            model_provider: None,
            model_id: None,
            credential_kind: None,
            reasoning_effort: None,
            agent_name: None,
            system_prompt_override: None,
            credential_id: None,
            workspace_mode: SessionWorkspaceMode::Inherit,
            worktree_path: None,
            worktree_branch: None,
            execution_device_id: None,
            execution_ssh_host: None,
            isolation_mode: WorkspaceIsolationMode::LocalCheckout,
            agent_state: SessionAgentState::Idle,
            unread_mail_count: 0,
            runtime_kind: SessionRuntimeKind::Native,
            acp_agent_id: None,
            acp_session_id: None,
            integration_thread: None,
            pinned: false,
            archived: false,
            marked_unread: false,
            sort_order: None,
            last_message_at_ms: None,
            created_at_ms: now,
            updated_at_ms: now,
        })
    }

    pub fn promote_session_to_user(
        &self,
        session_id: &str,
    ) -> Result<SessionSummary, StorageError> {
        let conn = self.lock()?;
        let now = now_ms();
        let changed = conn.execute(
            "UPDATE sessions
             SET session_origin = 'user', updated_at_ms = ?1
             WHERE id = ?2",
            params![now, session_id],
        )?;
        if changed == 0 {
            return Err(StorageError::NotFound(format!("session '{session_id}'")));
        }
        get_session_tx(&conn, session_id)?
            .ok_or_else(|| StorageError::NotFound(format!("session '{session_id}'")))
    }

    pub fn update_session_metadata(
        &self,
        session_id: &str,
        input: UpdateSessionMetadataInput,
    ) -> Result<SessionSummary, StorageError> {
        let mut conn = self.lock()?;
        let tx = conn.transaction()?;

        let current = get_session_tx(&tx, session_id)?
            .ok_or_else(|| StorageError::NotFound(format!("session '{session_id}'")))?;
        let is_integration_child = current.integration_thread.is_some();

        if is_integration_child {
            if input.archived.is_some() {
                return Err(StorageError::InvalidInput(
                    "integration sub-threads cannot be archived independently; archive the parent conversation instead"
                        .to_string(),
                ));
            }
            if input.pinned == Some(true) {
                return Err(StorageError::InvalidInput(
                    "integration sub-threads cannot be pinned independently".to_string(),
                ));
            }
        }

        let next_pinned = input.pinned.unwrap_or(current.pinned);
        let next_archived = input.archived.unwrap_or(current.archived);
        let next_marked_unread = input.marked_unread.unwrap_or(current.marked_unread);

        tx.execute(
            "UPDATE sessions
             SET pinned = ?1, archived = ?2, marked_unread = ?3
             WHERE id = ?4",
            params![
                i64::from(next_pinned),
                i64::from(next_archived),
                i64::from(next_marked_unread),
                session_id
            ],
        )?;

        if let Some(archived_flag) = input.archived {
            if !is_integration_child {
                tx.execute(
                    "UPDATE sessions
                     SET archived = ?1
                     WHERE parent_session_id = ?2
                       AND EXISTS (
                           SELECT 1
                           FROM session_integration_threads sit
                           WHERE sit.session_id = sessions.id
                       )",
                    params![i64::from(archived_flag), session_id],
                )?;
            }
        }

        let updated = get_session_tx(&tx, session_id)?
            .ok_or_else(|| StorageError::NotFound(format!("session '{session_id}'")))?;
        tx.commit()?;
        Ok(updated)
    }

    pub fn update_session_execution_target(
        &self,
        session_id: &str,
        input: UpdateSessionExecutionTargetInput,
    ) -> Result<SessionSummary, StorageError> {
        let conn = self.lock()?;
        let current = get_session_tx(&conn, session_id)?
            .ok_or_else(|| StorageError::NotFound(format!("session '{session_id}'")))?;

        let device_provided = input.execution_device_id.is_some();
        let ssh_provided = input.execution_ssh_host.is_some();
        let mut next_device_id = match input.execution_device_id {
            Some(opt) => opt.map(|v| v.trim().to_string()).filter(|v| !v.is_empty()),
            None => current.execution_device_id,
        };
        let mut next_ssh_host = match input.execution_ssh_host {
            Some(opt) => opt.map(|v| v.trim().to_string()).filter(|v| !v.is_empty()),
            None => current.execution_ssh_host,
        };
        if next_ssh_host.is_some() && ssh_provided {
            next_device_id = None;
        } else if device_provided && !ssh_provided {
            next_ssh_host = None;
        }
        let next_isolation = input.isolation_mode.unwrap_or(current.isolation_mode);
        let now = now_ms();

        conn.execute(
            "UPDATE sessions
             SET execution_device_id = ?1, execution_ssh_host = ?2, isolation_mode = ?3, updated_at_ms = ?4
             WHERE id = ?5",
            params![next_device_id, next_ssh_host, next_isolation.as_str(), now, session_id],
        )?;

        get_session_tx(&conn, session_id)?
            .ok_or_else(|| StorageError::NotFound(format!("session '{session_id}'")))
    }

    pub fn mark_session_read(
        &self,
        session_id: &str,
        include_children: bool,
    ) -> Result<MarkReadOutcome, StorageError> {
        let mut conn = self.lock()?;
        let tx = conn.transaction()?;

        let current = get_session_tx(&tx, session_id)?
            .ok_or_else(|| StorageError::NotFound(format!("session '{session_id}'")))?;
        let now = now_ms();

        let mut sessions_cleared = tx.execute(
            "UPDATE sessions SET marked_unread = 0 WHERE id = ?1 AND marked_unread != 0",
            params![session_id],
        )?;
        let mut mail_cleared = tx.execute(
            "UPDATE session_mailbox
             SET status = 'processed',
                 delivered_at_ms = COALESCE(delivered_at_ms, ?2),
                 processed_at_ms = COALESCE(processed_at_ms, ?2)
             WHERE to_session_id = ?1 AND status = 'unread'",
            params![session_id, now],
        )?;
        let mut integration_threads_cleared = tx.execute(
            "UPDATE session_integration_threads
             SET unread_count = 0
             WHERE session_id = ?1 AND unread_count != 0",
            params![session_id],
        )?;

        if include_children && current.integration_thread.is_none() {
            sessions_cleared += tx.execute(
                "UPDATE sessions
                 SET marked_unread = 0
                 WHERE parent_session_id = ?1
                   AND marked_unread != 0
                   AND EXISTS (
                       SELECT 1
                       FROM session_integration_threads sit
                       WHERE sit.session_id = sessions.id
                   )",
                params![session_id],
            )?;
            mail_cleared += tx.execute(
                "UPDATE session_mailbox
                 SET status = 'processed',
                     delivered_at_ms = COALESCE(delivered_at_ms, ?2),
                     processed_at_ms = COALESCE(processed_at_ms, ?2)
                 WHERE status = 'unread'
                   AND to_session_id IN (
                       SELECT s.id
                       FROM sessions s
                       INNER JOIN session_integration_threads sit ON sit.session_id = s.id
                       WHERE s.parent_session_id = ?1
                   )",
                params![session_id, now],
            )?;
            integration_threads_cleared += tx.execute(
                "UPDATE session_integration_threads
                 SET unread_count = 0
                 WHERE unread_count != 0
                   AND session_id IN (
                       SELECT id FROM sessions WHERE parent_session_id = ?1
                   )",
                params![session_id],
            )?;
        }

        tx.commit()?;
        Ok(MarkReadOutcome {
            sessions_cleared: u32::try_from(sessions_cleared).unwrap_or(u32::MAX),
            mail_cleared: u32::try_from(mail_cleared).unwrap_or(u32::MAX),
            integration_threads_cleared: u32::try_from(integration_threads_cleared)
                .unwrap_or(u32::MAX),
        })
    }

    pub fn mark_project_read(&self, project_id: &str) -> Result<MarkReadOutcome, StorageError> {
        let mut conn = self.lock()?;
        let tx = conn.transaction()?;

        if get_project_tx(&tx, project_id)?.is_none() {
            return Err(StorageError::NotFound(format!("project '{project_id}'")));
        }

        let now = now_ms();
        let sessions_cleared = tx.execute(
            "UPDATE sessions
             SET marked_unread = 0
             WHERE project_id = ?1 AND marked_unread != 0",
            params![project_id],
        )?;
        let mail_cleared = tx.execute(
            "UPDATE session_mailbox
             SET status = 'processed',
                 delivered_at_ms = COALESCE(delivered_at_ms, ?2),
                 processed_at_ms = COALESCE(processed_at_ms, ?2)
             WHERE project_id = ?1 AND status = 'unread'",
            params![project_id, now],
        )?;
        let integration_threads_cleared = tx.execute(
            "UPDATE session_integration_threads
             SET unread_count = 0
             WHERE unread_count != 0
               AND session_id IN (SELECT id FROM sessions WHERE project_id = ?1)",
            params![project_id],
        )?;

        tx.commit()?;
        Ok(MarkReadOutcome {
            sessions_cleared: u32::try_from(sessions_cleared).unwrap_or(u32::MAX),
            mail_cleared: u32::try_from(mail_cleared).unwrap_or(u32::MAX),
            integration_threads_cleared: u32::try_from(integration_threads_cleared)
                .unwrap_or(u32::MAX),
        })
    }

    pub fn mark_all_sessions_read(&self) -> Result<MarkReadOutcome, StorageError> {
        let mut conn = self.lock()?;
        let tx = conn.transaction()?;
        let now = now_ms();

        let sessions_cleared = tx.execute(
            "UPDATE sessions SET marked_unread = 0 WHERE marked_unread != 0",
            [],
        )?;
        let mail_cleared = tx.execute(
            "UPDATE session_mailbox
             SET status = 'processed',
                 delivered_at_ms = COALESCE(delivered_at_ms, ?1),
                 processed_at_ms = COALESCE(processed_at_ms, ?1)
             WHERE status = 'unread'",
            params![now],
        )?;
        let integration_threads_cleared = tx.execute(
            "UPDATE session_integration_threads SET unread_count = 0 WHERE unread_count != 0",
            [],
        )?;

        tx.commit()?;
        Ok(MarkReadOutcome {
            sessions_cleared: u32::try_from(sessions_cleared).unwrap_or(u32::MAX),
            mail_cleared: u32::try_from(mail_cleared).unwrap_or(u32::MAX),
            integration_threads_cleared: u32::try_from(integration_threads_cleared)
                .unwrap_or(u32::MAX),
        })
    }

    pub fn reorder_sessions(
        &self,
        project_id: &str,
        ordered_session_ids: &[String],
    ) -> Result<Vec<SessionSummary>, StorageError> {
        let mut conn = self.lock()?;
        let tx = conn.transaction()?;

        if get_project_tx(&tx, project_id)?.is_none() {
            return Err(StorageError::NotFound(format!("project '{project_id}'")));
        }

        {
            let mut stmt = tx.prepare_cached(
                "UPDATE sessions
                 SET sort_order = ?1
                 WHERE id = ?2 AND project_id = ?3",
            )?;
            for (idx, session_id) in ordered_session_ids.iter().enumerate() {
                let order_val = i64::try_from(idx).unwrap_or(i64::MAX);
                stmt.execute(params![order_val, session_id, project_id])?;
            }
        }

        let sessions = {
            let mut stmt = tx.prepare_cached(LIST_SESSIONS_SQL)?;
            let rows = stmt.query_map(params![project_id], map_session_row)?;
            let mut out = Vec::new();
            for row in rows {
                out.push(row?);
            }
            out
        };

        tx.commit()?;
        Ok(sessions)
    }

    pub fn update_session_acp_binding(
        &self,
        session_id: &str,
        runtime_kind: SessionRuntimeKind,
        acp_agent_id: Option<&str>,
        acp_session_id: Option<&str>,
    ) -> Result<SessionSummary, StorageError> {
        let conn = self.lock()?;
        let changed = conn.execute(
            "UPDATE sessions
             SET runtime_kind = ?1, acp_agent_id = ?2, acp_session_id = ?3, updated_at_ms = ?4
             WHERE id = ?5",
            params![
                runtime_kind.as_str(),
                acp_agent_id,
                acp_session_id,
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
        self.update_session_route_with_credential(
            session_id,
            provider_id,
            model_id,
            credential_kind,
            None,
            reasoning_effort,
        )
    }

    pub fn update_session_route_with_credential(
        &self,
        session_id: &str,
        provider_id: &str,
        model_id: &str,
        credential_kind: &str,
        credential_id: Option<&str>,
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
        let credential_id = credential_id
            .map(str::trim)
            .filter(|value| !value.is_empty());
        let reasoning_effort = reasoning_effort
            .map(str::trim)
            .filter(|value| !value.is_empty());

        let conn = self.lock()?;
        let changed = conn.execute(
            "UPDATE sessions
             SET model_provider = ?1,
                 model_id = ?2,
                 credential_kind = ?3,
                 credential_id = ?4,
                 reasoning_effort = ?5,
                 updated_at_ms = ?6
             WHERE id = ?7",
            params![
                provider_id,
                model_id,
                credential_kind,
                credential_id,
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

    #[allow(clippy::too_many_arguments)]
    pub fn set_session_route_and_cascade(
        &self,
        session_id: &str,
        provider_id: Option<&str>,
        model_id: Option<&str>,
        credential_kind: Option<&str>,
        credential_id: Option<&str>,
        reasoning_effort: Option<&str>,
        inherit_from_parent: bool,
    ) -> Result<UpdateSessionRouteResult, StorageError> {
        let mut conn = self.lock()?;
        let tx = conn.transaction()?;

        let target = get_session_tx(&tx, session_id)?
            .ok_or_else(|| StorageError::NotFound(format!("session '{session_id}'")))?;
        let now = now_ms();

        if inherit_from_parent {
            if target.integration_thread.is_none() {
                return Err(StorageError::InvalidInput(
                    "only integration sub-threads can inherit a route from a parent".to_string(),
                ));
            }
            let parent = target
                .parent_session_id
                .as_deref()
                .and_then(|pid| get_session_tx(&tx, pid).ok().flatten());
            let project_default =
                get_project_tx(&tx, &target.project_id)?.and_then(|p| p.default_route);

            let (next_provider, next_model, next_kind, next_cred_id, next_effort) = if let Some(p) =
                parent.as_ref().filter(|p| {
                    p.model_provider.is_some()
                        && p.model_id.is_some()
                        && p.credential_kind.is_some()
                }) {
                (
                    p.model_provider.clone(),
                    p.model_id.clone(),
                    p.credential_kind.clone(),
                    p.credential_id.clone(),
                    p.reasoning_effort.clone(),
                )
            } else if let Some(def) = project_default {
                (
                    Some(def.provider_id),
                    Some(def.model_id),
                    Some(def.credential_kind),
                    def.credential_id,
                    def.reasoning_effort,
                )
            } else {
                (None, None, None, None, None)
            };

            tx.execute(
                "UPDATE sessions
                 SET model_provider = ?1,
                     model_id = ?2,
                     credential_kind = ?3,
                     credential_id = ?4,
                     reasoning_effort = ?5,
                     updated_at_ms = ?6
                 WHERE id = ?7",
                params![
                    next_provider,
                    next_model,
                    next_kind,
                    next_cred_id,
                    next_effort,
                    now,
                    session_id
                ],
            )?;
            tx.execute(
                "UPDATE session_integration_threads
                 SET route_inherited = 1, updated_at_ms = ?2
                 WHERE session_id = ?1",
                params![session_id, now],
            )?;

            let updated = get_session_tx(&tx, session_id)?
                .ok_or_else(|| StorageError::NotFound(format!("session '{session_id}'")))?;
            tx.commit()?;
            return Ok(UpdateSessionRouteResult {
                session: updated,
                cascaded_children: Vec::new(),
            });
        }

        let provider_id = provider_id.map(str::trim).unwrap_or("");
        if provider_id.is_empty() {
            return Err(StorageError::InvalidInput(
                "session route provider_id must not be empty".to_string(),
            ));
        }
        let model_id = model_id.map(str::trim).unwrap_or("");
        if model_id.is_empty() {
            return Err(StorageError::InvalidInput(
                "session route model_id must not be empty".to_string(),
            ));
        }
        let credential_kind = credential_kind.map(str::trim).unwrap_or("");
        if credential_kind.is_empty() {
            return Err(StorageError::InvalidInput(
                "session route credential_kind must not be empty".to_string(),
            ));
        }
        let credential_id = credential_id
            .map(str::trim)
            .filter(|value| !value.is_empty());
        let reasoning_effort = reasoning_effort
            .map(str::trim)
            .filter(|value| !value.is_empty());

        tx.execute(
            "UPDATE sessions
             SET model_provider = ?1,
                 model_id = ?2,
                 credential_kind = ?3,
                 credential_id = ?4,
                 reasoning_effort = ?5,
                 updated_at_ms = ?6
             WHERE id = ?7",
            params![
                provider_id,
                model_id,
                credential_kind,
                credential_id,
                reasoning_effort,
                now,
                session_id
            ],
        )?;

        let mut cascaded_children = Vec::new();
        if target.integration_thread.is_some() {
            tx.execute(
                "UPDATE session_integration_threads
                 SET route_inherited = 0, updated_at_ms = ?2
                 WHERE session_id = ?1",
                params![session_id, now],
            )?;
        } else {
            let child_ids: Vec<String> = {
                let mut stmt = tx.prepare_cached(
                    "SELECT s.id
                     FROM sessions s
                     INNER JOIN session_integration_threads sit ON sit.session_id = s.id
                     WHERE s.parent_session_id = ?1
                       AND sit.route_inherited != 0",
                )?;
                let rows = stmt.query_map(params![session_id], |row| row.get::<_, String>(0))?;
                let mut ids = Vec::new();
                for row in rows {
                    ids.push(row?);
                }
                ids
            };
            for child_id in &child_ids {
                tx.execute(
                    "UPDATE sessions
                     SET model_provider = ?1,
                         model_id = ?2,
                         credential_kind = ?3,
                         credential_id = ?4,
                         reasoning_effort = ?5,
                         updated_at_ms = ?6
                     WHERE id = ?7",
                    params![
                        provider_id,
                        model_id,
                        credential_kind,
                        credential_id,
                        reasoning_effort,
                        now,
                        child_id
                    ],
                )?;
                if let Some(updated_child) = get_session_tx(&tx, child_id)? {
                    cascaded_children.push(updated_child);
                }
            }
        }

        let updated = get_session_tx(&tx, session_id)?
            .ok_or_else(|| StorageError::NotFound(format!("session '{session_id}'")))?;
        tx.commit()?;
        Ok(UpdateSessionRouteResult {
            session: updated,
            cascaded_children,
        })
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

        let effective_fork_seq = if up_to_seq >= i64::from(u32::MAX) {
            copied_messages.last().map(|m| m.0).unwrap_or(0)
        } else {
            up_to_seq
        };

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
                effective_fork_seq,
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
        let conn = self.read_lock()?;
        let mut stmt = conn.prepare_cached(
            "SELECT compact_window_start, compact_recap_json
             FROM sessions
             WHERE id = ?1",
        )?;
        let row: Option<(i64, Option<String>)> = stmt
            .query_row(params![session_id], |row| Ok((row.get(0)?, row.get(1)?)))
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
        let changed = conn
            .prepare_cached(
                "UPDATE sessions
                 SET compact_window_start = ?1, compact_recap_json = ?2, updated_at_ms = ?3
                 WHERE id = ?4",
            )?
            .execute(params![
                window_start_i64,
                redacted_json,
                now_ms(),
                session_id
            ])?;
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
        let changed = conn
            .prepare_cached(
                "UPDATE sessions SET compact_recap_json = ?1, updated_at_ms = ?2 WHERE id = ?3",
            )?
            .execute(params![redacted_json, now_ms(), session_id])?;
        if changed == 0 {
            return Err(StorageError::NotFound(format!("session '{session_id}'")));
        }
        Ok(())
    }

    pub fn load_session_messages(
        &self,
        session_id: &str,
    ) -> Result<Vec<StoredMessage>, StorageError> {
        let conn = self.read_lock()?;
        let mut stmt = conn.prepare_cached(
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

    pub fn load_recent_session_messages(
        &self,
        session_id: &str,
        limit: usize,
    ) -> Result<Vec<StoredMessage>, StorageError> {
        let capped = i64::try_from(limit.clamp(1, 50)).unwrap_or(20);
        let conn = self.read_lock()?;
        let mut stmt = conn.prepare_cached(
            "SELECT seq, role, json, search_text, created_at_ms
             FROM messages
             WHERE session_id = ?1
             ORDER BY seq DESC
             LIMIT ?2",
        )?;
        let rows = stmt.query_map(params![session_id, capped], |row| {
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
        messages.reverse();
        Ok(messages)
    }

    pub fn load_session_messages_raw(
        &self,
        session_id: &str,
    ) -> Result<Vec<RawStoredMessage>, StorageError> {
        let conn = self.read_lock()?;
        let mut stmt = conn.prepare_cached(
            "SELECT seq, role, json, created_at_ms
             FROM messages
             WHERE session_id = ?1
             ORDER BY seq ASC",
        )?;
        let rows = stmt.query_map(params![session_id], |row| {
            Ok(RawStoredMessage {
                seq: row.get(0)?,
                role: row.get(1)?,
                json: row.get(2)?,
                created_at_ms: row.get(3)?,
            })
        })?;

        let mut messages = Vec::new();
        for row in rows {
            messages.push(row?);
        }
        Ok(messages)
    }

    pub fn load_session_tool_trace_rows(
        &self,
        session_ids: &[String],
    ) -> Result<Vec<RawToolTraceRow>, StorageError> {
        if session_ids.is_empty() {
            return Ok(Vec::new());
        }
        let conn = self.read_lock()?;
        let mut out = Vec::new();
        for chunk in session_ids.chunks(500) {
            let placeholders = (1..=chunk.len())
                .map(|idx| format!("?{idx}"))
                .collect::<Vec<_>>()
                .join(", ");
            let sql = format!(
                "SELECT session_id, seq, role,
                        CASE
                            WHEN role = 'user'
                              OR (role = 'assistant' AND instr(json, 'toolCall') = 0)
                            THEN ''
                            ELSE json
                        END
                 FROM messages
                 WHERE session_id IN ({placeholders})
                   AND role IN ('user', 'assistant', 'tool')
                 ORDER BY session_id ASC, seq ASC"
            );
            let mut stmt = conn.prepare_cached(&sql)?;
            let params_iter = rusqlite::params_from_iter(chunk.iter().map(String::as_str));
            let rows = stmt.query_map(params_iter, |row| {
                Ok(RawToolTraceRow {
                    session_id: row.get(0)?,
                    seq: row.get(1)?,
                    role: row.get(2)?,
                    json: row.get(3)?,
                })
            })?;
            for row in rows {
                out.push(row?);
            }
        }
        Ok(out)
    }

    pub fn get_latest_assistant_message(
        &self,
        session_id: &str,
    ) -> Result<(usize, Option<StoredMessage>), StorageError> {
        let conn = self.read_lock()?;
        let mut stmt = conn.prepare_cached(
            "SELECT
                 (SELECT COUNT(*) FROM messages WHERE session_id = ?1) AS total_count,
                 m.seq,
                 m.role,
                 m.json,
                 m.search_text,
                 m.created_at_ms
             FROM (SELECT 1) AS _anchor
             LEFT JOIN (
                 SELECT seq, role, json, search_text, created_at_ms
                 FROM messages
                 WHERE session_id = ?1 AND role = 'assistant'
                 ORDER BY seq DESC
                 LIMIT 1
             ) m ON 1 = 1",
        )?;
        struct LatestAssistantRow {
            total_count: i64,
            seq: Option<i64>,
            role: Option<String>,
            json_str: Option<String>,
            search_text: Option<String>,
            created_at_ms: Option<i64>,
        }

        let row = stmt.query_row(params![session_id], |row| {
            Ok(LatestAssistantRow {
                total_count: row.get(0)?,
                seq: row.get(1)?,
                role: row.get(2)?,
                json_str: row.get(3)?,
                search_text: row.get(4)?,
                created_at_ms: row.get(5)?,
            })
        })?;

        let total_count = usize::try_from(row.total_count.max(0)).unwrap_or(usize::MAX);
        let latest = match (
            row.seq,
            row.role,
            row.json_str,
            row.search_text,
            row.created_at_ms,
        ) {
            (Some(seq), Some(role), Some(json_str), Some(search_text), Some(created_at_ms)) => {
                let json: Value = serde_json::from_str(&json_str)?;
                Some(StoredMessage {
                    seq,
                    role,
                    json,
                    search_text,
                    created_at_ms,
                })
            }
            _ => None,
        };
        Ok((total_count, latest))
    }

    pub fn append_session_message(
        &self,
        session_id: &str,
        role: &str,
        json: &Value,
        search_text: &str,
        created_at_ms: i64,
    ) -> Result<StoredMessage, StorageError> {
        let role = role.trim();
        if role.is_empty() {
            return Err(StorageError::InvalidInput(
                "message role must not be empty".to_string(),
            ));
        }

        // Redact and serialize completely off-lock before acquiring the SQLite writer mutex.
        let (redacted_json, _) = redact_json_cow(json, &HashSet::new());
        let json_str = serde_json::to_string(redacted_json.as_ref())?;
        let (redacted_search, _) = redact_text_cow(search_text);

        let mut conn = self.lock()?;
        let tx = conn.transaction()?;

        let exists: Option<i64> = tx
            .prepare_cached("SELECT 1 FROM sessions WHERE id = ?1")?
            .query_row(params![session_id], |row| row.get(0))
            .optional()?;
        if exists.is_none() {
            return Err(StorageError::NotFound(format!("session '{session_id}'")));
        }

        let next_seq: i64 = tx
            .prepare_cached("SELECT COALESCE(MAX(seq) + 1, 0) FROM messages WHERE session_id = ?1")?
            .query_row(params![session_id], |row| row.get(0))?;

        tx.prepare_cached(
            "INSERT INTO messages (session_id, seq, role, json, search_text, created_at_ms)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        )?
        .execute(params![
            session_id,
            next_seq,
            role,
            json_str,
            redacted_search.as_ref(),
            created_at_ms,
        ])?;

        tx.prepare_cached("UPDATE sessions SET updated_at_ms = ?1 WHERE id = ?2")?
            .execute(params![now_ms(), session_id])?;

        tx.commit()?;
        Ok(StoredMessage {
            seq: next_seq,
            role: role.to_string(),
            json: redacted_json.into_owned(),
            search_text: redacted_search.into_owned(),
            created_at_ms,
        })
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
            tx.prepare_cached("UPDATE sessions SET updated_at_ms = ?1 WHERE id = ?2")?
                .execute(params![now_ms(), session_id])?;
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
        // Redact all messages and compact recap off-lock before acquiring the writer mutex.
        let redacted_recap = serialize_redacted_recap(compact_recap)?;
        let prepared = prepare_message_rows(messages, withheld_tool_call_ids)?;

        let mut conn = self.lock()?;
        let tx = conn.transaction()?;

        let existing = load_existing_messages_tx(&tx, session_id)?;
        replace_session_messages_with_existing_tx(&tx, session_id, &existing, &prepared)?;
        tx.prepare_cached(
            "UPDATE sessions
             SET compact_window_start = ?1, compact_recap_json = ?2, updated_at_ms = ?3
             WHERE id = ?4",
        )?
        .execute(params![
            window_start_i64,
            redacted_recap,
            now_ms(),
            session_id
        ])?;

        tx.commit()?;
        Ok(())
    }

    pub fn save_session_turn_state_incremental(
        &self,
        session_id: &str,
        new_rows: &[StoredMessage],
        dirty_from: usize,
        compact_window_start: usize,
        compact_recap_json: Option<&Value>,
        withheld_tool_call_ids: &HashSet<String>,
    ) -> Result<bool, StorageError> {
        let window_start_i64 = i64::try_from(compact_window_start).map_err(|_| {
            StorageError::InvalidInput(format!(
                "compact_window_start {compact_window_start} exceeds SQLite integer range"
            ))
        })?;
        let Ok(dirty_from_i64) = i64::try_from(dirty_from) else {
            return Ok(false);
        };
        // Withheld tool call IDs may target an earlier message (seq < dirty_from); fall back
        // to full rewrite whenever prior rows exist so retroactive redaction is guaranteed.
        if dirty_from > 0 && !withheld_tool_call_ids.is_empty() {
            return Ok(false);
        }

        // Redact new rows and compact recap off-lock before acquiring the SQLite writer mutex.
        let prepared = prepare_message_rows(new_rows, withheld_tool_call_ids)?;
        for (offset, row) in prepared.iter().enumerate() {
            let expected = i64::try_from(offset)
                .ok()
                .and_then(|off| dirty_from_i64.checked_add(off));
            if expected != Some(row.seq) {
                return Ok(false);
            }
        }
        let Some(total_after_i64) = i64::try_from(prepared.len())
            .ok()
            .and_then(|len| dirty_from_i64.checked_add(len))
        else {
            return Ok(false);
        };
        if window_start_i64 > total_after_i64 {
            return Ok(false);
        }
        let redacted_recap = serialize_redacted_recap(compact_recap_json)?;

        let mut conn = self.lock()?;
        let tx = conn.transaction()?;

        let existing_window_start: Option<i64> = tx
            .prepare_cached("SELECT compact_window_start FROM sessions WHERE id = ?1")?
            .query_row(params![session_id], |row| row.get(0))
            .optional()?;
        let Some(existing_window_start) = existing_window_start else {
            return Err(StorageError::NotFound(format!("session '{session_id}'")));
        };
        if dirty_from > 0 && existing_window_start != window_start_i64 {
            return Ok(false);
        }

        let (db_count, db_max_seq): (i64, Option<i64>) = tx
            .prepare_cached("SELECT COUNT(*), MAX(seq) FROM messages WHERE session_id = ?1")?
            .query_row(params![session_id], |row| Ok((row.get(0)?, row.get(1)?)))?;
        let precondition_ok = if dirty_from_i64 == 0 {
            db_count == 0 && db_max_seq.is_none()
        } else {
            db_count == dirty_from_i64 && db_max_seq == Some(dirty_from_i64 - 1)
        };
        if !precondition_ok {
            return Ok(false);
        }

        if !prepared.is_empty() {
            let mut insert_stmt = tx.prepare_cached(
                "INSERT INTO messages (session_id, seq, role, json, search_text, created_at_ms)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            )?;
            for row in &prepared {
                insert_stmt.execute(params![
                    session_id,
                    row.seq,
                    row.role,
                    row.json_str,
                    row.search_text,
                    row.created_at_ms,
                ])?;
            }
        }

        tx.prepare_cached(
            "UPDATE sessions
             SET compact_window_start = ?1, compact_recap_json = ?2, updated_at_ms = ?3
             WHERE id = ?4",
        )?
        .execute(params![
            window_start_i64,
            redacted_recap,
            now_ms(),
            session_id
        ])?;

        tx.commit()?;
        Ok(true)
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

        let conn = self.read_lock()?;
        let mut stmt = conn.prepare_cached(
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
        let conn = self.read_lock()?;
        let raw: Option<String> = conn
            .prepare_cached("SELECT value_json FROM app_settings WHERE key = ?1")?
            .query_row(params![key], |row| row.get(0))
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
        conn.prepare_cached(
            "INSERT INTO app_settings (key, value_json, updated_at_ms)
             VALUES (?1, ?2, ?3)
             ON CONFLICT(key) DO UPDATE SET
                 value_json = excluded.value_json,
                 updated_at_ms = excluded.updated_at_ms",
        )?
        .execute(params![key, value_json, now_ms()])?;
        if key.starts_with("catalog.") {
            self.bump_catalog_generation();
        }
        Ok(())
    }

    pub fn delete_setting(&self, key: &str) -> Result<bool, StorageError> {
        let key = key.trim();
        if key.is_empty() {
            return Ok(false);
        }
        let conn = self.lock()?;
        let affected = conn
            .prepare_cached("DELETE FROM app_settings WHERE key = ?1")?
            .execute(params![key])?;
        if affected > 0 && key.starts_with("catalog.") {
            self.bump_catalog_generation();
        }
        Ok(affected > 0)
    }

    pub fn get_archivist_cursor(&self, session_id: &str) -> Result<usize, StorageError> {
        let conn = self.read_lock()?;
        let cursor: Option<i64> = conn
            .prepare_cached("SELECT archivist_cursor FROM sessions WHERE id = ?1")?
            .query_row(params![session_id], |row| row.get(0))
            .optional()?;
        Ok(usize::try_from(cursor.unwrap_or(0).max(0)).unwrap_or(0))
    }

    pub fn set_archivist_cursor(
        &self,
        session_id: &str,
        cursor: usize,
    ) -> Result<(), StorageError> {
        let cursor_i64 = i64::try_from(cursor).unwrap_or(i64::MAX);
        let conn = self.lock()?;
        conn.prepare_cached(
            "UPDATE sessions SET archivist_cursor = MAX(archivist_cursor, ?1) WHERE id = ?2",
        )?
        .execute(params![cursor_i64, session_id])?;
        Ok(())
    }

    pub fn scan_secrets(&self) -> Result<ScrubReport, StorageError> {
        let conn = self.read_lock()?;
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

        let has_updates = !pending.message_updates.is_empty()
            || !pending.recap_updates.is_empty()
            || !pending.mailbox_updates.is_empty()
            || !pending.plan_updates.is_empty()
            || !pending.proposal_updates.is_empty()
            || !pending.schedule_updates.is_empty()
            || !pending.schedule_run_updates.is_empty()
            || !pending.trajectory_updates.is_empty();

        if has_updates {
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

            if !pending.mailbox_updates.is_empty() {
                let mut stmt = tx.prepare("UPDATE session_mailbox SET body = ?1 WHERE id = ?2")?;
                for (id, body) in &pending.mailbox_updates {
                    stmt.execute(params![body, id])?;
                }
            }

            if !pending.plan_updates.is_empty() {
                let mut stmt = tx.prepare(
                    "UPDATE plans SET title = ?1, markdown = ?2, feedback = ?3 WHERE id = ?4",
                )?;
                for (id, title, markdown, feedback) in &pending.plan_updates {
                    stmt.execute(params![title, markdown, feedback, id])?;
                }
            }

            if !pending.proposal_updates.is_empty() {
                let mut stmt = tx.prepare(
                    "UPDATE review_proposals SET title = ?1, proposed_content = ?2 WHERE id = ?3",
                )?;
                for (id, title, content) in &pending.proposal_updates {
                    stmt.execute(params![title, content, id])?;
                }
            }

            if !pending.schedule_updates.is_empty() {
                let mut stmt = tx.prepare("UPDATE schedules SET prompt = ?1 WHERE id = ?2")?;
                for (id, prompt) in &pending.schedule_updates {
                    stmt.execute(params![prompt, id])?;
                }
            }

            if !pending.schedule_run_updates.is_empty() {
                let mut stmt =
                    tx.prepare("UPDATE schedule_runs SET summary = ?1, error = ?2 WHERE id = ?3")?;
                for (id, summary, error) in &pending.schedule_run_updates {
                    stmt.execute(params![summary, error, id])?;
                }
            }

            if !pending.trajectory_updates.is_empty() {
                let mut stmt =
                    tx.prepare("UPDATE trajectory_events SET payload_json = ?1 WHERE id = ?2")?;
                for (id, payload_json) in &pending.trajectory_updates {
                    stmt.execute(params![payload_json, id])?;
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

        if !session_exists_tx(&tx, &record.session_id)? {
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
        let conn = self.read_lock()?;
        let mut stmt = conn.prepare_cached(
            "SELECT id, session_id, sha256, mime, bytes, rel_path, created_at_ms
             FROM artifacts
             WHERE session_id = ?1 AND sha256 = ?2",
        )?;
        let record = stmt
            .query_row(params![session_id, sha256], map_artifact_row)
            .optional()?;
        Ok(record)
    }

    pub fn list_session_artifacts(
        &self,
        session_id: &str,
    ) -> Result<Vec<ArtifactRecord>, StorageError> {
        let conn = self.read_lock()?;
        let mut stmt = conn.prepare_cached(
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

pub(super) fn get_project_tx(conn: &Connection, id: &str) -> Result<Option<Project>, StorageError> {
    conn.prepare_cached(
        "SELECT id, name, kind, roots_json, archived, pinned, created_at_ms, updated_at_ms, settings_json
         FROM projects
         WHERE id = ?1",
    )?
    .query_row(params![id], map_project_row)
    .optional()
    .map_err(StorageError::from)
}

pub(super) fn get_session_tx(
    conn: &Connection,
    id: &str,
) -> Result<Option<SessionSummary>, StorageError> {
    conn.prepare_cached(GET_SESSION_BY_ID_SQL)?
        .query_row(params![id], map_session_row)
        .optional()
        .map_err(StorageError::from)
}

pub(super) fn session_exists_tx(conn: &Connection, session_id: &str) -> Result<bool, StorageError> {
    let exists: Option<i64> = conn
        .prepare_cached("SELECT 1 FROM sessions WHERE id = ?1 LIMIT 1")?
        .query_row(params![session_id], |row| row.get(0))
        .optional()?;
    Ok(exists.is_some())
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

fn parse_project_default_route(settings_json: &str) -> Option<ProjectDefaultRoute> {
    let parsed: Value = serde_json::from_str(settings_json).ok()?;
    let route_val = parsed.get("defaultRoute")?;
    let route: ProjectDefaultRoute = serde_json::from_value(route_val.clone()).ok()?;
    validate_project_default_route(route).ok()
}

fn validate_project_default_route(
    route: ProjectDefaultRoute,
) -> Result<ProjectDefaultRoute, StorageError> {
    let provider_id = route.provider_id.trim().to_string();
    let model_id = route.model_id.trim().to_string();
    let credential_kind = route.credential_kind.trim().to_string();
    if provider_id.is_empty() || model_id.is_empty() || credential_kind.is_empty() {
        return Err(StorageError::InvalidInput(
            "project default route requires non-empty provider_id, model_id, and credential_kind"
                .to_string(),
        ));
    }
    let credential_id = route
        .credential_id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToOwned::to_owned);
    let reasoning_effort = route
        .reasoning_effort
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToOwned::to_owned);
    Ok(ProjectDefaultRoute {
        provider_id,
        model_id,
        credential_kind,
        credential_id,
        reasoning_effort,
    })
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
    let pinned_int: i64 = row.get(5)?;
    let settings_json: String = row.get(8)?;
    let default_route = parse_project_default_route(&settings_json);

    Ok(Project {
        id: row.get(0)?,
        name: row.get(1)?,
        kind,
        roots,
        archived: archived_int != 0,
        pinned: pinned_int != 0,
        default_route,
        created_at_ms: row.get(6)?,
        updated_at_ms: row.get(7)?,
    })
}

pub(super) fn map_session_row(row: &Row<'_>) -> rusqlite::Result<SessionSummary> {
    let workspace_mode_raw: String = row.get(12)?;
    let workspace_mode = SessionWorkspaceMode::from_db_str(&workspace_mode_raw)
        .unwrap_or(SessionWorkspaceMode::Inherit);
    let agent_state_raw: String = row.get(15)?;
    let agent_state =
        SessionAgentState::from_db_str(&agent_state_raw).unwrap_or(SessionAgentState::Idle);
    let unread_raw: i64 = row.get(16)?;
    let runtime_kind_raw: String = row.get(19)?;
    let runtime_kind =
        SessionRuntimeKind::from_db_str(&runtime_kind_raw).unwrap_or(SessionRuntimeKind::Native);

    let integration_connector_id: Option<String> = row.get(22)?;
    let integration_thread = match integration_connector_id {
        Some(connector_id) => {
            let kind_raw: String = row.get(24)?;
            let kind = IntegrationThreadKind::from_db_str(&kind_raw)
                .unwrap_or(IntegrationThreadKind::McpThread);
            let watch_raw: Option<i64> = row.get(28)?;
            let unread_it_raw: i64 = row.get(29)?;
            Some(IntegrationThreadMeta {
                connector_id,
                account_id: row.get(23)?,
                kind,
                scope_label: row.get(25)?,
                scoped_tools_only: row.get::<_, i64>(26)? != 0,
                read_only: row.get::<_, i64>(27)? != 0,
                watch_interval_mins: watch_raw.and_then(|v| u32::try_from(v.max(0)).ok()),
                unread_count: u32::try_from(unread_it_raw.max(0)).unwrap_or(u32::MAX),
                digest_summary: row.get(30)?,
                digest_updated_at_ms: row.get(31)?,
                route_inherited: row.get::<_, i64>(37)? != 0,
                linked_external_chat_id: row.get(38)?,
            })
        }
        None => None,
    };

    let isolation_raw: String = row.get(40)?;
    let isolation_mode = WorkspaceIsolationMode::from_db_str(&isolation_raw)
        .unwrap_or(WorkspaceIsolationMode::LocalCheckout);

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
        agent_name: row.get(9)?,
        system_prompt_override: row.get(10)?,
        credential_id: row.get(11)?,
        workspace_mode,
        worktree_path: row.get(13)?,
        worktree_branch: row.get(14)?,
        execution_device_id: row.get(39)?,
        execution_ssh_host: row.get(41)?,
        isolation_mode,
        agent_state,
        unread_mail_count: u32::try_from(unread_raw.max(0)).unwrap_or(u32::MAX),
        runtime_kind,
        acp_agent_id: row.get(20)?,
        acp_session_id: row.get(21)?,
        integration_thread,
        pinned: row.get::<_, i64>(32)? != 0,
        archived: row.get::<_, i64>(33)? != 0,
        marked_unread: row.get::<_, i64>(34)? != 0,
        sort_order: row.get(35)?,
        last_message_at_ms: row.get(36)?,
        created_at_ms: row.get(17)?,
        updated_at_ms: row.get(18)?,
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
            let (redacted, _) = redact_json_cow(value, &HashSet::new());
            Ok(Some(serde_json::to_string(redacted.as_ref())?))
        }
        None => Ok(None),
    }
}

fn prepare_message_rows(
    messages: &[StoredMessage],
    withheld_tool_call_ids: &HashSet<String>,
) -> Result<Vec<PreparedMessageRow>, StorageError> {
    let mut ordered: Vec<&StoredMessage> = Vec::with_capacity(messages.len());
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
        ordered.push(msg);
    }
    ordered.sort_by_key(|msg| msg.seq);

    let mut prepared = Vec::with_capacity(ordered.len());
    for msg in ordered {
        let (redacted_json, _) = redact_json_cow(&msg.json, withheld_tool_call_ids);
        let json_str = serde_json::to_string(redacted_json.as_ref())?;
        let (search_text, _) = redact_text_cow(&msg.search_text);
        prepared.push(PreparedMessageRow {
            seq: msg.seq,
            role: msg.role.clone(),
            json_str,
            search_text: search_text.into_owned(),
            created_at_ms: msg.created_at_ms,
        });
    }
    Ok(prepared)
}

fn load_existing_messages_tx(
    tx: &rusqlite::Transaction<'_>,
    session_id: &str,
) -> Result<Vec<ExistingMessageRow>, StorageError> {
    if !session_exists_tx(tx, session_id)? {
        return Err(StorageError::NotFound(format!("session '{session_id}'")));
    }

    let mut stmt = tx.prepare_cached(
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
    Ok(out)
}

fn replace_session_messages_tx(
    tx: &rusqlite::Transaction<'_>,
    session_id: &str,
    prepared: &[PreparedMessageRow],
) -> Result<bool, StorageError> {
    let existing = load_existing_messages_tx(tx, session_id)?;
    replace_session_messages_with_existing_tx(tx, session_id, &existing, prepared)
}

fn replace_session_messages_with_existing_tx(
    tx: &rusqlite::Transaction<'_>,
    session_id: &str,
    existing: &[ExistingMessageRow],
    prepared: &[PreparedMessageRow],
) -> Result<bool, StorageError> {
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
        let mut delete_stmt = tx.prepare_cached("DELETE FROM messages WHERE id = ?1")?;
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
            let mut temp_shift_stmt =
                tx.prepare_cached("UPDATE messages SET seq = -id WHERE id = ?1")?;
            for &(row_id, _) in &shifted {
                temp_shift_stmt.execute(params![row_id])?;
            }

            let mut final_shift_stmt =
                tx.prepare_cached("UPDATE messages SET seq = ?1 WHERE id = ?2")?;
            for &(row_id, target_seq) in &shifted {
                final_shift_stmt.execute(params![target_seq, row_id])?;
            }
        }
    }

    if prefix_len < new_mid_end {
        let mut insert_stmt = tx.prepare_cached(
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
        Ok(mut value) => {
            let counts = redact_value_in_place(&mut value, &HashSet::new());
            if counts.is_empty() {
                Ok((raw.to_string(), counts))
            } else {
                Ok((serde_json::to_string(&value)?, counts))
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
    let mut mailbox_updates = Vec::new();
    let mut plan_updates = Vec::new();
    let mut proposal_updates = Vec::new();
    let mut schedule_updates = Vec::new();
    let mut schedule_run_updates = Vec::new();
    let mut trajectory_updates = Vec::new();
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

    if let Ok(mut stmt) = conn.prepare("SELECT id, body FROM session_mailbox") {
        let rows = stmt.query_map([], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
        })?;
        for row in rows {
            let (id, body) = row?;
            let outcome = redact_text(&body);
            if !outcome.counts.is_empty() {
                report.messages_scrubbed += 1;
                merge_findings(&mut report.findings_by_kind, outcome.counts);
                mailbox_updates.push((id, outcome.text));
            }
        }
    }

    if let Ok(mut stmt) = conn.prepare("SELECT id, title, markdown, feedback FROM plans") {
        let rows = stmt.query_map([], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, Option<String>>(3)?,
            ))
        })?;
        for row in rows {
            let (id, title, markdown, feedback) = row?;
            let t = redact_text(&title);
            let m = redact_text(&markdown);
            let (fb_text, fb_counts) = match feedback {
                Some(raw) => {
                    let out = redact_text(&raw);
                    (Some(out.text), out.counts)
                }
                None => (None, BTreeMap::new()),
            };
            if !t.counts.is_empty() || !m.counts.is_empty() || !fb_counts.is_empty() {
                report.messages_scrubbed += 1;
                merge_findings(&mut report.findings_by_kind, t.counts);
                merge_findings(&mut report.findings_by_kind, m.counts);
                merge_findings(&mut report.findings_by_kind, fb_counts);
                plan_updates.push((id, t.text, m.text, fb_text));
            }
        }
    }

    if let Ok(mut stmt) = conn.prepare("SELECT id, title, proposed_content FROM review_proposals") {
        let rows = stmt.query_map([], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
            ))
        })?;
        for row in rows {
            let (id, title, content) = row?;
            let t = redact_text(&title);
            let c = redact_text(&content);
            if !t.counts.is_empty() || !c.counts.is_empty() {
                report.messages_scrubbed += 1;
                merge_findings(&mut report.findings_by_kind, t.counts);
                merge_findings(&mut report.findings_by_kind, c.counts);
                proposal_updates.push((id, t.text, c.text));
            }
        }
    }

    if let Ok(mut stmt) = conn.prepare("SELECT id, prompt FROM schedules") {
        let rows = stmt.query_map([], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
        })?;
        for row in rows {
            let (id, prompt) = row?;
            let out = redact_text(&prompt);
            if !out.counts.is_empty() {
                report.messages_scrubbed += 1;
                merge_findings(&mut report.findings_by_kind, out.counts);
                schedule_updates.push((id, out.text));
            }
        }
    }

    if let Ok(mut stmt) = conn.prepare("SELECT id, summary, error FROM schedule_runs") {
        let rows = stmt.query_map([], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, Option<String>>(1)?,
                row.get::<_, Option<String>>(2)?,
            ))
        })?;
        for row in rows {
            let (id, summary, error) = row?;
            let (s_text, s_counts) = match summary {
                Some(raw) => {
                    let out = redact_text(&raw);
                    (Some(out.text), out.counts)
                }
                None => (None, BTreeMap::new()),
            };
            let (e_text, e_counts) = match error {
                Some(raw) => {
                    let out = redact_text(&raw);
                    (Some(out.text), out.counts)
                }
                None => (None, BTreeMap::new()),
            };
            if !s_counts.is_empty() || !e_counts.is_empty() {
                report.messages_scrubbed += 1;
                merge_findings(&mut report.findings_by_kind, s_counts);
                merge_findings(&mut report.findings_by_kind, e_counts);
                schedule_run_updates.push((id, s_text, e_text));
            }
        }
    }

    if let Ok(mut stmt) = conn.prepare("SELECT id, payload_json FROM trajectory_events") {
        let rows = stmt.query_map([], |row| {
            Ok((row.get::<_, i64>(0)?, row.get::<_, String>(1)?))
        })?;
        for row in rows {
            let (id, payload_raw) = row?;
            let (redacted_payload, counts) = redact_serialized_json(&payload_raw)?;
            if !counts.is_empty() {
                report.messages_scrubbed += 1;
                merge_findings(&mut report.findings_by_kind, counts);
                trajectory_updates.push((id, redacted_payload));
            }
        }
    }

    Ok(PendingScrub {
        message_updates,
        recap_updates,
        mailbox_updates,
        plan_updates,
        proposal_updates,
        schedule_updates,
        schedule_run_updates,
        trajectory_updates,
        report,
    })
}
