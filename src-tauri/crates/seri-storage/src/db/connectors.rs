use rusqlite::{params, OptionalExtension, Row};
use uuid::Uuid;

use crate::error::StorageError;
use crate::models::{
    BlueprintChildSpec, ConnectorAccountRecord, ConnectorBindingKind, ConnectorBindingRecord,
    ConnectorSessionLinkRecord, CreateConnectorAccountInput, CreateIntegrationThreadInput,
    CreateTreeBlueprintInput, SessionSummary, SessionWorkspaceMode, TreeBlueprint,
    UpdateConnectorAccountInput, UpdateIntegrationThreadInput, UpsertConnectorBindingInput,
    UpsertConnectorSessionLinkInput,
};
use crate::redact::redact_text;

use super::projects::{
    get_project_tx, get_session_tx, map_session_row, FIND_UNLINKED_BRIDGE_SESSION_SQL,
    LIST_CHILD_INTEGRATION_SESSIONS_SQL,
};
use super::{now_ms, Database};

const MAX_CONNECTOR_LABEL_CHARS: usize = 80;
const MAX_SCOPE_LABEL_CHARS: usize = 120;
const MAX_DIGEST_SUMMARY_CHARS: usize = 320;

fn map_account_row(row: &Row<'_>) -> rusqlite::Result<ConnectorAccountRecord> {
    Ok(ConnectorAccountRecord {
        id: row.get(0)?,
        connector_id: row.get(1)?,
        label: row.get(2)?,
        auth_kind: row.get(3)?,
        secret_id: row.get(4)?,
        masked_hint: row.get(5)?,
        external_identity_json: row.get(6)?,
        config_json: row.get(7)?,
        enabled: row.get::<_, i64>(8)? != 0,
        status: row.get(9)?,
        last_error: row.get(10)?,
        created_at_ms: row.get(11)?,
        updated_at_ms: row.get(12)?,
    })
}

fn map_binding_row(row: &Row<'_>) -> rusqlite::Result<ConnectorBindingRecord> {
    let raw_kind: String = row.get(3)?;
    let kind = ConnectorBindingKind::from_db_str(&raw_kind).ok_or_else(|| {
        rusqlite::Error::FromSqlConversionFailure(
            3,
            rusqlite::types::Type::Text,
            format!("invalid connector binding kind '{raw_kind}'").into(),
        )
    })?;
    Ok(ConnectorBindingRecord {
        id: row.get(0)?,
        account_id: row.get(1)?,
        project_id: row.get(2)?,
        kind,
        enabled: row.get::<_, i64>(4)? != 0,
        external_scope_json: row.get(5)?,
        routing_policy_json: row.get(6)?,
        created_at_ms: row.get(7)?,
        updated_at_ms: row.get(8)?,
    })
}

fn map_session_link_row(row: &Row<'_>) -> rusqlite::Result<ConnectorSessionLinkRecord> {
    Ok(ConnectorSessionLinkRecord {
        account_id: row.get(0)?,
        external_chat_id: row.get(1)?,
        external_thread_id: row.get(2)?,
        binding_id: row.get(3)?,
        session_id: row.get(4)?,
        last_inbound_msg_id: row.get(5)?,
        last_outbound_msg_id: row.get(6)?,
        updated_at_ms: row.get(7)?,
    })
}

fn normalize_label(raw: &str) -> Result<String, StorageError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(StorageError::InvalidInput(
            "connector account label must not be empty".to_string(),
        ));
    }
    if trimmed.chars().count() > MAX_CONNECTOR_LABEL_CHARS {
        return Err(StorageError::InvalidInput(format!(
            "connector account label exceeds {MAX_CONNECTOR_LABEL_CHARS} characters"
        )));
    }
    Ok(redact_text(trimmed).text)
}

fn sanitize_json_object(raw: &str, field: &str) -> Result<String, StorageError> {
    let trimmed = raw.trim();
    let candidate = if trimmed.is_empty() { "{}" } else { trimmed };
    let parsed: serde_json::Value = serde_json::from_str(candidate)
        .map_err(|err| StorageError::InvalidInput(format!("invalid JSON for {field}: {err}")))?;
    if !parsed.is_object() {
        return Err(StorageError::InvalidInput(format!(
            "{field} must be a JSON object"
        )));
    }
    let redacted = redact_text(candidate).text;
    Ok(redacted)
}

impl Database {
    pub fn list_connector_accounts(&self) -> Result<Vec<ConnectorAccountRecord>, StorageError> {
        let conn = self.read_lock()?;
        let mut stmt = conn.prepare(
            "SELECT id, connector_id, label, auth_kind, secret_id, masked_hint,
                    external_identity_json, config_json, enabled, status, last_error,
                    created_at_ms, updated_at_ms
             FROM connector_accounts
             ORDER BY created_at_ms ASC, id ASC",
        )?;
        let rows = stmt.query_map([], map_account_row)?;
        rows.collect::<Result<Vec<_>, _>>().map_err(Into::into)
    }

    pub fn get_connector_account(
        &self,
        id: &str,
    ) -> Result<Option<ConnectorAccountRecord>, StorageError> {
        let conn = self.read_lock()?;
        conn.query_row(
            "SELECT id, connector_id, label, auth_kind, secret_id, masked_hint,
                    external_identity_json, config_json, enabled, status, last_error,
                    created_at_ms, updated_at_ms
             FROM connector_accounts
             WHERE id = ?1",
            params![id],
            map_account_row,
        )
        .optional()
        .map_err(Into::into)
    }

    pub fn create_connector_account(
        &self,
        input: CreateConnectorAccountInput,
    ) -> Result<ConnectorAccountRecord, StorageError> {
        let connector_id = input.connector_id.trim();
        if connector_id.is_empty() {
            return Err(StorageError::InvalidInput(
                "connector_id must not be empty".to_string(),
            ));
        }
        let secret_id = input.secret_id.trim();
        if secret_id.is_empty() {
            return Err(StorageError::InvalidInput(
                "secret_id must not be empty".to_string(),
            ));
        }
        let label = normalize_label(&input.label)?;
        let external_identity_json =
            sanitize_json_object(&input.external_identity_json, "external_identity_json")?;
        let config_json = sanitize_json_object(&input.config_json, "config_json")?;
        let id = input
            .id
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| Uuid::new_v4().to_string());
        let now = now_ms();
        let masked_hint = input.masked_hint.map(|h| redact_text(&h).text);
        let status = if input.status.trim().is_empty() {
            "connected".to_string()
        } else {
            input.status.trim().to_string()
        };

