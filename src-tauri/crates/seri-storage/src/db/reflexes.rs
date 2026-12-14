use std::collections::BTreeMap;

use rusqlite::{params, OptionalExtension, Row};
use uuid::Uuid;

use crate::error::StorageError;
use crate::models::{
    ReflexOverlayFileDiff, ReflexOverlaySummary, ReflexParam, ReflexRecord, ReflexRunRecord,
    ReflexRunStatus, ReflexStep, ReflexStepResult, SaveReflexInput,
};
use crate::redact::redact_text;

use super::{now_ms, Database};

const MAX_REFLEX_NAME_CHARS: usize = 120;
const MAX_REFLEX_DESC_CHARS: usize = 600;
const MAX_REFLEX_STEPS: usize = 64;
const MAX_REFLEX_PARAMS: usize = 24;

impl Database {
    pub fn save_reflex(&self, input: SaveReflexInput) -> Result<ReflexRecord, StorageError> {
        let name = input.name.trim();
        if name.is_empty() || name.chars().count() > MAX_REFLEX_NAME_CHARS {
            return Err(StorageError::InvalidInput(format!(
                "reflex name must be 1..={MAX_REFLEX_NAME_CHARS} characters"
            )));
        }
        let description = input.description.trim();
        if description.chars().count() > MAX_REFLEX_DESC_CHARS {
            return Err(StorageError::InvalidInput(format!(
                "reflex description exceeds {MAX_REFLEX_DESC_CHARS} characters"
            )));
        }
        if input.steps.is_empty() || input.steps.len() > MAX_REFLEX_STEPS {
            return Err(StorageError::InvalidInput(format!(
                "reflex must have 1..={MAX_REFLEX_STEPS} steps"
            )));
        }
        if input.params.len() > MAX_REFLEX_PARAMS {
            return Err(StorageError::InvalidInput(format!(
                "reflex may define at most {MAX_REFLEX_PARAMS} parameters"
            )));
        }

        let sanitized_name = redact_text(name).text;
        let sanitized_desc = redact_text(description).text;
        let sanitized_params: Vec<ReflexParam> = input
            .params
            .into_iter()
            .map(|p| ReflexParam {
                name: p.name.trim().to_string(),
                label: redact_text(p.label.trim()).text,
                default_value: redact_text(&p.default_value).text,
                required: p.required,
            })
            .collect();
        let sanitized_steps: Vec<ReflexStep> = input
            .steps
            .into_iter()
            .map(|s| ReflexStep {
                id: s.id.trim().to_string(),
                label: redact_text(s.label.trim()).text,
                tool_name: s.tool_name.trim().to_string(),
                arguments_json: redact_text(&s.arguments_json).text,
                assertions: s.assertions,
                continue_on_error: s.continue_on_error,
            })
            .collect();

        let params_json = serde_json::to_string(&sanitized_params)?;
        let steps_json = serde_json::to_string(&sanitized_steps)?;
        let now = now_ms();
        let conn = self.lock()?;

        if let Some(existing_id) = input.id.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
            let changed = conn.execute(
                "UPDATE reflexes
                 SET name = ?1, description = ?2, params_json = ?3, steps_json = ?4,
                     allow_self_heal = ?5, version = version + 1, updated_at_ms = ?6
                 WHERE id = ?7",
                params![
                    sanitized_name,
                    sanitized_desc,
                    params_json,
                    steps_json,
                    if input.allow_self_heal { 1i64 } else { 0i64 },
                    now,
                    existing_id,
                ],
            )?;
            if changed == 0 {
                return Err(StorageError::NotFound(format!("reflex '{existing_id}'")));
            }
            return query_reflex_by_id(&conn, existing_id)?
                .ok_or_else(|| StorageError::NotFound(format!("reflex '{existing_id}'")));
        }

