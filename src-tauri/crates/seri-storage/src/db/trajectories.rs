use std::collections::{HashMap, HashSet};

use rusqlite::{params, OptionalExtension, Row};
use serde_json::Value;
use uuid::Uuid;

use crate::error::StorageError;
use crate::models::{
    NewPolicyVersionInput, NewTrajectoryEventInput, PolicyVersionRecord, PolicyWindowAggregate,
    SessionRegressionSummaryRow, TrajectoryCompactionRecord, TrajectoryEventRecord,
    TrajectoryStats, TrajectoryTierCount, UncompactedSessionCandidate,
    UpsertTrajectoryCompactionInput,
};
use crate::redact::{redact_text, redact_value_in_place};

use super::{now_ms, Database};

struct PreparedTrajectoryEvent {
    v: i64,
    session_id: String,
    project_id: String,
    kind: String,
    actor: String,
    provider_id: Option<String>,
    model_id: Option<String>,
    model_tier: Option<String>,
    credential_kind: Option<String>,
    payload_json: String,
    created_at_ms: i64,
}

fn prepare_trajectory_event(
    input: &NewTrajectoryEventInput,
) -> Result<PreparedTrajectoryEvent, StorageError> {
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

    let mut parsed_payload: Value = serde_json::from_str(&input.payload_json)
        .unwrap_or_else(|_| Value::String(input.payload_json.clone()));
    redact_value_in_place(&mut parsed_payload, &HashSet::new());
    let payload_json = serde_json::to_string(&parsed_payload)?;
    let created_at_ms = input.created_at_ms.unwrap_or_else(now_ms);
    let v = i64::from(input.v.max(1));

    Ok(PreparedTrajectoryEvent {
        v,
        session_id: session_id.to_string(),
        project_id: project_id.to_string(),
        kind: kind.to_string(),
        actor,
        provider_id: input.provider_id.clone(),
        model_id: input.model_id.clone(),
        model_tier: input.model_tier.clone(),
        credential_kind: input.credential_kind.clone(),
        payload_json,
        created_at_ms,
    })
}

