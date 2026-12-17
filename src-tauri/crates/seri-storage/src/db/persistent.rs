use std::collections::HashMap;

use rusqlite::{params, params_from_iter, OptionalExtension, Row};
use uuid::Uuid;

use crate::error::StorageError;
use crate::models::{
    CreatePersistentRunInput, PersistentAuditVerdict, PersistentCycleRecord, PersistentRunRecord,
    PersistentRunStatus, RecordPersistentCycleInput, UpdatePersistentRunPatch, WorkingLedger,
};
use crate::redact::redact_text;

use super::{now_ms, Database};

const MAX_GOAL_CHARS: usize = 8_000;
const MAX_CRITERIA_ITEMS: usize = 16;

impl Database {
    pub fn insert_persistent_run(
        &self,
        input: CreatePersistentRunInput,
    ) -> Result<PersistentRunRecord, StorageError> {
        let trimmed_goal = input.goal.trim();
        if trimmed_goal.is_empty() {
            return Err(StorageError::InvalidInput(
                "persistent goal cannot be empty".to_string(),
            ));
        }
        let goal = redact_text(&truncate_chars(trimmed_goal, MAX_GOAL_CHARS)).text;
        let done_criteria: Vec<String> = input
            .done_criteria
            .into_iter()
            .map(|c| redact_text(c.trim()).text)
            .filter(|c| !c.is_empty())
            .take(MAX_CRITERIA_ITEMS)
            .collect();
        let criteria_json = serde_json::to_string(&done_criteria)?;
        let sanitized_ledger = sanitize_ledger(input.working_ledger);
        let ledger_json = serde_json::to_string(&sanitized_ledger)?;
        let verify_command = input
            .verify_command
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(|s| redact_text(s).text);
        let deadline_secs = input.deadline_secs.clamp(60, 48 * 3600);
        let max_cycles = input.max_cycles.clamp(1, 100);

        let id = format!("persist-{}", Uuid::new_v4());
        let now = now_ms();
        let conn = self.lock()?;
        conn.prepare_cached(
            "INSERT INTO persistent_runs (
                id, project_id, session_id, goal, done_criteria_json, status,
                isolation, model_provider, model_id, credential_kind, credential_id,
                verify_command, deadline_secs, max_cycles, token_budget, cost_budget_usd,
                current_cycle, total_input_tokens, total_output_tokens, total_cost_usd,
                stagnation_count, working_ledger_json, pending_steer_note, applied,
                started_at_ms, elapsed_active_ms, finished_at_ms, error
             ) VALUES (
                ?1, ?2, ?3, ?4, ?5, 'planning',
                ?6, ?7, ?8, ?9, ?10,
                ?11, ?12, ?13, ?14, ?15,
                0, 0, 0, NULL,
                0, ?16, NULL, 0,
                ?17, 0, NULL, NULL
             )",
        )?
        .execute(params![
            id,
            input.project_id,
            input.session_id,
            goal,
            criteria_json,
            input.isolation,
            input.model_provider,
            input.model_id,
            input.credential_kind,
            input.credential_id,
            verify_command,
            deadline_secs as i64,
            i64::from(max_cycles),
            input.token_budget.map(|v| v as i64),
            input.cost_budget_usd,
            ledger_json,
            now,
        ])?;
        Ok(PersistentRunRecord {
            id,
            project_id: input.project_id,
            session_id: input.session_id,
            goal,
            done_criteria,
            status: PersistentRunStatus::Planning,
            isolation: input.isolation,
            model_provider: input.model_provider,
            model_id: input.model_id,
            credential_kind: input.credential_kind,
            credential_id: input.credential_id,
            verify_command,
            deadline_secs,
            max_cycles,
            token_budget: input.token_budget,
            cost_budget_usd: input.cost_budget_usd,
            current_cycle: 0,
            total_input_tokens: 0,
            total_output_tokens: 0,
            total_cost_usd: None,
            stagnation_count: 0,
            working_ledger: sanitized_ledger,
            pending_steer_note: None,
            applied: false,
            started_at_ms: now,
            elapsed_active_ms: 0,
            finished_at_ms: None,
            error: None,
            cycles: Vec::new(),
        })
    }

    pub fn get_persistent_run(
        &self,
        run_id: &str,
    ) -> Result<Option<PersistentRunRecord>, StorageError> {
        let conn = self.read_lock()?;
        query_persistent_run(&conn, run_id)
    }

    pub fn get_latest_persistent_run_for_session(
        &self,
        session_id: &str,
    ) -> Result<Option<PersistentRunRecord>, StorageError> {
        let conn = self.read_lock()?;
        let row = conn
            .prepare_cached(
                "SELECT id, project_id, session_id, goal, done_criteria_json, status,
                        isolation, model_provider, model_id, credential_kind, credential_id,
                        verify_command, deadline_secs, max_cycles, token_budget, cost_budget_usd,
                        current_cycle, total_input_tokens, total_output_tokens, total_cost_usd,
                        stagnation_count, working_ledger_json, pending_steer_note, applied,
                        started_at_ms, elapsed_active_ms, finished_at_ms, error
                 FROM persistent_runs
                 WHERE session_id = ?1
                 ORDER BY started_at_ms DESC
                 LIMIT 1",
            )?
            .query_row(params![session_id], map_persistent_run_row)
            .optional()?;
        match row {
            Some(mut record) => {
                record.cycles = query_persistent_cycles(&conn, &record.id)?;
                Ok(Some(record))
            }
            None => Ok(None),
        }
    }

    pub fn list_persistent_runs(
        &self,
        project_id: Option<&str>,
        limit: usize,
    ) -> Result<Vec<PersistentRunRecord>, StorageError> {
        let conn = self.read_lock()?;
        let cap = limit.clamp(1, 100) as i64;
        let mut runs: Vec<PersistentRunRecord> = if let Some(pid) = project_id {
            let mut stmt = conn.prepare_cached(
                "SELECT id, project_id, session_id, goal, done_criteria_json, status,
                        isolation, model_provider, model_id, credential_kind, credential_id,
                        verify_command, deadline_secs, max_cycles, token_budget, cost_budget_usd,
                        current_cycle, total_input_tokens, total_output_tokens, total_cost_usd,
                        stagnation_count, working_ledger_json, pending_steer_note, applied,
                        started_at_ms, elapsed_active_ms, finished_at_ms, error
                 FROM persistent_runs
                 WHERE project_id = ?1
                 ORDER BY started_at_ms DESC
                 LIMIT ?2",
            )?;
            let rows = stmt
                .query_map(params![pid, cap], map_persistent_run_row)?
                .collect::<Result<Vec<_>, _>>()?;
            rows
        } else {
            let mut stmt = conn.prepare_cached(
                "SELECT id, project_id, session_id, goal, done_criteria_json, status,
                        isolation, model_provider, model_id, credential_kind, credential_id,
                        verify_command, deadline_secs, max_cycles, token_budget, cost_budget_usd,
                        current_cycle, total_input_tokens, total_output_tokens, total_cost_usd,
                        stagnation_count, working_ledger_json, pending_steer_note, applied,
                        started_at_ms, elapsed_active_ms, finished_at_ms, error
                 FROM persistent_runs
                 ORDER BY started_at_ms DESC
                 LIMIT ?1",
            )?;
            let rows = stmt
                .query_map(params![cap], map_persistent_run_row)?
                .collect::<Result<Vec<_>, _>>()?;
            rows
        };

        if runs.is_empty() {
            return Ok(runs);
        }

        // Batch-load all cycles for the selected runs in a single IN (...) query (2 queries total).
        let placeholders = (1..=runs.len())
            .map(|idx| format!("?{idx}"))
            .collect::<Vec<_>>()
            .join(", ");
        let cycles_sql = format!(
            "SELECT id, run_id, cycle_index, phase_summary,
                    verify_passed, verify_exit_code, lsp_errors,
                    files_touched, added_lines, removed_lines,
                    audit_verdict, audit_reason, tokens_used, duration_ms, created_at_ms
             FROM persistent_cycles
             WHERE run_id IN ({placeholders})
             ORDER BY cycle_index ASC, created_at_ms ASC"
        );
        let mut cycles_by_run: HashMap<String, Vec<PersistentCycleRecord>> =
            HashMap::with_capacity(runs.len());
        {
            let mut stmt = conn.prepare(&cycles_sql)?;
            let rows = stmt.query_map(
                params_from_iter(runs.iter().map(|run| run.id.as_str())),
                map_persistent_cycle_row,
            )?;
            for row in rows {
                let cycle = row?;
                cycles_by_run
                    .entry(cycle.run_id.clone())
                    .or_default()
                    .push(cycle);
            }
        }

        for run in &mut runs {
            if let Some(cycles) = cycles_by_run.remove(&run.id) {
                run.cycles = cycles;
            }
        }
        Ok(runs)
    }

    pub fn update_persistent_run(
        &self,
        run_id: &str,
        patch: UpdatePersistentRunPatch,
    ) -> Result<PersistentRunRecord, StorageError> {
        // Redact/sanitize patch fields off-lock before acquiring the SQLite writer mutex.
        let sanitized_ledger = patch.working_ledger.map(sanitize_ledger);
        let redacted_error = patch
            .error
            .map(|opt| opt.map(|raw| redact_text(raw.trim()).text));

        let conn = self.lock()?;
        // Load only the run row (without cycles) to avoid double-loading cycles inside the writer lock.
        let mut existing = query_persistent_run_row(&conn, run_id)?
            .ok_or_else(|| StorageError::NotFound(format!("persistent run '{run_id}'")))?;

        if let Some(status) = patch.status {
            existing.status = status;
        }
        if let Some(current_cycle) = patch.current_cycle {
            existing.current_cycle = current_cycle;
        }
        if let Some(total_input_tokens) = patch.total_input_tokens {
            existing.total_input_tokens = total_input_tokens;
        }
        if let Some(total_output_tokens) = patch.total_output_tokens {
            existing.total_output_tokens = total_output_tokens;
        }
        if let Some(total_cost_usd) = patch.total_cost_usd {
            existing.total_cost_usd = total_cost_usd;
        }
        if let Some(stagnation_count) = patch.stagnation_count {
            existing.stagnation_count = stagnation_count;
        }
        if let Some(working_ledger) = sanitized_ledger {
            existing.working_ledger = working_ledger;
        }
        if let Some(applied) = patch.applied {
            existing.applied = applied;
        }
        if let Some(elapsed_active_ms) = patch.elapsed_active_ms {
            existing.elapsed_active_ms = elapsed_active_ms;
        }
        if let Some(finished_at_ms) = patch.finished_at_ms {
            existing.finished_at_ms = finished_at_ms;
        }
        if let Some(error) = redacted_error {
            existing.error = error;
        }
        let ledger_json = serde_json::to_string(&existing.working_ledger)?;

        conn.prepare_cached(
            "UPDATE persistent_runs
             SET status = ?1,
                 current_cycle = ?2,
                 total_input_tokens = ?3,
                 total_output_tokens = ?4,
                 total_cost_usd = ?5,
                 stagnation_count = ?6,
                 working_ledger_json = ?7,
                 applied = ?8,
                 elapsed_active_ms = ?9,
                 finished_at_ms = ?10,
                 error = ?11
             WHERE id = ?12",
        )?
        .execute(params![
            existing.status.as_str(),
            i64::from(existing.current_cycle),
            existing.total_input_tokens as i64,
            existing.total_output_tokens as i64,
            existing.total_cost_usd,
            i64::from(existing.stagnation_count),
            ledger_json,
            if existing.applied { 1i64 } else { 0i64 },
            existing.elapsed_active_ms as i64,
            existing.finished_at_ms,
            existing.error,
            run_id,
        ])?;

        existing.cycles = query_persistent_cycles(&conn, run_id)?;
        Ok(existing)
    }

    pub fn set_persistent_steer_note(
        &self,
        run_id: &str,
        note: Option<&str>,
    ) -> Result<PersistentRunRecord, StorageError> {
        let sanitized = note
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(|s| redact_text(&truncate_chars(s, 4_000)).text);
        let conn = self.lock()?;
        let changed = conn
            .prepare_cached("UPDATE persistent_runs SET pending_steer_note = ?1 WHERE id = ?2")?
            .execute(params![sanitized, run_id])?;
        if changed == 0 {
            return Err(StorageError::NotFound(format!("persistent run '{run_id}'")));
        }
        query_persistent_run(&conn, run_id)?
            .ok_or_else(|| StorageError::NotFound(format!("persistent run '{run_id}'")))
    }

    pub fn take_persistent_steer_note(&self, run_id: &str) -> Result<Option<String>, StorageError> {
        let conn = self.lock()?;
        let note: Option<String> = conn
            .prepare_cached("SELECT pending_steer_note FROM persistent_runs WHERE id = ?1")?
            .query_row(params![run_id], |row| row.get(0))
            .optional()?
            .flatten();
        if note.is_some() {
            conn.prepare_cached(
                "UPDATE persistent_runs SET pending_steer_note = NULL WHERE id = ?1",
            )?
            .execute(params![run_id])?;
        }
        Ok(note)
    }

    pub fn record_persistent_cycle(
        &self,
        input: RecordPersistentCycleInput,
    ) -> Result<PersistentCycleRecord, StorageError> {
        let id = format!("pcyc-{}", Uuid::new_v4());
        let now = now_ms();
        let summary = redact_text(&truncate_chars(input.phase_summary.trim(), 2_000)).text;
        let audit_reason = input
            .audit_reason
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(|s| redact_text(&truncate_chars(s, 1_500)).text);

        let conn = self.lock()?;
        conn.prepare_cached(
            "INSERT INTO persistent_cycles (
                id, run_id, cycle_index, phase_summary,
                verify_passed, verify_exit_code, lsp_errors,
                files_touched, added_lines, removed_lines,
                audit_verdict, audit_reason, tokens_used, duration_ms, created_at_ms
             ) VALUES (
                ?1, ?2, ?3, ?4,
                ?5, ?6, ?7,
                ?8, ?9, ?10,
                ?11, ?12, ?13, ?14, ?15
             )",
        )?
        .execute(params![
            id,
            input.run_id,
            i64::from(input.cycle_index),
            summary,
            input.verify_passed.map(|b| if b { 1i64 } else { 0i64 }),
            input.verify_exit_code,
            input.lsp_errors.map(i64::from),
            i64::from(input.files_touched),
            i64::from(input.added_lines),
            i64::from(input.removed_lines),
            input.audit_verdict.map(PersistentAuditVerdict::as_str),
            audit_reason,
            input.tokens_used as i64,
            input.duration_ms as i64,
            now,
        ])?;

        Ok(PersistentCycleRecord {
            id,
            run_id: input.run_id,
            cycle_index: input.cycle_index,
            phase_summary: summary,
            verify_passed: input.verify_passed,
            verify_exit_code: input.verify_exit_code,
            lsp_errors: input.lsp_errors,
            files_touched: input.files_touched,
            added_lines: input.added_lines,
            removed_lines: input.removed_lines,
            audit_verdict: input.audit_verdict,
            audit_reason,
            tokens_used: input.tokens_used,
            duration_ms: input.duration_ms,
            created_at_ms: now,
        })
    }

    pub fn list_persistent_cycles(
        &self,
        run_id: &str,
    ) -> Result<Vec<PersistentCycleRecord>, StorageError> {
        let conn = self.read_lock()?;
        query_persistent_cycles(&conn, run_id)
    }

    /// Returns active persistent runs left over from an unexpected shutdown so startup
    /// recovery can decide whether to auto-resume or pause them.
    pub fn list_interrupted_persistent_runs(
        &self,
    ) -> Result<Vec<PersistentRunRecord>, StorageError> {
        let conn = self.read_lock()?;
        let mut stmt = conn.prepare_cached(
            "SELECT id, project_id, session_id, goal, done_criteria_json, status,
                    isolation, model_provider, model_id, credential_kind, credential_id,
                    verify_command, deadline_secs, max_cycles, token_budget, cost_budget_usd,
                    current_cycle, total_input_tokens, total_output_tokens, total_cost_usd,
                    stagnation_count, working_ledger_json, pending_steer_note, applied,
                    started_at_ms, elapsed_active_ms, finished_at_ms, error
             FROM persistent_runs
             WHERE status IN ('planning', 'working', 'verifying', 'auditing', 'resting')
             ORDER BY started_at_ms DESC",
        )?;
        let rows = stmt
            .query_map([], map_persistent_run_row)?
            .collect::<Result<Vec<_>, _>>()?;
        let mut out = Vec::with_capacity(rows.len());
        for mut record in rows {
            record.cycles = query_persistent_cycles(&conn, &record.id)?;
            out.push(record);
        }
        Ok(out)
    }

    /// Marks any active persistent runs left over from an unexpected shutdown as `paused`
    /// so the user can resume them cleanly on the next launch.
    pub fn mark_interrupted_persistent_runs_paused(&self) -> Result<u32, StorageError> {
        let conn = self.lock()?;
        let updated = conn
            .prepare_cached(
                "UPDATE persistent_runs
                 SET status = 'paused'
                 WHERE status IN ('planning', 'working', 'verifying', 'auditing', 'resting')",
            )?
            .execute([])?;
        Ok(u32::try_from(updated).unwrap_or(u32::MAX))
    }
}

