pub mod fs;
pub mod port;
pub mod process;

use std::collections::{HashMap, HashSet, VecDeque};
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};

use tokio::task::JoinHandle;
use tokio_util::sync::CancellationToken;

use crate::types::{
    OsEventCallback, OsEventPayload, OsEventTriggerConfig, OsWatcherRuntimeStatus, OsWatcherSpec,
    OsWatcherStatusEntry,
};

const ONE_HOUR_MS: i64 = 60 * 60 * 1_000;
const ALWAYS_EXCLUDED_DIR_NAMES: &[&str] = &[".git", "node_modules", "target"];

pub(crate) fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

/// Hard-enforces exclusion of `.git/`, `node_modules/`, `target/`, and any caller-provided
/// excluded roots (such as `SERI_DATA_DIR/`) to prevent watcher storms or self-trigger loops.
pub fn is_excluded_watch_path(path: &Path, extra_excluded: &[PathBuf]) -> bool {
    for component in path.components() {
        if let Component::Normal(os_str) = component {
            let name = os_str.to_string_lossy();
            if ALWAYS_EXCLUDED_DIR_NAMES
                .iter()
                .any(|excluded| name.eq_ignore_ascii_case(excluded))
            {
                return true;
            }
        }
    }
    for root in extra_excluded {
        if path == root || path.starts_with(root) {
            return true;
        }
    }
    false
}

/// Enforces cooldown, rolling 1-hour circuit breaker (`max_fires_per_hour`), and BLAKE3 dedupe.
#[derive(Debug)]
pub struct FireRateLimiter {
    cooldown_ms: i64,
    max_fires_per_hour: u32,
    recent_fires_ms: VecDeque<i64>,
    last_fire_ms: Option<i64>,
    seen_dedupe_keys: HashSet<String>,
}

impl FireRateLimiter {
    pub fn new(cooldown_secs: u32, max_fires_per_hour: u32) -> Self {
        Self {
            cooldown_ms: i64::from(cooldown_secs) * 1_000,
            max_fires_per_hour: max_fires_per_hour.max(1),
            recent_fires_ms: VecDeque::new(),
            last_fire_ms: None,
            seen_dedupe_keys: HashSet::new(),
        }
    }

    fn prune(&mut self, now_ms: i64) {
        let cutoff = now_ms.saturating_sub(ONE_HOUR_MS);
        while self.recent_fires_ms.front().is_some_and(|&ts| ts < cutoff) {
            self.recent_fires_ms.pop_front();
        }
    }

    pub fn try_accept(&mut self, now_ms: i64, dedupe_key: Option<&str>) -> bool {
        self.prune(now_ms);
        if self.recent_fires_ms.len() >= self.max_fires_per_hour as usize {
            return false;
        }
        if let Some(last) = self.last_fire_ms {
            if self.cooldown_ms > 0 && now_ms.saturating_sub(last) < self.cooldown_ms {
                return false;
            }
        }
        if let Some(key) = dedupe_key {
            if !key.is_empty() && self.seen_dedupe_keys.contains(key) {
                return false;
            }
            if !key.is_empty() {
                if self.seen_dedupe_keys.len() >= 1_024 {
                    self.seen_dedupe_keys.clear();
                }
                self.seen_dedupe_keys.insert(key.to_string());
            }
        }
        self.last_fire_ms = Some(now_ms);
        self.recent_fires_ms.push_back(now_ms);
        true
    }

    pub fn fires_in_last_hour(&mut self, now_ms: i64) -> u32 {
        self.prune(now_ms);
        self.recent_fires_ms.len() as u32
    }

    pub fn is_circuit_open(&mut self, now_ms: i64) -> bool {
        self.fires_in_last_hour(now_ms) >= self.max_fires_per_hour
    }
}

struct RunningWatcher {
    spec: OsWatcherSpec,
    limiter: Arc<Mutex<FireRateLimiter>>,
    cancel: CancellationToken,
    task: JoinHandle<()>,
}

/// Manages active zero-token OS event watchers derived from owned `os_event` schedules.
/// Spawns zero background tasks when no `os_event` schedules are enabled.
#[derive(Default)]
pub struct OsWatcherRuntime {
    watchers: tokio::sync::Mutex<HashMap<String, RunningWatcher>>,
    total_fired: Arc<AtomicU32>,
}

impl OsWatcherRuntime {
    pub fn new() -> Self {
        Self::default()
    }

