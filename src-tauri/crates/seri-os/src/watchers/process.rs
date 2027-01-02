use std::sync::{Arc, Mutex};
use std::time::Duration;

use sysinfo::{Disks, ProcessesToUpdate, System};
use tokio::task::JoinHandle;
use tokio_util::sync::CancellationToken;

use crate::types::{
    OsEventCallback, OsEventPayload, OsEventTriggerConfig, OsTriggerKind, OsWatcherSpec,
    ProcessTriggerCondition, ResourceMetricKind,
};
use crate::watchers::{now_ms, FireRateLimiter};

const SYSINFO_POLL_INTERVAL: Duration = Duration::from_secs(5);

pub(crate) fn spawn_sysinfo_watcher(
    spec: OsWatcherSpec,
    limiter: Arc<Mutex<FireRateLimiter>>,
    cancel: CancellationToken,
    on_event: OsEventCallback,
) -> JoinHandle<()> {
    tokio::spawn(async move {
        let mut sys = System::new();
        let mut disks = Disks::new_with_refreshed_list();
        let mut prev_process_present: Option<bool> = None;
        let mut interval = tokio::time::interval(SYSINFO_POLL_INTERVAL);
        interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);

        loop {
            tokio::select! {
                _ = cancel.cancelled() => break,
                _ = interval.tick() => {
                    match &spec.config {
                        OsEventTriggerConfig::ProcessWatch {
                            process_name,
                            trigger_on,
                            ..
                        } => {
                            let needle = process_name.trim().to_ascii_lowercase();
                            if needle.is_empty() {
                                continue;
                            }
                            sys.refresh_processes(ProcessesToUpdate::All, true);
                            let is_running = sys.processes().values().any(|p| {
                                p.name().to_string_lossy().to_ascii_lowercase().contains(&needle)
                            });
                            let should_fire = match (prev_process_present, trigger_on) {
                                (Some(false), ProcessTriggerCondition::Started) if is_running => true,
                                (Some(true), ProcessTriggerCondition::Exited) if !is_running => true,
                                _ => false,
                            };
                            prev_process_present = Some(is_running);
                            if !should_fire {
                                continue;
                            }
                            let ts = now_ms();
                            let accepted = limiter
                                .lock()
                                .map(|mut l| l.try_accept(ts, None))
                                .unwrap_or(false);
                            if accepted {
                                let verb = match trigger_on {
                                    ProcessTriggerCondition::Started => "started",
                                    ProcessTriggerCondition::Exited => "exited",
                                };
                                on_event(OsEventPayload {
                                    schedule_id: spec.schedule_id.clone(),
                                    trigger_kind: OsTriggerKind::ProcessWatch,
                                    summary: format!("Process '{process_name}' {verb}."),
                                    dedupe_key: format!("proc:{needle}:{verb}:{ts}"),
                                    occurred_at_ms: ts,
                                });
                            }
                        }
                        OsEventTriggerConfig::ResourceWatch {
                            metric,
                            threshold_pct,
                            ..
                        } => {
                            let pct: f32 = match metric {
                                ResourceMetricKind::Cpu => {
                                    sys.refresh_cpu_usage();
                                    sys.global_cpu_usage()
                                }
                                ResourceMetricKind::Memory => {
                                    sys.refresh_memory();
                                    let total = sys.total_memory().max(1);
                                    (sys.used_memory() as f32 / total as f32) * 100.0
                                }
                                ResourceMetricKind::Disk => {
                                    disks.refresh(true);
                                    disks
                                        .list()
                                        .iter()
                                        .filter(|d| d.total_space() > 0)
                                        .map(|d| {
                                            let used = d.total_space().saturating_sub(d.available_space());
                                            (used as f32 / d.total_space() as f32) * 100.0
                                        })
                                        .fold(0.0_f32, f32::max)
                                }
                            };
                            if pct < f32::from(*threshold_pct) {
                                continue;
                            }
                            let ts = now_ms();
                            let accepted = limiter
                                .lock()
                                .map(|mut l| l.try_accept(ts, None))
                                .unwrap_or(false);
                            if accepted {
                                on_event(OsEventPayload {
                                    schedule_id: spec.schedule_id.clone(),
                                    trigger_kind: OsTriggerKind::ResourceWatch,
                                    summary: format!(
                                        "{metric:?} usage reached {:.1}% (threshold {}%).",
                                        pct, threshold_pct
                                    ),
                                    dedupe_key: format!("res:{metric:?}:{ts}"),
                                    occurred_at_ms: ts,
                                });
                            }
                        }
                        _ => break,
                    }
                }
            }
        }
    })
}
