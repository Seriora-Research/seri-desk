use std::future::Future;
use std::pin::Pin;
use std::str::FromStr;

use chrono::{DateTime, FixedOffset, Local, TimeZone, Utc};
use cron::Schedule as CronSchedule;
use serde_json::Value;
use seri_providers::ToolDefinition;
use seri_storage::models::{
    CreateScheduleInput, NewScheduleRunInput, ScheduleCadenceKind, ScheduleDeliveryReceipt,
    ScheduleMisfirePolicy, SchedulePhase, ScheduleRecord, ScheduleRunRecord, ScheduleRunStatus,
    ScheduleRunTriggerReason, ScheduleRuntimeState, UpdateScheduleInput, UpdateScheduleRunInput,
};
use seri_storage::Database;
use tokio_util::sync::CancellationToken;

use crate::error::CoreError;
use crate::events::DenialKind;
use crate::loop_engine::{ToolCallContext, ToolExecutionOutcome, ToolExecutor};

pub const MIN_INTERVAL_SECONDS: u64 = 10;
pub const MAX_INTERVAL_SECONDS: u64 = 30 * 24 * 60 * 60;
pub const DEFAULT_RETENTION_DAYS: u32 = 30;
pub const MAX_RETENTION_DAYS: u32 = 3650;
pub const DEFAULT_MAX_DURATION_SECONDS: u32 = 300;
pub const MIN_SCHEDULE_DURATION_SECONDS: u32 = 10;
pub const MAX_SCHEDULE_DURATION_SECONDS: u32 = 3600;
pub const DEFAULT_BACKOFF_BASE_MS: i64 = 60_000;
pub const MAX_BACKOFF_MS: i64 = 24 * 60 * 60 * 1_000;
pub const TRANSIENT_MAX_BACKOFF_MS: i64 = 60 * 60 * 1_000;
pub const AUTO_PAUSE_FAILURE_THRESHOLD: u32 = 3;
pub const TRANSIENT_AUTO_PAUSE_THRESHOLD: u32 = 8;
pub const DEFAULT_MISFIRE_WINDOW_SECONDS: u32 = 43_200;
pub const MAX_MISFIRE_WINDOW_SECONDS: u32 = 7 * 24 * 60 * 60;
pub const SHORT_INTERVAL_SKIP_THRESHOLD_SECS: u64 = 1_800;
pub const DEFAULT_WAKE_JUMP_THRESHOLD_MS: i64 = 120_000;
pub const MS_PER_DAY: i64 = 24 * 60 * 60 * 1_000;
pub const INTERRUPTED_RUN_ERROR: &str = "Interrupted by app restart or system sleep";

pub const SCHEDULED_READ_ONLY_TOOLS: &[&str] = &["read_file", "glob", "grep"];
pub const SCHEDULED_WEB_TOOLS: &[&str] = &["web_fetch", "web_search"];

