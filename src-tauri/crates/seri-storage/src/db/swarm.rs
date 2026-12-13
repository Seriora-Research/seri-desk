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
        conn.execute(
            "INSERT INTO swarm_runs (
                id, project_id, session_id, prompt, status, isolation,
                coordinator_model_json, verify_command, plan_json,
                integration_summary, applied_at_ms, created_at_ms, finished_at_ms
             ) VALUES (
                ?1, ?2, ?3, ?4, 'planning', ?5,
                ?6, ?7, '{}',
                NULL, NULL, ?8, NULL
             )",
            params![
                id,
                input.project_id,
                input.session_id,
                prompt,
                input.isolation,
                input.coordinator_model_json,
                verify_command,
                now,
            ],
        )?;
        query_swarm_run(&conn, &id)?
            .ok_or_else(|| StorageError::NotFound(format!("swarm run '{id}'")))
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
        let id: Option<String> = conn
            .query_row(
                "SELECT id FROM swarm_runs
                 WHERE session_id = ?1
                 ORDER BY created_at_ms DESC
                 LIMIT 1",
                params![session_id],
                |row| row.get(0),
            )
            .optional()?;
        match id {
            Some(run_id) => query_swarm_run(&conn, &run_id),
            None => Ok(None),
        }
    }

    pub fn update_swarm_run(
        &self,
        run_id: &str,
        patch: UpdateSwarmRunPatch,
    ) -> Result<SwarmRunRecord, StorageError> {
        let conn = self.lock()?;
        let existing = query_swarm_run(&conn, run_id)?
            .ok_or_else(|| StorageError::NotFound(format!("swarm run '{run_id}'")))?;
        let status = patch.status.unwrap_or(existing.status);
        let plan_json = patch
            .plan_json
            .map(|raw| redact_text(&raw).text)
            .unwrap_or(existing.plan_json);
        let integration_summary = match patch.integration_summary {
            Some(Some(raw)) => {
                Some(redact_text(&truncate_chars(raw.trim(), MAX_SUMMARY_CHARS)).text)
            }
            Some(None) => None,
            None => existing.integration_summary,
        };
        let applied_at_ms = patch.applied_at_ms.unwrap_or(existing.applied_at_ms);
        let finished_at_ms = patch.finished_at_ms.unwrap_or(existing.finished_at_ms);

        conn.execute(
            "UPDATE swarm_runs
             SET status = ?1,
                 plan_json = ?2,
                 integration_summary = ?3,
                 applied_at_ms = ?4,
                 finished_at_ms = ?5
             WHERE id = ?6",
            params![
                status.as_str(),
                plan_json,
                integration_summary,
                applied_at_ms,
                finished_at_ms,
                run_id,
            ],
        )?;
        query_swarm_run(&conn, run_id)?
            .ok_or_else(|| StorageError::NotFound(format!("swarm run '{run_id}'")))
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
        conn.execute(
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
            params![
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
            ],
        )?;
        query_swarm_worker(&conn, &id)?
            .ok_or_else(|| StorageError::NotFound(format!("swarm worker '{id}'")))
    }

    pub fn update_swarm_worker(
        &self,
        worker_id: &str,
        patch: UpdateSwarmWorkerPatch,
    ) -> Result<SwarmWorkerRecord, StorageError> {
        let conn = self.lock()?;
        let existing = query_swarm_worker(&conn, worker_id)?
            .ok_or_else(|| StorageError::NotFound(format!("swarm worker '{worker_id}'")))?;
        let status = patch.status.unwrap_or(existing.status);
        let files_touched = patch.files_touched.unwrap_or(existing.files_touched);
        let added_lines = patch.added_lines.unwrap_or(existing.added_lines);
        let removed_lines = patch.removed_lines.unwrap_or(existing.removed_lines);
        let elapsed_ms = patch.elapsed_ms.unwrap_or(existing.elapsed_ms);
        let input_tokens = patch.input_tokens.unwrap_or(existing.input_tokens);
        let output_tokens = patch.output_tokens.unwrap_or(existing.output_tokens);
        let cost_usd = patch.cost_usd.unwrap_or(existing.cost_usd);
        let summary = match patch.summary {
            Some(Some(raw)) => {
                Some(redact_text(&truncate_chars(raw.trim(), MAX_SUMMARY_CHARS)).text)
            }
            Some(None) => None,
            None => existing.summary,
        };
        let error = match patch.error {
            Some(Some(raw)) => Some(redact_text(raw.trim()).text),
            Some(None) => None,
            None => existing.error,
        };

        conn.execute(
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
            params![
                status.as_str(),
                i64::from(files_touched),
                i64::from(added_lines),
                i64::from(removed_lines),
                elapsed_ms as i64,
                input_tokens as i64,
                output_tokens as i64,
                cost_usd,
                summary,
                error,
                worker_id,
            ],
        )?;
        query_swarm_worker(&conn, worker_id)?
            .ok_or_else(|| StorageError::NotFound(format!("swarm worker '{worker_id}'")))
    }
}

fn query_swarm_run(
    conn: &rusqlite::Connection,
    run_id: &str,
) -> Result<Option<SwarmRunRecord>, StorageError> {
    let row = conn
        .query_row(
            "SELECT id, project_id, session_id, prompt, status, isolation,
                    coordinator_model_json, verify_command, plan_json,
                    integration_summary, applied_at_ms, created_at_ms, finished_at_ms
             FROM swarm_runs
             WHERE id = ?1",
            params![run_id],
            map_swarm_run_row,
        )
        .optional()?;
    let Some(mut run) = row else {
        return Ok(None);
    };
    let mut stmt = conn.prepare(
        "SELECT id, run_id, session_id, handle, role, brief,
                owned_paths_json, depends_on_json, provider_id, model_id, model_label,
                status, files_touched, added_lines, removed_lines,
                elapsed_ms, input_tokens, output_tokens, cost_usd, summary, error
         FROM swarm_workers
         WHERE run_id = ?1
         ORDER BY rowid ASC",
    )?;
    run.workers = stmt
        .query_map(params![run_id], map_swarm_worker_row)?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(Some(run))
}

fn query_swarm_worker(
    conn: &rusqlite::Connection,
    worker_id: &str,
) -> Result<Option<SwarmWorkerRecord>, StorageError> {
    conn.query_row(
        "SELECT id, run_id, session_id, handle, role, brief,
                owned_paths_json, depends_on_json, provider_id, model_id, model_label,
                status, files_touched, added_lines, removed_lines,
                elapsed_ms, input_tokens, output_tokens, cost_usd, summary, error
         FROM swarm_workers
         WHERE id = ?1",
        params![worker_id],
        map_swarm_worker_row,
    )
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