impl Database {
    pub fn insert_trajectory_event(
        &self,
        input: NewTrajectoryEventInput,
    ) -> Result<TrajectoryEventRecord, StorageError> {
        let prepared = prepare_trajectory_event(&input)?;

        let mut conn = self.lock()?;
        let tx = conn.transaction()?;
        let next_seq: i64 = tx
            .prepare_cached(
                "SELECT COALESCE(MAX(seq), 0) + 1 FROM trajectory_events WHERE session_id = ?1",
            )?
            .query_row(params![prepared.session_id], |row| row.get(0))?;

        tx.prepare_cached(
            "INSERT INTO trajectory_events (
                v, session_id, project_id, seq, kind, actor,
                provider_id, model_id, model_tier, credential_kind,
                payload_json, created_at_ms
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)",
        )?
        .execute(params![
            prepared.v,
            prepared.session_id,
            prepared.project_id,
            next_seq,
            prepared.kind,
            prepared.actor,
            prepared.provider_id,
            prepared.model_id,
            prepared.model_tier,
            prepared.credential_kind,
            prepared.payload_json,
            prepared.created_at_ms,
        ])?;
        let id = tx.last_insert_rowid();
        let record = tx
            .prepare_cached(
                "SELECT id, v, session_id, project_id, seq, kind, actor,
                        provider_id, model_id, model_tier, credential_kind,
                        payload_json, created_at_ms
                 FROM trajectory_events
                 WHERE id = ?1",
            )?
            .query_row(params![id], row_to_trajectory_event)?;
        tx.commit()?;
        Ok(record)
    }

    pub fn insert_trajectory_events_batch(
        &self,
        inputs: &[NewTrajectoryEventInput],
    ) -> Result<usize, StorageError> {
        if inputs.is_empty() {
            return Ok(0);
        }

        // Validate and redact every payload off-lock before acquiring the SQLite writer mutex.
        let mut prepared = Vec::with_capacity(inputs.len());
        for input in inputs {
            prepared.push(prepare_trajectory_event(input)?);
        }

        let mut conn = self.lock()?;
        let tx = conn.transaction()?;
        let mut seq_by_session: HashMap<String, i64> = HashMap::new();
        {
            let mut max_seq_stmt = tx.prepare_cached(
                "SELECT COALESCE(MAX(seq), 0) FROM trajectory_events WHERE session_id = ?1",
            )?;
            let mut insert_stmt = tx.prepare_cached(
                "INSERT INTO trajectory_events (
                    v, session_id, project_id, seq, kind, actor,
                    provider_id, model_id, model_tier, credential_kind,
                    payload_json, created_at_ms
                 ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)",
            )?;

            for item in &prepared {
                let next_seq = match seq_by_session.get_mut(&item.session_id) {
                    Some(last) => {
                        *last += 1;
                        *last
                    }
                    None => {
                        let current_max: i64 =
                            max_seq_stmt.query_row(params![item.session_id], |row| row.get(0))?;
                        let next = current_max + 1;
                        seq_by_session.insert(item.session_id.clone(), next);
                        next
                    }
                };

                insert_stmt.execute(params![
                    item.v,
                    item.session_id,
                    item.project_id,
                    next_seq,
                    item.kind,
                    item.actor,
                    item.provider_id,
                    item.model_id,
                    item.model_tier,
                    item.credential_kind,
                    item.payload_json,
                    item.created_at_ms,
                ])?;
            }
        }
        tx.commit()?;
        Ok(prepared.len())
    }

    pub fn list_trajectory_events(
        &self,
        session_id: &str,
    ) -> Result<Vec<TrajectoryEventRecord>, StorageError> {
        let conn = self.read_lock()?;
        let mut stmt = conn.prepare_cached(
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

    pub fn list_trajectory_events_for_tier(
        &self,
        model_tier: &str,
        since_ms: Option<i64>,
    ) -> Result<Vec<TrajectoryEventRecord>, StorageError> {
        let conn = self.read_lock()?;
        let mut stmt = conn.prepare_cached(
            "SELECT id, v, session_id, project_id, seq, kind, actor,
                    provider_id, model_id, model_tier, credential_kind,
                    payload_json, created_at_ms
             FROM trajectory_events
             WHERE model_tier = ?1
               AND (?2 IS NULL OR created_at_ms >= ?2)
             ORDER BY created_at_ms ASC, session_id ASC, seq ASC",
        )?;
        let rows = stmt.query_map(
            params![model_tier.trim(), since_ms],
            row_to_trajectory_event,
        )?;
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
        let project_id = project_id.map(str::trim).filter(|s| !s.is_empty());
        let model_tier = model_tier.map(str::trim).filter(|s| !s.is_empty());
        let mut ids = Vec::new();
        if since_ms.is_none() && project_id.is_none() {
            if let Some(tier) = model_tier {
                let mut stmt = conn.prepare_cached(
                    "SELECT session_id
                     FROM trajectory_events
                     WHERE model_tier = ?1
                     GROUP BY session_id
                     ORDER BY MAX(created_at_ms) DESC",
                )?;
                let rows = stmt.query_map(params![tier], |row| row.get::<_, String>(0))?;
                for row in rows {
                    ids.push(row?);
                }
                return Ok(ids);
            }
        }
        let mut stmt = conn.prepare_cached(
            "SELECT session_id
             FROM trajectory_events
             WHERE (?1 IS NULL OR created_at_ms >= ?1)
               AND (?2 IS NULL OR project_id = ?2)
               AND (?3 IS NULL OR model_tier = ?3)
             GROUP BY session_id
             ORDER BY MAX(created_at_ms) DESC",
        )?;
        let rows = stmt.query_map(params![since_ms, project_id, model_tier], |row| {
            row.get::<_, String>(0)
        })?;
        for row in rows {
            ids.push(row?);
        }
        Ok(ids)
    }

    pub fn aggregate_policy_window_metrics(
        &self,
        model_tier: &str,
        start_ms: i64,
        end_ms: Option<i64>,
    ) -> Result<PolicyWindowAggregate, StorageError> {
        const SELECT_COLS: &str = "
            SELECT
                COALESCE(SUM(CASE WHEN kind = 'turn_start' THEN 1 ELSE 0 END), 0),
                COALESCE(SUM(CASE WHEN kind = 'tool_call' THEN 1 ELSE 0 END), 0),
                COALESCE(SUM(CASE WHEN kind = 'tool_result' THEN 1 ELSE 0 END), 0),
                COALESCE(SUM(CASE
                    WHEN kind = 'tool_result'
                     AND json_valid(payload_json)
                     AND json_extract(payload_json, '$.result.isError') = 1
                    THEN 1 ELSE 0 END), 0),
                COALESCE(SUM(CASE WHEN kind = 'retry' THEN 1 ELSE 0 END), 0),
                COALESCE(SUM(CASE WHEN kind = 'usage' THEN 1 ELSE 0 END), 0),
                COALESCE(SUM(CASE
                    WHEN kind = 'usage' AND json_valid(payload_json) THEN
                        MAX(0, COALESCE(CAST(json_extract(payload_json, '$.inputTokens') AS INTEGER), 0))
                        + MAX(0, COALESCE(CAST(json_extract(payload_json, '$.outputTokens') AS INTEGER), 0))
                    ELSE 0 END), 0),
                COALESCE(SUM(CASE
                    WHEN kind = 'done' AND json_valid(payload_json) THEN
                        MAX(0, COALESCE(CAST(json_extract(payload_json, '$.inputTokens') AS INTEGER), 0))
                        + MAX(0, COALESCE(CAST(json_extract(payload_json, '$.outputTokens') AS INTEGER), 0))
                    ELSE 0 END), 0)
            FROM trajectory_events";

        let conn = self.read_lock()?;
        let tier = model_tier.trim();
        let map_agg = |row: &Row<'_>| -> rusqlite::Result<PolicyWindowAggregate> {
            Ok(PolicyWindowAggregate {
                turn_count: u32::try_from(row.get::<_, i64>(0)?.max(0)).unwrap_or(u32::MAX),
                tool_call_count: u32::try_from(row.get::<_, i64>(1)?.max(0)).unwrap_or(u32::MAX),
                tool_result_count: u32::try_from(row.get::<_, i64>(2)?.max(0)).unwrap_or(u32::MAX),
                tool_error_count: u32::try_from(row.get::<_, i64>(3)?.max(0)).unwrap_or(u32::MAX),
                retry_count: u32::try_from(row.get::<_, i64>(4)?.max(0)).unwrap_or(u32::MAX),
                usage_event_count: u32::try_from(row.get::<_, i64>(5)?.max(0)).unwrap_or(u32::MAX),
                usage_tokens: u64::try_from(row.get::<_, i64>(6)?.max(0)).unwrap_or(0),
                done_tokens: u64::try_from(row.get::<_, i64>(7)?.max(0)).unwrap_or(0),
            })
        };

        let agg = match end_ms {
            Some(end) => {
                let sql = format!(
                    "{SELECT_COLS}
                     WHERE model_tier = ?1
                       AND actor = 'parent'
                       AND created_at_ms >= ?2
                       AND created_at_ms < ?3"
                );
                conn.prepare_cached(&sql)?
                    .query_row(params![tier, start_ms, end], map_agg)?
            }
            None => {
                let sql = format!(
                    "{SELECT_COLS}
                     WHERE model_tier = ?1
                       AND actor = 'parent'
                       AND created_at_ms >= ?2"
                );
                conn.prepare_cached(&sql)?
                    .query_row(params![tier, start_ms], map_agg)?
            }
        };
        Ok(agg)
    }

    pub fn list_session_regression_summaries(
        &self,
        session_ids: &[String],
    ) -> Result<Vec<SessionRegressionSummaryRow>, StorageError> {
        if session_ids.is_empty() {
            return Ok(Vec::new());
        }
        let conn = self.read_lock()?;
        let mut out = Vec::with_capacity(session_ids.len());
        for chunk in session_ids.chunks(500) {
            let placeholders = (1..=chunk.len())
                .map(|idx| format!("?{idx}"))
                .collect::<Vec<_>>()
                .join(", ");
            let sql = format!(
                "SELECT te.session_id,
                        COALESCE((
                            SELECT te2.created_at_ms
                            FROM trajectory_events te2
                            WHERE te2.session_id = te.session_id
                            ORDER BY te2.seq ASC
                            LIMIT 1
                        ), 0) AS first_event_ms,
                        MAX(te.seq) AS max_seq,
                        GROUP_CONCAT(DISTINCT CASE WHEN te.actor = 'parent' THEN te.model_tier END) AS parent_tiers,
                        COALESCE(SUM(CASE
                            WHEN te.kind = 'checkpoint'
                             AND json_valid(te.payload_json)
                             AND json_extract(te.payload_json, '$.op') IN ('restore', 'undo', 'undo-to-message')
                            THEN 1 ELSE 0 END), 0) AS checkpoint_reverts,
                        COALESCE(SUM(CASE
                            WHEN te.kind = 'done'
                             AND json_valid(te.payload_json)
                             AND json_extract(te.payload_json, '$.reason') = 'aborted'
                            THEN 1 ELSE 0 END), 0) AS user_aborts,
                        COALESCE(SUM(CASE WHEN te.kind = 'denial' THEN 1 ELSE 0 END), 0) AS permission_denials,
                        COALESCE(SUM(CASE
                            WHEN te.kind = 'tool_result'
                             AND json_valid(te.payload_json)
                             AND json_extract(te.payload_json, '$.result.isError') = 1
                            THEN 1 ELSE 0 END), 0) AS tool_error_count,
                        tc.last_event_seq,
                        tc.metrics_json
                 FROM trajectory_events te
                 LEFT JOIN trajectory_compactions tc ON tc.session_id = te.session_id
                 WHERE te.session_id IN ({placeholders})
                 GROUP BY te.session_id"
            );
            let mut stmt = conn.prepare_cached(&sql)?;
            let params_iter = rusqlite::params_from_iter(chunk.iter().map(String::as_str));
            let rows = stmt.query_map(params_iter, |row| {
                let raw_tiers: Option<String> = row.get(3)?;
                let parent_tiers = raw_tiers
                    .map(|s| {
                        s.split(',')
                            .map(str::trim)
                            .filter(|t| !t.is_empty())
                            .map(ToOwned::to_owned)
                            .collect()
                    })
                    .unwrap_or_default();
                let compaction_seq: Option<i64> = row.get(8)?;
                Ok(SessionRegressionSummaryRow {
                    session_id: row.get(0)?,
                    first_event_ms: row.get(1)?,
                    max_event_seq: u32::try_from(row.get::<_, i64>(2)?.max(0)).unwrap_or(u32::MAX),
                    parent_tiers,
                    checkpoint_reverts: u32::try_from(row.get::<_, i64>(4)?.max(0))
                        .unwrap_or(u32::MAX),
                    user_aborts: u32::try_from(row.get::<_, i64>(5)?.max(0)).unwrap_or(u32::MAX),
                    permission_denials: u32::try_from(row.get::<_, i64>(6)?.max(0))
                        .unwrap_or(u32::MAX),
                    tool_error_count: u32::try_from(row.get::<_, i64>(7)?.max(0))
                        .unwrap_or(u32::MAX),
                    compaction_last_event_seq: compaction_seq
                        .map(|v| u32::try_from(v.max(0)).unwrap_or(u32::MAX)),
                    compaction_metrics_json: row.get(9)?,
                })
            })?;
            for row in rows {
                out.push(row?);
            }
        }
        Ok(out)
    }

    pub fn list_session_tool_result_outcomes(
        &self,
        session_ids: &[String],
    ) -> Result<Vec<(String, String, bool)>, StorageError> {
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
                "SELECT session_id,
                        CASE
                            WHEN json_valid(payload_json)
                            THEN COALESCE(CAST(json_extract(payload_json, '$.name') AS TEXT), 'unknown')
                            ELSE 'unknown'
                        END,
                        CASE
                            WHEN json_valid(payload_json)
                             AND json_extract(payload_json, '$.result.isError') = 1
                            THEN 1 ELSE 0
                        END
                 FROM trajectory_events
                 WHERE session_id IN ({placeholders})
                   AND kind = 'tool_result'
                 ORDER BY session_id ASC, seq ASC"
            );
            let mut stmt = conn.prepare_cached(&sql)?;
            let params_iter = rusqlite::params_from_iter(chunk.iter().map(String::as_str));
            let rows = stmt.query_map(params_iter, |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, i64>(2)? != 0,
                ))
            })?;
            for row in rows {
                out.push(row?);
            }
        }
        Ok(out)
    }

    pub fn list_session_parent_tiers(
        &self,
        session_ids: &[String],
    ) -> Result<HashMap<String, Vec<String>>, StorageError> {
        if session_ids.is_empty() {
            return Ok(HashMap::new());
        }
        let conn = self.read_lock()?;
        let mut by_session: HashMap<String, Vec<String>> =
            HashMap::with_capacity(session_ids.len());
        for chunk in session_ids.chunks(500) {
            let placeholders = (1..=chunk.len())
                .map(|idx| format!("?{idx}"))
                .collect::<Vec<_>>()
                .join(", ");
            let sql = format!(
                "SELECT session_id, model_tier
                 FROM trajectory_events
                 WHERE session_id IN ({placeholders})
                   AND actor = 'parent'
                   AND model_tier IS NOT NULL
                 GROUP BY session_id, model_tier"
            );
            let mut stmt = conn.prepare_cached(&sql)?;
            let params_iter = rusqlite::params_from_iter(chunk.iter().map(String::as_str));
            let rows = stmt.query_map(params_iter, |row| {
                Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
            })?;
            for row in rows {
                let (sid, tier) = row?;
                by_session.entry(sid).or_default().push(tier);
            }
        }
        Ok(by_session)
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

        let mut parsed_narrative: Value = serde_json::from_str(&input.narrative_json)
            .unwrap_or_else(|_| Value::String(input.narrative_json.clone()));
        redact_value_in_place(&mut parsed_narrative, &HashSet::new());
        let narrative_json = serde_json::to_string(&parsed_narrative)?;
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
        let mut results = Vec::new();
        match allowed_tiers {
            None => {
                let mut stmt = conn.prepare_cached(
                    "SELECT session_id, project_id, schema_version, last_event_seq,
                            primary_model_id, primary_provider_id, effective_tier, tier_mixed,
                            metrics_json, narrative_json, created_at_ms, updated_at_ms
                     FROM trajectory_compactions
                     ORDER BY updated_at_ms DESC
                     LIMIT ?1",
                )?;
                let rows = stmt.query_map(params![capped], row_to_trajectory_compaction)?;
                for row in rows {
                    results.push(row?);
                }
            }
            Some([]) => {}
            Some(tiers) => {
                let placeholders = (1..=tiers.len())
                    .map(|idx| format!("?{idx}"))
                    .collect::<Vec<_>>()
                    .join(", ");
                let limit_param = tiers.len() + 1;
                let sql = format!(
                    "SELECT session_id, project_id, schema_version, last_event_seq,
                            primary_model_id, primary_provider_id, effective_tier, tier_mixed,
                            metrics_json, narrative_json, created_at_ms, updated_at_ms
                     FROM trajectory_compactions
                     WHERE effective_tier IN ({placeholders})
                     ORDER BY updated_at_ms DESC
                     LIMIT ?{limit_param}"
                );
                let mut stmt = conn.prepare_cached(&sql)?;
                let mut bound: Vec<rusqlite::types::Value> = tiers
                    .iter()
                    .map(|t| rusqlite::types::Value::Text((*t).to_string()))
                    .collect();
                bound.push(rusqlite::types::Value::Integer(capped));
                let rows = stmt.query_map(
                    rusqlite::params_from_iter(bound),
                    row_to_trajectory_compaction,
                )?;
                for row in rows {
                    results.push(row?);
                }
            }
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
        let map_row = |row: &Row<'_>| -> rusqlite::Result<UncompactedSessionCandidate> {
            let latest_seq: i64 = row.get(2)?;
            Ok(UncompactedSessionCandidate {
                session_id: row.get(0)?,
                project_id: row.get(1)?,
                latest_event_seq: u32::try_from(latest_seq.max(0)).unwrap_or(u32::MAX),
                latest_event_ms: row.get(3)?,
            })
        };
        let mut out = Vec::new();
        match since_ms {
            Some(since) => {
                let mut stmt = conn.prepare_cached(
                    "SELECT te.session_id,
                            MIN(te.project_id) AS project_id,
                            MAX(te.seq) AS latest_seq,
                            MAX(te.created_at_ms) AS latest_ms
                     FROM trajectory_events te
                     LEFT JOIN trajectory_compactions tc ON tc.session_id = te.session_id
                     WHERE te.created_at_ms >= ?1
                     GROUP BY te.session_id
                     HAVING tc.session_id IS NULL OR MAX(te.seq) > tc.last_event_seq
                     ORDER BY latest_ms DESC
                     LIMIT ?2",
                )?;
                let rows = stmt.query_map(params![since, capped], map_row)?;
                for row in rows {
                    out.push(row?);
                }
            }
            None => {
                let mut stmt = conn.prepare_cached(
                    "SELECT te.session_id,
                            MIN(te.project_id) AS project_id,
                            MAX(te.seq) AS latest_seq,
                            MAX(te.created_at_ms) AS latest_ms
                     FROM trajectory_events te
                     LEFT JOIN trajectory_compactions tc ON tc.session_id = te.session_id
                     GROUP BY te.session_id
                     HAVING tc.session_id IS NULL OR MAX(te.seq) > tc.last_event_seq
                     ORDER BY latest_ms DESC
                     LIMIT ?1",
                )?;
                let rows = stmt.query_map(params![capped], map_row)?;
                for row in rows {
                    out.push(row?);
                }
            }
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
        let mut stmt = conn.prepare_cached(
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::{CreateProjectInput, CreateSessionInput};

    fn sample_event(
        session_id: &str,
        project_id: &str,
        kind: &str,
        payload_json: &str,
        created_at_ms: i64,
    ) -> NewTrajectoryEventInput {
        NewTrajectoryEventInput {
            v: 1,
            session_id: session_id.to_string(),
            project_id: project_id.to_string(),
            kind: kind.to_string(),
            actor: "parent".to_string(),
            provider_id: Some("openrouter".to_string()),
            model_id: Some("anthropic/claude-opus-4-6".to_string()),
            model_tier: Some("frontier".to_string()),
            credential_kind: Some("api-key".to_string()),
            payload_json: payload_json.to_string(),
            created_at_ms: Some(created_at_ms),
        }
    }

    #[test]
    fn insert_trajectory_events_batch_assigns_monotonic_seqs_and_redacts_secrets() {
        let db = Database::open_in_memory().unwrap();
        let proj = db
            .create_project(CreateProjectInput {
                name: "BatchProj".to_string(),
                roots: Vec::new(),
            })
            .unwrap();
        let s1 = db
            .create_session(CreateSessionInput {
                project_id: proj.id.clone(),
                title: Some("S1".to_string()),
            })
            .unwrap();
        let s2 = db
            .create_session(CreateSessionInput {
                project_id: proj.id.clone(),
                title: Some("S2".to_string()),
            })
            .unwrap();

        assert_eq!(db.insert_trajectory_events_batch(&[]).unwrap(), 0);

        // Seed 1 event in s1 via single insert to verify batch continues from existing MAX(seq).
        db.insert_trajectory_event(sample_event(&s1.id, &proj.id, "turn_start", "{}", 1_000))
            .unwrap();

        let secret = "ghp_1234567890abcdefghijklmnopWXYZ";
        let batch = vec![
            sample_event(
                &s1.id,
                &proj.id,
                "tool_call",
                &format!(r#"{{"cmd":"echo {secret}"}}"#),
                1_001,
            ),
            sample_event(&s2.id, &proj.id, "turn_start", "{}", 1_002),
            sample_event(
                &s1.id,
                &proj.id,
                "done",
                r#"{"reason":"no-tool-call"}"#,
                1_003,
            ),
            sample_event(
                &s2.id,
                &proj.id,
                "done",
                r#"{"reason":"no-tool-call"}"#,
                1_004,
            ),
        ];

        assert_eq!(db.insert_trajectory_events_batch(&batch).unwrap(), 4);

        let s1_events = db.list_trajectory_events(&s1.id).unwrap();
        assert_eq!(s1_events.len(), 3);
        assert_eq!(
            s1_events.iter().map(|e| e.seq).collect::<Vec<_>>(),
            vec![1, 2, 3]
        );
        assert_eq!(
            s1_events
                .iter()
                .map(|e| e.kind.as_str())
                .collect::<Vec<_>>(),
            vec!["turn_start", "tool_call", "done"]
        );
        assert!(
            !s1_events[1].payload_json.contains(secret),
            "batch insert must redact secrets before storage"
        );

        let s2_events = db.list_trajectory_events(&s2.id).unwrap();
        assert_eq!(s2_events.len(), 2);
        assert_eq!(
            s2_events.iter().map(|e| e.seq).collect::<Vec<_>>(),
            vec![1, 2]
        );
    }

    #[test]
    fn insert_trajectory_events_batch_rejects_invalid_input_atomically() {
        let db = Database::open_in_memory().unwrap();
        let proj = db
            .create_project(CreateProjectInput {
                name: "BatchInvalid".to_string(),
                roots: Vec::new(),
            })
            .unwrap();
        let s1 = db
            .create_session(CreateSessionInput {
                project_id: proj.id.clone(),
                title: Some("S1".to_string()),
            })
            .unwrap();

        let batch = vec![
            sample_event(&s1.id, &proj.id, "turn_start", "{}", 2_000),
            sample_event("", &proj.id, "done", "{}", 2_001),
        ];
        assert!(matches!(
            db.insert_trajectory_events_batch(&batch),
            Err(StorageError::InvalidInput(_))
        ));
        assert!(db.list_trajectory_events(&s1.id).unwrap().is_empty());
    }
}