#[derive(Debug, Clone)]
pub enum Cadence {
    Once(DateTime<FixedOffset>),
    Interval {
        seconds: u64,
    },
    Cron {
        normalized: String,
        schedule: Box<CronSchedule>,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScheduleTimezone {
    Local,
    Utc,
    FixedOffset(FixedOffset),
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum RunFailureKind {
    #[default]
    Generic,
    AuthOrConfig,
    Transient,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct RunTelemetry {
    pub input_tokens: u64,
    pub output_tokens: u64,
    pub cost_usd: f64,
    pub dedupe_hash: Option<String>,
    pub delivery_receipts: Vec<ScheduleDeliveryReceipt>,
    pub was_quiet: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub enum RunOutcome {
    Ok {
        summary: String,
    },
    OkWithTelemetry {
        summary: String,
        telemetry: RunTelemetry,
    },
    TimedOut {
        error: String,
    },
    Failed {
        error: String,
    },
    FailedWithKind {
        error: String,
        kind: RunFailureKind,
    },
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RecoveryReport {
    pub interrupted_runs: usize,
    pub reset_schedules: usize,
    pub skipped_schedules: usize,
    pub catch_up_schedules: usize,
    pub wake_jump_detected: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ClaimedScheduleRun {
    pub schedule: ScheduleRecord,
    pub run: ScheduleRunRecord,
}

pub fn parse_timezone(raw: &str) -> Result<ScheduleTimezone, CoreError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.eq_ignore_ascii_case("local") {
        return Ok(ScheduleTimezone::Local);
    }
    if trimmed.eq_ignore_ascii_case("utc") || trimmed.eq_ignore_ascii_case("z") {
        return Ok(ScheduleTimezone::Utc);
    }
    if let Ok(offset) = FixedOffset::from_str(trimmed) {
        return Ok(ScheduleTimezone::FixedOffset(offset));
    }
    Err(CoreError::Scheduler(format!(
        "unsupported timezone \"{trimmed}\": expected \"local\", \"UTC\", or a fixed offset like \"+02:00\" / \"-05:00\""
    )))
}

pub fn parse_cadence(kind: ScheduleCadenceKind, value: &str) -> Result<Cadence, CoreError> {
    let trimmed = value.trim();
    if trimmed.is_empty() {
        return Err(CoreError::Scheduler(
            "schedule cadence value must not be empty".to_string(),
        ));
    }

    match kind {
        ScheduleCadenceKind::Once => {
            let dt = DateTime::parse_from_rfc3339(trimmed).map_err(|err| {
                CoreError::Scheduler(format!(
                    "invalid RFC 3339 once timestamp \"{trimmed}\": {err}"
                ))
            })?;
            Ok(Cadence::Once(dt))
        }
        ScheduleCadenceKind::Interval => {
            let seconds = trimmed.parse::<u64>().map_err(|err| {
                CoreError::Scheduler(format!(
                    "invalid interval seconds \"{trimmed}\": expected positive integer ({err})"
                ))
            })?;
            if !(MIN_INTERVAL_SECONDS..=MAX_INTERVAL_SECONDS).contains(&seconds) {
                return Err(CoreError::Scheduler(format!(
                    "interval must be between {MIN_INTERVAL_SECONDS}s and {MAX_INTERVAL_SECONDS}s (got {seconds}s)"
                )));
            }
            Ok(Cadence::Interval { seconds })
        }
        ScheduleCadenceKind::Cron => {
            let normalized = normalize_cron_expression(trimmed)?;
            let schedule = CronSchedule::from_str(&normalized).map_err(|err| {
                CoreError::Scheduler(format!("invalid cron expression \"{trimmed}\": {err}"))
            })?;
            Ok(Cadence::Cron {
                normalized,
                schedule: Box::new(schedule),
            })
        }
    }
}

pub fn normalize_cron_expression(raw: &str) -> Result<String, CoreError> {
    let fields: Vec<&str> = raw.split_whitespace().collect();
    match fields.len() {
        5 => {
            let dow = normalize_posix_dow_field(fields[4])?;
            Ok(format!(
                "0 {} {} {} {} {} *",
                fields[0], fields[1], fields[2], fields[3], dow
            ))
        }
        6 => Ok(format!("{} *", fields.join(" "))),
        7 => Ok(fields.join(" ")),
        other => Err(CoreError::Scheduler(format!(
            "cron expression must have 5, 6, or 7 whitespace-separated fields (got {other})"
        ))),
    }
}

fn normalize_posix_dow_field(field: &str) -> Result<String, CoreError> {
    if field == "*" || field == "?" {
        return Ok(field.to_string());
    }
    let mut parts = Vec::new();
    for part in field.split(',') {
        let (range_part, step_part) = match part.split_once('/') {
            Some((r, s)) => (r, Some(s)),
            None => (part, None),
        };
        let mapped_range = if range_part == "*" {
            "*".to_string()
        } else if let Some((start, end)) = range_part.split_once('-') {
            format!(
                "{}-{}",
                map_posix_dow_atom(start)?,
                map_posix_dow_atom(end)?
            )
        } else {
            map_posix_dow_atom(range_part)?
        };
        if let Some(step) = step_part {
            parts.push(format!("{mapped_range}/{step}"));
        } else {
            parts.push(mapped_range);
        }
    }
    Ok(parts.join(","))
}

fn map_posix_dow_atom(atom: &str) -> Result<String, CoreError> {
    let trimmed = atom.trim();
    if trimmed.is_empty() {
        return Err(CoreError::Scheduler(
            "empty day-of-week token in 5-field cron expression".to_string(),
        ));
    }
    if let Ok(num) = trimmed.parse::<u8>() {
        // POSIX 5-field cron maps 0 or 7 -> Sunday, 1 -> Monday .. 6 -> Saturday.
        // The `cron` crate uses 1 -> Sunday, 2 -> Monday .. 7 -> Saturday.
        let mapped = match num {
            0 | 7 => 1,
            1..=6 => num + 1,
            _ => {
                return Err(CoreError::Scheduler(format!(
                    "day-of-week value \"{trimmed}\" out of range 0..=7 in 5-field cron"
                )));
            }
        };
        Ok(mapped.to_string())
    } else {
        Ok(trimmed.to_string())
    }
}

pub fn compute_next_run_at_ms(
    cadence: &Cadence,
    tz: &ScheduleTimezone,
    after_ms: i64,
) -> Option<i64> {
    match cadence {
        Cadence::Once(dt) => {
            let target = dt.timestamp_millis();
            if target > after_ms {
                Some(target)
            } else {
                None
            }
        }
        Cadence::Interval { seconds } => {
            let delta_ms = i64::try_from(*seconds).ok()?.checked_mul(1_000)?;
            after_ms.checked_add(delta_ms)
        }
        Cadence::Cron { schedule, .. } => {
            let utc_after = DateTime::<Utc>::from_timestamp_millis(after_ms)?;
            match *tz {
                ScheduleTimezone::Utc => schedule
                    .after(&utc_after)
                    .next()
                    .map(|dt| dt.timestamp_millis()),
                ScheduleTimezone::Local => {
                    let local_after = Local.from_utc_datetime(&utc_after.naive_utc());
                    schedule
                        .after(&local_after)
                        .next()
                        .map(|dt| dt.timestamp_millis())
                }
                ScheduleTimezone::FixedOffset(offset) => {
                    let fixed_after = offset.from_utc_datetime(&utc_after.naive_utc());
                    schedule
                        .after(&fixed_after)
                        .next()
                        .map(|dt| dt.timestamp_millis())
                }
            }
        }
    }
}

pub fn compute_backoff_delay_ms(consecutive_failures: u32, base_ms: i64) -> Option<i64> {
    if consecutive_failures < 2 {
        return None;
    }
    let shift = consecutive_failures.saturating_sub(1).min(30);
    let factor = 1_i64.checked_shl(shift).unwrap_or(i64::MAX);
    let delay = base_ms.saturating_mul(factor).min(MAX_BACKOFF_MS);
    Some(delay.max(0))
}

pub fn detect_wake_jump(last_tick_ms: i64, now_ms: i64, threshold_ms: i64) -> bool {
    now_ms.saturating_sub(last_tick_ms) > threshold_ms.max(0)
}

pub fn create_validated_schedule(
    db: &Database,
    mut input: CreateScheduleInput,
    now_ms: i64,
) -> Result<ScheduleRecord, CoreError> {
    let is_os_event = input.trigger_kind == seri_storage::models::ScheduleTriggerKind::OsEvent;
    let cadence = if is_os_event {
        if input.cadence_value.trim().is_empty() {
            input.cadence_value = "os_event".to_string();
        }
        if input
            .trigger_config_json
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .is_none()
        {
            return Err(CoreError::Scheduler(
                "OS event automation requires trigger_config_json".to_string(),
            ));
        }
        None
    } else {
        Some(parse_cadence(input.cadence_kind, &input.cadence_value)?)
    };
    let tz_str = input.timezone.as_deref().unwrap_or("local");
    let tz = parse_timezone(tz_str)?;

    let retention_days = input.retention_days.unwrap_or(DEFAULT_RETENTION_DAYS);
    if !(1..=MAX_RETENTION_DAYS).contains(&retention_days) {
        return Err(CoreError::Scheduler(format!(
            "retention_days must be between 1 and {MAX_RETENTION_DAYS} (got {retention_days})"
        )));
    }
    let max_duration_seconds = input
        .max_duration_seconds
        .unwrap_or(DEFAULT_MAX_DURATION_SECONDS);
    if !(MIN_SCHEDULE_DURATION_SECONDS..=MAX_SCHEDULE_DURATION_SECONDS)
        .contains(&max_duration_seconds)
    {
        return Err(CoreError::Scheduler(format!(
            "max_duration_seconds must be between {MIN_SCHEDULE_DURATION_SECONDS} and {MAX_SCHEDULE_DURATION_SECONDS} (got {max_duration_seconds})"
        )));
    }

    let enabled = input.enabled.unwrap_or(true);
    let next_run_at_ms = if is_os_event {
        None
    } else if enabled {
        let cadence = cadence.as_ref().expect("non-os-event schedule has cadence");
        match input.next_run_at_ms {
            Some(explicit) => Some(explicit),
            None => match cadence {
                Cadence::Once(dt) => {
                    let target = dt.timestamp_millis();
                    if target <= now_ms {
                        return Err(CoreError::Scheduler(
                            "once schedule timestamp must be in the future".to_string(),
                        ));
                    }
                    Some(target)
                }
                _ => compute_next_run_at_ms(cadence, &tz, now_ms),
            },
        }
    } else {
        None
    };

    let misfire_policy = input.misfire_policy.unwrap_or(match cadence.as_ref() {
        Some(Cadence::Interval { seconds }) if *seconds < SHORT_INTERVAL_SKIP_THRESHOLD_SECS => {
            ScheduleMisfirePolicy::SkipMissed
        }
        _ => ScheduleMisfirePolicy::CatchUpOnce,
    });
    let misfire_window_seconds = input
        .misfire_window_seconds
        .unwrap_or(DEFAULT_MISFIRE_WINDOW_SECONDS);
    if !(1..=MAX_MISFIRE_WINDOW_SECONDS).contains(&misfire_window_seconds) {
        return Err(CoreError::Scheduler(format!(
            "misfire_window_seconds must be between 1 and {MAX_MISFIRE_WINDOW_SECONDS} (got {misfire_window_seconds})"
        )));
    }

    input.timezone = Some(tz_str.trim().to_string());
    input.retention_days = Some(retention_days);
    input.max_duration_seconds = Some(max_duration_seconds);
    input.misfire_policy = Some(misfire_policy);
    input.misfire_window_seconds = Some(misfire_window_seconds);
    input.enabled = Some(enabled);
    input.next_run_at_ms = next_run_at_ms;

    Ok(db.create_schedule(input)?)
}

pub fn update_validated_schedule(
    db: &Database,
    schedule_id: &str,
    mut input: UpdateScheduleInput,
    now_ms: i64,
) -> Result<ScheduleRecord, CoreError> {
    let existing = db
        .get_schedule(schedule_id)?
        .ok_or_else(|| CoreError::Scheduler(format!("schedule '{schedule_id}' not found")))?;

    let trigger_kind = input.trigger_kind.unwrap_or(existing.trigger_kind);
    let is_os_event = trigger_kind == seri_storage::models::ScheduleTriggerKind::OsEvent;
    let cadence_kind = input.cadence_kind.unwrap_or(existing.cadence_kind);
    let cadence_value = input
        .cadence_value
        .as_deref()
        .unwrap_or(&existing.cadence_value);
    let timezone = input.timezone.as_deref().unwrap_or(&existing.timezone);

    let cadence = if is_os_event {
        None
    } else {
        Some(parse_cadence(cadence_kind, cadence_value)?)
    };
    let tz = parse_timezone(timezone)?;

    if let Some(retention_days) = input.retention_days {
        if !(1..=MAX_RETENTION_DAYS).contains(&retention_days) {
            return Err(CoreError::Scheduler(format!(
                "retention_days must be between 1 and {MAX_RETENTION_DAYS} (got {retention_days})"
            )));
        }
    }
    if let Some(max_duration_seconds) = input.max_duration_seconds {
        if !(MIN_SCHEDULE_DURATION_SECONDS..=MAX_SCHEDULE_DURATION_SECONDS)
            .contains(&max_duration_seconds)
        {
            return Err(CoreError::Scheduler(format!(
                "max_duration_seconds must be between {MIN_SCHEDULE_DURATION_SECONDS} and {MAX_SCHEDULE_DURATION_SECONDS} (got {max_duration_seconds})"
            )));
        }
    }
    if let Some(misfire_window_seconds) = input.misfire_window_seconds {
        if !(1..=MAX_MISFIRE_WINDOW_SECONDS).contains(&misfire_window_seconds) {
            return Err(CoreError::Scheduler(format!(
                "misfire_window_seconds must be between 1 and {MAX_MISFIRE_WINDOW_SECONDS} (got {misfire_window_seconds})"
            )));
        }
    }

    let cadence_changed =
        input.cadence_kind.is_some() || input.cadence_value.is_some() || input.timezone.is_some();
    let re_enabled = input.enabled == Some(true) && !existing.enabled;
    if !is_os_event && (cadence_changed || re_enabled) && input.next_run_at_ms.is_none() {
        let cadence = cadence.as_ref().expect("non-os-event schedule has cadence");
        input.next_run_at_ms = match cadence {
            Cadence::Once(dt) => {
                let target = dt.timestamp_millis();
                if target <= now_ms {
                    return Err(CoreError::Scheduler(
                        "once schedule timestamp must be in the future".to_string(),
                    ));
                }
                Some(target)
            }
            _ => compute_next_run_at_ms(cadence, &tz, now_ms),
        };
    }

    let updated = db.update_schedule(schedule_id, input)?;
    if re_enabled
        && (existing.pause_reason.is_some()
            || existing.backoff_until_ms.is_some()
            || existing.consecutive_failures > 0)
    {
        return Ok(db.update_schedule_runtime_state(
            schedule_id,
            ScheduleRuntimeState {
                enabled: true,
                phase: updated.phase,
                next_run_at_ms: updated.next_run_at_ms,
                last_run_at_ms: updated.last_run_at_ms,
                consecutive_failures: 0,
                backoff_until_ms: None,
                pause_reason: None,
                updated_at_ms: now_ms,
            },
        )?);
    }

    Ok(updated)
}

pub fn reconcile_missed_schedules(db: &Database, now_ms: i64) -> Result<(usize, usize), CoreError> {
    let schedules = db.list_schedules(None)?;
    let mut skipped = 0usize;
    let mut catch_up_preserved = 0usize;

    for schedule in schedules {
        if !schedule.enabled
            || schedule.pause_reason.is_some()
            || schedule.phase != SchedulePhase::Idle
        {
            continue;
        }
        let Some(next_run) = schedule.next_run_at_ms else {
            continue;
        };
        if next_run > now_ms {
            continue;
        }

        let missed_by_ms = now_ms.saturating_sub(next_run);
        let window_ms = i64::from(schedule.misfire_window_seconds).saturating_mul(1_000);
        if schedule.misfire_policy == ScheduleMisfirePolicy::CatchUpOnce
            && missed_by_ms <= window_ms
        {
            catch_up_preserved += 1;
            continue;
        }

        let cadence = parse_cadence(schedule.cadence_kind, &schedule.cadence_value)?;
        let tz = parse_timezone(&schedule.timezone)?;

        let (new_enabled, new_next_run) = match cadence {
            Cadence::Once(_) => (false, None),
            _ => (true, compute_next_run_at_ms(&cadence, &tz, now_ms)),
        };

        let reason = if schedule.misfire_policy == ScheduleMisfirePolicy::CatchUpOnce {
            "Skipped: missed while desktop was asleep or offline (outside catch-up window)."
        } else {
            "Skipped: missed while desktop was asleep or offline."
        };
        let _ = db.insert_schedule_run(NewScheduleRunInput {
            schedule_id: schedule.id.clone(),
            project_id: schedule.project_id.clone(),
            session_id: None,
            status: ScheduleRunStatus::Skipped,
            trigger_reason: ScheduleRunTriggerReason::Scheduled,
            started_at_ms: now_ms,
            finished_at_ms: Some(now_ms),
            summary: Some(reason.to_string()),
            error: None,
            input_tokens: 0,
            output_tokens: 0,
            cost_usd: 0.0,
            slot_scheduled_at_ms: Some(next_run),
            dedupe_hash: None,
            delivery_receipts: Vec::new(),
            was_quiet: false,
        });

        db.update_schedule_runtime_state(
            &schedule.id,
            ScheduleRuntimeState {
                enabled: new_enabled,
                phase: SchedulePhase::Idle,
                next_run_at_ms: new_next_run,
                last_run_at_ms: schedule.last_run_at_ms,
                consecutive_failures: schedule.consecutive_failures,
                backoff_until_ms: schedule.backoff_until_ms,
                pause_reason: schedule.pause_reason,
                updated_at_ms: now_ms,
            },
        )?;
        skipped += 1;
    }

    Ok((skipped, catch_up_preserved))
}

pub fn skip_missed_schedules(db: &Database, now_ms: i64) -> Result<usize, CoreError> {
    Ok(reconcile_missed_schedules(db, now_ms)?.0)
}

pub fn recover_and_skip_missed_schedules(
    db: &Database,
    now_ms: i64,
) -> Result<RecoveryReport, CoreError> {
    let mut report = RecoveryReport::default();

    for status in [ScheduleRunStatus::Claimed, ScheduleRunStatus::Running] {
        let interrupted = db.list_schedule_runs_by_status(status)?;
        for run in interrupted {
            db.update_schedule_run(
                &run.id,
                UpdateScheduleRunInput {
                    session_id: None,
                    status: Some(ScheduleRunStatus::Failed),
                    finished_at_ms: Some(Some(now_ms)),
                    summary: None,
                    error: Some(Some(INTERRUPTED_RUN_ERROR.to_string())),
                    ..Default::default()
                },
            )?;
            report.interrupted_runs += 1;
        }
    }

    let schedules = db.list_schedules(None)?;
    for schedule in schedules {
        if schedule.phase != SchedulePhase::Idle {
            db.update_schedule_runtime_state(
                &schedule.id,
                ScheduleRuntimeState {
                    enabled: schedule.enabled,
                    phase: SchedulePhase::Idle,
                    next_run_at_ms: schedule.next_run_at_ms,
                    last_run_at_ms: schedule.last_run_at_ms,
                    consecutive_failures: schedule.consecutive_failures,
                    backoff_until_ms: schedule.backoff_until_ms,
                    pause_reason: schedule.pause_reason,
                    updated_at_ms: now_ms,
                },
            )?;
            report.reset_schedules += 1;
        }
    }

    let (skipped, catch_up) = reconcile_missed_schedules(db, now_ms)?;
    report.skipped_schedules = skipped;
    report.catch_up_schedules = catch_up;
    Ok(report)
}

pub fn recover_on_tick_if_wake_jump(
    db: &Database,
    last_tick_ms: i64,
    now_ms: i64,
    threshold_ms: i64,
) -> Result<Option<RecoveryReport>, CoreError> {
    if !detect_wake_jump(last_tick_ms, now_ms, threshold_ms) {
        return Ok(None);
    }
    let mut report = recover_and_skip_missed_schedules(db, now_ms)?;
    report.wake_jump_detected = true;
    Ok(Some(report))
}

pub fn claim_due_schedules(
    db: &Database,
    now_ms: i64,
) -> Result<Vec<ClaimedScheduleRun>, CoreError> {
    let claimed = db.claim_due_schedules_atomic(now_ms)?;
    Ok(claimed
        .into_iter()
        .map(|(schedule, run)| ClaimedScheduleRun { schedule, run })
        .collect())
}

pub fn mark_run_firing(
    db: &Database,
    schedule_id: &str,
    run_id: &str,
    session_id: Option<&str>,
    now_ms: i64,
) -> Result<(ScheduleRecord, ScheduleRunRecord), CoreError> {
    let schedule = db
        .get_schedule(schedule_id)?
        .ok_or_else(|| CoreError::Scheduler(format!("schedule '{schedule_id}' not found")))?;
    if schedule.phase != SchedulePhase::Claimed {
        return Err(CoreError::InvalidState(format!(
            "cannot mark schedule '{schedule_id}' firing from phase '{}'",
            schedule.phase.as_str()
        )));
    }

    let updated_run = db.update_schedule_run(
        run_id,
        UpdateScheduleRunInput {
            session_id: Some(session_id.map(ToOwned::to_owned)),
            status: Some(ScheduleRunStatus::Running),
            finished_at_ms: None,
            summary: None,
            error: None,
            ..Default::default()
        },
    )?;

    let updated_schedule = db.update_schedule_runtime_state(
        schedule_id,
        ScheduleRuntimeState {
            enabled: schedule.enabled,
            phase: SchedulePhase::Firing,
            next_run_at_ms: schedule.next_run_at_ms,
            last_run_at_ms: schedule.last_run_at_ms,
            consecutive_failures: schedule.consecutive_failures,
            backoff_until_ms: schedule.backoff_until_ms,
            pause_reason: schedule.pause_reason,
            updated_at_ms: now_ms,
        },
    )?;

    Ok((updated_schedule, updated_run))
}

pub fn record_run_outcome(
    db: &Database,
    schedule_id: &str,
    run_id: &str,
    outcome: RunOutcome,
    now_ms: i64,
) -> Result<(ScheduleRecord, ScheduleRunRecord), CoreError> {
    let schedule = db
        .get_schedule(schedule_id)?
        .ok_or_else(|| CoreError::Scheduler(format!("schedule '{schedule_id}' not found")))?;
    let cadence = parse_cadence(schedule.cadence_kind, &schedule.cadence_value)?;
    let tz = parse_timezone(&schedule.timezone)?;

    match outcome {
        RunOutcome::Ok { summary } => record_ok_outcome(
            db,
            schedule,
            schedule_id,
            run_id,
            &cadence,
            &tz,
            summary,
            RunTelemetry::default(),
            now_ms,
        ),
        RunOutcome::OkWithTelemetry { summary, telemetry } => record_ok_outcome(
            db,
            schedule,
            schedule_id,
            run_id,
            &cadence,
            &tz,
            summary,
            telemetry,
            now_ms,
        ),
        RunOutcome::Failed { error } => record_failure_outcome(
            db,
            schedule,
            schedule_id,
            run_id,
            &cadence,
            &tz,
            error,
            false,
            RunFailureKind::Generic,
            now_ms,
        ),
        RunOutcome::FailedWithKind { error, kind } => record_failure_outcome(
            db,
            schedule,
            schedule_id,
            run_id,
            &cadence,
            &tz,
            error,
            false,
            kind,
            now_ms,
        ),
        RunOutcome::TimedOut { error } => record_failure_outcome(
            db,
            schedule,
            schedule_id,
            run_id,
            &cadence,
            &tz,
            error,
            true,
            RunFailureKind::Generic,
            now_ms,
        ),
    }
}

#[allow(clippy::too_many_arguments)]
fn record_ok_outcome(
    db: &Database,
    schedule: ScheduleRecord,
    schedule_id: &str,
    run_id: &str,
    cadence: &Cadence,
    tz: &ScheduleTimezone,
    summary: String,
    telemetry: RunTelemetry,
    now_ms: i64,
) -> Result<(ScheduleRecord, ScheduleRunRecord), CoreError> {
    let updated_run = db.update_schedule_run(
        run_id,
        UpdateScheduleRunInput {
            session_id: None,
            status: Some(ScheduleRunStatus::Ok),
            finished_at_ms: Some(Some(now_ms)),
            summary: Some(Some(summary)),
            error: Some(None),
            input_tokens: Some(telemetry.input_tokens),
            output_tokens: Some(telemetry.output_tokens),
            cost_usd: Some(telemetry.cost_usd),
            dedupe_hash: telemetry.dedupe_hash.map(Some),
            delivery_receipts: Some(telemetry.delivery_receipts),
            was_quiet: Some(telemetry.was_quiet),
        },
    )?;

    let (enabled, next_run_at_ms) = match cadence {
        Cadence::Once(_) => (false, None),
        _ => (
            schedule.enabled,
            if schedule.enabled {
                compute_next_run_at_ms(cadence, tz, now_ms)
            } else {
                None
            },
        ),
    };

    let updated_schedule = db.update_schedule_runtime_state(
        schedule_id,
        ScheduleRuntimeState {
            enabled,
            phase: SchedulePhase::Idle,
            next_run_at_ms,
            last_run_at_ms: Some(now_ms),
            consecutive_failures: 0,
            backoff_until_ms: None,
            pause_reason: if enabled { None } else { schedule.pause_reason },
            updated_at_ms: now_ms,
        },
    )?;

    Ok((updated_schedule, updated_run))
}

#[allow(clippy::too_many_arguments)]
fn record_failure_outcome(
    db: &Database,
    schedule: ScheduleRecord,
    schedule_id: &str,
    run_id: &str,
    cadence: &Cadence,
    tz: &ScheduleTimezone,
    error: String,
    is_timeout: bool,
    failure_kind: RunFailureKind,
    now_ms: i64,
) -> Result<(ScheduleRecord, ScheduleRunRecord), CoreError> {
    let run_status = if is_timeout {
        ScheduleRunStatus::TimedOut
    } else {
        ScheduleRunStatus::Failed
    };
    let trimmed_error = error.trim();
    let err_text = if trimmed_error.is_empty() {
        if is_timeout {
            "Scheduled run timed out".to_string()
        } else {
            "Scheduled run failed".to_string()
        }
    } else {
        trimmed_error.to_string()
    };

    let updated_run = db.update_schedule_run(
        run_id,
        UpdateScheduleRunInput {
            session_id: None,
            status: Some(run_status),
            finished_at_ms: Some(Some(now_ms)),
            summary: None,
            error: Some(Some(err_text.clone())),
            ..Default::default()
        },
    )?;

    let new_failures = schedule.consecutive_failures.saturating_add(1);
    let pause_threshold = match failure_kind {
        RunFailureKind::AuthOrConfig => 1,
        RunFailureKind::Transient => TRANSIENT_AUTO_PAUSE_THRESHOLD,
        RunFailureKind::Generic => AUTO_PAUSE_FAILURE_THRESHOLD,
    };

    let (enabled, next_run_at_ms, backoff_until_ms, pause_reason) =
        if new_failures >= pause_threshold {
            let reason = if failure_kind == RunFailureKind::AuthOrConfig {
                format!("Paused (action required): {err_text}")
            } else {
                format!("Auto-paused after {new_failures} consecutive failures: {err_text}")
            };
            (false, None, None, Some(reason))
        } else {
            let backoff_delay = match failure_kind {
                RunFailureKind::Transient => {
                    let delay = match new_failures {
                        1 => DEFAULT_BACKOFF_BASE_MS,
                        2 => 5 * DEFAULT_BACKOFF_BASE_MS,
                        3 => 15 * DEFAULT_BACKOFF_BASE_MS,
                        4 => 30 * DEFAULT_BACKOFF_BASE_MS,
                        _ => TRANSIENT_MAX_BACKOFF_MS,
                    };
                    Some(delay)
                }
                _ => compute_backoff_delay_ms(new_failures, DEFAULT_BACKOFF_BASE_MS),
            };
            let backoff_until = backoff_delay.map(|delay| now_ms.saturating_add(delay));
            let next_run = match cadence {
                Cadence::Once(_) => Some(backoff_until.unwrap_or(now_ms)),
                _ => compute_next_run_at_ms(cadence, tz, now_ms),
            };
            (
                schedule.enabled,
                next_run,
                backoff_until,
                schedule.pause_reason,
            )
        };

    let updated_schedule = db.update_schedule_runtime_state(
        schedule_id,
        ScheduleRuntimeState {
            enabled,
            phase: SchedulePhase::Idle,
            next_run_at_ms,
            last_run_at_ms: Some(now_ms),
            consecutive_failures: new_failures,
            backoff_until_ms,
            pause_reason,
            updated_at_ms: now_ms,
        },
    )?;

    Ok((updated_schedule, updated_run))
}

pub fn pause_schedule(
    db: &Database,
    schedule_id: &str,
    reason: Option<&str>,
    now_ms: i64,
) -> Result<ScheduleRecord, CoreError> {
    let schedule = db
        .get_schedule(schedule_id)?
        .ok_or_else(|| CoreError::Scheduler(format!("schedule '{schedule_id}' not found")))?;
    let pause_reason = reason
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("Paused by user")
        .to_string();

    Ok(db.update_schedule_runtime_state(
        schedule_id,
        ScheduleRuntimeState {
            enabled: false,
            phase: schedule.phase,
            next_run_at_ms: None,
            last_run_at_ms: schedule.last_run_at_ms,
            consecutive_failures: schedule.consecutive_failures,
            backoff_until_ms: schedule.backoff_until_ms,
            pause_reason: Some(pause_reason),
            updated_at_ms: now_ms,
        },
    )?)
}

pub fn resume_schedule(
    db: &Database,
    schedule_id: &str,
    now_ms: i64,
) -> Result<ScheduleRecord, CoreError> {
    let schedule = db
        .get_schedule(schedule_id)?
        .ok_or_else(|| CoreError::Scheduler(format!("schedule '{schedule_id}' not found")))?;
    let cadence = parse_cadence(schedule.cadence_kind, &schedule.cadence_value)?;
    let tz = parse_timezone(&schedule.timezone)?;
    let next_run_at_ms = compute_next_run_at_ms(&cadence, &tz, now_ms).ok_or_else(|| {
        CoreError::Scheduler(format!(
            "cannot resume schedule '{schedule_id}': cadence produces no future run time"
        ))
    })?;

    Ok(db.update_schedule_runtime_state(
        schedule_id,
        ScheduleRuntimeState {
            enabled: true,
            phase: schedule.phase,
            next_run_at_ms: Some(next_run_at_ms),
            last_run_at_ms: schedule.last_run_at_ms,
            consecutive_failures: 0,
            backoff_until_ms: None,
            pause_reason: None,
            updated_at_ms: now_ms,
        },
    )?)
}

pub fn trigger_schedule_now(
    db: &Database,
    schedule_id: &str,
    now_ms: i64,
) -> Result<ClaimedScheduleRun, CoreError> {
    let (schedule, run) = db.claim_schedule_now_atomic(schedule_id, now_ms)?;
    Ok(ClaimedScheduleRun { schedule, run })
}

pub fn prune_old_runs(db: &Database, now_ms: i64) -> Result<usize, CoreError> {
    let schedules = db.list_schedules(None)?;
    let mut total_deleted = 0usize;
    for schedule in schedules {
        let retention_ms = i64::from(schedule.retention_days).saturating_mul(MS_PER_DAY);
        let cutoff_ms = now_ms.saturating_sub(retention_ms);
        total_deleted += db.prune_schedule_runs(&schedule.id, cutoff_ms)?;
    }
    Ok(total_deleted)
}

pub fn is_tool_allowed_for_schedule(tool_name: &str, allow_web_tools: bool) -> bool {
    let normalized = tool_name.trim().to_ascii_lowercase();
    if SCHEDULED_READ_ONLY_TOOLS.contains(&normalized.as_str()) {
        return true;
    }
    if allow_web_tools && SCHEDULED_WEB_TOOLS.contains(&normalized.as_str()) {
        return true;
    }
    false
}

pub fn filter_scheduled_tool_definitions(
    defs: Vec<ToolDefinition>,
    allow_web_tools: bool,
) -> Vec<ToolDefinition> {
    defs.into_iter()
        .filter(|def| is_tool_allowed_for_schedule(&def.name, allow_web_tools))
        .collect()
}

pub struct ScheduledToolExecutor<T> {
    inner: T,
    allow_web_tools: bool,
}

impl<T> ScheduledToolExecutor<T> {
    pub fn new(inner: T, allow_web_tools: bool) -> Self {
        Self {
            inner,
            allow_web_tools,
        }
    }

    pub fn inner(&self) -> &T {
        &self.inner
    }
}

impl<T: ToolExecutor> ToolExecutor for ScheduledToolExecutor<T> {
    fn definitions(&self) -> Vec<ToolDefinition> {
        filter_scheduled_tool_definitions(self.inner.definitions(), self.allow_web_tools)
    }

    fn definitions_version(&self) -> u64 {
        self.inner.definitions_version()
    }

    fn is_read_only(&self, name: &str) -> bool {
        is_tool_allowed_for_schedule(name, self.allow_web_tools) && self.inner.is_read_only(name)
    }

    fn execute<'a>(
        &'a self,
        name: &'a str,
        arguments: &'a Value,
        ctx: ToolCallContext,
        cancel: CancellationToken,
    ) -> Pin<Box<dyn Future<Output = ToolExecutionOutcome> + Send + 'a>> {
        if !is_tool_allowed_for_schedule(name, self.allow_web_tools) {
            let reason = if SCHEDULED_WEB_TOOLS.contains(&name.trim().to_ascii_lowercase().as_str())
            {
                format!(
                    "Tool \"{name}\" is disabled for this unattended scheduled run (allow_web_tools is false)."
                )
            } else {
                format!("Tool \"{name}\" is not permitted in unattended read-only scheduled runs.")
            };
            return Box::pin(async move {
                ToolExecutionOutcome::Denied {
                    kind: DenialKind::Blocked,
                    reason,
                    is_destructive: false,
                    withhold_arguments: true,
                }
            });
        }
        self.inner.execute(name, arguments, ctx, cancel)
    }
}

#[cfg(test)]
mod tests {
    use chrono::Datelike;
    use serde_json::json;
    use seri_storage::models::{CreateProjectInput, NewScheduleRunInput, ScheduleTargetKind};

    use super::*;

    fn setup_db_and_project() -> (Database, String) {
        let db = Database::open_in_memory().unwrap();
        let project = db
            .create_project(CreateProjectInput {
                name: "Scheduler Test".to_string(),
                roots: vec!["/workspace/sched".to_string()],
            })
            .unwrap();
        (db, project.id)
    }

    fn make_tool_def(name: &str) -> ToolDefinition {
        ToolDefinition {
            name: name.to_string(),
            description: format!("Tool {name}"),
            parameters: json!({ "type": "object" }),
        }
    }

    struct StubExecutor {
        defs: Vec<ToolDefinition>,
    }

    impl ToolExecutor for StubExecutor {
        fn definitions(&self) -> Vec<ToolDefinition> {
            self.defs.clone()
        }

        fn is_read_only(&self, name: &str) -> bool {
            SCHEDULED_READ_ONLY_TOOLS.contains(&name)
        }

        fn execute<'a>(
            &'a self,
            name: &'a str,
            _arguments: &'a Value,
            _ctx: ToolCallContext,
            _cancel: CancellationToken,
        ) -> Pin<Box<dyn Future<Output = ToolExecutionOutcome> + Send + 'a>> {
            let out = format!("executed:{name}");
            Box::pin(async move {
                ToolExecutionOutcome::Ok {
                    output_preview: out.clone(),
                    output: out,
                }
            })
        }
    }

    #[test]
    fn parses_once_interval_and_five_field_cron_cadences() {
        let now_dt = DateTime::parse_from_rfc3339("2026-06-12T08:30:00Z").unwrap(); // Friday
        let now_ms = now_dt.timestamp_millis();

        let once = parse_cadence(ScheduleCadenceKind::Once, "2026-06-12T10:00:00+00:00").unwrap();
        let once_next = compute_next_run_at_ms(&once, &ScheduleTimezone::Utc, now_ms).unwrap();
        assert_eq!(
            once_next,
            DateTime::parse_from_rfc3339("2026-06-12T10:00:00Z")
                .unwrap()
                .timestamp_millis()
        );
        assert_eq!(
            compute_next_run_at_ms(&once, &ScheduleTimezone::Utc, once_next),
            None
        );

        assert!(parse_cadence(ScheduleCadenceKind::Once, "2026-06-12T10:00:00").is_err());

        let interval = parse_cadence(ScheduleCadenceKind::Interval, "60").unwrap();
        assert_eq!(
            compute_next_run_at_ms(&interval, &ScheduleTimezone::Utc, now_ms),
            Some(now_ms + 60_000)
        );
        assert!(parse_cadence(ScheduleCadenceKind::Interval, "5").is_err());
        assert!(parse_cadence(ScheduleCadenceKind::Interval, "99999999").is_err());

        // Friday 08:30Z -> weekday 09:00Z fires Friday 09:00Z
        let weekday_cron = parse_cadence(ScheduleCadenceKind::Cron, "0 9 * * 1-5").unwrap();
        let next_fri =
            compute_next_run_at_ms(&weekday_cron, &ScheduleTimezone::Utc, now_ms).unwrap();
        let fri_dt = DateTime::<Utc>::from_timestamp_millis(next_fri).unwrap();
        assert_eq!(fri_dt.to_rfc3339(), "2026-06-12T09:00:00+00:00");
        assert_eq!(fri_dt.weekday(), chrono::Weekday::Fri);

        // After Friday 09:00Z, next 1-5 weekday is Monday 2026-06-15 09:00Z (skips Sat/Sun)
        let next_mon =
            compute_next_run_at_ms(&weekday_cron, &ScheduleTimezone::Utc, next_fri).unwrap();
        let mon_dt = DateTime::<Utc>::from_timestamp_millis(next_mon).unwrap();
        assert_eq!(mon_dt.to_rfc3339(), "2026-06-15T09:00:00+00:00");
        assert_eq!(mon_dt.weekday(), chrono::Weekday::Mon);

        // POSIX Sunday as 0 and 7 both map to Sunday 2026-06-14 00:00Z
        for expr in ["0 0 * * 0", "0 0 * * 7"] {
            let sun_cron = parse_cadence(ScheduleCadenceKind::Cron, expr).unwrap();
            let next_sun =
                compute_next_run_at_ms(&sun_cron, &ScheduleTimezone::Utc, now_ms).unwrap();
            let sun_dt = DateTime::<Utc>::from_timestamp_millis(next_sun).unwrap();
            assert_eq!(sun_dt.to_rfc3339(), "2026-06-14T00:00:00+00:00");
            assert_eq!(sun_dt.weekday(), chrono::Weekday::Sun);
        }

        // Fixed offset timezone +02:00: 09:00+02:00 is 07:00Z
        let tz = parse_timezone("+02:00").unwrap();
        let morning_after = DateTime::parse_from_rfc3339("2026-06-12T06:00:00Z")
            .unwrap()
            .timestamp_millis();
        let next_offset = compute_next_run_at_ms(&weekday_cron, &tz, morning_after).unwrap();
        assert_eq!(
            DateTime::<Utc>::from_timestamp_millis(next_offset)
                .unwrap()
                .to_rfc3339(),
            "2026-06-12T07:00:00+00:00"
        );
    }

    #[test]
    fn once_schedule_fires_once_then_disables_itself() {
        let (db, project_id) = setup_db_and_project();
        let t0 = DateTime::parse_from_rfc3339("2026-06-12T08:00:00Z")
            .unwrap()
            .timestamp_millis();
        let target = DateTime::parse_from_rfc3339("2026-06-12T08:05:00Z")
            .unwrap()
            .timestamp_millis();

        let sched = create_validated_schedule(
            &db,
            CreateScheduleInput {
                project_id,
                name: "One-off report".to_string(),
                prompt: "Summarize README".to_string(),
                target_kind: ScheduleTargetKind::Prompt,
                reflex_id: None,
                cadence_kind: ScheduleCadenceKind::Once,
                cadence_value: "2026-06-12T08:05:00Z".to_string(),
                timezone: Some("UTC".to_string()),
                allow_web_tools: false,
                retention_days: None,
                max_duration_seconds: None,
                enabled: Some(true),
                next_run_at_ms: None,
                ..Default::default()
            },
            t0,
        )
        .unwrap();
        assert_eq!(sched.next_run_at_ms, Some(target));

        assert!(claim_due_schedules(&db, target - 1).unwrap().is_empty());

        let claimed = claim_due_schedules(&db, target).unwrap();
        assert_eq!(claimed.len(), 1);
        assert_eq!(claimed[0].schedule.phase, SchedulePhase::Claimed);

        let (firing_sched, firing_run) = mark_run_firing(
            &db,
            &sched.id,
            &claimed[0].run.id,
            Some("sess-once-1"),
            target + 50,
        )
        .unwrap();
        assert_eq!(firing_sched.phase, SchedulePhase::Firing);
        assert_eq!(firing_run.status, ScheduleRunStatus::Running);
        assert_eq!(firing_run.session_id.as_deref(), Some("sess-once-1"));

        let (done_sched, done_run) = record_run_outcome(
            &db,
            &sched.id,
            &claimed[0].run.id,
            RunOutcome::Ok {
                summary: "All good".to_string(),
            },
            target + 1_000,
        )
        .unwrap();
        assert_eq!(done_sched.phase, SchedulePhase::Idle);
        assert!(!done_sched.enabled);
        assert_eq!(done_sched.next_run_at_ms, None);
        assert_eq!(done_run.status, ScheduleRunStatus::Ok);
        assert!(claim_due_schedules(&db, target + 60_000)
            .unwrap()
            .is_empty());
    }

    #[test]
    fn sleep_wake_recovery_skips_missed_slots_and_recovers_interrupted_runs_idempotently() {
        let (db, project_id) = setup_db_and_project();
        let t0 = 1_700_000_000_000_i64;

        let interval_sched = create_validated_schedule(
            &db,
            CreateScheduleInput {
                project_id: project_id.clone(),
                name: "Every 60s".to_string(),
                prompt: "Check status".to_string(),
                target_kind: ScheduleTargetKind::Prompt,
                reflex_id: None,
                cadence_kind: ScheduleCadenceKind::Interval,
                cadence_value: "60".to_string(),
                timezone: Some("UTC".to_string()),
                allow_web_tools: false,
                retention_days: None,
                max_duration_seconds: None,
                enabled: Some(true),
                next_run_at_ms: None,
                ..Default::default()
            },
            t0,
        )
        .unwrap();

        let firing_sched = create_validated_schedule(
            &db,
            CreateScheduleInput {
                project_id: project_id.clone(),
                name: "Was mid-flight".to_string(),
                prompt: "Mid-flight check".to_string(),
                target_kind: ScheduleTargetKind::Prompt,
                reflex_id: None,
                cadence_kind: ScheduleCadenceKind::Interval,
                cadence_value: "120".to_string(),
                timezone: Some("UTC".to_string()),
                allow_web_tools: false,
                retention_days: None,
                max_duration_seconds: None,
                enabled: Some(true),
                next_run_at_ms: Some(t0 + 1_000),
                ..Default::default()
            },
            t0,
        )
        .unwrap();

        // Simulate firing_sched was claimed & firing when laptop went to sleep.
        let claimed = claim_due_schedules(&db, t0 + 1_000).unwrap();
        assert_eq!(claimed.len(), 1);
        assert_eq!(claimed[0].schedule.id, firing_sched.id);
        mark_run_firing(&db, &firing_sched.id, &claimed[0].run.id, None, t0 + 1_100).unwrap();

        // Laptop sleeps for 2 hours!
        let wake_ms = t0 + 2 * 60 * 60 * 1_000;
        assert!(detect_wake_jump(
            t0 + 1_100,
            wake_ms,
            DEFAULT_WAKE_JUMP_THRESHOLD_MS
        ));

        let report =
            recover_on_tick_if_wake_jump(&db, t0 + 1_100, wake_ms, DEFAULT_WAKE_JUMP_THRESHOLD_MS)
                .unwrap()
                .expect("wake jump should trigger recovery");
        assert!(report.wake_jump_detected);
        assert_eq!(report.interrupted_runs, 1);
        assert_eq!(report.reset_schedules, 1);
        assert_eq!(report.skipped_schedules, 2);

        // No stampede on immediate claim after wake!
        assert!(claim_due_schedules(&db, wake_ms).unwrap().is_empty());

        let reloaded_interval = db.get_schedule(&interval_sched.id).unwrap().unwrap();
        assert_eq!(reloaded_interval.phase, SchedulePhase::Idle);
        assert_eq!(reloaded_interval.next_run_at_ms, Some(wake_ms + 60_000));

        let interrupted_run = db.get_schedule_run(&claimed[0].run.id).unwrap().unwrap();
        assert_eq!(interrupted_run.status, ScheduleRunStatus::Failed);
        assert_eq!(
            interrupted_run.error.as_deref(),
            Some(INTERRUPTED_RUN_ERROR)
        );

        // Recovery is idempotent.
        let second = recover_and_skip_missed_schedules(&db, wake_ms).unwrap();
        assert_eq!(second.interrupted_runs, 0);
        assert_eq!(second.reset_schedules, 0);
        assert_eq!(second.skipped_schedules, 0);
    }

    #[test]
    fn failures_trigger_exponential_backoff_on_second_and_auto_pause_on_third_then_resume_clears() {
        let (db, project_id) = setup_db_and_project();
        let t0 = 1_700_000_000_000_i64;

        let sched = create_validated_schedule(
            &db,
            CreateScheduleInput {
                project_id,
                name: "Flaky check".to_string(),
                prompt: "Inspect logs".to_string(),
                target_kind: ScheduleTargetKind::Prompt,
                reflex_id: None,
                cadence_kind: ScheduleCadenceKind::Interval,
                cadence_value: "30".to_string(),
                timezone: Some("UTC".to_string()),
                allow_web_tools: false,
                retention_days: None,
                max_duration_seconds: None,
                enabled: Some(true),
                next_run_at_ms: Some(t0),
                ..Default::default()
            },
            t0,
        )
        .unwrap();

        // Failure 1: no backoff yet, consecutive_failures = 1
        let c1 = claim_due_schedules(&db, t0).unwrap();
        assert_eq!(c1.len(), 1);
        let (s1, r1) = record_run_outcome(
            &db,
            &sched.id,
            &c1[0].run.id,
            RunOutcome::Failed {
                error: "upstream 503".to_string(),
            },
            t0 + 1_000,
        )
        .unwrap();
        assert_eq!(r1.status, ScheduleRunStatus::Failed);
        assert_eq!(s1.consecutive_failures, 1);
        assert_eq!(s1.backoff_until_ms, None);
        assert!(s1.enabled);
        assert_eq!(s1.pause_reason, None);

        // Failure 2 (timeout): exponential backoff applied (2 * base = 120_000ms)
        let t2 = s1.next_run_at_ms.unwrap();
        let c2 = claim_due_schedules(&db, t2).unwrap();
        assert_eq!(c2.len(), 1);
        let (s2, r2) = record_run_outcome(
            &db,
            &sched.id,
            &c2[0].run.id,
            RunOutcome::TimedOut {
                error: "exceeded 300s".to_string(),
            },
            t2 + 1_000,
        )
        .unwrap();
        assert_eq!(r2.status, ScheduleRunStatus::TimedOut);
        assert_eq!(s2.consecutive_failures, 2);
        let backoff_until = s2
            .backoff_until_ms
            .expect("backoff expected on 2nd failure");
        assert_eq!(backoff_until, t2 + 1_000 + 2 * DEFAULT_BACKOFF_BASE_MS);
        assert!(s2.enabled);

        // Cannot be claimed while backoff window is active, even though next_run_at_ms passed.
        assert!(claim_due_schedules(&db, s2.next_run_at_ms.unwrap())
            .unwrap()
            .is_empty());

        // Failure 3 after backoff expires -> auto-paused with explicit pause_reason.
        let c3 = claim_due_schedules(&db, backoff_until).unwrap();
        assert_eq!(c3.len(), 1);
        let (s3, _) = record_run_outcome(
            &db,
            &sched.id,
            &c3[0].run.id,
            RunOutcome::Failed {
                error: "provider down".to_string(),
            },
            backoff_until + 1_000,
        )
        .unwrap();
        assert_eq!(s3.consecutive_failures, 3);
        assert!(!s3.enabled);
        assert_eq!(s3.next_run_at_ms, None);
        assert!(s3
            .pause_reason
            .as_deref()
            .unwrap()
            .contains("Auto-paused after 3 consecutive failures"));
        assert!(claim_due_schedules(&db, backoff_until + 10_000_000)
            .unwrap()
            .is_empty());

        // Resume clears failure counter, backoff, and pause_reason and schedules next future run.
        let resumed_at = backoff_until + 5_000;
        let resumed = resume_schedule(&db, &sched.id, resumed_at).unwrap();
        assert!(resumed.enabled);
        assert_eq!(resumed.consecutive_failures, 0);
        assert_eq!(resumed.backoff_until_ms, None);
        assert_eq!(resumed.pause_reason, None);
        assert_eq!(resumed.next_run_at_ms, Some(resumed_at + 30_000));
    }

    #[test]
    fn prunes_old_runs_by_schedule_retention_while_keeping_definition_and_recent_runs() {
        let (db, project_id) = setup_db_and_project();
        let now = 1_700_000_000_000_i64;
        let sched = create_validated_schedule(
            &db,
            CreateScheduleInput {
                project_id: project_id.clone(),
                name: "Retention test".to_string(),
                prompt: "Check repo".to_string(),
                target_kind: ScheduleTargetKind::Prompt,
                reflex_id: None,
                cadence_kind: ScheduleCadenceKind::Interval,
                cadence_value: "3600".to_string(),
                timezone: Some("UTC".to_string()),
                allow_web_tools: false,
                retention_days: Some(7),
                max_duration_seconds: None,
                enabled: Some(true),
                next_run_at_ms: None,
                ..Default::default()
            },
            now,
        )
        .unwrap();

        let old_run = db
            .insert_schedule_run(NewScheduleRunInput {
                schedule_id: sched.id.clone(),
                project_id: project_id.clone(),
                session_id: None,
                status: ScheduleRunStatus::Ok,
                started_at_ms: now - 10 * MS_PER_DAY,
                finished_at_ms: Some(now - 10 * MS_PER_DAY + 1_000),
                summary: Some("Old run".to_string()),
                error: None,
                ..Default::default()
            })
            .unwrap();
        let recent_run = db
            .insert_schedule_run(NewScheduleRunInput {
                schedule_id: sched.id.clone(),
                project_id,
                session_id: None,
                status: ScheduleRunStatus::Ok,
                started_at_ms: now - 2 * MS_PER_DAY,
                finished_at_ms: Some(now - 2 * MS_PER_DAY + 1_000),
                summary: Some("Recent run".to_string()),
                error: None,
                ..Default::default()
            })
            .unwrap();

        let deleted = prune_old_runs(&db, now).unwrap();
        assert_eq!(deleted, 1);
        assert_eq!(db.get_schedule_run(&old_run.id).unwrap(), None);
        assert!(db.get_schedule_run(&recent_run.id).unwrap().is_some());
        assert!(db.get_schedule(&sched.id).unwrap().is_some());
    }

    #[test]
    fn pause_trigger_now_and_update_validated_schedule_work_end_to_end() {
        let (db, project_id) = setup_db_and_project();
        let t0 = 1_700_000_000_000_i64;
        let sched = create_validated_schedule(
            &db,
            CreateScheduleInput {
                project_id,
                name: "Manual check".to_string(),
                prompt: "Inspect workspace".to_string(),
                target_kind: ScheduleTargetKind::Prompt,
                reflex_id: None,
                cadence_kind: ScheduleCadenceKind::Interval,
                cadence_value: "300".to_string(),
                timezone: Some("UTC".to_string()),
                allow_web_tools: false,
                retention_days: Some(30),
                max_duration_seconds: Some(120),
                enabled: Some(true),
                next_run_at_ms: None,
                ..Default::default()
            },
            t0,
        )
        .unwrap();

        let paused = pause_schedule(&db, &sched.id, Some("Maintenance window"), t0 + 100).unwrap();
        assert!(!paused.enabled);
        assert_eq!(paused.pause_reason.as_deref(), Some("Maintenance window"));
        assert_eq!(paused.next_run_at_ms, None);

        let triggered = trigger_schedule_now(&db, &sched.id, t0 + 200).unwrap();
        assert_eq!(triggered.schedule.phase, SchedulePhase::Claimed);
        assert_eq!(triggered.run.status, ScheduleRunStatus::Claimed);

        // Cannot double-trigger while already Claimed.
        assert!(trigger_schedule_now(&db, &sched.id, t0 + 250).is_err());

        record_run_outcome(
            &db,
            &sched.id,
            &triggered.run.id,
            RunOutcome::Ok {
                summary: "Manual run done".to_string(),
            },
            t0 + 500,
        )
        .unwrap();

        let updated = update_validated_schedule(
            &db,
            &sched.id,
            UpdateScheduleInput {
                cadence_kind: Some(ScheduleCadenceKind::Interval),
                cadence_value: Some("60".to_string()),
                enabled: Some(true),
                ..Default::default()
            },
            t0 + 600,
        )
        .unwrap();
        assert_eq!(updated.cadence_value, "60");
        assert_eq!(updated.next_run_at_ms, Some(t0 + 600 + 60_000));
    }

    #[tokio::test]
    async fn enforces_strict_readonly_toolset_and_gates_web_tools_on_allow_web_tools() {
        let all_defs = vec![
            make_tool_def("read_file"),
            make_tool_def("glob"),
            make_tool_def("grep"),
            make_tool_def("edit"),
            make_tool_def("write_file"),
            make_tool_def("shell"),
            make_tool_def("web_fetch"),
            make_tool_def("web_search"),
            make_tool_def("mcp_github_create_issue"),
        ];

        let no_web = filter_scheduled_tool_definitions(all_defs.clone(), false);
        let no_web_names: Vec<&str> = no_web.iter().map(|d| d.name.as_str()).collect();
        assert_eq!(no_web_names, vec!["read_file", "glob", "grep"]);

        let with_web = filter_scheduled_tool_definitions(all_defs.clone(), true);
        let with_web_names: Vec<&str> = with_web.iter().map(|d| d.name.as_str()).collect();
        assert_eq!(
            with_web_names,
            vec!["read_file", "glob", "grep", "web_fetch", "web_search"]
        );

        let ctx = ToolCallContext {
            project_id: "proj-1".to_string(),
            session_id: "sess-1".to_string(),
            workspace_roots: vec![],
            tool_call_id: "call-1".to_string(),
        };

        let exec_no_web = ScheduledToolExecutor::new(
            StubExecutor {
                defs: all_defs.clone(),
            },
            false,
        );
        assert!(matches!(
            exec_no_web
                .execute(
                    "read_file",
                    &json!({}),
                    ctx.clone(),
                    CancellationToken::new()
                )
                .await,
            ToolExecutionOutcome::Ok { .. }
        ));
        for forbidden in [
            "edit",
            "write_file",
            "shell",
            "web_fetch",
            "web_search",
            "mcp_github_create_issue",
        ] {
            assert!(
                matches!(
                    exec_no_web
                        .execute(forbidden, &json!({}), ctx.clone(), CancellationToken::new())
                        .await,
                    ToolExecutionOutcome::Denied {
                        kind: DenialKind::Blocked,
                        ..
                    }
                ),
                "expected {forbidden} to be denied when allow_web_tools=false"
            );
        }

        let exec_with_web = ScheduledToolExecutor::new(StubExecutor { defs: all_defs }, true);
        assert!(matches!(
            exec_with_web
                .execute(
                    "web_fetch",
                    &json!({}),
                    ctx.clone(),
                    CancellationToken::new()
                )
                .await,
            ToolExecutionOutcome::Ok { .. }
        ));
        assert!(matches!(
            exec_with_web
                .execute(
                    "web_search",
                    &json!({}),
                    ctx.clone(),
                    CancellationToken::new()
                )
                .await,
            ToolExecutionOutcome::Ok { .. }
        ));
        for still_forbidden in ["edit", "write_file", "shell", "mcp_github_create_issue"] {
            assert!(
                matches!(
                    exec_with_web
                        .execute(
                            still_forbidden,
                            &json!({}),
                            ctx.clone(),
                            CancellationToken::new()
                        )
                        .await,
                    ToolExecutionOutcome::Denied {
                        kind: DenialKind::Blocked,
                        ..
                    }
                ),
                "expected {still_forbidden} to remain denied even when allow_web_tools=true"
            );
        }
    }

    #[test]
    fn update_validated_schedule_reenabling_paused_schedule_recomputes_next_run_and_clears_pause() {
        let (db, project_id) = setup_db_and_project();
        let now = 1_750_000_000_000i64;
        let created = create_validated_schedule(
            &db,
            CreateScheduleInput {
                project_id,
                name: "Hourly check".to_string(),
                prompt: "Check status".to_string(),
                target_kind: ScheduleTargetKind::Prompt,
                reflex_id: None,
                cadence_kind: ScheduleCadenceKind::Interval,
                cadence_value: "3600".to_string(),
                timezone: Some("UTC".to_string()),
                allow_web_tools: false,
                retention_days: Some(30),
                max_duration_seconds: Some(120),
                enabled: Some(true),
                next_run_at_ms: None,
                ..Default::default()
            },
            now,
        )
        .unwrap();

        let paused = pause_schedule(&db, &created.id, Some("Paused by user"), now + 1000).unwrap();
        assert!(!paused.enabled);
        assert_eq!(paused.pause_reason.as_deref(), Some("Paused by user"));
        assert!(paused.next_run_at_ms.is_none());

        // Triggering Run Now while paused must preserve pause_reason and enabled=false on Ok.
        let claimed = trigger_schedule_now(&db, &created.id, now + 2000).unwrap();
        let (after_run, _) = record_run_outcome(
            &db,
            &created.id,
            &claimed.run.id,
            RunOutcome::Ok {
                summary: "Manual preview ok".to_string(),
            },
            now + 3000,
        )
        .unwrap();
        assert!(!after_run.enabled);
        assert_eq!(after_run.pause_reason.as_deref(), Some("Paused by user"));

        // Re-enabling through update_validated_schedule recomputes next_run_at_ms and clears pause.
        let reenabled = update_validated_schedule(
            &db,
            &created.id,
            UpdateScheduleInput {
                enabled: Some(true),
                ..UpdateScheduleInput::default()
            },
            now + 4000,
        )
        .unwrap();
        assert!(reenabled.enabled);
        assert!(reenabled.pause_reason.is_none());
        assert_eq!(reenabled.next_run_at_ms, Some(now + 4000 + 3_600_000));
    }

    #[test]
    fn misfire_catch_up_once_runs_within_window_and_records_skipped_beyond_window() {
        let (db, project_id) = setup_db_and_project();
        let t0 = 1_750_000_000_000_i64;

        let daily = create_validated_schedule(
            &db,
            CreateScheduleInput {
                project_id: project_id.clone(),
                name: "Morning brief".to_string(),
                prompt: "Daily news".to_string(),
                cadence_kind: ScheduleCadenceKind::Interval,
                cadence_value: "86400".to_string(),
                timezone: Some("UTC".to_string()),
                enabled: Some(true),
                next_run_at_ms: Some(t0),
                ..Default::default()
            },
            t0 - 10_000,
        )
        .unwrap();
        assert_eq!(daily.misfire_policy, ScheduleMisfirePolicy::CatchUpOnce);

        // Laptop opens 20 minutes after scheduled time (within 12h window) -> preserved for 1 catch-up run!
        let wake_within = t0 + 20 * 60 * 1_000;
        let report = recover_and_skip_missed_schedules(&db, wake_within).unwrap();
        assert_eq!(report.catch_up_schedules, 1);
        assert_eq!(report.skipped_schedules, 0);

        let claimed = claim_due_schedules(&db, wake_within).unwrap();
        assert_eq!(claimed.len(), 1);
        assert_eq!(
            claimed[0].run.trigger_reason,
            ScheduleRunTriggerReason::CatchUp
        );
        assert_eq!(claimed[0].run.slot_scheduled_at_ms, Some(t0));

        // Finish catch-up run -> advances normally.
        let (after_ok, _) = record_run_outcome(
            &db,
            &daily.id,
            &claimed[0].run.id,
            RunOutcome::Ok {
                summary: "Caught up".to_string(),
            },
            wake_within + 1_000,
        )
        .unwrap();
        assert!(after_ok.next_run_at_ms.unwrap() > wake_within);

        // Now miss by 14 hours (> 12h window) -> skipped with explicit Skipped run row!
        let wake_too_late = after_ok.next_run_at_ms.unwrap() + 14 * 60 * 60 * 1_000;
        let late_report = recover_and_skip_missed_schedules(&db, wake_too_late).unwrap();
        assert_eq!(late_report.skipped_schedules, 1);
        assert_eq!(late_report.catch_up_schedules, 0);
        let runs = db.list_schedule_runs(&daily.id, Some(10)).unwrap();
        assert!(runs.iter().any(|r| r.status == ScheduleRunStatus::Skipped));
    }

    #[test]
    fn failure_kinds_split_auth_immediate_pause_from_transient_backoff() {
        let (db, project_id) = setup_db_and_project();
        let t0 = 1_750_000_000_000_i64;

        let auth_sched = create_validated_schedule(
            &db,
            CreateScheduleInput {
                project_id: project_id.clone(),
                name: "Auth check".to_string(),
                prompt: "Check".to_string(),
                cadence_kind: ScheduleCadenceKind::Interval,
                cadence_value: "3600".to_string(),
                timezone: Some("UTC".to_string()),
                enabled: Some(true),
                next_run_at_ms: Some(t0),
                ..Default::default()
            },
            t0 - 1_000,
        )
        .unwrap();

        let claimed = claim_due_schedules(&db, t0).unwrap();
        let (paused, _) = record_run_outcome(
            &db,
            &auth_sched.id,
            &claimed[0].run.id,
            RunOutcome::FailedWithKind {
                error: "OAuth subscription expired".to_string(),
                kind: RunFailureKind::AuthOrConfig,
            },
            t0 + 500,
        )
        .unwrap();
        assert!(!paused.enabled);
        assert!(paused
            .pause_reason
            .as_deref()
            .unwrap()
            .contains("action required"));

        let net_sched = create_validated_schedule(
            &db,
            CreateScheduleInput {
                project_id,
                name: "Network check".to_string(),
                prompt: "Check".to_string(),
                cadence_kind: ScheduleCadenceKind::Interval,
                cadence_value: "3600".to_string(),
                timezone: Some("UTC".to_string()),
                enabled: Some(true),
                next_run_at_ms: Some(t0),
                ..Default::default()
            },
            t0 - 1_000,
        )
        .unwrap();

        // 3 transient blips must NOT permanently disable the schedule.
        let mut cursor = t0;
        for attempt in 1..=3 {
            let c = trigger_schedule_now(&db, &net_sched.id, cursor).unwrap();
            let (s, _) = record_run_outcome(
                &db,
                &net_sched.id,
                &c.run.id,
                RunOutcome::FailedWithKind {
                    error: "DNS timeout".to_string(),
                    kind: RunFailureKind::Transient,
                },
                cursor + 500,
            )
            .unwrap();
            assert!(
                s.enabled,
                "transient failure #{attempt} should keep schedule enabled"
            );
            assert!(s.backoff_until_ms.is_some());
            cursor += 2_000;
        }
    }
}