        let id = Uuid::new_v4().to_string();
        conn.execute(
            "INSERT INTO reflexes (
                id, project_id, name, description, source_session_id,
                params_json, steps_json, allow_self_heal, version,
                run_count, last_run_at_ms, last_status, created_at_ms, updated_at_ms
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, 1, 0, NULL, NULL, ?9, ?9)",
            params![
                id,
                input.project_id,
                sanitized_name,
                sanitized_desc,
                input.source_session_id,
                params_json,
                steps_json,
                if input.allow_self_heal { 1i64 } else { 0i64 },
                now,
            ],
        )?;

        query_reflex_by_id(&conn, &id)?
            .ok_or_else(|| StorageError::NotFound(format!("reflex '{id}'")))
    }

    pub fn get_reflex(&self, id: &str) -> Result<Option<ReflexRecord>, StorageError> {
        let conn = self.read_lock()?;
        query_reflex_by_id(&conn, id)
    }

    pub fn list_reflexes(
        &self,
        project_id: Option<&str>,
    ) -> Result<Vec<ReflexRecord>, StorageError> {
        let conn = self.read_lock()?;
        if let Some(pid) = project_id {
            let mut stmt = conn.prepare(
                "SELECT id, project_id, name, description, source_session_id,
                        params_json, steps_json, allow_self_heal, version,
                        run_count, last_run_at_ms, last_status, created_at_ms, updated_at_ms
                 FROM reflexes
                 WHERE project_id = ?1
                 ORDER BY updated_at_ms DESC",
            )?;
            let rows = stmt
                .query_map(params![pid], map_reflex_row)?
                .collect::<Result<Vec<_>, _>>()?;
            Ok(rows)
        } else {
            let mut stmt = conn.prepare(
                "SELECT id, project_id, name, description, source_session_id,
                        params_json, steps_json, allow_self_heal, version,
                        run_count, last_run_at_ms, last_status, created_at_ms, updated_at_ms
                 FROM reflexes
                 ORDER BY updated_at_ms DESC",
            )?;
            let rows = stmt
                .query_map([], map_reflex_row)?
                .collect::<Result<Vec<_>, _>>()?;
            Ok(rows)
        }
    }

    pub fn delete_reflex(&self, id: &str) -> Result<bool, StorageError> {
        let conn = self.lock()?;
        let affected = conn.execute("DELETE FROM reflexes WHERE id = ?1", params![id])?;
        Ok(affected > 0)
    }

    pub fn apply_reflex_steps_patch(
        &self,
        reflex_id: &str,
        steps: &[ReflexStep],
    ) -> Result<ReflexRecord, StorageError> {
        if steps.is_empty() || steps.len() > MAX_REFLEX_STEPS {
            return Err(StorageError::InvalidInput(format!(
                "reflex patch must contain 1..={MAX_REFLEX_STEPS} steps"
            )));
        }
        let sanitized_steps: Vec<ReflexStep> = steps
            .iter()
            .map(|s| ReflexStep {
                id: s.id.trim().to_string(),
                label: redact_text(s.label.trim()).text,
                tool_name: s.tool_name.trim().to_string(),
                arguments_json: redact_text(&s.arguments_json).text,
                assertions: s.assertions.clone(),
                continue_on_error: s.continue_on_error,
            })
            .collect();
        let steps_json = serde_json::to_string(&sanitized_steps)?;
        let now = now_ms();
        let conn = self.lock()?;
        let changed = conn.execute(
            "UPDATE reflexes
             SET steps_json = ?1, version = version + 1, updated_at_ms = ?2
             WHERE id = ?3",
            params![steps_json, now, reflex_id],
        )?;
        if changed == 0 {
            return Err(StorageError::NotFound(format!("reflex '{reflex_id}'")));
        }
        query_reflex_by_id(&conn, reflex_id)?
            .ok_or_else(|| StorageError::NotFound(format!("reflex '{reflex_id}'")))
    }

    pub fn insert_reflex_run(
        &self,
        reflex_id: &str,
        project_id: &str,
        param_values: &BTreeMap<String, String>,
    ) -> Result<ReflexRunRecord, StorageError> {
        let id = Uuid::new_v4().to_string();
        let now = now_ms();
        let redacted_params: BTreeMap<String, String> = param_values
            .iter()
            .map(|(k, v)| (k.clone(), redact_text(v).text))
            .collect();
        let params_json = serde_json::to_string(&redacted_params)?;
        let conn = self.lock()?;
        conn.execute(
            "INSERT INTO reflex_runs (
                id, reflex_id, project_id, status, param_values_json,
                step_results_json, total_duration_ms, total_tokens,
                healed_steps, patch_proposal_id, started_at_ms, finished_at_ms
             ) VALUES (?1, ?2, ?3, 'running', ?4, '[]', 0, 0, 0, NULL, ?5, NULL)",
            params![id, reflex_id, project_id, params_json, now],
        )?;
        conn.execute(
            "UPDATE reflexes
             SET last_status = 'running', last_run_at_ms = ?1
             WHERE id = ?2",
            params![now, reflex_id],
        )?;
        Ok(ReflexRunRecord {
            id,
            reflex_id: reflex_id.to_string(),
            project_id: project_id.to_string(),
            status: ReflexRunStatus::Running,
            param_values: redacted_params,
            step_results: Vec::new(),
            total_duration_ms: 0,
            total_tokens: 0,
            healed_steps: 0,
            patch_proposal_id: None,
            overlay: None,
            started_at_ms: now,
            finished_at_ms: None,
        })
    }

    pub fn get_reflex_run(&self, run_id: &str) -> Result<Option<ReflexRunRecord>, StorageError> {
        let conn = self.read_lock()?;
        query_reflex_run_by_id(&conn, run_id)
    }

    pub fn update_reflex_run_overlay(
        &self,
        run_id: &str,
        overlay: Option<&ReflexOverlaySummary>,
    ) -> Result<ReflexRunRecord, StorageError> {
        let overlay_json = match overlay {
            Some(summary) => Some(serde_json::to_string(&sanitize_overlay_summary(summary))?),
            None => None,
        };
        let conn = self.lock()?;
        let changed = conn.execute(
            "UPDATE reflex_runs
             SET overlay_json = ?1
             WHERE id = ?2",
            params![overlay_json, run_id],
        )?;
        if changed == 0 {
            return Err(StorageError::NotFound(format!("reflex run '{run_id}'")));
        }
        query_reflex_run_by_id(&conn, run_id)?
            .ok_or_else(|| StorageError::NotFound(format!("reflex run '{run_id}'")))
    }

    #[allow(clippy::too_many_arguments)]
    pub fn finish_reflex_run(
        &self,
        run_id: &str,
        reflex_id: &str,
        status: ReflexRunStatus,
        step_results: &[ReflexStepResult],
        total_duration_ms: u64,
        total_tokens: u32,
        healed_steps: u32,
        patch_proposal_id: Option<&str>,
    ) -> Result<ReflexRunRecord, StorageError> {
        let now = now_ms();
        let redacted_results: Vec<ReflexStepResult> = step_results
            .iter()
            .map(|r| ReflexStepResult {
                step_id: r.step_id.clone(),
                label: redact_text(&r.label).text,
                tool_name: r.tool_name.clone(),
                status: r.status,
                duration_ms: r.duration_ms,
                tokens_used: r.tokens_used,
                healed: r.healed,
                heal_reason: r.heal_reason.as_deref().map(|s| redact_text(s).text),
                repaired_arguments_json: r
                    .repaired_arguments_json
                    .as_deref()
                    .map(|s| redact_text(s).text),
                assertion_summary: redact_text(&r.assertion_summary).text,
                output_preview: redact_text(&r.output_preview).text,
                error: r.error.as_deref().map(|s| redact_text(s).text),
            })
            .collect();
        let results_json = serde_json::to_string(&redacted_results)?;
        let conn = self.lock()?;
        conn.execute(
            "UPDATE reflex_runs
             SET status = ?1, step_results_json = ?2, total_duration_ms = ?3,
                 total_tokens = ?4, healed_steps = ?5, patch_proposal_id = ?6,
                 finished_at_ms = ?7
             WHERE id = ?8",
            params![
                status.as_str(),
                results_json,
                total_duration_ms as i64,
                total_tokens as i64,
                healed_steps as i64,
                patch_proposal_id,
                now,
                run_id,
            ],
        )?;
        conn.execute(
            "UPDATE reflexes
             SET run_count = run_count + 1, last_run_at_ms = ?1, last_status = ?2, updated_at_ms = ?1
             WHERE id = ?3",
            params![now, status.as_str(), reflex_id],
        )?;
        query_reflex_run_by_id(&conn, run_id)?
            .ok_or_else(|| StorageError::NotFound(format!("reflex run '{run_id}'")))
    }

    pub fn list_reflex_runs(
        &self,
        reflex_id: &str,
        limit: usize,
    ) -> Result<Vec<ReflexRunRecord>, StorageError> {
        let conn = self.read_lock()?;
        let capped = limit.clamp(1, 100) as i64;
        let mut stmt = conn.prepare(
            "SELECT id, reflex_id, project_id, status, param_values_json,
                    step_results_json, total_duration_ms, total_tokens,
                    healed_steps, patch_proposal_id, started_at_ms, finished_at_ms, overlay_json
             FROM reflex_runs
             WHERE reflex_id = ?1
             ORDER BY started_at_ms DESC
             LIMIT ?2",
        )?;
        let rows = stmt
            .query_map(params![reflex_id, capped], map_reflex_run_row)?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(rows)
    }
}