fn sanitize_ledger(mut ledger: WorkingLedger) -> WorkingLedger {
    ledger.goal = redact_text(ledger.goal.trim()).text;
    ledger.done_criteria = ledger
        .done_criteria
        .into_iter()
        .map(|s| redact_text(s.trim()).text)
        .filter(|s| !s.is_empty())
        .take(MAX_CRITERIA_ITEMS)
        .collect();
    ledger.verified_facts = ledger
        .verified_facts
        .into_iter()
        .map(|s| redact_text(s.trim()).text)
        .filter(|s| !s.is_empty())
        .take(32)
        .collect();
    for h in &mut ledger.hypotheses_tried {
        h.approach = redact_text(h.approach.trim()).text;
        h.outcome = redact_text(h.outcome.trim()).text;
        h.evidence = redact_text(h.evidence.trim()).text;
    }
    if ledger.hypotheses_tried.len() > 24 {
        let keep_from = ledger.hypotheses_tried.len() - 24;
        ledger.hypotheses_tried.drain(0..keep_from);
    }
    ledger.last_verify_summary = ledger
        .last_verify_summary
        .map(|s| redact_text(s.trim()).text)
        .filter(|s| !s.is_empty());
    ledger.next_plan = ledger
        .next_plan
        .map(|s| redact_text(s.trim()).text)
        .filter(|s| !s.is_empty());
    ledger
}

