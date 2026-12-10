use std::collections::HashSet;

use rusqlite::{params, OptionalExtension, Row};
use serde_json::Value;
use uuid::Uuid;

use crate::error::StorageError;
use crate::models::{
    NewPolicyVersionInput, NewTrajectoryEventInput, PolicyVersionRecord,
    TrajectoryCompactionRecord, TrajectoryEventRecord, TrajectoryStats, TrajectoryTierCount,
    UncompactedSessionCandidate, UpsertTrajectoryCompactionInput,
};
use crate::redact::{redact_json, redact_text};

use super::{now_ms, Database};

impl Database {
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
        let conn = self.read_lock()?;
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
        let conn = self.read_lock()?;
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
        let conn = self.read_lock()?;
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
        let conn = self.read_lock()?;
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
        let conn = self.read_lock()?;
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
        let conn = self.read_lock()?;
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
        let conn = self.read_lock()?;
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
        let conn = self.read_lock()?;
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
        let conn = self.read_lock()?;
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
        let conn = self.read_lock()?;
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
