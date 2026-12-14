use rusqlite::{params, Connection, OptionalExtension, Row};
use serde_json::Value;
use uuid::Uuid;

use crate::error::StorageError;
use crate::models::{
    CreatePlanInput, HooksTrustRecord, McpTrustRecord, NewReviewProposalInput, PlanRecord,
    PlanStatus, PluginStateRecord, ReviewProposalKind, ReviewProposalRecord, ReviewProposalStatus,
    UpsertHooksTrustInput, UpsertMcpTrustInput, UpsertPluginStateInput,
};
use crate::redact::redact_text;

use super::projects::{get_project_tx, get_session_tx};
use super::{now_ms, Database};

impl Database {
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
        let conn = self.read_lock()?;
        get_plan_tx(&conn, plan_id)
    }

    pub fn list_session_plans(&self, session_id: &str) -> Result<Vec<PlanRecord>, StorageError> {
        let conn = self.read_lock()?;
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
        let conn = self.read_lock()?;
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
        let conn = self.read_lock()?;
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
        let conn = self.read_lock()?;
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
        let conn = self.read_lock()?;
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
        let conn = self.read_lock()?;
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

    pub fn get_hooks_trust(
        &self,
        project_id: &str,
        dir_path: &str,
    ) -> Result<Option<HooksTrustRecord>, StorageError> {
        let conn = self.read_lock()?;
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
        let conn = self.read_lock()?;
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

fn map_hooks_trust_row(row: &Row<'_>) -> rusqlite::Result<HooksTrustRecord> {
    Ok(HooksTrustRecord {
        project_id: row.get(0)?,
        dir_path: row.get(1)?,
        sha256_manifest_json: row.get(2)?,
        aggregate_sha256: row.get(3)?,
        approved_at_ms: row.get(4)?,
    })
}
