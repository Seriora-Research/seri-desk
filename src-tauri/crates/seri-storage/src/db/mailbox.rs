use rusqlite::{params, OptionalExtension, Row};
use uuid::Uuid;

use crate::error::StorageError;
use crate::models::{
    CreateAgentSessionInput, MailboxContextRef, MailboxMessageKind, MailboxMessageStatus,
    NewSessionMailInput, SessionAgentState, SessionMailRecord, SessionSummary,
    SessionWorkspaceMode,
};
use crate::redact::redact_text;

use super::projects::{
    get_project_tx, get_session_tx, map_session_row, session_exists_tx, DEFAULT_SESSION_TITLE,
    FIND_SESSION_BY_REF_SQL,
};
use super::{now_ms, Database};

pub const MAX_AGENT_NAME_CHARS: usize = 32;
pub const MAX_SYSTEM_PROMPT_OVERRIDE_CHARS: usize = 8_000;
pub const MAX_MAIL_BODY_CHARS: usize = 8_000;
pub const MAX_MAIL_CONTEXT_REFS: usize = 16;

const RESERVED_AGENT_HANDLES: &[&str] = &["all", "user", "system", "everyone", "here"];

pub fn validate_agent_name(raw: &str) -> Result<String, StorageError> {
    let trimmed = raw.trim().trim_start_matches('@').to_ascii_lowercase();
    if trimmed.is_empty() || trimmed.len() > MAX_AGENT_NAME_CHARS {
        return Err(StorageError::InvalidInput(format!(
            "agent_name must be 1..={MAX_AGENT_NAME_CHARS} characters"
        )));
    }
    let mut chars = trimmed.chars();
    let Some(first) = chars.next() else {
        return Err(StorageError::InvalidInput(
            "agent_name must not be empty".to_string(),
        ));
    };
    if !first.is_ascii_alphanumeric() {
        return Err(StorageError::InvalidInput(
            "agent_name must start with an ASCII letter or digit".to_string(),
        ));
    }
    if !chars.all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_') {
        return Err(StorageError::InvalidInput(
            "agent_name may only contain a-z, 0-9, '-', and '_'".to_string(),
        ));
    }
    if RESERVED_AGENT_HANDLES.contains(&trimmed.as_str()) {
        return Err(StorageError::InvalidInput(format!(
            "agent_name '{trimmed}' is reserved"
        )));
    }
    Ok(trimmed)
}

