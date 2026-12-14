use rusqlite::{params, OptionalExtension, Row};
use uuid::Uuid;

use crate::error::StorageError;
use crate::models::{
    CreateSwarmRunInput, CreateSwarmWorkerInput, SwarmRunRecord, SwarmRunStatus, SwarmWorkerRecord,
    SwarmWorkerStatus, UpdateSwarmRunPatch, UpdateSwarmWorkerPatch,
};
use crate::redact::redact_text;

use super::{now_ms, Database};

const MAX_PROMPT_CHARS: usize = 12_000;
const MAX_SUMMARY_CHARS: usize = 8_000;

impl Database {
    pub fn insert_swarm_run(
        &self,
        input: CreateSwarmRunInput,
    ) -> Result<SwarmRunRecord, StorageError> {
        let trimmed = input.prompt.trim();
        if trimmed.is_empty() {
            return Err(StorageError::InvalidInput(
                "swarm prompt cannot be empty".to_string(),
            ));
        }
        let prompt = redact_text(&truncate_chars(trimmed, MAX_PROMPT_CHARS)).text;
        let verify_command = input
            .verify_command
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(|s| redact_text(s).text);
        let id = format!("swarm-{}", Uuid::new_v4());
        let now = now_ms();

        let conn = self.lock()?;
        conn.prepare_cached(
            "INSERT INTO swarm_runs (
                id, project_id, session_id, prompt, status, isolation,
                coordinator_model_json, verify_command, plan_json,
                integration_summary, applied_at_ms, created_at_ms, finished_at_ms
             ) VALUES (
                ?1, ?2, ?3, ?4, 'planning', ?5,
                ?6, ?7, '{}',
                NULL, NULL, ?8, NULL
             )",
        )?
        .execute(params![
            id,
            input.project_id,
            input.session_id,
            prompt,
            input.isolation,
            input.coordinator_model_json,
            verify_command,
            now,
        ])?;
        Ok(SwarmRunRecord {
            id,
            project_id: input.project_id,
            session_id: input.session_id,
            prompt,
            status: SwarmRunStatus::Planning,
            isolation: input.isolation,
            coordinator_model_json: input.coordinator_model_json,
            verify_command,
            plan_json: "{}".to_string(),
            integration_summary: None,
            applied_at_ms: None,
            created_at_ms: now,
            finished_at_ms: None,
            workers: Vec::new(),
        })
    }

    pub fn get_swarm_run(&self, run_id: &str) -> Result<Option<SwarmRunRecord>, StorageError> {
        let conn = self.read_lock()?;
        query_swarm_run(&conn, run_id)
    }

    pub fn get_latest_swarm_run_for_session(
        &self,
        session_id: &str,
    ) -> Result<Option<SwarmRunRecord>, StorageError> {
        let conn = self.read_lock()?;
        let row = conn
            .prepare_cached(
                "SELECT id, project_id, session_id, prompt, status, isolation,
                        coordinator_model_json, verify_command, plan_json,
                        integration_summary, applied_at_ms, created_at_ms, finished_at_ms
                 FROM swarm_runs
                 WHERE session_id = ?1
                 ORDER BY created_at_ms DESC
                 LIMIT 1",
            )?
            .query_row(params![session_id], map_swarm_run_row)
            .optional()?;
        let Some(mut run) = row else {
            return Ok(None);
        };
        run.workers = query_swarm_workers_for_run(&conn, &run.id)?;
        Ok(Some(run))
    }

    pub fn update_swarm_run(
        &self,
        run_id: &str,
        patch: UpdateSwarmRunPatch,
    ) -> Result<SwarmRunRecord, StorageError> {
        // Redact patch fields off-lock before acquiring the SQLite writer mutex.
        let redacted_plan = patch.plan_json.map(|raw| redact_text(&raw).text);
        let redacted_summary = patch.integration_summary.map(|opt| {
            opt.map(|raw| redact_text(&truncate_chars(raw.trim(), MAX_SUMMARY_CHARS)).text)
        });

        let conn = self.lock()?;
        let mut existing = query_swarm_run_row(&conn, run_id)?
            .ok_or_else(|| StorageError::NotFound(format!("swarm run '{run_id}'")))?;
        if let Some(status) = patch.status {
            existing.status = status;
        }
        if let Some(plan_json) = redacted_plan {
            existing.plan_json = plan_json;
        }
        if let Some(integration_summary) = redacted_summary {
            existing.integration_summary = integration_summary;
        }
        if let Some(applied_at_ms) = patch.applied_at_ms {
            existing.applied_at_ms = applied_at_ms;
        }
        if let Some(finished_at_ms) = patch.finished_at_ms {
            existing.finished_at_ms = finished_at_ms;
        }

        conn.prepare_cached(
            "UPDATE swarm_runs
             SET status = ?1,
                 plan_json = ?2,
                 integration_summary = ?3,
                 applied_at_ms = ?4,
                 finished_at_ms = ?5
             WHERE id = ?6",
        )?
        .execute(params![
            existing.status.as_str(),
            existing.plan_json,
            existing.integration_summary,
            existing.applied_at_ms,
            existing.finished_at_ms,
            run_id,
        ])?;
        existing.workers = query_swarm_workers_for_run(&conn, run_id)?;
        Ok(existing)
    }

    pub fn insert_swarm_worker(
        &self,
        input: CreateSwarmWorkerInput,
    ) -> Result<SwarmWorkerRecord, StorageError> {
        let id = format!("swk-{}", Uuid::new_v4());
        let brief = redact_text(&truncate_chars(input.brief.trim(), MAX_PROMPT_CHARS)).text;
        let owned_json = serde_json::to_string(&input.owned_paths)?;
        let depends_json = serde_json::to_string(&input.depends_on)?;

        let conn = self.lock()?;
        conn.prepare_cached(
            "INSERT INTO swarm_workers (
                id, run_id, session_id, handle, role, brief,
                owned_paths_json, depends_on_json, provider_id, model_id, model_label,
                status, files_touched, added_lines, removed_lines,
                elapsed_ms, input_tokens, output_tokens, cost_usd, summary, error
             ) VALUES (
                ?1, ?2, ?3, ?4, ?5, ?6,
                ?7, ?8, ?9, ?10, ?11,
                'queued', 0, 0, 0,
                0, 0, 0, NULL, NULL, NULL
             )",
        )?
        .execute(params![
            id,
            input.run_id,
            input.session_id,
            input.handle,
            input.role,
            brief,
            owned_json,
            depends_json,
            input.provider_id,
            input.model_id,
            input.model_label,
        ])?;
        Ok(SwarmWorkerRecord {
            id,
            run_id: input.run_id,
            session_id: input.session_id,
            handle: input.handle,
            role: input.role,
            brief,
            owned_paths: input.owned_paths,
            depends_on: input.depends_on,
            provider_id: input.provider_id,
            model_id: input.model_id,
            model_label: input.model_label,
            status: SwarmWorkerStatus::Queued,
            files_touched: 0,
            added_lines: 0,
            removed_lines: 0,
            elapsed_ms: 0,
            input_tokens: 0,
            output_tokens: 0,
            cost_usd: None,
            summary: None,
            error: None,
        })
    }

    pub fn update_swarm_worker(
        &self,
        worker_id: &str,
        patch: UpdateSwarmWorkerPatch,
    ) -> Result<SwarmWorkerRecord, StorageError> {
        // Redact summary and error off-lock before acquiring the SQLite writer mutex.
        let redacted_summary = patch.summary.map(|opt| {
            opt.map(|raw| redact_text(&truncate_chars(raw.trim(), MAX_SUMMARY_CHARS)).text)
        });
        let redacted_error = patch
            .error
            .map(|opt| opt.map(|raw| redact_text(raw.trim()).text));

        let conn = self.lock()?;
        let mut existing = query_swarm_worker(&conn, worker_id)?
            .ok_or_else(|| StorageError::NotFound(format!("swarm worker '{worker_id}'")))?;
        if let Some(status) = patch.status {
            existing.status = status;
        }
        if let Some(files_touched) = patch.files_touched {
            existing.files_touched = files_touched;
        }
        if let Some(added_lines) = patch.added_lines {
            existing.added_lines = added_lines;
        }
        if let Some(removed_lines) = patch.removed_lines {
            existing.removed_lines = removed_lines;
        }
        if let Some(elapsed_ms) = patch.elapsed_ms {
            existing.elapsed_ms = elapsed_ms;
        }
        if let Some(input_tokens) = patch.input_tokens {
            existing.input_tokens = input_tokens;
        }
        if let Some(output_tokens) = patch.output_tokens {
            existing.output_tokens = output_tokens;
        }
        if let Some(cost_usd) = patch.cost_usd {
            existing.cost_usd = cost_usd;
        }
        if let Some(summary) = redacted_summary {
            existing.summary = summary;
        }
        if let Some(error) = redacted_error {
            existing.error = error;
        }

        conn.prepare_cached(
            "UPDATE swarm_workers
             SET status = ?1,
                 files_touched = ?2,
                 added_lines = ?3,
                 removed_lines = ?4,
                 elapsed_ms = ?5,
                 input_tokens = ?6,
                 output_tokens = ?7,
                 cost_usd = ?8,
                 summary = ?9,
                 error = ?10
             WHERE id = ?11",
        )?
        .execute(params![
            existing.status.as_str(),
            i64::from(existing.files_touched),
            i64::from(existing.added_lines),
            i64::from(existing.removed_lines),
            existing.elapsed_ms as i64,
            existing.input_tokens as i64,
            existing.output_tokens as i64,
            existing.cost_usd,
            existing.summary,
            existing.error,
            worker_id,
        ])?;
        Ok(existing)
    }
}

