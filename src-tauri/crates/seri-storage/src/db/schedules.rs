use rusqlite::{params, Connection, OptionalExtension, Row};
use uuid::Uuid;

use crate::error::StorageError;
use crate::models::{
    AutomationCapabilityGrant, AutomationDeliveryTarget, CreateScheduleInput, NewScheduleRunInput,
    ScheduleCadenceKind, ScheduleDeliveryReceipt, ScheduleMisfirePolicy, SchedulePhase,
    ScheduleRecord, ScheduleRunRecord, ScheduleRunStatus, ScheduleRunTriggerReason,
    ScheduleRuntimeState, ScheduleTargetKind, ScheduleTriggerKind, UpdateScheduleInput,
    UpdateScheduleRunInput,
};
use crate::redact::redact_text;

use super::projects::get_project_tx;
use super::{now_ms, Database};

const SCHEDULE_COLUMNS: &str =
    "id, project_id, name, prompt, cadence_kind, cadence_value, timezone,
    allow_web_tools, retention_days, max_duration_seconds, enabled, phase,
    next_run_at_ms, last_run_at_ms, consecutive_failures, backoff_until_ms,
    pause_reason, created_at_ms, updated_at_ms, target_kind, reflex_id,
    misfire_policy, misfire_window_seconds, model_provider, model_id,
    credential_kind, credential_id, reasoning_effort,
    capability_grants_json, delivery_targets_json, notify_only_on_actionable,
    reflex_params_json, target_session_id, trigger_kind, trigger_config_json";

const SCHEDULE_RUN_COLUMNS: &str = "id, schedule_id, project_id, session_id, status,
    trigger_reason, started_at_ms, finished_at_ms, summary, error,
    input_tokens, output_tokens, cost_usd, slot_scheduled_at_ms, dedupe_hash, created_at_ms,
    delivery_receipts_json, was_quiet";

const CATCH_UP_LAG_THRESHOLD_MS: i64 = 60_000;

fn normalize_opt_trimmed(value: Option<String>) -> Option<String> {
    value
        .as_deref()
        .map(str::trim)
        .filter(|v| !v.is_empty())
        .map(str::to_string)
}