    pub async fn reconcile(
        &self,
        specs: Vec<OsWatcherSpec>,
        extra_excluded: Vec<PathBuf>,
        on_event: OsEventCallback,
    ) {
        let mut guard = self.watchers.lock().await;
        let desired_ids: HashSet<String> = specs.iter().map(|s| s.schedule_id.clone()).collect();

        // Stop removed or changed watchers.
        let to_remove: Vec<String> = guard
            .iter()
            .filter(|(id, running)| {
                !desired_ids.contains(*id)
                    || specs
                        .iter()
                        .find(|s| s.schedule_id == **id)
                        .is_some_and(|s| s != &running.spec)
            })
            .map(|(id, _)| id.clone())
            .collect();

        for id in to_remove {
            if let Some(running) = guard.remove(&id) {
                running.cancel.cancel();
                running.task.abort();
            }
        }

        // Start newly added or updated watchers.
        for spec in specs {
            if guard.contains_key(&spec.schedule_id) {
                continue;
            }
            let limiter = Arc::new(Mutex::new(FireRateLimiter::new(
                spec.config.cooldown_secs(),
                spec.config.max_fires_per_hour(),
            )));
            let cancel = CancellationToken::new();
            let total_fired = Arc::clone(&self.total_fired);
            let cb = Arc::clone(&on_event);
            let wrapped_cb: OsEventCallback = Arc::new(move |payload: OsEventPayload| {
                total_fired.fetch_add(1, Ordering::Relaxed);
                cb(payload);
            });

            let task = match &spec.config {
                OsEventTriggerConfig::FsWatch { .. } => fs::spawn_fs_watcher(
                    spec.clone(),
                    extra_excluded.clone(),
                    Arc::clone(&limiter),
                    cancel.clone(),
                    wrapped_cb,
                ),
                OsEventTriggerConfig::ProcessWatch { .. }
                | OsEventTriggerConfig::ResourceWatch { .. } => process::spawn_sysinfo_watcher(
                    spec.clone(),
                    Arc::clone(&limiter),
                    cancel.clone(),
                    wrapped_cb,
                ),
                OsEventTriggerConfig::PortWatch { .. } => port::spawn_port_watcher(
                    spec.clone(),
                    Arc::clone(&limiter),
                    cancel.clone(),
                    wrapped_cb,
                ),
            };

            guard.insert(
                spec.schedule_id.clone(),
                RunningWatcher {
                    spec,
                    limiter,
                    cancel,
                    task,
                },
            );
        }
    }

    pub async fn status(&self) -> OsWatcherRuntimeStatus {
        let guard = self.watchers.lock().await;
        let now = now_ms();
        let mut entries: Vec<OsWatcherStatusEntry> = guard
            .values()
            .map(|running| {
                let (fires_last_hour, circuit_open) = running
                    .limiter
                    .lock()
                    .map(|mut l| (l.fires_in_last_hour(now), l.is_circuit_open(now)))
                    .unwrap_or((0, false));
                OsWatcherStatusEntry {
                    schedule_id: running.spec.schedule_id.clone(),
                    name: running.spec.name.clone(),
                    trigger_kind: running.spec.config.kind(),
                    target_summary: running.spec.config.target_summary(),
                    fires_last_hour,
                    max_fires_per_hour: running.spec.config.max_fires_per_hour(),
                    circuit_open,
                }
            })
            .collect();
        entries.sort_by(|a, b| a.name.cmp(&b.name));
        OsWatcherRuntimeStatus {
            active_watcher_count: entries.len() as u32,
            total_fired_events: self.total_fired.load(Ordering::Relaxed),
            watchers: entries,
        }
    }

    pub async fn shutdown_all(&self) {
        let mut guard = self.watchers.lock().await;
        for (_, running) in guard.drain() {
            running.cancel.cancel();
            running.task.abort();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn excluded_watch_paths_block_git_node_modules_target_and_data_dir() {
        let data_dir = PathBuf::from("/tmp/seri-data");
        let excluded = std::slice::from_ref(&data_dir);
        assert!(is_excluded_watch_path(
            Path::new("/repo/.git/HEAD"),
            excluded
        ));
        assert!(is_excluded_watch_path(
            Path::new("/repo/node_modules/pkg/index.js"),
            excluded
        ));
        assert!(is_excluded_watch_path(
            Path::new("/repo/src-tauri/target/debug/seri"),
            excluded
        ));
        assert!(is_excluded_watch_path(
            Path::new("/tmp/seri-data/seri.db"),
            excluded
        ));
        assert!(!is_excluded_watch_path(
            Path::new("/repo/inbox/invoice.pdf"),
            excluded
        ));
    }

    #[test]
    fn rate_limiter_enforces_cooldown_dedupe_and_hourly_circuit_breaker() {
        let mut limiter = FireRateLimiter::new(10, 2);
        assert!(limiter.try_accept(1_000, Some("hash-a")));
        // Blocked by cooldown (only 2s elapsed).
        assert!(!limiter.try_accept(3_000, Some("hash-b")));
        // Blocked by BLAKE3 dedupe even after cooldown.
        assert!(!limiter.try_accept(20_000, Some("hash-a")));
        // Accepted with new hash after cooldown.
        assert!(limiter.try_accept(20_000, Some("hash-b")));
        // Circuit breaker open (2/2 fires in last hour).
        assert!(limiter.is_circuit_open(25_000));
        assert!(!limiter.try_accept(40_000, Some("hash-c")));
    }
}