fn query_reflex_by_id(
    conn: &rusqlite::Connection,
    id: &str,
) -> Result<Option<ReflexRecord>, StorageError> {
    conn.query_row(
        "SELECT id, project_id, name, description, source_session_id,
                params_json, steps_json, allow_self_heal, version,
                run_count, last_run_at_ms, last_status, created_at_ms, updated_at_ms
         FROM reflexes
         WHERE id = ?1",
        params![id],
        map_reflex_row,
    )
    .optional()
    .map_err(StorageError::from)
}

fn query_reflex_run_by_id(
    conn: &rusqlite::Connection,
    id: &str,
) -> Result<Option<ReflexRunRecord>, StorageError> {
    conn.query_row(
        "SELECT id, reflex_id, project_id, status, param_values_json,
                step_results_json, total_duration_ms, total_tokens,
                healed_steps, patch_proposal_id, started_at_ms, finished_at_ms, overlay_json
         FROM reflex_runs
         WHERE id = ?1",
        params![id],
        map_reflex_run_row,
    )
    .optional()
    .map_err(StorageError::from)
}

fn sanitize_overlay_summary(summary: &ReflexOverlaySummary) -> ReflexOverlaySummary {
    ReflexOverlaySummary {
        status: summary.status,
        files_changed: summary.files_changed,
        additions: summary.additions,
        deletions: summary.deletions,
        files: summary
            .files
            .iter()
            .map(|f| ReflexOverlayFileDiff {
                path: redact_text(&f.path).text,
                additions: f.additions,
                deletions: f.deletions,
                unified_diff: redact_text(&f.unified_diff).text,
            })
            .collect(),
    }
}