fn truncate_chars(text: &str, max: usize) -> String {
    if text.chars().count() <= max {
        text.to_string()
    } else {
        text.chars().take(max).collect()
    }
}

fn query_persistent_run_row(
    conn: &rusqlite::Connection,
    run_id: &str,
) -> Result<Option<PersistentRunRecord>, StorageError> {
    conn.prepare_cached(
        "SELECT id, project_id, session_id, goal, done_criteria_json, status,
                isolation, model_provider, model_id, credential_kind, credential_id,
                verify_command, deadline_secs, max_cycles, token_budget, cost_budget_usd,
                current_cycle, total_input_tokens, total_output_tokens, total_cost_usd,
                stagnation_count, working_ledger_json, pending_steer_note, applied,
                started_at_ms, elapsed_active_ms, finished_at_ms, error
         FROM persistent_runs
         WHERE id = ?1",
    )?
    .query_row(params![run_id], map_persistent_run_row)
    .optional()
    .map_err(StorageError::from)
}

fn query_persistent_run(
    conn: &rusqlite::Connection,
    run_id: &str,
) -> Result<Option<PersistentRunRecord>, StorageError> {
    match query_persistent_run_row(conn, run_id)? {
        Some(mut record) => {
            record.cycles = query_persistent_cycles(conn, &record.id)?;
            Ok(Some(record))
        }
        None => Ok(None),
    }
}