impl Database {
    pub fn create_agent_session(
        &self,
        input: CreateAgentSessionInput,
    ) -> Result<SessionSummary, StorageError> {
        let project_id = input.project_id.trim();
        if project_id.is_empty() {
            return Err(StorageError::InvalidInput(
                "project_id must not be empty".to_string(),
            ));
        }

        let agent_name = match input.agent_name.as_deref() {
            Some(raw) if !raw.trim().is_empty() => Some(validate_agent_name(raw)?),
            _ => None,
        };

        let system_prompt_override = input
            .system_prompt_override
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(|raw| {
                let capped: String = raw.chars().take(MAX_SYSTEM_PROMPT_OVERRIDE_CHARS).collect();
                redact_text(&capped).text
            });

        let title = input
            .title
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(|s| redact_text(s).text)
            .or_else(|| agent_name.as_ref().map(|n| format!("@{n}")))
            .unwrap_or_else(|| DEFAULT_SESSION_TITLE.to_string());

        let id = Uuid::new_v4().to_string();
        let now = now_ms();

        let mut conn = self.lock()?;
        let tx = conn.transaction()?;

        let project = get_project_tx(&tx, project_id)?
            .ok_or_else(|| StorageError::NotFound(format!("project '{project_id}' not found")))?;

        if let Some(ref parent_id) = input.parent_session_id {
            let parent_trimmed = parent_id.trim();
            if !parent_trimmed.is_empty() {
                let parent = get_session_tx(&tx, parent_trimmed)?.ok_or_else(|| {
                    StorageError::NotFound(format!("parent session '{parent_trimmed}' not found"))
                })?;
                if parent.project_id != project_id {
                    return Err(StorageError::InvalidInput(
                        "parent session must belong to the same project".to_string(),
                    ));
                }
            }
        }

        if let Some(ref handle) = agent_name {
            let exists: bool = tx
                .query_row(
                    "SELECT 1 FROM sessions WHERE project_id = ?1 AND LOWER(agent_name) = ?2",
                    params![project_id, handle],
                    |_| Ok(true),
                )
                .optional()?
                .unwrap_or(false);
            if exists {
                return Err(StorageError::InvalidInput(format!(
                    "agent_name '@{handle}' already exists in this project"
                )));
            }
        }

        let clean_opt = |v: Option<&str>| -> Option<String> {
            v.map(str::trim)
                .filter(|s| !s.is_empty())
                .map(ToOwned::to_owned)
        };
        let explicit_provider = clean_opt(input.model_provider.as_deref());
        let explicit_model = clean_opt(input.model_id.as_deref());
        let has_explicit_route = explicit_provider.is_some() && explicit_model.is_some();
        let (eff_provider, eff_model, eff_kind, eff_cred_id, eff_effort) = if has_explicit_route {
            (
                explicit_provider,
                explicit_model,
                clean_opt(input.credential_kind.as_deref()),
                clean_opt(input.credential_id.as_deref()),
                clean_opt(input.reasoning_effort.as_deref()),
            )
        } else if let Some(def) = project.default_route {
            (
                Some(def.provider_id),
                Some(def.model_id),
                Some(def.credential_kind),
                def.credential_id,
                clean_opt(input.reasoning_effort.as_deref()).or(def.reasoning_effort),
            )
        } else {
            (
                explicit_provider,
                explicit_model,
                clean_opt(input.credential_kind.as_deref()),
                clean_opt(input.credential_id.as_deref()),
                clean_opt(input.reasoning_effort.as_deref()),
            )
        };

        tx.execute(
            "INSERT INTO sessions (
                id, project_id, parent_session_id, fork_from_seq, title,
                model_provider, model_id, credential_kind, credential_id, reasoning_effort,
                agent_name, system_prompt_override, workspace_mode, worktree_path, worktree_branch,
                agent_state, created_at_ms, updated_at_ms
             ) VALUES (
                ?1, ?2, ?3, NULL, ?4,
                ?5, ?6, ?7, ?8, ?9,
                ?10, ?11, ?12, ?13, ?14,
                'idle', ?15, ?15
             )",
            params![
                id,
                project_id,
                input
                    .parent_session_id
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty()),
                title,
                eff_provider,
                eff_model,
                eff_kind,
                eff_cred_id,
                eff_effort,
                agent_name,
                system_prompt_override,
                input.workspace_mode.as_str(),
                input
                    .worktree_path
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty()),
                input
                    .worktree_branch
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty()),
                now,
            ],
        )?;

        let session = get_session_tx(&tx, &id)?.ok_or_else(|| {
            StorageError::NotFound(format!("created agent session '{id}' missing"))
        })?;
        tx.commit()?;
        Ok(session)
    }

    pub fn find_session_by_ref(
        &self,
        project_id: &str,
        session_ref: &str,
    ) -> Result<Option<SessionSummary>, StorageError> {
        let project_id = project_id.trim();
        let trimmed = session_ref.trim();
        if project_id.is_empty() || trimmed.is_empty() {
            return Ok(None);
        }
        let handle = trimmed.trim_start_matches('@').to_ascii_lowercase();
        let conn = self.read_lock()?;
        let mut stmt = conn.prepare_cached(FIND_SESSION_BY_REF_SQL)?;
        let session = stmt
            .query_row(params![project_id, trimmed, handle], map_session_row)
            .optional()?;
        Ok(session)
    }

    pub fn count_project_agent_sessions(&self, project_id: &str) -> Result<usize, StorageError> {
        let conn = self.read_lock()?;
        let count: i64 = conn
            .prepare_cached(
                "SELECT COUNT(*) FROM sessions WHERE project_id = ?1 AND agent_name IS NOT NULL",
            )?
            .query_row(params![project_id.trim()], |row| row.get(0))?;
        Ok(usize::try_from(count.max(0)).unwrap_or(0))
    }

    pub fn update_session_agent_state(
        &self,
        session_id: &str,
        state: SessionAgentState,
    ) -> Result<bool, StorageError> {
        let conn = self.lock()?;
        let updated = conn
            .prepare_cached(
                "UPDATE sessions SET agent_state = ?2, updated_at_ms = ?3 WHERE id = ?1",
            )?
            .execute(params![session_id.trim(), state.as_str(), now_ms()])?;
        Ok(updated > 0)
    }

    pub fn update_session_agent_config(
        &self,
        session_id: &str,
        agent_name: Option<&str>,
        system_prompt_override: Option<&str>,
        credential_id: Option<&str>,
    ) -> Result<SessionSummary, StorageError> {
        let session_id = session_id.trim();
        let validated_name = match agent_name {
            Some(raw) if !raw.trim().is_empty() => Some(validate_agent_name(raw)?),
            _ => None,
        };
        let sanitized_prompt = system_prompt_override
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(|raw| {
                let capped: String = raw.chars().take(MAX_SYSTEM_PROMPT_OVERRIDE_CHARS).collect();
                redact_text(&capped).text
            });
        let clean_cred_id = credential_id.map(str::trim).filter(|s| !s.is_empty());

        let mut conn = self.lock()?;
        let tx = conn.transaction()?;
        let existing = get_session_tx(&tx, session_id)?
            .ok_or_else(|| StorageError::NotFound(format!("session '{session_id}' not found")))?;

        if let Some(ref handle) = validated_name {
            let conflict: bool = tx
                .query_row(
                    "SELECT 1 FROM sessions
                     WHERE project_id = ?1 AND LOWER(agent_name) = ?2 AND id != ?3",
                    params![existing.project_id, handle, session_id],
                    |_| Ok(true),
                )
                .optional()?
                .unwrap_or(false);
            if conflict {
                return Err(StorageError::InvalidInput(format!(
                    "agent_name '@{handle}' already exists in this project"
                )));
            }
        }

        tx.execute(
            "UPDATE sessions
             SET agent_name = ?2,
                 system_prompt_override = ?3,
                 credential_id = ?4,
                 updated_at_ms = ?5
             WHERE id = ?1",
            params![
                session_id,
                validated_name,
                sanitized_prompt,
                clean_cred_id,
                now_ms(),
            ],
        )?;

        let updated = get_session_tx(&tx, session_id)?
            .ok_or_else(|| StorageError::NotFound(format!("session '{session_id}' not found")))?;
        tx.commit()?;
        Ok(updated)
    }

    pub fn update_session_worktree(
        &self,
        session_id: &str,
        workspace_mode: SessionWorkspaceMode,
        worktree_path: Option<&str>,
        worktree_branch: Option<&str>,
    ) -> Result<SessionSummary, StorageError> {
        let session_id = session_id.trim();
        let mut conn = self.lock()?;
        let tx = conn.transaction()?;
        if !session_exists_tx(&tx, session_id)? {
            return Err(StorageError::NotFound(format!(
                "session '{session_id}' not found"
            )));
        }
        tx.execute(
            "UPDATE sessions
             SET workspace_mode = ?2,
                 worktree_path = ?3,
                 worktree_branch = ?4,
                 updated_at_ms = ?5
             WHERE id = ?1",
            params![
                session_id,
                workspace_mode.as_str(),
                worktree_path.map(str::trim).filter(|s| !s.is_empty()),
                worktree_branch.map(str::trim).filter(|s| !s.is_empty()),
                now_ms(),
            ],
        )?;
        let updated = get_session_tx(&tx, session_id)?
            .ok_or_else(|| StorageError::NotFound(format!("session '{session_id}' not found")))?;
        tx.commit()?;
        Ok(updated)
    }

    pub fn insert_session_mail(
        &self,
        input: NewSessionMailInput,
    ) -> Result<SessionMailRecord, StorageError> {
        let project_id = input.project_id.trim();
        let to_session_id = input.to_session_id.trim();
        let trimmed_body = input.body.trim();
        if project_id.is_empty() || to_session_id.is_empty() || trimmed_body.is_empty() {
            return Err(StorageError::InvalidInput(
                "session mail requires non-empty project_id, to_session_id, and body".to_string(),
            ));
        }

        let capped_body: String = trimmed_body.chars().take(MAX_MAIL_BODY_CHARS).collect();
        let redacted_body = redact_text(&capped_body).text;
        let sanitized_refs: Vec<MailboxContextRef> = input
            .context_refs
            .into_iter()
            .take(MAX_MAIL_CONTEXT_REFS)
            .map(|r| MailboxContextRef {
                kind: redact_text(r.kind.trim()).text,
                label: redact_text(r.label.trim()).text,
                target: redact_text(r.target.trim()).text,
            })
            .filter(|r| !r.target.is_empty())
            .collect();
        let refs_json = serde_json::to_string(&sanitized_refs)?;

        let id = Uuid::new_v4().to_string();
        let now = now_ms();
        let from_id = input
            .from_session_id
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(ToOwned::to_owned);
        let correlation_id = input
            .correlation_id
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(ToOwned::to_owned);

        let mut conn = self.lock()?;
        let tx = conn.transaction()?;

        let target_session = get_session_tx(&tx, to_session_id)?.ok_or_else(|| {
            StorageError::NotFound(format!("target session '{to_session_id}' not found"))
        })?;
        if target_session.project_id != project_id {
            return Err(StorageError::InvalidInput(
                "cross-project session mail is forbidden".to_string(),
            ));
        }

        if let Some(ref sender_id) = from_id {
            let sender_session = get_session_tx(&tx, sender_id)?.ok_or_else(|| {
                StorageError::NotFound(format!("sender session '{sender_id}' not found"))
            })?;
            if sender_session.project_id != project_id {
                return Err(StorageError::InvalidInput(
                    "cross-project session mail is forbidden".to_string(),
                ));
            }
        }

        tx.prepare_cached(
            "INSERT INTO session_mailbox (
                id, project_id, from_session_id, to_session_id, kind,
                hop_depth, correlation_id, body, context_refs_json,
                is_tainted, status, created_at_ms
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, 'unread', ?11)",
        )?
        .execute(params![
            id,
            project_id,
            from_id,
            to_session_id,
            input.kind.as_str(),
            i64::from(input.hop_depth),
            correlation_id,
            redacted_body,
            refs_json,
            i64::from(input.is_tainted),
            now,
        ])?;

        let record = tx
            .prepare_cached(
                "SELECT m.id, m.project_id, m.from_session_id, sf.agent_name, sf.title,
                        m.to_session_id, st.agent_name, st.title,
                        m.kind, m.hop_depth, m.correlation_id, m.body, m.context_refs_json,
                        m.status, m.created_at_ms, m.delivered_at_ms, m.processed_at_ms, m.is_tainted
                 FROM session_mailbox m
                 LEFT JOIN sessions sf ON sf.id = m.from_session_id
                 LEFT JOIN sessions st ON st.id = m.to_session_id
                 WHERE m.id = ?1",
            )?
            .query_row(params![id], map_session_mail_row)?;
        tx.commit()?;
        Ok(record)
    }

    pub fn list_session_mail(
        &self,
        session_id: &str,
        status: Option<MailboxMessageStatus>,
        limit: u32,
    ) -> Result<Vec<SessionMailRecord>, StorageError> {
        let conn = self.read_lock()?;
        let capped = i64::from(limit.clamp(1, 200));
        let mut stmt = conn.prepare_cached(
            "SELECT m.id, m.project_id, m.from_session_id, sf.agent_name, sf.title,
                    m.to_session_id, st.agent_name, st.title,
                    m.kind, m.hop_depth, m.correlation_id, m.body, m.context_refs_json,
                    m.status, m.created_at_ms, m.delivered_at_ms, m.processed_at_ms, m.is_tainted
             FROM session_mailbox m
             LEFT JOIN sessions sf ON sf.id = m.from_session_id
             LEFT JOIN sessions st ON st.id = m.to_session_id
             WHERE m.to_session_id = ?1
               AND (?2 IS NULL OR m.status = ?2)
             ORDER BY m.created_at_ms ASC
             LIMIT ?3",
        )?;
        let rows = stmt.query_map(
            params![session_id.trim(), status.map(|s| s.as_str()), capped],
            map_session_mail_row,
        )?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row?);
        }
        Ok(out)
    }

    pub fn list_session_mail_activity(
        &self,
        session_id: &str,
        limit: u32,
    ) -> Result<Vec<SessionMailRecord>, StorageError> {
        let conn = self.read_lock()?;
        let capped = i64::from(limit.clamp(1, 200));
        let mut stmt = conn.prepare_cached(
            "SELECT m.id, m.project_id, m.from_session_id, sf.agent_name, sf.title,
                    m.to_session_id, st.agent_name, st.title,
                    m.kind, m.hop_depth, m.correlation_id, m.body, m.context_refs_json,
                    m.status, m.created_at_ms, m.delivered_at_ms, m.processed_at_ms, m.is_tainted
             FROM (
                 SELECT row_ord, id, project_id, from_session_id, to_session_id, kind,
                        hop_depth, correlation_id, body, context_refs_json,
                        status, created_at_ms, delivered_at_ms, processed_at_ms, is_tainted
                 FROM (
                     SELECT rowid AS row_ord, id, project_id, from_session_id, to_session_id, kind,
                            hop_depth, correlation_id, body, context_refs_json,
                            status, created_at_ms, delivered_at_ms, processed_at_ms, is_tainted
                     FROM session_mailbox
                     WHERE to_session_id = ?1
                     ORDER BY created_at_ms ASC, rowid ASC
                     LIMIT ?2
                 )
                 UNION ALL
                 SELECT row_ord, id, project_id, from_session_id, to_session_id, kind,
                        hop_depth, correlation_id, body, context_refs_json,
                        status, created_at_ms, delivered_at_ms, processed_at_ms, is_tainted
                 FROM (
                     SELECT rowid AS row_ord, id, project_id, from_session_id, to_session_id, kind,
                            hop_depth, correlation_id, body, context_refs_json,
                            status, created_at_ms, delivered_at_ms, processed_at_ms, is_tainted
                     FROM session_mailbox
                     WHERE from_session_id = ?1 AND to_session_id != ?1
                     ORDER BY created_at_ms ASC, rowid ASC
                     LIMIT ?2
                 )
                 ORDER BY created_at_ms ASC, row_ord ASC
                 LIMIT ?2
             ) m
             LEFT JOIN sessions sf ON sf.id = m.from_session_id
             LEFT JOIN sessions st ON st.id = m.to_session_id
             ORDER BY m.created_at_ms ASC, m.row_ord ASC",
        )?;
        let rows = stmt.query_map(params![session_id.trim(), capped], map_session_mail_row)?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row?);
        }
        Ok(out)
    }

    pub fn count_unread_mail(&self, session_id: &str) -> Result<u32, StorageError> {
        let conn = self.read_lock()?;
        let count: i64 = conn
            .prepare_cached(
                "SELECT COUNT(*) FROM session_mailbox WHERE to_session_id = ?1 AND status = 'unread'",
            )?
            .query_row(params![session_id.trim()], |row| row.get(0))?;
        Ok(u32::try_from(count.max(0)).unwrap_or(u32::MAX))
    }

    /// Atomically transitions all `unread` mailbox messages for `session_id` to `delivered`
    /// and returns them ordered oldest-first so the receiving turn drains them once.
    pub fn claim_unread_mail(
        &self,
        session_id: &str,
    ) -> Result<Vec<SessionMailRecord>, StorageError> {
        let sid = session_id.trim();
        let now = now_ms();
        let mut conn = self.lock()?;
        let tx = conn.transaction()?;

        let mut stmt = tx.prepare_cached(
            "SELECT m.id, m.project_id, m.from_session_id, sf.agent_name, sf.title,
                    m.to_session_id, st.agent_name, st.title,
                    m.kind, m.hop_depth, m.correlation_id, m.body, m.context_refs_json,
                    m.status, m.created_at_ms, m.delivered_at_ms, m.processed_at_ms, m.is_tainted
             FROM session_mailbox m
             LEFT JOIN sessions sf ON sf.id = m.from_session_id
             LEFT JOIN sessions st ON st.id = m.to_session_id
             WHERE m.to_session_id = ?1 AND m.status = 'unread'
             ORDER BY m.created_at_ms ASC",
        )?;
        let rows = stmt.query_map(params![sid], map_session_mail_row)?;
        let mut claimed = Vec::new();
        for row in rows {
            let mut rec = row?;
            rec.status = MailboxMessageStatus::Delivered;
            rec.delivered_at_ms = Some(now);
            claimed.push(rec);
        }
        drop(stmt);

        if !claimed.is_empty() {
            let mut update_stmt = tx.prepare_cached(
                "UPDATE session_mailbox
                 SET status = 'delivered', delivered_at_ms = ?2
                 WHERE id = ?1 AND status = 'unread'",
            )?;
            for rec in &claimed {
                update_stmt.execute(params![rec.id, now])?;
            }
        }
        tx.commit()?;
        Ok(claimed)
    }

    pub fn mark_mail_status(
        &self,
        ids: &[String],
        status: MailboxMessageStatus,
    ) -> Result<usize, StorageError> {
        if ids.is_empty() {
            return Ok(0);
        }
        let now = now_ms();
        let mut conn = self.lock()?;
        let tx = conn.transaction()?;
        let mut updated = 0usize;
        {
            let mut update_stmt = tx.prepare_cached(
                "UPDATE session_mailbox
                 SET status = ?2,
                     processed_at_ms = CASE WHEN ?2 IN ('processed', 'dropped') THEN ?3 ELSE processed_at_ms END
                 WHERE id = ?1",
            )?;
            for id in ids {
                updated += update_stmt.execute(params![id.trim(), status.as_str(), now])?;
            }
        }
        tx.commit()?;
        Ok(updated)
    }

    pub fn list_session_mail_by_correlation(
        &self,
        correlation_id: &str,
        limit: usize,
    ) -> Result<Vec<SessionMailRecord>, StorageError> {
        let trimmed = correlation_id.trim();
        if trimmed.is_empty() {
            return Ok(Vec::new());
        }
        let cap = limit.clamp(1, 200) as i64;
        let conn = self.read_lock()?;
        let mut stmt = conn.prepare_cached(
            "SELECT m.id, m.project_id, m.from_session_id, sf.agent_name, sf.title,
                    m.to_session_id, st.agent_name, st.title,
                    m.kind, m.hop_depth, m.correlation_id, m.body, m.context_refs_json,
                    m.status, m.created_at_ms, m.delivered_at_ms, m.processed_at_ms, m.is_tainted
             FROM session_mailbox m
             LEFT JOIN sessions sf ON sf.id = m.from_session_id
             LEFT JOIN sessions st ON st.id = m.to_session_id
             WHERE m.correlation_id = ?1
             ORDER BY m.created_at_ms ASC
             LIMIT ?2",
        )?;
        let rows = stmt
            .query_map(params![trimmed, cap], map_session_mail_row)?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(rows)
    }
}