impl Database {
    pub fn list_schedules(
        &self,
        project_id: Option<&str>,
    ) -> Result<Vec<ScheduleRecord>, StorageError> {
        let conn = self.read_lock()?;
        let mut records = Vec::new();
        match project_id {
            Some(pid) => {
                let sql = format!(
                    "SELECT {SCHEDULE_COLUMNS} FROM schedules WHERE project_id = ?1 ORDER BY created_at_ms DESC, rowid DESC"
                );
                let mut stmt = conn.prepare(&sql)?;
                let rows = stmt.query_map(params![pid], map_schedule_row)?;
                for row in rows {
                    records.push(row?);
                }
            }
            None => {
                let sql = format!(
                    "SELECT {SCHEDULE_COLUMNS} FROM schedules ORDER BY created_at_ms DESC, rowid DESC"
                );
                let mut stmt = conn.prepare(&sql)?;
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

    pub fn list_owned_enabled_os_event_schedules(
        &self,
    ) -> Result<Vec<ScheduleRecord>, StorageError> {
        let conn = self.read_lock()?;
        let sql = format!(
            "SELECT {SCHEDULE_COLUMNS}
             FROM schedules
             WHERE enabled = 1
               AND pause_reason IS NULL
               AND trigger_kind = 'os-event'
               AND trigger_config_json IS NOT NULL
               AND (owner_device_id IS NULL OR owner_device_id = (SELECT device_id FROM sync_device_state WHERE singleton = 1))
             ORDER BY created_at_ms ASC"
        );
        let mut stmt = conn.prepare(&sql)?;
        let rows = stmt.query_map([], map_schedule_row)?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row?);
        }
        Ok(out)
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
        let trigger_kind = input.trigger_kind;
        let trigger_config_json = input
            .trigger_config_json
            .as_deref()
            .map(str::trim)
            .filter(|v| !v.is_empty())
            .map(|v| redact_text(v).text);
        let cadence_value_owned = {
            let trimmed = input.cadence_value.trim();
            if trimmed.is_empty() && trigger_kind == ScheduleTriggerKind::OsEvent {
                "os_event".to_string()
            } else {
                trimmed.to_string()
            }
        };
        let cadence_value = cadence_value_owned.as_str();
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
        let misfire_policy = input.misfire_policy.unwrap_or_default();
        let misfire_window_seconds = input.misfire_window_seconds.unwrap_or(43_200);
        if misfire_window_seconds == 0 {
            return Err(StorageError::InvalidInput(
                "schedule misfire_window_seconds must be >= 1".to_string(),
            ));
        }
        let model_provider = normalize_opt_trimmed(input.model_provider);
        let model_id = normalize_opt_trimmed(input.model_id);
        let credential_kind = normalize_opt_trimmed(input.credential_kind);
        let credential_id = normalize_opt_trimmed(input.credential_id);
        let reasoning_effort = normalize_opt_trimmed(input.reasoning_effort);
        let capability_grants = input.capability_grants.unwrap_or_default();
        let delivery_targets = input.delivery_targets.unwrap_or_default();
        let notify_only_on_actionable = input.notify_only_on_actionable.unwrap_or(false);
        let reflex_params = match target_kind {
            ScheduleTargetKind::Reflex => input.reflex_params.unwrap_or_default(),
            ScheduleTargetKind::Prompt => std::collections::BTreeMap::new(),
        };
        let capability_grants_json = serde_json::to_string(&capability_grants)?;
        let delivery_targets_json = serde_json::to_string(&delivery_targets)?;
        let reflex_params_json = serde_json::to_string(&reflex_params)?;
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
                 pause_reason, created_at_ms, updated_at_ms, target_kind, reflex_id,
                 misfire_policy, misfire_window_seconds, model_provider, model_id,
                 credential_kind, credential_id, reasoning_effort,
                 capability_grants_json, delivery_targets_json, notify_only_on_actionable,
                 reflex_params_json, trigger_kind, trigger_config_json
             )
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, NULL, 0, NULL, NULL, ?14, ?14, ?15, ?16, ?17, ?18, ?19, ?20, ?21, ?22, ?23, ?24, ?25, ?26, ?27, ?28, ?29)",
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
                misfire_policy.as_str(),
                i64::from(misfire_window_seconds),
                model_provider,
                model_id,
                credential_kind,
                credential_id,
                reasoning_effort,
                capability_grants_json,
                delivery_targets_json,
                i64::from(notify_only_on_actionable),
                reflex_params_json,
                trigger_kind.as_str(),
                trigger_config_json,
            ],
        )?;

        Ok(ScheduleRecord {
            id,
            project_id: project_id.to_string(),
            name: redacted_name,
            prompt: redacted_prompt,
            trigger_kind,
            trigger_config_json,
            target_kind,
            reflex_id: normalized_reflex_id,
            target_session_id: None,
            reflex_params,
            cadence_kind: input.cadence_kind,
            cadence_value: cadence_value.to_string(),
            timezone,
            allow_web_tools,
            capability_grants,
            delivery_targets,
            notify_only_on_actionable,
            retention_days,
            max_duration_seconds,
            misfire_policy,
            misfire_window_seconds,
            model_provider,
            model_id,
            credential_kind,
            credential_id,
            reasoning_effort,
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
        let misfire_policy = input.misfire_policy.unwrap_or(existing.misfire_policy);
        let misfire_window_seconds = input
            .misfire_window_seconds
            .unwrap_or(existing.misfire_window_seconds);
        if misfire_window_seconds == 0 {
            return Err(StorageError::InvalidInput(
                "schedule misfire_window_seconds must be >= 1".to_string(),
            ));
        }
        let (model_provider, model_id, credential_kind, credential_id, reasoning_effort) =
            if input.clear_model_route == Some(true) {
                (None, None, None, None, None)
            } else {
                (
                    input
                        .model_provider
                        .map(|v| normalize_opt_trimmed(Some(v)))
                        .unwrap_or(existing.model_provider),
                    input
                        .model_id
                        .map(|v| normalize_opt_trimmed(Some(v)))
                        .unwrap_or(existing.model_id),
                    input
                        .credential_kind
                        .map(|v| normalize_opt_trimmed(Some(v)))
                        .unwrap_or(existing.credential_kind),
                    input
                        .credential_id
                        .map(|v| normalize_opt_trimmed(Some(v)))
                        .unwrap_or(existing.credential_id),
                    input
                        .reasoning_effort
                        .map(|v| normalize_opt_trimmed(Some(v)))
                        .unwrap_or(existing.reasoning_effort),
                )
            };
        let capability_grants = input
            .capability_grants
            .unwrap_or(existing.capability_grants);
        let delivery_targets = input.delivery_targets.unwrap_or(existing.delivery_targets);
        let notify_only_on_actionable = input
            .notify_only_on_actionable
            .unwrap_or(existing.notify_only_on_actionable);
        let reflex_params = match target_kind {
            ScheduleTargetKind::Prompt => std::collections::BTreeMap::new(),
            ScheduleTargetKind::Reflex => input.reflex_params.unwrap_or(existing.reflex_params),
        };
        let capability_grants_json = serde_json::to_string(&capability_grants)?;
        let delivery_targets_json = serde_json::to_string(&delivery_targets)?;
        let reflex_params_json = serde_json::to_string(&reflex_params)?;
        let trigger_kind = input.trigger_kind.unwrap_or(existing.trigger_kind);
        let trigger_config_json = match input.trigger_config_json {
            Some(raw) => {
                let trimmed = raw.trim();
                if trimmed.is_empty() {
                    None
                } else {
                    Some(redact_text(trimmed).text)
                }
            }
            None => existing.trigger_config_json,
        };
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
                 reflex_id = ?13,
                 misfire_policy = ?14,
                 misfire_window_seconds = ?15,
                 model_provider = ?16,
                 model_id = ?17,
                 credential_kind = ?18,
                 credential_id = ?19,
                 reasoning_effort = ?20,
                 capability_grants_json = ?21,
                 delivery_targets_json = ?22,
                 notify_only_on_actionable = ?23,
                 reflex_params_json = ?24,
                 trigger_kind = ?25,
                 trigger_config_json = ?26
             WHERE id = ?27",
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
                misfire_policy.as_str(),
                i64::from(misfire_window_seconds),
                model_provider,
                model_id,
                credential_kind,
                credential_id,
                reasoning_effort,
                capability_grants_json,
                delivery_targets_json,
                i64::from(notify_only_on_actionable),
                reflex_params_json,
                trigger_kind.as_str(),
                trigger_config_json,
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
            let sql = format!(
                "SELECT {SCHEDULE_COLUMNS}
                 FROM schedules
                 WHERE enabled = 1
                   AND pause_reason IS NULL
                   AND phase = 'idle'
                   AND trigger_kind != 'os-event'
                   AND next_run_at_ms IS NOT NULL
                   AND next_run_at_ms <= ?1
                   AND (backoff_until_ms IS NULL OR backoff_until_ms <= ?1)
                   AND (owner_device_id IS NULL OR owner_device_id = (SELECT device_id FROM sync_device_state WHERE singleton = 1))
                 ORDER BY next_run_at_ms ASC, created_at_ms ASC"
            );
            let mut stmt = tx.prepare(&sql)?;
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
            let slot_scheduled_at_ms = schedule.next_run_at_ms;
            let trigger_reason = match slot_scheduled_at_ms {
                Some(slot) if now_ms.saturating_sub(slot) > CATCH_UP_LAG_THRESHOLD_MS => {
                    ScheduleRunTriggerReason::CatchUp
                }
                _ => ScheduleRunTriggerReason::Scheduled,
            };
            let run_id = Uuid::new_v4().to_string();
            tx.execute(
                "INSERT INTO schedule_runs (
                     id, schedule_id, project_id, session_id, status, trigger_reason,
                     started_at_ms, finished_at_ms, summary, error,
                     input_tokens, output_tokens, cost_usd, slot_scheduled_at_ms, dedupe_hash, created_at_ms
                 )
                 VALUES (?1, ?2, ?3, NULL, 'claimed', ?4, ?5, NULL, NULL, NULL, 0, 0, 0.0, ?6, NULL, ?5)",
                params![
                    run_id,
                    schedule.id,
                    schedule.project_id,
                    trigger_reason.as_str(),
                    now_ms,
                    slot_scheduled_at_ms,
                ],
            )?;

            let updated_schedule = get_schedule_tx(&tx, &schedule.id)?
                .ok_or_else(|| StorageError::NotFound(format!("schedule '{}'", schedule.id)))?;
            let run = ScheduleRunRecord {
                id: run_id,
                schedule_id: schedule.id,
                project_id: schedule.project_id,
                session_id: None,
                status: ScheduleRunStatus::Claimed,
                trigger_reason,
                started_at_ms: now_ms,
                finished_at_ms: None,
                summary: None,
                error: None,
                input_tokens: 0,
                output_tokens: 0,
                cost_usd: 0.0,
                slot_scheduled_at_ms,
                dedupe_hash: None,
                delivery_receipts: Vec::new(),
                was_quiet: false,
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
                 id, schedule_id, project_id, session_id, status, trigger_reason,
                 started_at_ms, finished_at_ms, summary, error,
                 input_tokens, output_tokens, cost_usd, slot_scheduled_at_ms, dedupe_hash, created_at_ms
             )
             VALUES (?1, ?2, ?3, NULL, 'claimed', 'manual', ?4, NULL, NULL, NULL, 0, 0, 0.0, NULL, NULL, ?4)",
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
            trigger_reason: ScheduleRunTriggerReason::Manual,
            started_at_ms: now_ms,
            finished_at_ms: None,
            summary: None,
            error: None,
            input_tokens: 0,
            output_tokens: 0,
            cost_usd: 0.0,
            slot_scheduled_at_ms: None,
            dedupe_hash: None,
            delivery_receipts: Vec::new(),
            was_quiet: false,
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
        let sql = format!(
            "SELECT {SCHEDULE_COLUMNS}
             FROM schedules
             WHERE target_session_id = ?1
             ORDER BY created_at_ms DESC
             LIMIT 1"
        );
        conn.query_row(&sql, params![session_id], map_schedule_row)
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
        let sql = format!(
            "SELECT {SCHEDULE_RUN_COLUMNS}
             FROM schedule_runs
             WHERE schedule_id = ?1
             ORDER BY started_at_ms DESC, rowid DESC
             LIMIT ?2"
        );
        let mut stmt = conn.prepare(&sql)?;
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
        let sql = format!(
            "SELECT {SCHEDULE_RUN_COLUMNS}
             FROM schedule_runs
             WHERE status = ?1
             ORDER BY started_at_ms ASC, rowid ASC"
        );
        let mut stmt = conn.prepare(&sql)?;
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
        let dedupe_hash = normalize_opt_trimmed(input.dedupe_hash);
        let delivery_receipts_json = serde_json::to_string(&input.delivery_receipts)?;

        conn.execute(
            "INSERT INTO schedule_runs (
                 id, schedule_id, project_id, session_id, status, trigger_reason,
                 started_at_ms, finished_at_ms, summary, error,
                 input_tokens, output_tokens, cost_usd, slot_scheduled_at_ms, dedupe_hash, created_at_ms,
                 delivery_receipts_json, was_quiet
             )
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18)",
            params![
                id,
                input.schedule_id,
                input.project_id,
                input.session_id,
                input.status.as_str(),
                input.trigger_reason.as_str(),
                input.started_at_ms,
                input.finished_at_ms,
                summary,
                error,
                input.input_tokens as i64,
                input.output_tokens as i64,
                input.cost_usd,
                input.slot_scheduled_at_ms,
                dedupe_hash,
                created_at_ms,
                delivery_receipts_json,
                i64::from(input.was_quiet),
            ],
        )?;

        Ok(ScheduleRunRecord {
            id,
            schedule_id: input.schedule_id,
            project_id: input.project_id,
            session_id: input.session_id,
            status: input.status,
            trigger_reason: input.trigger_reason,
            started_at_ms: input.started_at_ms,
            finished_at_ms: input.finished_at_ms,
            summary,
            error,
            input_tokens: input.input_tokens,
            output_tokens: input.output_tokens,
            cost_usd: input.cost_usd,
            slot_scheduled_at_ms: input.slot_scheduled_at_ms,
            dedupe_hash,
            delivery_receipts: input.delivery_receipts,
            was_quiet: input.was_quiet,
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
        let input_tokens = update.input_tokens.unwrap_or(existing.input_tokens);
        let output_tokens = update.output_tokens.unwrap_or(existing.output_tokens);
        let cost_usd = update.cost_usd.unwrap_or(existing.cost_usd);
        let dedupe_hash = match update.dedupe_hash {
            Some(opt) => normalize_opt_trimmed(opt),
            None => existing.dedupe_hash,
        };
        let delivery_receipts = update
            .delivery_receipts
            .unwrap_or(existing.delivery_receipts);
        let delivery_receipts_json = serde_json::to_string(&delivery_receipts)?;
        let was_quiet = update.was_quiet.unwrap_or(existing.was_quiet);

        conn.execute(
            "UPDATE schedule_runs
             SET session_id = ?1,
                 status = ?2,
                 finished_at_ms = ?3,
                 summary = ?4,
                 error = ?5,
                 input_tokens = ?6,
                 output_tokens = ?7,
                 cost_usd = ?8,
                 dedupe_hash = ?9,
                 delivery_receipts_json = ?10,
                 was_quiet = ?11
             WHERE id = ?12",
            params![
                session_id,
                status.as_str(),
                finished_at_ms,
                summary,
                error,
                input_tokens as i64,
                output_tokens as i64,
                cost_usd,
                dedupe_hash,
                delivery_receipts_json,
                i64::from(was_quiet),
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
        let mut conn = self.lock()?;
        let tx = conn.transaction()?;

        let pruned_session_ids: Vec<String> = {
            let mut stmt = tx.prepare(
                "SELECT session_id
                 FROM schedule_runs
                 WHERE schedule_id = ?1
                   AND status NOT IN ('claimed', 'running')
                   AND COALESCE(finished_at_ms, started_at_ms) < ?2
                   AND session_id IS NOT NULL",
            )?;
            let rows = stmt.query_map(params![schedule_id, cutoff_ms], |row| {
                row.get::<_, String>(0)
            })?;
            let mut ids = Vec::new();
            for row in rows {
                ids.push(row?);
            }
            ids
        };

        let deleted = tx.execute(
            "DELETE FROM schedule_runs
             WHERE schedule_id = ?1
               AND status NOT IN ('claimed', 'running')
               AND COALESCE(finished_at_ms, started_at_ms) < ?2",
            params![schedule_id, cutoff_ms],
        )?;

        for session_id in pruned_session_ids {
            let _ = tx.execute(
                "DELETE FROM sessions WHERE id = ?1 AND session_origin = 'automation'",
                params![session_id],
            );
        }

        tx.commit()?;
        Ok(deleted)
    }
}

fn get_schedule_tx(conn: &Connection, id: &str) -> Result<Option<ScheduleRecord>, StorageError> {
    let sql = format!("SELECT {SCHEDULE_COLUMNS} FROM schedules WHERE id = ?1");
    conn.query_row(&sql, params![id], map_schedule_row)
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

    let misfire_str: String = row.get(21)?;
    let misfire_policy = ScheduleMisfirePolicy::from_db_str(&misfire_str).ok_or_else(|| {
        rusqlite::Error::FromSqlConversionFailure(
            21,
            rusqlite::types::Type::Text,
            Box::new(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                format!("unknown schedule misfire_policy '{misfire_str}'"),
            )),
        )
    })?;

    let allow_web_int: i64 = row.get(7)?;
    let enabled_int: i64 = row.get(10)?;
    let grants_raw: String = row.get(28)?;
    let targets_raw: String = row.get(29)?;
    let notify_only_int: i64 = row.get(30)?;
    let reflex_params_raw: String = row.get(31)?;
    let capability_grants: Vec<AutomationCapabilityGrant> =
        serde_json::from_str(&grants_raw).unwrap_or_default();
    let delivery_targets: Vec<AutomationDeliveryTarget> =
        serde_json::from_str(&targets_raw).unwrap_or_default();
    let reflex_params: std::collections::BTreeMap<String, String> =
        serde_json::from_str(&reflex_params_raw).unwrap_or_default();

    let trigger_kind_str: String = row.get(33)?;
    let trigger_kind =
        ScheduleTriggerKind::from_db_str(&trigger_kind_str).unwrap_or(ScheduleTriggerKind::Cron);
    let trigger_config_json: Option<String> = row.get(34)?;

    Ok(ScheduleRecord {
        id: row.get(0)?,
        project_id: row.get(1)?,
        name: row.get(2)?,
        prompt: row.get(3)?,
        trigger_kind,
        trigger_config_json,
        target_kind,
        reflex_id: row.get(20)?,
        target_session_id: row.get(32)?,
        reflex_params,
        cadence_kind,
        cadence_value: row.get(5)?,
        timezone: row.get(6)?,
        allow_web_tools: allow_web_int != 0,
        capability_grants,
        delivery_targets,
        notify_only_on_actionable: notify_only_int != 0,
        retention_days: map_required_u32(row, 8)?,
        max_duration_seconds: map_required_u32(row, 9)?,
        misfire_policy,
        misfire_window_seconds: map_required_u32(row, 22)?,
        model_provider: row.get(23)?,
        model_id: row.get(24)?,
        credential_kind: row.get(25)?,
        credential_id: row.get(26)?,
        reasoning_effort: row.get(27)?,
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
    let sql = format!("SELECT {SCHEDULE_RUN_COLUMNS} FROM schedule_runs WHERE id = ?1");
    conn.query_row(&sql, params![id], map_schedule_run_row)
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
    let trigger_str: String = row.get(5)?;
    let trigger_reason = ScheduleRunTriggerReason::from_db_str(&trigger_str).ok_or_else(|| {
        rusqlite::Error::FromSqlConversionFailure(
            5,
            rusqlite::types::Type::Text,
            Box::new(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                format!("unknown schedule run trigger_reason '{trigger_str}'"),
            )),
        )
    })?;
    let input_tokens_raw: i64 = row.get(10)?;
    let output_tokens_raw: i64 = row.get(11)?;
    let receipts_raw: String = row.get(16)?;
    let was_quiet_int: i64 = row.get(17)?;
    let delivery_receipts: Vec<ScheduleDeliveryReceipt> =
        serde_json::from_str(&receipts_raw).unwrap_or_default();

    Ok(ScheduleRunRecord {
        id: row.get(0)?,
        schedule_id: row.get(1)?,
        project_id: row.get(2)?,
        session_id: row.get(3)?,
        status,
        trigger_reason,
        started_at_ms: row.get(6)?,
        finished_at_ms: row.get(7)?,
        summary: row.get(8)?,
        error: row.get(9)?,
        input_tokens: u64::try_from(input_tokens_raw.max(0)).unwrap_or(0),
        output_tokens: u64::try_from(output_tokens_raw.max(0)).unwrap_or(0),
        cost_usd: row.get(12)?,
        slot_scheduled_at_ms: row.get(13)?,
        dedupe_hash: row.get(14)?,
        delivery_receipts,
        was_quiet: was_quiet_int != 0,
        created_at_ms: row.get(15)?,
    })
}