fn query_persistent_cycles(
    conn: &rusqlite::Connection,
    run_id: &str,
) -> Result<Vec<PersistentCycleRecord>, StorageError> {
    let mut stmt = conn.prepare_cached(
        "SELECT id, run_id, cycle_index, phase_summary,
                verify_passed, verify_exit_code, lsp_errors,
                files_touched, added_lines, removed_lines,
                audit_verdict, audit_reason, tokens_used, duration_ms, created_at_ms
         FROM persistent_cycles
         WHERE run_id = ?1
         ORDER BY cycle_index ASC, created_at_ms ASC",
    )?;
    let rows = stmt
        .query_map(params![run_id], map_persistent_cycle_row)?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(rows)
}

fn map_persistent_run_row(row: &Row<'_>) -> rusqlite::Result<PersistentRunRecord> {
    let criteria_json: String = row.get(4)?;
    let status_raw: String = row.get(5)?;
    let ledger_json: String = row.get(21)?;
    let applied_int: i64 = row.get(23)?;

    Ok(PersistentRunRecord {
        id: row.get(0)?,
        project_id: row.get(1)?,
        session_id: row.get(2)?,
        goal: row.get(3)?,
        done_criteria: serde_json::from_str(&criteria_json).unwrap_or_default(),
        status: PersistentRunStatus::from_db_str(&status_raw)
            .unwrap_or(PersistentRunStatus::Failed),
        isolation: row.get(6)?,
        model_provider: row.get(7)?,
        model_id: row.get(8)?,
        credential_kind: row.get(9)?,
        credential_id: row.get(10)?,
        verify_command: row.get(11)?,
        deadline_secs: u64::try_from(row.get::<_, i64>(12)?).unwrap_or(3600),
        max_cycles: u32::try_from(row.get::<_, i64>(13)?).unwrap_or(12),
        token_budget: row
            .get::<_, Option<i64>>(14)?
            .and_then(|v| u64::try_from(v).ok()),
        cost_budget_usd: row.get(15)?,
        current_cycle: u32::try_from(row.get::<_, i64>(16)?).unwrap_or(0),
        total_input_tokens: u64::try_from(row.get::<_, i64>(17)?).unwrap_or(0),
        total_output_tokens: u64::try_from(row.get::<_, i64>(18)?).unwrap_or(0),
        total_cost_usd: row.get(19)?,
        stagnation_count: u32::try_from(row.get::<_, i64>(20)?).unwrap_or(0),
        working_ledger: serde_json::from_str(&ledger_json).unwrap_or_default(),
        pending_steer_note: row.get(22)?,
        applied: applied_int != 0,
        started_at_ms: row.get(24)?,
        elapsed_active_ms: u64::try_from(row.get::<_, i64>(25)?).unwrap_or(0),
        finished_at_ms: row.get(26)?,
        error: row.get(27)?,
        cycles: Vec::new(),
    })
}