        let conn = self.lock()?;
        conn.execute(
            "INSERT INTO connector_accounts
                (id, connector_id, label, auth_kind, secret_id, masked_hint,
                 external_identity_json, config_json, enabled, status, last_error,
                 created_at_ms, updated_at_ms)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, NULL, ?11, ?11)",
            params![
                id,
                connector_id,
                label,
                input.auth_kind.trim(),
                secret_id,
                masked_hint,
                external_identity_json,
                config_json,
                i64::from(input.enabled),
                status,
                now,
            ],
        )?;
        drop(conn);
        self.get_connector_account(&id)?.ok_or_else(|| {
            StorageError::NotFound(format!("connector account '{id}' missing after insert"))
        })
    }

    pub fn update_connector_account(
        &self,
        id: &str,
        input: UpdateConnectorAccountInput,
    ) -> Result<ConnectorAccountRecord, StorageError> {
        let existing = self
            .get_connector_account(id)?
            .ok_or_else(|| StorageError::NotFound(format!("connector account '{id}' not found")))?;

        let label = match input.label {
            Some(l) => normalize_label(&l)?,
            None => existing.label,
        };
        let masked_hint = match input.masked_hint {
            Some(hint) => hint.map(|h| redact_text(&h).text),
            None => existing.masked_hint,
        };
        let external_identity_json = match input.external_identity_json {
            Some(raw) => sanitize_json_object(&raw, "external_identity_json")?,
            None => existing.external_identity_json,
        };
        let config_json = match input.config_json {
            Some(raw) => sanitize_json_object(&raw, "config_json")?,
            None => existing.config_json,
        };
        let enabled = input.enabled.unwrap_or(existing.enabled);
        let status = input
            .status
            .filter(|s| !s.trim().is_empty())
            .unwrap_or(existing.status);
        let last_error = match input.last_error {
            Some(err) => err.map(|e| redact_text(&e).text),
            None => existing.last_error,
        };
        let now = now_ms();

        let conn = self.lock()?;
        conn.execute(
            "UPDATE connector_accounts
             SET label = ?2,
                 masked_hint = ?3,
                 external_identity_json = ?4,
                 config_json = ?5,
                 enabled = ?6,
                 status = ?7,
                 last_error = ?8,
                 updated_at_ms = ?9
             WHERE id = ?1",
            params![
                id,
                label,
                masked_hint,
                external_identity_json,
                config_json,
                i64::from(enabled),
                status,
                last_error,
                now,
            ],
        )?;
        drop(conn);
        self.get_connector_account(id)?.ok_or_else(|| {
            StorageError::NotFound(format!("connector account '{id}' missing after update"))
        })
    }

    pub fn set_connector_account_status(
        &self,
        id: &str,
        status: &str,
        last_error: Option<&str>,
    ) -> Result<(), StorageError> {
        let now = now_ms();
        let redacted_err = last_error.map(|e| redact_text(e).text);
        let conn = self.lock()?;
        conn.execute(
            "UPDATE connector_accounts
             SET status = ?2, last_error = ?3, updated_at_ms = ?4
             WHERE id = ?1",
            params![id, status.trim(), redacted_err, now],
        )?;
        Ok(())
    }

    pub fn delete_connector_account(&self, id: &str) -> Result<bool, StorageError> {
        let conn = self.lock()?;
        let affected = conn.execute("DELETE FROM connector_accounts WHERE id = ?1", params![id])?;
        Ok(affected > 0)
    }

    pub fn list_connector_bindings(&self) -> Result<Vec<ConnectorBindingRecord>, StorageError> {
        let conn = self.read_lock()?;
        let mut stmt = conn.prepare(
            "SELECT id, account_id, project_id, kind, enabled,
                    external_scope_json, routing_policy_json, created_at_ms, updated_at_ms
             FROM connector_bindings
             ORDER BY created_at_ms ASC, id ASC",
        )?;
        let rows = stmt.query_map([], map_binding_row)?;
        rows.collect::<Result<Vec<_>, _>>().map_err(Into::into)
    }

    pub fn list_connector_bindings_for_project(
        &self,
        project_id: &str,
    ) -> Result<Vec<ConnectorBindingRecord>, StorageError> {
        let conn = self.read_lock()?;
        let mut stmt = conn.prepare(
            "SELECT id, account_id, project_id, kind, enabled,
                    external_scope_json, routing_policy_json, created_at_ms, updated_at_ms
             FROM connector_bindings
             WHERE project_id = ?1
             ORDER BY created_at_ms ASC, id ASC",
        )?;
        let rows = stmt.query_map(params![project_id], map_binding_row)?;
        rows.collect::<Result<Vec<_>, _>>().map_err(Into::into)
    }

    pub fn list_connector_bindings_for_account(
        &self,
        account_id: &str,
    ) -> Result<Vec<ConnectorBindingRecord>, StorageError> {
        let conn = self.read_lock()?;
        let mut stmt = conn.prepare(
            "SELECT id, account_id, project_id, kind, enabled,
                    external_scope_json, routing_policy_json, created_at_ms, updated_at_ms
             FROM connector_bindings
             WHERE account_id = ?1
             ORDER BY created_at_ms ASC, id ASC",
        )?;
        let rows = stmt.query_map(params![account_id], map_binding_row)?;
        rows.collect::<Result<Vec<_>, _>>().map_err(Into::into)
    }

    pub fn upsert_connector_binding(
        &self,
        input: UpsertConnectorBindingInput,
    ) -> Result<ConnectorBindingRecord, StorageError> {
        let external_scope_json =
            sanitize_json_object(&input.external_scope_json, "external_scope_json")?;
        let routing_policy_json =
            sanitize_json_object(&input.routing_policy_json, "routing_policy_json")?;
        let now = now_ms();
        let conn = self.lock()?;

        let resolved_id = if let Some(explicit) = input.id.filter(|s| !s.trim().is_empty()) {
            explicit
        } else {
            let existing_id: Option<String> = conn
                .query_row(
                    "SELECT id FROM connector_bindings
                     WHERE account_id = ?1 AND project_id = ?2 AND kind = ?3
                     LIMIT 1",
                    params![input.account_id, input.project_id, input.kind.as_str()],
                    |row| row.get(0),
                )
                .optional()?;
            existing_id.unwrap_or_else(|| Uuid::new_v4().to_string())
        };

        conn.execute(
            "INSERT INTO connector_bindings
                (id, account_id, project_id, kind, enabled,
                 external_scope_json, routing_policy_json, created_at_ms, updated_at_ms)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?8)
             ON CONFLICT(id) DO UPDATE SET
                 account_id = excluded.account_id,
                 project_id = excluded.project_id,
                 kind = excluded.kind,
                 enabled = excluded.enabled,
                 external_scope_json = excluded.external_scope_json,
                 routing_policy_json = excluded.routing_policy_json,
                 updated_at_ms = excluded.updated_at_ms",
            params![
                resolved_id,
                input.account_id,
                input.project_id,
                input.kind.as_str(),
                i64::from(input.enabled),
                external_scope_json,
                routing_policy_json,
                now,
            ],
        )?;
        let record = conn.query_row(
            "SELECT id, account_id, project_id, kind, enabled,
                    external_scope_json, routing_policy_json, created_at_ms, updated_at_ms
             FROM connector_bindings
             WHERE id = ?1",
            params![resolved_id],
            map_binding_row,
        )?;
        Ok(record)
    }

    pub fn delete_connector_binding(&self, id: &str) -> Result<bool, StorageError> {
        let conn = self.lock()?;
        let affected = conn.execute("DELETE FROM connector_bindings WHERE id = ?1", params![id])?;
        Ok(affected > 0)
    }

    pub fn get_connector_session_link(
        &self,
        account_id: &str,
        external_chat_id: &str,
        external_thread_id: &str,
    ) -> Result<Option<ConnectorSessionLinkRecord>, StorageError> {
        let conn = self.read_lock()?;
        conn.query_row(
            "SELECT account_id, external_chat_id, external_thread_id, binding_id,
                    session_id, last_inbound_msg_id, last_outbound_msg_id, updated_at_ms
             FROM connector_session_links
             WHERE account_id = ?1 AND external_chat_id = ?2 AND external_thread_id = ?3",
            params![account_id, external_chat_id, external_thread_id],
            map_session_link_row,
        )
        .optional()
        .map_err(Into::into)
    }

    pub fn get_connector_session_link_by_session(
        &self,
        session_id: &str,
    ) -> Result<Option<ConnectorSessionLinkRecord>, StorageError> {
        let conn = self.read_lock()?;
        conn.query_row(
            "SELECT account_id, external_chat_id, external_thread_id, binding_id,
                    session_id, last_inbound_msg_id, last_outbound_msg_id, updated_at_ms
             FROM connector_session_links
             WHERE session_id = ?1
             ORDER BY updated_at_ms DESC
             LIMIT 1",
            params![session_id],
            map_session_link_row,
        )
        .optional()
        .map_err(Into::into)
    }

    pub fn list_connector_session_links(
        &self,
    ) -> Result<Vec<ConnectorSessionLinkRecord>, StorageError> {
        let conn = self.read_lock()?;
        let mut stmt = conn.prepare(
            "SELECT account_id, external_chat_id, external_thread_id, binding_id,
                    session_id, last_inbound_msg_id, last_outbound_msg_id, updated_at_ms
             FROM connector_session_links
             ORDER BY updated_at_ms DESC",
        )?;
        let rows = stmt.query_map([], map_session_link_row)?;
        rows.collect::<Result<Vec<_>, _>>().map_err(Into::into)
    }

    pub fn upsert_connector_session_link(
        &self,
        input: UpsertConnectorSessionLinkInput,
    ) -> Result<ConnectorSessionLinkRecord, StorageError> {
        let now = now_ms();
        let conn = self.lock()?;
        conn.execute(
            "INSERT INTO connector_session_links
                (account_id, external_chat_id, external_thread_id, binding_id,
                 session_id, last_inbound_msg_id, last_outbound_msg_id, updated_at_ms)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
             ON CONFLICT(account_id, external_chat_id, external_thread_id) DO UPDATE SET
                 binding_id = excluded.binding_id,
                 session_id = excluded.session_id,
                 last_inbound_msg_id = COALESCE(excluded.last_inbound_msg_id, connector_session_links.last_inbound_msg_id),
                 last_outbound_msg_id = COALESCE(excluded.last_outbound_msg_id, connector_session_links.last_outbound_msg_id),
                 updated_at_ms = excluded.updated_at_ms",
            params![
                input.account_id,
                input.external_chat_id,
                input.external_thread_id,
                input.binding_id,
                input.session_id,
                input.last_inbound_msg_id,
                input.last_outbound_msg_id,
                now,
            ],
        )?;
        drop(conn);
        self.get_connector_session_link(
            &input.account_id,
            &input.external_chat_id,
            &input.external_thread_id,
        )?
        .ok_or_else(|| StorageError::NotFound("connector session link missing after upsert".into()))
    }

    pub fn delete_connector_session_link_by_session(
        &self,
        session_id: &str,
    ) -> Result<usize, StorageError> {
        let conn = self.lock()?;
        let affected = conn.execute(
            "DELETE FROM connector_session_links WHERE session_id = ?1",
            params![session_id],
        )?;
        Ok(affected)
    }

    pub fn get_connector_cursor(
        &self,
        account_id: &str,
        cursor_key: &str,
    ) -> Result<Option<String>, StorageError> {
        let conn = self.read_lock()?;
        conn.query_row(
            "SELECT cursor_value FROM connector_cursors WHERE account_id = ?1 AND cursor_key = ?2",
            params![account_id, cursor_key],
            |row| row.get(0),
        )
        .optional()
        .map_err(Into::into)
    }

    pub fn set_connector_cursor(
        &self,
        account_id: &str,
        cursor_key: &str,
        cursor_value: &str,
    ) -> Result<(), StorageError> {
        let now = now_ms();
        let conn = self.lock()?;
        conn.execute(
            "INSERT INTO connector_cursors (account_id, cursor_key, cursor_value, updated_at_ms)
             VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT(account_id, cursor_key) DO UPDATE SET
                 cursor_value = excluded.cursor_value,
                 updated_at_ms = excluded.updated_at_ms",
            params![account_id, cursor_key, cursor_value, now],
        )?;
        Ok(())
    }

    /// Atomically records an inbound external event ID. Returns `true` if this is the first
    /// time the event was observed, or `false` if it is a duplicate.
    pub fn record_connector_event_if_new(
        &self,
        account_id: &str,
        external_event_id: &str,
        ttl_ms: i64,
    ) -> Result<bool, StorageError> {
        let now = now_ms();
        let expires_at = now.saturating_add(ttl_ms.max(60_000));
        let conn = self.lock()?;
        let inserted = conn.execute(
            "INSERT OR IGNORE INTO connector_dedupe
                (account_id, external_event_id, received_at_ms, expires_at_ms)
             VALUES (?1, ?2, ?3, ?4)",
            params![account_id, external_event_id, now, expires_at],
        )?;
        Ok(inserted == 1)
    }

    pub fn prune_expired_connector_dedupe(&self) -> Result<usize, StorageError> {
        let now = now_ms();
        let conn = self.lock()?;
        let deleted = conn.execute(
            "DELETE FROM connector_dedupe WHERE expires_at_ms <= ?1",
            params![now],
        )?;
        Ok(deleted)
    }

    pub fn create_integration_thread_session(
        &self,
        input: CreateIntegrationThreadInput,
    ) -> Result<SessionSummary, StorageError> {
        let project_id = input.project_id.trim();
        if project_id.is_empty() {
            return Err(StorageError::InvalidInput(
                "project_id must not be empty".to_string(),
            ));
        }
        let connector_id = input.connector_id.trim();
        if connector_id.is_empty() {
            return Err(StorageError::InvalidInput(
                "connector_id must not be empty".to_string(),
            ));
        }
        let scope_label = sanitize_scope_label(&input.scope_label);
        let fallback_title = if scope_label.is_empty() {
            connector_id.to_string()
        } else {
            scope_label.clone()
        };
        let title = input
            .title
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(|s| redact_text(s).text)
            .unwrap_or(fallback_title);

        let now = now_ms();
        let session_id = Uuid::new_v4().to_string();

        let mut conn = self.lock()?;
        let tx = conn.transaction()?;

        let project = get_project_tx(&tx, project_id)?
            .ok_or_else(|| StorageError::NotFound(format!("project '{project_id}' not found")))?;

        // Flatten parent to root if caller passed a child integration thread, preventing 3-level nesting.
        let resolved_parent: Option<SessionSummary> = match input
            .parent_session_id
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            Some(pid) => {
                let parent = get_session_tx(&tx, pid)?.ok_or_else(|| {
                    StorageError::NotFound(format!("parent session '{pid}' not found"))
                })?;
                if parent.project_id != project_id {
                    return Err(StorageError::InvalidInput(
                        "parent session must belong to the same project".to_string(),
                    ));
                }
                if parent.integration_thread.is_some() {
                    if let Some(root_id) = parent.parent_session_id.as_deref() {
                        get_session_tx(&tx, root_id)?.or(Some(parent))
                    } else {
                        Some(parent)
                    }
                } else {
                    Some(parent)
                }
            }
            None => None,
        };
        let resolved_parent_id = resolved_parent.as_ref().map(|p| p.id.clone());

        let clean_opt = |v: Option<&str>| -> Option<String> {
            v.map(str::trim)
                .filter(|s| !s.is_empty())
                .map(ToOwned::to_owned)
        };
        let explicit_provider = clean_opt(input.model_provider.as_deref());
        let explicit_model = clean_opt(input.model_id.as_deref());
        let has_explicit_route = explicit_provider.is_some() && explicit_model.is_some();
        let route_inherited = !has_explicit_route;

        let (model_provider, model_id, credential_kind, credential_id, reasoning_effort) =
            if has_explicit_route {
                (
                    explicit_provider,
                    explicit_model,
                    clean_opt(input.credential_kind.as_deref()),
                    clean_opt(input.credential_id.as_deref()),
                    clean_opt(input.reasoning_effort.as_deref()),
                )
            } else if let Some(parent) = resolved_parent.as_ref().filter(|p| {
                p.model_provider.is_some() && p.model_id.is_some() && p.credential_kind.is_some()
            }) {
                (
                    parent.model_provider.clone(),
                    parent.model_id.clone(),
                    parent.credential_kind.clone(),
                    parent.credential_id.clone(),
                    clean_opt(input.reasoning_effort.as_deref())
                        .or_else(|| parent.reasoning_effort.clone()),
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
                    None,
                    None,
                    None,
                    None,
                    clean_opt(input.reasoning_effort.as_deref()),
                )
            };

        tx.execute(
            "INSERT INTO sessions
                (id, project_id, parent_session_id, title,
                 model_provider, model_id, credential_kind, credential_id, reasoning_effort,
                 created_at_ms, updated_at_ms)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?10)",
            params![
                session_id,
                project_id,
                resolved_parent_id,
                title,
                model_provider,
                model_id,
                credential_kind,
                credential_id,
                reasoning_effort,
                now
            ],
        )?;

        let account_id = input
            .account_id
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty());
        let watch_mins = input
            .watch_interval_mins
            .map(|v| i64::from(v.clamp(1, 1440)));

        tx.execute(
            "INSERT INTO session_integration_threads
                (session_id, connector_id, account_id, kind, scope_label,
                 scoped_tools_only, read_only, watch_interval_mins,
                 unread_count, digest_summary, digest_updated_at_ms,
                 route_inherited, created_at_ms, updated_at_ms)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, 0, '', 0, ?9, ?10, ?10)",
            params![
                session_id,
                connector_id,
                account_id,
                input.kind.as_str(),
                scope_label,
                i64::from(input.scoped_tools_only),
                i64::from(input.read_only),
                watch_mins,
                i64::from(route_inherited),
                now,
            ],
        )?;

        let created = get_session_tx(&tx, &session_id)?.ok_or_else(|| {
            StorageError::NotFound(format!("session '{session_id}' missing after insert"))
        })?;
        tx.commit()?;
        Ok(created)
    }

    pub fn list_child_integration_threads(
        &self,
        parent_session_id: &str,
    ) -> Result<Vec<SessionSummary>, StorageError> {
        let conn = self.read_lock()?;
        let mut stmt = conn.prepare_cached(LIST_CHILD_INTEGRATION_SESSIONS_SQL)?;
        let rows = stmt.query_map(params![parent_session_id], map_session_row)?;
        rows.collect::<Result<Vec<_>, _>>().map_err(Into::into)
    }

    pub fn list_all_child_integration_thread_ids(
        &self,
        parent_session_id: &str,
    ) -> Result<Vec<String>, StorageError> {
        let conn = self.read_lock()?;
        let mut stmt = conn.prepare_cached(
            "SELECT s.id
             FROM sessions s
             INNER JOIN session_integration_threads sit ON sit.session_id = s.id
             WHERE s.parent_session_id = ?1
             ORDER BY s.created_at_ms ASC",
        )?;
        let rows = stmt.query_map(params![parent_session_id], |row| row.get::<_, String>(0))?;
        rows.collect::<Result<Vec<_>, _>>().map_err(Into::into)
    }

    pub fn find_unlinked_bridge_session(
        &self,
        account_id: &str,
        connector_id: &str,
        preferred_project_id: &str,
        preferred_parent_id: Option<&str>,
        unused_only: bool,
    ) -> Result<Option<SessionSummary>, StorageError> {
        let conn = self.read_lock()?;
        conn.query_row(
            FIND_UNLINKED_BRIDGE_SESSION_SQL,
            params![
                connector_id,
                account_id,
                preferred_project_id,
                preferred_parent_id,
                i64::from(unused_only),
            ],
            map_session_row,
        )
        .optional()
        .map_err(Into::into)
    }

    pub fn set_integration_thread_account_id(
        &self,
        session_id: &str,
        account_id: &str,
    ) -> Result<bool, StorageError> {
        let now = now_ms();
        let conn = self.lock()?;
        let changed = conn.execute(
            "UPDATE session_integration_threads
             SET account_id = ?2, updated_at_ms = ?3
             WHERE session_id = ?1",
            params![session_id, account_id, now],
        )?;
        Ok(changed > 0)
    }

    pub fn update_integration_thread(
        &self,
        session_id: &str,
        input: UpdateIntegrationThreadInput,
    ) -> Result<SessionSummary, StorageError> {
        let mut conn = self.lock()?;
        let tx = conn.transaction()?;

        let existing = get_session_tx(&tx, session_id)?
            .ok_or_else(|| StorageError::NotFound(format!("session '{session_id}' not found")))?;
        let Some(meta) = existing.integration_thread else {
            return Err(StorageError::InvalidInput(format!(
                "session '{session_id}' is not an integration sub-thread"
            )));
        };

        let next_scope = match input.scope_label {
            Some(raw) => sanitize_scope_label(&raw),
            None => meta.scope_label,
        };
        let next_scoped = input.scoped_tools_only.unwrap_or(meta.scoped_tools_only);
        let next_read_only = input.read_only.unwrap_or(meta.read_only);
        let next_watch = match input.watch_interval_mins {
            Some(v) => v.map(|m| m.clamp(1, 1440)),
            None => meta.watch_interval_mins,
        };
        let now = now_ms();

        tx.execute(
            "UPDATE session_integration_threads
             SET scope_label = ?2,
                 scoped_tools_only = ?3,
                 read_only = ?4,
                 watch_interval_mins = ?5,
                 updated_at_ms = ?6
             WHERE session_id = ?1",
            params![
                session_id,
                next_scope,
                i64::from(next_scoped),
                i64::from(next_read_only),
                next_watch.map(i64::from),
                now,
            ],
        )?;

        if !next_scope.is_empty() && next_scope != existing.title {
            tx.execute(
                "UPDATE sessions SET title = ?2, updated_at_ms = ?3 WHERE id = ?1",
                params![session_id, next_scope, now],
            )?;
        }

        let updated = get_session_tx(&tx, session_id)?
            .ok_or_else(|| StorageError::NotFound(format!("session '{session_id}' missing")))?;
        tx.commit()?;
        Ok(updated)
    }

    pub fn update_integration_thread_digest(
        &self,
        session_id: &str,
        digest_summary: &str,
        increment_unread: bool,
    ) -> Result<bool, StorageError> {
        let now = now_ms();
        let cleaned = sanitize_digest_summary(digest_summary);
        let delta = i64::from(increment_unread);
        let conn = self.lock()?;
        let changed = conn.execute(
            "UPDATE session_integration_threads
             SET digest_summary = ?2,
                 digest_updated_at_ms = ?3,
                 unread_count = unread_count + ?4,
                 updated_at_ms = ?3
             WHERE session_id = ?1",
            params![session_id, cleaned, now, delta],
        )?;
        Ok(changed > 0)
    }

    pub fn mark_integration_thread_read(
        &self,
        session_id: &str,
    ) -> Result<SessionSummary, StorageError> {
        let now = now_ms();
        let conn = self.lock()?;
        conn.execute(
            "UPDATE session_integration_threads
             SET unread_count = 0, updated_at_ms = ?2
             WHERE session_id = ?1",
            params![session_id, now],
        )?;
        drop(conn);
        self.get_session(session_id)?
            .ok_or_else(|| StorageError::NotFound(format!("session '{session_id}' not found")))
    }

    pub fn set_integration_thread_parent(
        &self,
        session_id: &str,
        parent_session_id: Option<&str>,
    ) -> Result<SessionSummary, StorageError> {
        let now = now_ms();
        let conn = self.lock()?;
        conn.execute(
            "UPDATE sessions
             SET parent_session_id = ?2, updated_at_ms = ?3
             WHERE id = ?1",
            params![session_id, parent_session_id, now],
        )?;
        drop(conn);
        self.get_session(session_id)?
            .ok_or_else(|| StorageError::NotFound(format!("session '{session_id}' not found")))
    }

    pub fn list_tree_blueprints(&self) -> Result<Vec<TreeBlueprint>, StorageError> {
        let conn = self.read_lock()?;
        let mut stmt = conn.prepare(
            "SELECT id, name, description, agent_name, system_prompt_override, workspace_mode,
                    model_provider, model_id, credential_kind, credential_id, reasoning_effort,
                    children_json, created_at_ms, updated_at_ms
             FROM tree_blueprints
             ORDER BY updated_at_ms DESC, created_at_ms DESC",
        )?;
        let rows = stmt.query_map([], map_tree_blueprint_row)?;
        rows.collect::<Result<Vec<_>, _>>().map_err(Into::into)
    }

    pub fn get_tree_blueprint(&self, id: &str) -> Result<Option<TreeBlueprint>, StorageError> {
        let conn = self.read_lock()?;
        conn.query_row(
            "SELECT id, name, description, agent_name, system_prompt_override, workspace_mode,
                    model_provider, model_id, credential_kind, credential_id, reasoning_effort,
                    children_json, created_at_ms, updated_at_ms
             FROM tree_blueprints
             WHERE id = ?1",
            params![id],
            map_tree_blueprint_row,
        )
        .optional()
        .map_err(Into::into)
    }

    pub fn create_tree_blueprint(
        &self,
        input: CreateTreeBlueprintInput,
    ) -> Result<TreeBlueprint, StorageError> {
        let trimmed_name = input.name.trim();
        if trimmed_name.is_empty() {
            return Err(StorageError::InvalidInput(
                "blueprint name must not be empty".to_string(),
            ));
        }
        let name: String = redact_text(trimmed_name)
            .text
            .chars()
            .take(MAX_CONNECTOR_LABEL_CHARS)
            .collect();
        let description: String = redact_text(input.description.trim())
            .text
            .chars()
            .take(MAX_DIGEST_SUMMARY_CHARS)
            .collect();
        let system_prompt_override = input
            .system_prompt_override
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(|s| redact_text(s).text);
        let children_json = serde_json::to_string(&input.children)?;
        let id = Uuid::new_v4().to_string();
        let now = now_ms();

        let conn = self.lock()?;
        conn.execute(
            "INSERT INTO tree_blueprints
                (id, name, description, agent_name, system_prompt_override, workspace_mode,
                 model_provider, model_id, credential_kind, credential_id, reasoning_effort,
                 children_json, created_at_ms, updated_at_ms)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?13)",
            params![
                id,
                name,
                description,
                input.agent_name,
                system_prompt_override,
                input.workspace_mode.as_str(),
                input.model_provider,
                input.model_id,
                input.credential_kind,
                input.credential_id,
                input.reasoning_effort,
                children_json,
                now,
            ],
        )?;
        drop(conn);
        self.get_tree_blueprint(&id)?.ok_or_else(|| {
            StorageError::NotFound(format!("tree blueprint '{id}' missing after insert"))
        })
    }

    pub fn delete_tree_blueprint(&self, id: &str) -> Result<bool, StorageError> {
        let conn = self.lock()?;
        let affected = conn.execute("DELETE FROM tree_blueprints WHERE id = ?1", params![id])?;
        Ok(affected > 0)
    }

    pub fn list_due_integration_watchers(
        &self,
        now_epoch_ms: i64,
    ) -> Result<Vec<crate::models::DueIntegrationWatcher>, StorageError> {
        let conn = self.read_lock()?;
        let mut stmt = conn.prepare(
            "SELECT t.session_id, s.project_id, t.connector_id, t.account_id,
                    t.scope_label, t.read_only, t.watch_interval_mins,
                    t.digest_summary, t.digest_updated_at_ms
             FROM session_integration_threads t
             JOIN sessions s ON s.id = t.session_id
             WHERE s.archived = 0
               AND t.watch_interval_mins IS NOT NULL
               AND t.watch_interval_mins > 0
               AND (t.digest_updated_at_ms = 0
                    OR (?1 - t.digest_updated_at_ms) >= (t.watch_interval_mins * 60000))
             ORDER BY t.digest_updated_at_ms ASC",
        )?;
        let rows = stmt.query_map(params![now_epoch_ms], |row| {
            let read_only_int: i64 = row.get(5)?;
            let interval_raw: i64 = row.get(6)?;
            Ok(crate::models::DueIntegrationWatcher {
                session_id: row.get(0)?,
                project_id: row.get(1)?,
                connector_id: row.get(2)?,
                account_id: row.get(3)?,
                scope_label: row.get(4)?,
                read_only: read_only_int != 0,
                watch_interval_mins: u32::try_from(interval_raw.max(1)).unwrap_or(1),
                digest_summary: row.get(7)?,
                digest_updated_at_ms: row.get(8)?,
            })
        })?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row?);
        }
        Ok(out)
    }

    pub fn touch_integration_thread_checked(
        &self,
        session_id: &str,
        checked_at_ms: i64,
    ) -> Result<bool, StorageError> {
        let conn = self.lock()?;
        let changed = conn.execute(
            "UPDATE session_integration_threads
             SET digest_updated_at_ms = ?2,
                 updated_at_ms = ?2
             WHERE session_id = ?1",
            params![session_id, checked_at_ms],
        )?;
        Ok(changed > 0)
    }
}