fn map_session_mail_row(row: &Row<'_>) -> rusqlite::Result<SessionMailRecord> {
    let kind_raw: String = row.get(8)?;
    let kind = MailboxMessageKind::from_db_str(&kind_raw).unwrap_or(MailboxMessageKind::Task);
    let hop_raw: i64 = row.get(9)?;
    let refs_json: String = row.get(12)?;
    let context_refs: Vec<MailboxContextRef> = if refs_json.is_empty() || refs_json == "[]" {
        Vec::new()
    } else {
        serde_json::from_str(&refs_json).unwrap_or_default()
    };
    let status_raw: String = row.get(13)?;
    let status =
        MailboxMessageStatus::from_db_str(&status_raw).unwrap_or(MailboxMessageStatus::Unread);

    let is_tainted: i64 = row.get(17)?;

    Ok(SessionMailRecord {
        id: row.get(0)?,
        project_id: row.get(1)?,
        from_session_id: row.get(2)?,
        from_agent_name: row.get(3)?,
        from_session_title: row.get(4)?,
        to_session_id: row.get(5)?,
        to_agent_name: row.get(6)?,
        to_session_title: row.get(7)?,
        kind,
        hop_depth: u32::try_from(hop_raw.max(0)).unwrap_or(u32::MAX),
        correlation_id: row.get(10)?,
        body: row.get(11)?,
        context_refs,
        is_tainted: is_tainted != 0,
        status,
        created_at_ms: row.get(14)?,
        delivered_at_ms: row.get(15)?,
        processed_at_ms: row.get(16)?,
    })
}