fn map_persistent_cycle_row(row: &Row<'_>) -> rusqlite::Result<PersistentCycleRecord> {
    let verify_passed: Option<i64> = row.get(4)?;
    let verdict_raw: Option<String> = row.get(10)?;
    Ok(PersistentCycleRecord {
        id: row.get(0)?,
        run_id: row.get(1)?,
        cycle_index: u32::try_from(row.get::<_, i64>(2)?).unwrap_or(0),
        phase_summary: row.get(3)?,
        verify_passed: verify_passed.map(|v| v != 0),
        verify_exit_code: row.get(5)?,
        lsp_errors: row
            .get::<_, Option<i64>>(6)?
            .and_then(|v| u32::try_from(v).ok()),
        files_touched: u32::try_from(row.get::<_, i64>(7)?).unwrap_or(0),
        added_lines: u32::try_from(row.get::<_, i64>(8)?).unwrap_or(0),
        removed_lines: u32::try_from(row.get::<_, i64>(9)?).unwrap_or(0),
        audit_verdict: verdict_raw
            .as_deref()
            .and_then(PersistentAuditVerdict::from_db_str),
        audit_reason: row.get(11)?,
        tokens_used: u64::try_from(row.get::<_, i64>(12)?).unwrap_or(0),
        duration_ms: u64::try_from(row.get::<_, i64>(13)?).unwrap_or(0),
        created_at_ms: row.get(14)?,
    })
}
