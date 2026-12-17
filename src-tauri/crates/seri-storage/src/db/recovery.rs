use rusqlite::{params, OptionalExtension};

use crate::error::StorageError;
use crate::models::{ActiveTurnRecord, ActiveTurnStatus, UpsertActiveTurnInput};
use crate::redact::redact_text;

use super::{now_ms, Database};

const MAX_PROMPT_SUMMARY_CHARS: usize = 240;

fn sanitize_prompt_summary(raw: &str) -> String {
    let collapsed = raw.split_whitespace().collect::<Vec<_>>().join(" ");
    let redacted = redact_text(&collapsed).text;
    if redacted.chars().count() <= MAX_PROMPT_SUMMARY_CHARS {
        return redacted;
    }
    let truncated: String = redacted
        .chars()
        .take(MAX_PROMPT_SUMMARY_CHARS.saturating_sub(1))
        .collect();
    format!("{truncated}…")
}

fn map_active_turn_row(row: &rusqlite::Row<'_>) -> Result<ActiveTurnRecord, rusqlite::Error> {
    let status_raw: String = row.get(14)?;
    let status = ActiveTurnStatus::from_db(&status_raw).map_err(|err| {
        rusqlite::Error::FromSqlConversionFailure(
            14,
            rusqlite::types::Type::Text,
            Box::new(std::io::Error::new(std::io::ErrorKind::InvalidData, err)),
        )
    })?;
    let plan_mode_int: i64 = row.get(8)?;
    let context_window: Option<i64> = row.get(9)?;
    let max_duration_secs: Option<i64> = row.get(10)?;
    let last_tool_mutating_int: i64 = row.get(13)?;

    Ok(ActiveTurnRecord {
        session_id: row.get(0)?,
        project_id: row.get(1)?,
        provider_id: row.get(2)?,
        model_id: row.get(3)?,
        credential_kind: row.get(4)?,
        credential_id: row.get(5)?,
        reasoning_effort: row.get(6)?,
        speed_mode: row.get(7)?,
        plan_mode: plan_mode_int != 0,
        context_window: context_window.and_then(|v| u32::try_from(v).ok()),
        max_duration_secs: max_duration_secs.and_then(|v| u32::try_from(v).ok()),
        prompt_summary: row.get(11)?,
        last_tool_name: row.get(12)?,
        last_tool_mutating: last_tool_mutating_int != 0,
        status,
        started_at_ms: row.get(15)?,
        updated_at_ms: row.get(16)?,
    })
}

const SELECT_ACTIVE_TURN_COLUMNS: &str = "
    session_id,
    project_id,
    provider_id,
    model_id,
    credential_kind,
    credential_id,
    reasoning_effort,
    speed_mode,
    plan_mode,
    context_window,
    max_duration_secs,
    prompt_summary,
    last_tool_name,
    last_tool_mutating,
    status,
    started_at_ms,
    updated_at_ms
";

impl Database {
    pub fn upsert_active_turn(
        &self,
        input: &UpsertActiveTurnInput,
    ) -> Result<ActiveTurnRecord, StorageError> {
        let now = now_ms();
        let prompt_summary = sanitize_prompt_summary(&input.prompt_summary);
        let conn = self.lock()?;
        conn.prepare_cached(
            "INSERT INTO active_turns (
                session_id, project_id, provider_id, model_id, credential_kind, credential_id,
                reasoning_effort, speed_mode, plan_mode, context_window, max_duration_secs,
                prompt_summary, last_tool_name, last_tool_mutating, status, started_at_ms, updated_at_ms
             ) VALUES (
                ?1, ?2, ?3, ?4, ?5, ?6,
                ?7, ?8, ?9, ?10, ?11,
                ?12, NULL, 0, ?13, ?14, ?14
             )
             ON CONFLICT(session_id) DO UPDATE SET
                project_id = excluded.project_id,
                provider_id = excluded.provider_id,
                model_id = excluded.model_id,
                credential_kind = excluded.credential_kind,
                credential_id = excluded.credential_id,
                reasoning_effort = excluded.reasoning_effort,
                speed_mode = excluded.speed_mode,
                plan_mode = excluded.plan_mode,
                context_window = excluded.context_window,
                max_duration_secs = excluded.max_duration_secs,
                prompt_summary = excluded.prompt_summary,
                last_tool_name = NULL,
                last_tool_mutating = 0,
                status = excluded.status,
                updated_at_ms = excluded.updated_at_ms",
        )?
        .execute(params![
            input.session_id,
            input.project_id,
            input.provider_id,
            input.model_id,
            input.credential_kind,
            input.credential_id,
            input.reasoning_effort,
            input.speed_mode,
            if input.plan_mode { 1i64 } else { 0i64 },
            input.context_window.map(i64::from),
            input.max_duration_secs.map(i64::from),
            prompt_summary,
            input.status.as_str(),
            now,
        ])?;

        let sql =
            format!("SELECT {SELECT_ACTIVE_TURN_COLUMNS} FROM active_turns WHERE session_id = ?1");
        let row = conn
            .prepare_cached(&sql)?
            .query_row(params![input.session_id], map_active_turn_row)
            .map_err(StorageError::from);
        row
    }

    pub fn record_active_turn_tool(
        &self,
        session_id: &str,
        tool_name: &str,
        mutating_in_flight: bool,
    ) -> Result<(), StorageError> {
        let now = now_ms();
        let conn = self.lock()?;
        conn.prepare_cached(
            "UPDATE active_turns
             SET last_tool_name = ?1,
                 last_tool_mutating = ?2,
                 updated_at_ms = ?3
             WHERE session_id = ?4",
        )?
        .execute(params![
            tool_name,
            if mutating_in_flight { 1i64 } else { 0i64 },
            now,
            session_id,
        ])?;
        Ok(())
    }

    pub fn update_active_turn_status(
        &self,
        session_id: &str,
        status: ActiveTurnStatus,
    ) -> Result<bool, StorageError> {
        let now = now_ms();
        let conn = self.lock()?;
        let updated = conn
            .prepare_cached(
                "UPDATE active_turns
                 SET status = ?1, updated_at_ms = ?2
                 WHERE session_id = ?3",
            )?
            .execute(params![status.as_str(), now, session_id])?;
        Ok(updated > 0)
    }

    pub fn clear_active_turn(&self, session_id: &str) -> Result<bool, StorageError> {
        let conn = self.lock()?;
        let deleted = conn
            .prepare_cached("DELETE FROM active_turns WHERE session_id = ?1")?
            .execute(params![session_id])?;
        Ok(deleted > 0)
    }

    pub fn get_active_turn(
        &self,
        session_id: &str,
    ) -> Result<Option<ActiveTurnRecord>, StorageError> {
        let conn = self.read_lock()?;
        let sql =
            format!("SELECT {SELECT_ACTIVE_TURN_COLUMNS} FROM active_turns WHERE session_id = ?1");
        let row = conn
            .prepare_cached(&sql)?
            .query_row(params![session_id], map_active_turn_row)
            .optional()
            .map_err(StorageError::from);
        row
    }

    pub fn list_active_turns(&self) -> Result<Vec<ActiveTurnRecord>, StorageError> {
        let conn = self.read_lock()?;
        let sql = format!(
            "SELECT {SELECT_ACTIVE_TURN_COLUMNS}
             FROM active_turns
             ORDER BY updated_at_ms DESC"
        );
        let mut stmt = conn.prepare_cached(&sql)?;
        let rows = stmt.query_map([], map_active_turn_row)?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row?);
        }
        Ok(out)
    }
}