fn query_swarm_run_row(
    conn: &rusqlite::Connection,
    run_id: &str,
) -> Result<Option<SwarmRunRecord>, StorageError> {
    conn.prepare_cached(
        "SELECT id, project_id, session_id, prompt, status, isolation,
                coordinator_model_json, verify_command, plan_json,
                integration_summary, applied_at_ms, created_at_ms, finished_at_ms
         FROM swarm_runs
         WHERE id = ?1",
    )?
    .query_row(params![run_id], map_swarm_run_row)
    .optional()
    .map_err(StorageError::from)
}

fn query_swarm_workers_for_run(
    conn: &rusqlite::Connection,
    run_id: &str,
) -> Result<Vec<SwarmWorkerRecord>, StorageError> {
    let mut stmt = conn.prepare_cached(
        "SELECT id, run_id, session_id, handle, role, brief,
                owned_paths_json, depends_on_json, provider_id, model_id, model_label,
                status, files_touched, added_lines, removed_lines,
                elapsed_ms, input_tokens, output_tokens, cost_usd, summary, error
         FROM swarm_workers
         WHERE run_id = ?1
         ORDER BY rowid ASC",
    )?;
    let rows = stmt
        .query_map(params![run_id], map_swarm_worker_row)?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(rows)
}

fn query_swarm_run(
    conn: &rusqlite::Connection,
    run_id: &str,
) -> Result<Option<SwarmRunRecord>, StorageError> {
    let Some(mut run) = query_swarm_run_row(conn, run_id)? else {
        return Ok(None);
    };
    run.workers = query_swarm_workers_for_run(conn, run_id)?;
    Ok(Some(run))
}

