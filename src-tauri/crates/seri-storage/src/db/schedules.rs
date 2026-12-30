use rusqlite::{params, Connection, OptionalExtension, Row};
use uuid::Uuid;

use crate::error::StorageError;
use crate::models::{
    CreateScheduleInput, NewScheduleRunInput, ScheduleCadenceKind, SchedulePhase, ScheduleRecord,
    ScheduleRunRecord, ScheduleRunStatus, ScheduleRuntimeState, ScheduleTargetKind,
    UpdateScheduleInput, UpdateScheduleRunInput,
};
use crate::redact::redact_text;

use super::projects::get_project_tx;
use super::{now_ms, Database};

impl Database {
    pub fn list_schedules(
        &self,
        project_id: Option<&str>,
    ) -> Result<Vec<ScheduleRecord>, StorageError> {
        let conn = self.read_lock()?;
        let mut records = Vec::new();
        match project_id {
            Some(pid) => {
                let mut stmt = conn.prepare(
                    "SELECT id, project_id, name, prompt, cadence_kind, cadence_value, timezone,
                            allow_web_tools, retention_days, max_duration_seconds, enabled, phase,
                            next_run_at_ms, last_run_at_ms, consecutive_failures, backoff_until_ms,
                            pause_reason, created_at_ms, updated_at_ms, target_kind, reflex_id,
                            target_session_id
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
                            pause_reason, created_at_ms, updated_at_ms, target_kind, reflex_id,
                            target_session_id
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
        let conn = self.read_lock()?;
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
        let target_kind = input.target_kind;
        let prompt = input.prompt.trim();
        let reflex_id = input
            .reflex_id
            .as_deref()
            .map(str::trim)
            .filter(|v| !v.is_empty())
            .map(str::to_string);
        match target_kind {
            ScheduleTargetKind::Prompt => {
                if prompt.is_empty() {
                    return Err(StorageError::InvalidInput(
                        "schedule prompt must not be empty".to_string(),
                    ));
                }
            }
            ScheduleTargetKind::Reflex => {
                if reflex_id.is_none() {
                    return Err(StorageError::InvalidInput(
                        "schedule reflex_id must not be empty when target_kind is 'reflex'"
                            .to_string(),
                    ));
                }
            }
        }
        let normalized_reflex_id = match target_kind {
            ScheduleTargetKind::Prompt => None,
            ScheduleTargetKind::Reflex => reflex_id,
        };
        let allow_web_tools = match target_kind {
            ScheduleTargetKind::Prompt => input.allow_web_tools,
            ScheduleTargetKind::Reflex => false,
        };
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
        let redacted_prompt = if prompt.is_empty() {
            String::new()
        } else {
            redact_text(prompt).text
        };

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
                 pause_reason, created_at_ms, updated_at_ms, target_kind, reflex_id
             )
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, NULL, 0, NULL, NULL, ?14, ?14, ?15, ?16)",
            params![
                id,
                project_id,
                redacted_name,
                redacted_prompt,
                input.cadence_kind.as_str(),
                cadence_value,
                timezone,
                i64::from(allow_web_tools),
                i64::from(retention_days),
                i64::from(max_duration_seconds),
                i64::from(enabled),
                SchedulePhase::Idle.as_str(),
                input.next_run_at_ms,
                now,
                target_kind.as_str(),
                normalized_reflex_id,
            ],
        )?;

        Ok(ScheduleRecord {
            id,
            project_id: project_id.to_string(),
            name: redacted_name,
            prompt: redacted_prompt,
            target_kind,
            reflex_id: normalized_reflex_id,
            target_session_id: None,
            cadence_kind: input.cadence_kind,
            cadence_value: cadence_value.to_string(),
            timezone,
            allow_web_tools,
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
        let target_kind = input.target_kind.unwrap_or(existing.target_kind);
        let prompt = match input.prompt {
            Some(raw) => {
                let trimmed = raw.trim();
                if trimmed.is_empty() {
                    String::new()
                } else {
                    redact_text(trimmed).text
                }
            }
            None => existing.prompt,
        };
        let reflex_id = match target_kind {
            ScheduleTargetKind::Prompt => None,
            ScheduleTargetKind::Reflex => match input.reflex_id {
                Some(raw) => {
                    let trimmed = raw.trim();
                    if trimmed.is_empty() {
                        None
                    } else {
                        Some(trimmed.to_string())
                    }
                }
                None => existing.reflex_id,
            },
        };
        match target_kind {
            ScheduleTargetKind::Prompt => {
                if prompt.trim().is_empty() {
                    return Err(StorageError::InvalidInput(
                        "schedule prompt must not be empty".to_string(),
                    ));
                }
            }
            ScheduleTargetKind::Reflex => {
                if reflex_id.is_none() {
                    return Err(StorageError::InvalidInput(
                        "schedule reflex_id must not be empty when target_kind is 'reflex'"
                            .to_string(),
                    ));
                }
            }
        }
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
        let allow_web_tools = match target_kind {
            ScheduleTargetKind::Prompt => input.allow_web_tools.unwrap_or(existing.allow_web_tools),
            ScheduleTargetKind::Reflex => false,
        };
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
                 updated_at_ms = ?11,
                 target_kind = ?12,
                 reflex_id = ?13
             WHERE id = ?14",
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
                target_kind.as_str(),
                reflex_id,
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
                        pause_reason, created_at_ms, updated_at_ms, target_kind, reflex_id,
                        target_session_id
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

    pub fn set_schedule_target_session(
        &self,
        schedule_id: &str,
        target_session_id: Option<&str>,
    ) -> Result<ScheduleRecord, StorageError> {
        let normalized = target_session_id.map(str::trim).filter(|s| !s.is_empty());
        let conn = self.lock()?;
        let changed = conn.execute(
            "UPDATE schedules
             SET target_session_id = ?1, updated_at_ms = ?2
             WHERE id = ?3",
            params![normalized, now_ms(), schedule_id],
        )?;
        if changed == 0 {
            return Err(StorageError::NotFound(format!("schedule '{schedule_id}'")));
        }
        get_schedule_tx(&conn, schedule_id)?
            .ok_or_else(|| StorageError::NotFound(format!("schedule '{schedule_id}'")))
    }

    pub fn get_schedule_by_target_session(
        &self,
        session_id: &str,
    ) -> Result<Option<ScheduleRecord>, StorageError> {
        let conn = self.read_lock()?;
        conn.query_row(
            "SELECT id, project_id, name, prompt, cadence_kind, cadence_value, timezone,
                    allow_web_tools, retention_days, max_duration_seconds, enabled, phase,
                    next_run_at_ms, last_run_at_ms, consecutive_failures, backoff_until_ms,
                    pause_reason, created_at_ms, updated_at_ms, target_kind, reflex_id,
                    target_session_id
             FROM schedules
             WHERE target_session_id = ?1
             ORDER BY created_at_ms DESC
             LIMIT 1",
            params![session_id],
            map_schedule_row,
        )
        .optional()
        .map_err(StorageError::from)
    }

    pub fn delete_schedules_for_target_session(
        &self,
        session_id: &str,
    ) -> Result<usize, StorageError> {
        let conn = self.lock()?;
        let changed = conn.execute(
            "DELETE FROM schedules WHERE target_session_id = ?1",
            params![session_id],
        )?;
        Ok(changed)
    }

    pub fn list_schedule_runs(
        &self,
        schedule_id: &str,
        limit: Option<u32>,
    ) -> Result<Vec<ScheduleRunRecord>, StorageError> {
        let conn = self.read_lock()?;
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
        let conn = self.read_lock()?;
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
        let conn = self.read_lock()?;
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
}

fn get_schedule_tx(conn: &Connection, id: &str) -> Result<Option<ScheduleRecord>, StorageError> {
    conn.query_row(
        "SELECT id, project_id, name, prompt, cadence_kind, cadence_value, timezone,
                allow_web_tools, retention_days, max_duration_seconds, enabled, phase,
                next_run_at_ms, last_run_at_ms, consecutive_failures, backoff_until_ms,
                pause_reason, created_at_ms, updated_at_ms, target_kind, reflex_id,
                target_session_id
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

    let target_kind_str: String = row.get(19)?;
    let target_kind = ScheduleTargetKind::from_db_str(&target_kind_str).ok_or_else(|| {
        rusqlite::Error::FromSqlConversionFailure(
            19,
            rusqlite::types::Type::Text,
            Box::new(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                format!("unknown schedule target_kind '{target_kind_str}'"),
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
        target_kind,
        reflex_id: row.get(20)?,
        target_session_id: row.get(21)?,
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