fn map_reflex_row(row: &Row<'_>) -> rusqlite::Result<ReflexRecord> {
    let params_raw: String = row.get(5)?;
    let steps_raw: String = row.get(6)?;
    let allow_self_heal: i64 = row.get(7)?;
    let version: i64 = row.get(8)?;
    let run_count: i64 = row.get(9)?;
    let last_status_raw: Option<String> = row.get(11)?;

    let params: Vec<ReflexParam> = serde_json::from_str(&params_raw).unwrap_or_default();
    let steps: Vec<ReflexStep> = serde_json::from_str(&steps_raw).unwrap_or_default();
    let last_status = last_status_raw
        .as_deref()
        .and_then(ReflexRunStatus::from_db_str);

    Ok(ReflexRecord {
        id: row.get(0)?,
        project_id: row.get(1)?,
        name: row.get(2)?,
        description: row.get(3)?,
        source_session_id: row.get(4)?,
        params,
        steps,
        allow_self_heal: allow_self_heal != 0,
        version: u32::try_from(version.max(1)).unwrap_or(1),
        run_count: u32::try_from(run_count.max(0)).unwrap_or(0),
        last_run_at_ms: row.get(10)?,
        last_status,
        created_at_ms: row.get(12)?,
        updated_at_ms: row.get(13)?,
    })
}

fn map_reflex_run_row(row: &Row<'_>) -> rusqlite::Result<ReflexRunRecord> {
    let status_raw: String = row.get(3)?;
    let params_raw: String = row.get(4)?;
    let results_raw: String = row.get(5)?;
    let total_duration_ms: i64 = row.get(6)?;
    let total_tokens: i64 = row.get(7)?;
    let healed_steps: i64 = row.get(8)?;

    let status = ReflexRunStatus::from_db_str(&status_raw).unwrap_or(ReflexRunStatus::Failed);
    let param_values: BTreeMap<String, String> =
        serde_json::from_str(&params_raw).unwrap_or_default();
    let step_results: Vec<ReflexStepResult> =
        serde_json::from_str(&results_raw).unwrap_or_default();

    let overlay_raw: Option<String> = row.get(12)?;
    let overlay: Option<ReflexOverlaySummary> = overlay_raw
        .as_deref()
        .and_then(|raw| serde_json::from_str(raw).ok());

    Ok(ReflexRunRecord {
        id: row.get(0)?,
        reflex_id: row.get(1)?,
        project_id: row.get(2)?,
        status,
        param_values,
        step_results,
        total_duration_ms: u64::try_from(total_duration_ms.max(0)).unwrap_or(0),
        total_tokens: u32::try_from(total_tokens.max(0)).unwrap_or(0),
        healed_steps: u32::try_from(healed_steps.max(0)).unwrap_or(0),
        patch_proposal_id: row.get(9)?,
        overlay,
        started_at_ms: row.get(10)?,
        finished_at_ms: row.get(11)?,
    })
}