fn map_tree_blueprint_row(row: &Row<'_>) -> rusqlite::Result<TreeBlueprint> {
    let ws_raw: String = row.get(5)?;
    let workspace_mode =
        SessionWorkspaceMode::from_db_str(&ws_raw).unwrap_or(SessionWorkspaceMode::Inherit);
    let children_json: String = row.get(11)?;
    let children: Vec<BlueprintChildSpec> =
        serde_json::from_str(&children_json).unwrap_or_default();
    Ok(TreeBlueprint {
        id: row.get(0)?,
        name: row.get(1)?,
        description: row.get(2)?,
        agent_name: row.get(3)?,
        system_prompt_override: row.get(4)?,
        workspace_mode,
        model_provider: row.get(6)?,
        model_id: row.get(7)?,
        credential_kind: row.get(8)?,
        credential_id: row.get(9)?,
        reasoning_effort: row.get(10)?,
        children,
        created_at_ms: row.get(12)?,
        updated_at_ms: row.get(13)?,
    })
}

fn sanitize_scope_label(raw: &str) -> String {
    let single_line: String = raw
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .chars()
        .take(MAX_SCOPE_LABEL_CHARS)
        .collect();
    redact_text(&single_line).text
}

fn sanitize_digest_summary(raw: &str) -> String {
    let single_line: String = raw
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .chars()
        .take(MAX_DIGEST_SUMMARY_CHARS)
        .collect();
    redact_text(&single_line).text
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::{IntegrationThreadKind, GENERAL_PROJECT_ID};

    #[test]
    fn connector_accounts_bindings_links_cursors_and_dedupe_roundtrip() {
        let db = Database::open_in_memory().unwrap();

        let account = db
            .create_connector_account(CreateConnectorAccountInput {
                id: None,
                connector_id: "linear".to_string(),
                label: "Work Linear".to_string(),
                auth_kind: "mcp-oauth".to_string(),
                secret_id: "conn-linear-1".to_string(),
                masked_hint: Some("OAuth".to_string()),
                external_identity_json: r#"{"workspace":"Seriora"}"#.to_string(),
                config_json: r#"{"mcpUrl":"https://mcp.linear.app/mcp"}"#.to_string(),
                enabled: true,
                status: "connected".to_string(),
            })
            .unwrap();
        assert_eq!(db.list_connector_accounts().unwrap().len(), 1);

        let binding = db
            .upsert_connector_binding(UpsertConnectorBindingInput {
                id: None,
                account_id: account.id.clone(),
                project_id: GENERAL_PROJECT_ID.to_string(),
                kind: ConnectorBindingKind::Tools,
                enabled: true,
                external_scope_json: "{}".to_string(),
                routing_policy_json: "{}".to_string(),
            })
            .unwrap();
        assert_eq!(binding.kind, ConnectorBindingKind::Tools);

        // Second upsert for same (account, project, kind) updates in place.
        let updated_binding = db
            .upsert_connector_binding(UpsertConnectorBindingInput {
                id: None,
                account_id: account.id.clone(),
                project_id: GENERAL_PROJECT_ID.to_string(),
                kind: ConnectorBindingKind::Tools,
                enabled: false,
                external_scope_json: r#"{"readOnly":true}"#.to_string(),
                routing_policy_json: "{}".to_string(),
            })
            .unwrap();
        assert_eq!(updated_binding.id, binding.id);
        assert!(!updated_binding.enabled);

        let session = db
            .create_session(crate::models::CreateSessionInput {
                project_id: GENERAL_PROJECT_ID.to_string(),
                title: Some("Bridged Chat".to_string()),
            })
            .unwrap();
        let link = db
            .upsert_connector_session_link(UpsertConnectorSessionLinkInput {
                account_id: account.id.clone(),
                external_chat_id: "chat-42".to_string(),
                external_thread_id: "thread-1".to_string(),
                binding_id: binding.id.clone(),
                session_id: session.id.clone(),
                last_inbound_msg_id: Some("m-1".to_string()),
                last_outbound_msg_id: None,
            })
            .unwrap();
        assert_eq!(link.session_id, session.id);
        assert_eq!(
            db.get_connector_session_link_by_session(&session.id)
                .unwrap()
                .unwrap()
                .external_chat_id,
            "chat-42"
        );

        db.set_connector_cursor(&account.id, "update_id", "9001")
            .unwrap();
        assert_eq!(
            db.get_connector_cursor(&account.id, "update_id")
                .unwrap()
                .as_deref(),
            Some("9001")
        );

        assert!(db
            .record_connector_event_if_new(&account.id, "evt-1", 60_000)
            .unwrap());
        assert!(!db
            .record_connector_event_if_new(&account.id, "evt-1", 60_000)
            .unwrap());

        // Cascade delete cleans up bindings, links, cursors, and dedupe rows.
        assert!(db.delete_connector_account(&account.id).unwrap());
        assert!(db.list_connector_bindings().unwrap().is_empty());
        assert!(db.list_connector_session_links().unwrap().is_empty());
        assert!(db
            .get_connector_cursor(&account.id, "update_id")
            .unwrap()
            .is_none());
    }

    #[test]
    fn integration_thread_crud_digest_unread_and_flattening() {
        let db = Database::open_in_memory().unwrap();
        let account = db
            .create_connector_account(CreateConnectorAccountInput {
                id: None,
                connector_id: "linear".to_string(),
                label: "Work Linear".to_string(),
                auth_kind: "mcp-oauth".to_string(),
                secret_id: "conn-linear-it".to_string(),
                masked_hint: Some("OAuth".to_string()),
                external_identity_json: "{}".to_string(),
                config_json: "{}".to_string(),
                enabled: true,
                status: "connected".to_string(),
            })
            .unwrap();

        let parent = db
            .create_session(crate::models::CreateSessionInput {
                project_id: GENERAL_PROJECT_ID.to_string(),
                title: Some("Release v0.7".to_string()),
            })
            .unwrap();

        let child = db
            .create_integration_thread_session(CreateIntegrationThreadInput {
                project_id: GENERAL_PROJECT_ID.to_string(),
                parent_session_id: Some(parent.id.clone()),
                title: None,
                connector_id: "linear".to_string(),
                account_id: Some(account.id.clone()),
                kind: IntegrationThreadKind::McpThread,
                scope_label: "Sprint 14".to_string(),
                scoped_tools_only: true,
                read_only: false,
                watch_interval_mins: Some(15),
                model_provider: None,
                model_id: None,
                credential_kind: None,
                credential_id: None,
                reasoning_effort: None,
            })
            .unwrap();

        assert_eq!(child.parent_session_id.as_deref(), Some(parent.id.as_str()));
        assert_eq!(child.title, "Sprint 14");
        let meta = child.integration_thread.as_ref().unwrap();
        assert_eq!(meta.connector_id, "linear");
        assert_eq!(meta.kind, IntegrationThreadKind::McpThread);
        assert!(meta.scoped_tools_only);
        assert_eq!(meta.watch_interval_mins, Some(15));
        assert_eq!(meta.unread_count, 0);

        // Creating an integration thread targeting a child flattens to root parent.
        let flattened = db
            .create_integration_thread_session(CreateIntegrationThreadInput {
                project_id: GENERAL_PROJECT_ID.to_string(),
                parent_session_id: Some(child.id.clone()),
                title: None,
                connector_id: "github".to_string(),
                account_id: None,
                kind: IntegrationThreadKind::McpThread,
                scope_label: "PR #188".to_string(),
                scoped_tools_only: true,
                read_only: true,
                watch_interval_mins: None,
                model_provider: None,
                model_id: None,
                credential_kind: None,
                credential_id: None,
                reasoning_effort: None,
            })
            .unwrap();
        assert_eq!(
            flattened.parent_session_id.as_deref(),
            Some(parent.id.as_str())
        );

        // Digest updates + unread count + mark read.
        assert!(db
            .update_integration_thread_digest(&child.id, "1 blocker left: SER-149", true)
            .unwrap());
        let children = db.list_child_integration_threads(&parent.id).unwrap();
        assert_eq!(children.len(), 2);
        let reloaded = db.get_session(&child.id).unwrap().unwrap();
        let reloaded_meta = reloaded.integration_thread.unwrap();
        assert_eq!(reloaded_meta.digest_summary, "1 blocker left: SER-149");
        assert_eq!(reloaded_meta.unread_count, 1);

        let cleared = db.mark_integration_thread_read(&child.id).unwrap();
        assert_eq!(cleared.integration_thread.unwrap().unread_count, 0);

        // Update toggles.
        let updated = db
            .update_integration_thread(
                &child.id,
                UpdateIntegrationThreadInput {
                    scope_label: Some("Sprint 15".to_string()),
                    scoped_tools_only: Some(false),
                    read_only: Some(true),
                    watch_interval_mins: Some(None),
                },
            )
            .unwrap();
        assert_eq!(updated.title, "Sprint 15");
        let u_meta = updated.integration_thread.unwrap();
        assert!(!u_meta.scoped_tools_only);
        assert!(u_meta.read_only);
        assert_eq!(u_meta.watch_interval_mins, None);

        // Deleting connector account preserves session transcript and sets account_id NULL.
        assert!(db.delete_connector_account(&account.id).unwrap());
        let after_del = db.get_session(&child.id).unwrap().unwrap();
        assert!(after_del.integration_thread.unwrap().account_id.is_none());
    }

    #[test]
    fn integration_threads_inherit_parent_route_and_allow_explicit_override() {
        let db = Database::open_in_memory().unwrap();
        let parent = db
            .create_session(crate::models::CreateSessionInput {
                project_id: GENERAL_PROJECT_ID.to_string(),
                title: Some("Parent Sub Chat".to_string()),
            })
            .unwrap();
        db.update_session_route_with_credential(
            &parent.id,
            "openai-codex",
            "gpt-5.4",
            "subscription",
            Some("sub-work"),
            Some("high"),
        )
        .unwrap();

        let inherited = db
            .create_integration_thread_session(CreateIntegrationThreadInput {
                project_id: GENERAL_PROJECT_ID.to_string(),
                parent_session_id: Some(parent.id.clone()),
                title: None,
                connector_id: "slack".to_string(),
                account_id: None,
                kind: IntegrationThreadKind::Bridge,
                scope_label: "#dev-alerts".to_string(),
                scoped_tools_only: false,
                read_only: false,
                watch_interval_mins: None,
                model_provider: None,
                model_id: None,
                credential_kind: None,
                credential_id: None,
                reasoning_effort: None,
            })
            .unwrap();
        assert_eq!(inherited.model_provider.as_deref(), Some("openai-codex"));
        assert_eq!(inherited.model_id.as_deref(), Some("gpt-5.4"));
        assert_eq!(inherited.credential_kind.as_deref(), Some("subscription"));
        assert_eq!(inherited.credential_id.as_deref(), Some("sub-work"));
        assert_eq!(inherited.reasoning_effort.as_deref(), Some("high"));

        let overridden = db
            .create_integration_thread_session(CreateIntegrationThreadInput {
                project_id: GENERAL_PROJECT_ID.to_string(),
                parent_session_id: Some(parent.id.clone()),
                title: None,
                connector_id: "linear".to_string(),
                account_id: None,
                kind: IntegrationThreadKind::McpThread,
                scope_label: "Sprint 15".to_string(),
                scoped_tools_only: true,
                read_only: false,
                watch_interval_mins: None,
                model_provider: Some("grok-web".to_string()),
                model_id: Some("grok-4".to_string()),
                credential_kind: Some("subscription".to_string()),
                credential_id: Some("sub-grok-personal".to_string()),
                reasoning_effort: Some("medium".to_string()),
            })
            .unwrap();
        assert_eq!(overridden.model_provider.as_deref(), Some("grok-web"));
        assert_eq!(overridden.model_id.as_deref(), Some("grok-4"));
        assert_eq!(overridden.credential_kind.as_deref(), Some("subscription"));
        assert_eq!(
            overridden.credential_id.as_deref(),
            Some("sub-grok-personal")
        );
        assert_eq!(overridden.reasoning_effort.as_deref(), Some("medium"));
    }
}
