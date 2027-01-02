use std::sync::Arc;

use seri_os::{
    send_wol_magic_packet, OsEventPayload, OsEventTriggerConfig, OsWatcherRuntimeStatus,
    OsWatcherSpec, WolResult,
};
use seri_storage::models::{
    NewScheduleRunInput, SchedulePhase, ScheduleRunStatus, ScheduleRunTriggerReason,
    ScheduleRuntimeState,
};

use crate::state::{AppState, SCHEDULE_RUN_UPDATED_EVENT, SCHEDULE_UPDATED_EVENT};

pub const OS_WATCHER_FIRED_EVENT: &str = "seri:os-watcher-fired";
pub const QUICK_OVERLAY_TOGGLE_EVENT: &str = "seri:toggle-quick-overlay";

/// Reconciles active zero-token OS event watchers against enabled `os-event` schedules
/// owned by this device (`owner_device_id IS NULL OR owner_device_id == self`).
pub async fn reconcile_os_watchers_impl(state: &AppState) -> OsWatcherRuntimeStatus {
    let db = state.db.clone();
    let schedules = tokio::task::spawn_blocking(move || db.list_owned_enabled_os_event_schedules())
        .await
        .ok()
        .and_then(Result::ok)
        .unwrap_or_default();

    let mut specs = Vec::with_capacity(schedules.len());
    for sched in schedules {
        let Some(raw_cfg) = sched.trigger_config_json.as_deref() else {
            continue;
        };
        if let Ok(config) = serde_json::from_str::<OsEventTriggerConfig>(raw_cfg) {
            specs.push(OsWatcherSpec {
                schedule_id: sched.id,
                name: sched.name,
                config,
            });
        }
    }

    let state_for_cb = state.clone();
    let callback = Arc::new(move |payload: OsEventPayload| {
        let app_state = state_for_cb.clone();
        tokio::spawn(async move {
            record_zero_token_os_event(&app_state, payload).await;
        });
    });

    state
        .os_watchers
        .reconcile(specs, vec![state.data_dir.clone()], callback)
        .await;

    state.os_watchers.status().await
}

async fn record_zero_token_os_event(state: &AppState, payload: OsEventPayload) {
    let db = state.db.clone();
    let schedule_id = payload.schedule_id.clone();
    let summary = payload.summary.clone();
    let dedupe_key = payload.dedupe_key.clone();
    let occurred_at = payload.occurred_at_ms;

    let recorded = tokio::task::spawn_blocking(move || {
        let sched = db.get_schedule(&schedule_id).ok().flatten()?;
        let run = db
            .insert_schedule_run(NewScheduleRunInput {
                schedule_id: sched.id.clone(),
                project_id: sched.project_id.clone(),
                session_id: None,
                status: ScheduleRunStatus::Ok,
                trigger_reason: ScheduleRunTriggerReason::Scheduled,
                started_at_ms: occurred_at,
                finished_at_ms: Some(occurred_at),
                summary: Some(summary),
                error: None,
                input_tokens: 0,
                output_tokens: 0,
                cost_usd: 0.0,
                slot_scheduled_at_ms: None,
                dedupe_hash: Some(dedupe_key),
                delivery_receipts: Vec::new(),
                was_quiet: false,
            })
            .ok()?;

        let updated_sched = db
            .update_schedule_runtime_state(
                &sched.id,
                ScheduleRuntimeState {
                    enabled: sched.enabled,
                    phase: SchedulePhase::Idle,
                    next_run_at_ms: None,
                    last_run_at_ms: Some(occurred_at),
                    consecutive_failures: 0,
                    backoff_until_ms: None,
                    pause_reason: sched.pause_reason,
                    updated_at_ms: occurred_at,
                },
            )
            .ok();

        Some((run, updated_sched))
    })
    .await
    .ok()
    .flatten();

    state.emit_ui_event(OS_WATCHER_FIRED_EVENT, &payload);
    if let Some((run, updated_sched)) = recorded {
        state.emit_ui_event(
            SCHEDULE_RUN_UPDATED_EVENT,
            &serde_json::json!({
                "scheduleId": run.schedule_id,
                "run": run,
            }),
        );
        if let Some(sched) = updated_sched {
            state.emit_ui_event(SCHEDULE_UPDATED_EVENT, &sched);
        }
    }
}