fn query_swarm_worker(
    conn: &rusqlite::Connection,
    worker_id: &str,
) -> Result<Option<SwarmWorkerRecord>, StorageError> {
    conn.prepare_cached(
        "SELECT id, run_id, session_id, handle, role, brief,
                owned_paths_json, depends_on_json, provider_id, model_id, model_label,
                status, files_touched, added_lines, removed_lines,
                elapsed_ms, input_tokens, output_tokens, cost_usd, summary, error
         FROM swarm_workers
         WHERE id = ?1",
    )?
    .query_row(params![worker_id], map_swarm_worker_row)
    .optional()
    .map_err(StorageError::from)
}

fn map_swarm_run_row(row: &Row<'_>) -> rusqlite::Result<SwarmRunRecord> {
    let status_raw: String = row.get(4)?;
    let status = SwarmRunStatus::from_db_str(&status_raw).unwrap_or(SwarmRunStatus::Failed);
    Ok(SwarmRunRecord {
        id: row.get(0)?,
        project_id: row.get(1)?,
        session_id: row.get(2)?,
        prompt: row.get(3)?,
        status,
        isolation: row.get(5)?,
        coordinator_model_json: row.get(6)?,
        verify_command: row.get(7)?,
        plan_json: row.get(8)?,
        integration_summary: row.get(9)?,
        applied_at_ms: row.get(10)?,
        created_at_ms: row.get(11)?,
        finished_at_ms: row.get(12)?,
        workers: Vec::new(),
    })
}

fn map_swarm_worker_row(row: &Row<'_>) -> rusqlite::Result<SwarmWorkerRecord> {
    let owned_json: String = row.get(6)?;
    let depends_json: String = row.get(7)?;
    let status_raw: String = row.get(11)?;
    let status = SwarmWorkerStatus::from_db_str(&status_raw).unwrap_or(SwarmWorkerStatus::Failed);
    Ok(SwarmWorkerRecord {
        id: row.get(0)?,
        run_id: row.get(1)?,
        session_id: row.get(2)?,
        handle: row.get(3)?,
        role: row.get(4)?,
        brief: row.get(5)?,
        owned_paths: serde_json::from_str(&owned_json).unwrap_or_default(),
        depends_on: serde_json::from_str(&depends_json).unwrap_or_default(),
        provider_id: row.get(8)?,
        model_id: row.get(9)?,
        model_label: row.get(10)?,
        status,
        files_touched: u32::try_from(row.get::<_, i64>(12)?.max(0)).unwrap_or(u32::MAX),
        added_lines: u32::try_from(row.get::<_, i64>(13)?.max(0)).unwrap_or(u32::MAX),
        removed_lines: u32::try_from(row.get::<_, i64>(14)?.max(0)).unwrap_or(u32::MAX),
        elapsed_ms: u64::try_from(row.get::<_, i64>(15)?.max(0)).unwrap_or(0),
        input_tokens: u64::try_from(row.get::<_, i64>(16)?.max(0)).unwrap_or(0),
        output_tokens: u64::try_from(row.get::<_, i64>(17)?.max(0)).unwrap_or(0),
        cost_usd: row.get(18)?,
        summary: row.get(19)?,
        error: row.get(20)?,
    })
}

fn truncate_chars(text: &str, max: usize) -> String {
    let mut chars = text.chars();
    let prefix: String = chars.by_ref().take(max).collect();
    if chars.next().is_some() {
        format!("{prefix}...")
    } else {
        prefix
    }
}