pub async fn get_os_watcher_status_impl(state: &AppState) -> OsWatcherRuntimeStatus {
    state.os_watchers.status().await
}

pub fn send_wake_on_lan_impl(
    mac_address: &str,
    broadcast_addr: Option<&str>,
) -> Result<WolResult, String> {
    send_wol_magic_packet(mac_address, broadcast_addr).map_err(|err| err.to_string())
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use seri_os::OsEventTriggerConfig;
    use seri_storage::models::{
        CreateScheduleInput, ScheduleCadenceKind, ScheduleTriggerKind, GENERAL_PROJECT_ID,
    };
    use seri_storage::secrets::MemorySecretStore;
    use tempfile::tempdir;

    use super::*;

    #[tokio::test]
    async fn owned_fs_watcher_records_zero_token_run_and_skips_foreign_owner() {
        let data_dir = tempdir().unwrap();
        let watch_dir = tempdir().unwrap();
        let state = AppState::init_with_secrets(
            data_dir.path().to_path_buf(),
            Arc::new(MemorySecretStore::new()),
        )
        .unwrap();

        let cfg = OsEventTriggerConfig::FsWatch {
            path: watch_dir.path().to_string_lossy().to_string(),
            recursive: false,
            extensions: vec!["log".to_string()],
            stability_ms: 40,
            cooldown_secs: 0,
            max_fires_per_hour: 10,
        };
        let owned = state
            .db
            .create_schedule(CreateScheduleInput {
                project_id: GENERAL_PROJECT_ID.to_string(),
                name: "Watch build logs".to_string(),
                prompt: "Summarize new log".to_string(),
                trigger_kind: ScheduleTriggerKind::OsEvent,
                trigger_config_json: Some(serde_json::to_string(&cfg).unwrap()),
                cadence_kind: ScheduleCadenceKind::Cron,
                cadence_value: "os_event".to_string(),
                enabled: Some(true),
                ..Default::default()
            })
            .unwrap();

        // Create a second OS event schedule owned by ANOTHER synced device — must NOT start locally!
        let foreign = state
            .db
            .create_schedule(CreateScheduleInput {
                project_id: GENERAL_PROJECT_ID.to_string(),
                name: "Mac Mini Only".to_string(),
                prompt: "Foreign watcher".to_string(),
                trigger_kind: ScheduleTriggerKind::OsEvent,
                trigger_config_json: Some(serde_json::to_string(&cfg).unwrap()),
                cadence_kind: ScheduleCadenceKind::Cron,
                cadence_value: "os_event".to_string(),
                enabled: Some(true),
                ..Default::default()
            })
            .unwrap();
        state
            .db
            .set_schedule_owner_device(&foreign.id, Some("other-device-mac-mini"))
            .unwrap();

        let status = reconcile_os_watchers_impl(&state).await;
        assert_eq!(status.active_watcher_count, 1);
        assert_eq!(status.watchers[0].schedule_id, owned.id);

        tokio::time::sleep(Duration::from_millis(120)).await;
        std::fs::write(watch_dir.path().join("deploy.log"), "build ok").unwrap();

        // Wait up to 5s for 0-token ScheduleRunRecord to appear in SQLite.
        let mut recorded_runs = Vec::new();
        for _ in 0..50 {
            recorded_runs = state.db.list_schedule_runs(&owned.id, Some(10)).unwrap();
            if !recorded_runs.is_empty() {
                break;
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
        assert_eq!(recorded_runs.len(), 1);
        assert_eq!(recorded_runs[0].input_tokens, 0);
        assert_eq!(recorded_runs[0].output_tokens, 0);
        assert!(recorded_runs[0]
            .summary
            .as_deref()
            .unwrap_or("")
            .contains("deploy.log"));

        // Foreign schedule must have 0 runs.
        assert!(state
            .db
            .list_schedule_runs(&foreign.id, Some(10))
            .unwrap()
            .is_empty());

        state.os_watchers.shutdown_all().await;
    }
}
