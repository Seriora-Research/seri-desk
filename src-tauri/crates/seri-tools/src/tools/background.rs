use std::collections::{HashMap, VecDeque};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, RwLock};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use seri_storage::redact::redact_text;
use specta_typescript::Number;
use tokio::io::{AsyncRead, AsyncReadExt};
use tokio::sync::Notify;
use tokio_util::sync::CancellationToken;

use crate::error::ToolError;
use crate::tools::shell::{build_shell_command, ProcessTreeGuard};

pub const MAX_CONCURRENT_BG_PROCESSES: usize = 12;
pub const MAX_RETAINED_FINISHED_BG_PROCESSES: usize = 20;
const MAX_RING_BYTES: usize = 128 * 1024;
const PREVIEW_TAIL_LINES: usize = 40;
const PREVIEW_MAX_CHARS: usize = 3_000;
const DEFAULT_TAIL_LINES: usize = 120;
const MAX_TAIL_LINES: usize = 500;
pub const DEFAULT_BG_WAIT_SECS: u64 = 30;
pub const MAX_BG_WAIT_SECS: u64 = 300;

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| i64::try_from(d.as_millis()).unwrap_or(i64::MAX))
        .unwrap_or(0)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "kebab-case")]
pub enum BackgroundProcessStatus {
    Running,
    Exited,
    Stopped,
    Failed,
}

impl BackgroundProcessStatus {
    pub fn is_running(self) -> bool {
        matches!(self, Self::Running)
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Running => "running",
            Self::Exited => "exited",
            Self::Stopped => "stopped",
            Self::Failed => "failed",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct BackgroundProcessSummary {
    pub id: String,
    pub session_id: String,
    pub project_id: String,
    pub label: String,
    pub command: String,
    pub working_dir: String,
    pub status: BackgroundProcessStatus,
    pub exit_code: Option<i32>,
    #[specta(type = Number)]
    pub started_at_ms: i64,
    #[specta(type = Option<Number>)]
    pub finished_at_ms: Option<i64>,
    #[specta(type = Number)]
    pub output_bytes: u64,
    pub tail_preview: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct BackgroundProcessLogsView {
    pub summary: BackgroundProcessSummary,
    pub logs: String,
    pub truncated: bool,
}

#[derive(Debug, Clone)]
pub struct BackgroundStartRequest {
    pub session_id: String,
    pub project_id: String,
    pub command: String,
    pub working_dir: PathBuf,
    pub label: Option<String>,
}

type OnProcessesChanged = Arc<dyn Fn(Vec<BackgroundProcessSummary>) + Send + Sync>;
type OnProcessStartedHook = Arc<dyn Fn() -> Box<dyn std::any::Any + Send + Sync> + Send + Sync>;

struct OutputRingBuffer {
    chunks: VecDeque<u8>,
    total_bytes: u64,
    truncated: bool,
}

impl OutputRingBuffer {
    fn new() -> Self {
        Self {
            chunks: VecDeque::new(),
            total_bytes: 0,
            truncated: false,
        }
    }

    fn push(&mut self, bytes: &[u8]) {
        if bytes.is_empty() {
            return;
        }
        self.total_bytes = self.total_bytes.saturating_add(bytes.len() as u64);
        if bytes.len() >= MAX_RING_BYTES {
            self.chunks.clear();
            let start = bytes.len() - MAX_RING_BYTES;
            self.chunks.extend(&bytes[start..]);
            self.truncated = true;
            return;
        }
        let overflow = (self.chunks.len() + bytes.len()).saturating_sub(MAX_RING_BYTES);
        if overflow > 0 {
            self.chunks.drain(..overflow);
            self.truncated = true;
        }
        self.chunks.extend(bytes);
    }

    fn read_tail(&self, max_lines: usize, max_chars: Option<usize>) -> String {
        if self.chunks.is_empty() {
            return String::new();
        }
        let (front, back) = self.chunks.as_slices();
        let mut raw = Vec::with_capacity(self.chunks.len());
        raw.extend_from_slice(front);
        raw.extend_from_slice(back);
        let text = String::from_utf8_lossy(&raw);
        let lines: Vec<&str> = text.lines().collect();
        let start = lines.len().saturating_sub(max_lines);
        let joined = lines[start..].join("\n");
        let redacted = redact_text(&joined).text;
        match max_chars {
            Some(cap) if redacted.chars().count() > cap => {
                let tail: String = redacted
                    .chars()
                    .rev()
                    .take(cap)
                    .collect::<Vec<_>>()
                    .into_iter()
                    .rev()
                    .collect();
                tail
            }
            _ => redacted,
        }
    }
}

struct ManagedProcessState {
    id: String,
    session_id: String,
    project_id: String,
    label: String,
    command: String,
    working_dir: String,
    status: BackgroundProcessStatus,
    exit_code: Option<i32>,
    started_at_ms: i64,
    finished_at_ms: Option<i64>,
    output: OutputRingBuffer,
    stop_token: CancellationToken,
    tree_guard: Option<ProcessTreeGuard>,
}

impl ManagedProcessState {
    fn summary(&self) -> BackgroundProcessSummary {
        BackgroundProcessSummary {
            id: self.id.clone(),
            session_id: self.session_id.clone(),
            project_id: self.project_id.clone(),
            label: self.label.clone(),
            command: self.command.clone(),
            working_dir: self.working_dir.clone(),
            status: self.status,
            exit_code: self.exit_code,
            started_at_ms: self.started_at_ms,
            finished_at_ms: self.finished_at_ms,
            output_bytes: self.output.total_bytes,
            tail_preview: self
                .output
                .read_tail(PREVIEW_TAIL_LINES, Some(PREVIEW_MAX_CHARS)),
        }
    }
}

struct ManagedProcessEntry {
    state: Mutex<ManagedProcessState>,
    notify: Notify,
}

pub struct BackgroundProcessManager {
    next_id: AtomicU64,
    state_version: AtomicU64,
    entries: Mutex<HashMap<String, Arc<ManagedProcessEntry>>>,
    on_change: RwLock<Option<OnProcessesChanged>>,
    on_start_guard: RwLock<Option<OnProcessStartedHook>>,
}

impl Default for BackgroundProcessManager {
    fn default() -> Self {
        Self::new()
    }
}

impl BackgroundProcessManager {
    pub fn new() -> Self {
        Self {
            next_id: AtomicU64::new(1),
            state_version: AtomicU64::new(0),
            entries: Mutex::new(HashMap::new()),
            on_change: RwLock::new(None),
            on_start_guard: RwLock::new(None),
        }
    }

    pub fn state_version(&self) -> u64 {
        self.state_version.load(Ordering::Acquire)
    }

    pub fn has_entries(&self) -> bool {
        self.entries
            .lock()
            .map(|map| !map.is_empty())
            .unwrap_or(false)
    }

    pub fn set_on_change(&self, callback: OnProcessesChanged) {
        if let Ok(mut slot) = self.on_change.write() {
            *slot = Some(callback);
        }
    }

    /// Registers a factory returning an RAII guard (e.g., an OS wake-lock guard)
    /// held for the lifetime of each running background process.
    pub fn set_on_start_guard(&self, factory: OnProcessStartedHook) {
        if let Ok(mut slot) = self.on_start_guard.write() {
            *slot = Some(factory);
        }
    }

    pub fn start(
        self: &Arc<Self>,
        request: BackgroundStartRequest,
    ) -> Result<BackgroundProcessSummary, ToolError> {
        let trimmed_cmd = request.command.trim();
        if trimmed_cmd.is_empty() {
            return Err(ToolError::InvalidInput(
                "bg_start requires a non-empty \"command\" string".to_string(),
            ));
        }
        if !request.working_dir.is_dir() {
            return Err(ToolError::InvalidInput(format!(
                "working directory does not exist: \"{}\"",
                request.working_dir.display()
            )));
        }

        {
            let guard = self.entries.lock().map_err(|_| {
                ToolError::Execution("background process lock poisoned".to_string())
            })?;
            let running_count = guard
                .values()
                .filter(|entry| {
                    entry
                        .state
                        .lock()
                        .map(|s| s.status.is_running())
                        .unwrap_or(false)
                })
                .count();
            if running_count >= MAX_CONCURRENT_BG_PROCESSES {
                return Err(ToolError::Execution(format!(
                    "Background process limit reached ({MAX_CONCURRENT_BG_PROCESSES} running). Stop a running process before starting another."
                )));
            }
        }

        let mut cmd = build_shell_command(trimmed_cmd, &request.working_dir);
        let mut child = cmd.spawn()?;
        let tree_guard = ProcessTreeGuard::attach(&child);
        let stdout = child.stdout.take();
        let stderr = child.stderr.take();

        let id = format!("bg-{}", self.next_id.fetch_add(1, Ordering::Relaxed));
        let redacted_command = redact_text(trimmed_cmd).text;
        let label = request
            .label
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(|s| redact_text(s).text)
            .unwrap_or_else(|| derive_process_label(&redacted_command));
        let stop_token = CancellationToken::new();

        let state = ManagedProcessState {
            id: id.clone(),
            session_id: request.session_id,
            project_id: request.project_id,
            label,
            command: redacted_command,
            working_dir: request.working_dir.to_string_lossy().to_string(),
            status: BackgroundProcessStatus::Running,
            exit_code: None,
            started_at_ms: now_ms(),
            finished_at_ms: None,
            output: OutputRingBuffer::new(),
            stop_token: stop_token.clone(),
            tree_guard,
        };
        let summary = state.summary();

        let entry = Arc::new(ManagedProcessEntry {
            state: Mutex::new(state),
            notify: Notify::new(),
        });

        {
            let mut map = self.entries.lock().map_err(|_| {
                ToolError::Execution("background process lock poisoned".to_string())
            })?;
            map.insert(id.clone(), Arc::clone(&entry));
            prune_finished_locked(&mut map);
        }

        let lifecycle_guard = self
            .on_start_guard
            .read()
            .ok()
            .and_then(|slot| slot.as_ref().map(|factory| factory()));

        let manager = Arc::clone(self);
        let entry_bg = Arc::clone(&entry);
        tokio::spawn(async move {
            let _guard = lifecycle_guard;
            let stdout_task = stdout.map(|out| {
                let e = Arc::clone(&entry_bg);
                tokio::spawn(pump_stream_to_entry(out, e))
            });
            let stderr_task = stderr.map(|err| {
                let e = Arc::clone(&entry_bg);
                tokio::spawn(pump_stream_to_entry(err, e))
            });

            enum Outcome {
                Exited(std::io::Result<std::process::ExitStatus>),
                Stopped,
            }

            let outcome = tokio::select! {
                biased;
                () = stop_token.cancelled() => Outcome::Stopped,
                res = child.wait() => Outcome::Exited(res),
            };

            if matches!(outcome, Outcome::Stopped) {
                if let Ok(s) = entry_bg.state.lock() {
                    if let Some(tg) = &s.tree_guard {
                        tg.kill_tree();
                    }
                }
                let _ = child.kill().await;
                let _ = child.wait().await;
            }

            if let Some(task) = stdout_task {
                let _ = tokio::time::timeout(Duration::from_secs(2), task).await;
            }
            if let Some(task) = stderr_task {
                let _ = tokio::time::timeout(Duration::from_secs(2), task).await;
            }

            if let Ok(mut s) = entry_bg.state.lock() {
                s.tree_guard.take();
                s.finished_at_ms = Some(now_ms());
                match outcome {
                    Outcome::Stopped => {
                        s.status = BackgroundProcessStatus::Stopped;
                    }
                    Outcome::Exited(Ok(exit)) => {
                        let code = exit.code().unwrap_or(-1);
                        s.exit_code = Some(code);
                        s.status = if code == 0 {
                            BackgroundProcessStatus::Exited
                        } else {
                            BackgroundProcessStatus::Failed
                        };
                    }
                    Outcome::Exited(Err(_)) => {
                        s.status = BackgroundProcessStatus::Failed;
                    }
                }
            }

            entry_bg.notify.notify_waiters();
            manager.emit_changed();
        });

        self.emit_changed();
        Ok(summary)
    }

    pub fn list(&self) -> Vec<BackgroundProcessSummary> {
        let mut out: Vec<BackgroundProcessSummary> = self
            .entries
            .lock()
            .ok()
            .map(|map| {
                map.values()
                    .filter_map(|entry| entry.state.lock().ok().map(|s| s.summary()))
                    .collect()
            })
            .unwrap_or_default();
        out.sort_by(|a, b| {
            b.status
                .is_running()
                .cmp(&a.status.is_running())
                .then_with(|| b.started_at_ms.cmp(&a.started_at_ms))
                .then_with(|| a.id.cmp(&b.id))
        });
        out
    }

    pub fn list_for_session(&self, session_id: &str) -> Vec<BackgroundProcessSummary> {
        self.list()
            .into_iter()
            .filter(|p| p.session_id == session_id)
            .collect()
    }

    pub fn get_logs(
        &self,
        process_id: &str,
        tail_lines: Option<usize>,
    ) -> Result<BackgroundProcessLogsView, ToolError> {
        let entry = self.get_entry(process_id)?;
        let lines = tail_lines
            .unwrap_or(DEFAULT_TAIL_LINES)
            .clamp(1, MAX_TAIL_LINES);
        let guard = entry
            .state
            .lock()
            .map_err(|_| ToolError::Execution("background process lock poisoned".to_string()))?;
        Ok(BackgroundProcessLogsView {
            summary: guard.summary(),
            logs: guard.output.read_tail(lines, None),
            truncated: guard.output.truncated,
        })
    }

    pub async fn wait_for(
        &self,
        process_id: &str,
        timeout_secs: Option<u64>,
        wait_for_text: Option<&str>,
        cancel: CancellationToken,
    ) -> Result<(BackgroundProcessLogsView, bool), ToolError> {
        let (view, matched, _woken_early) = self
            .wait_for_with_wake(process_id, timeout_secs, wait_for_text, cancel, None)
            .await?;
        Ok((view, matched))
    }

    pub async fn wait_for_with_wake(
        &self,
        process_id: &str,
        timeout_secs: Option<u64>,
        wait_for_text: Option<&str>,
        cancel: CancellationToken,
        early_wake: Option<&Notify>,
    ) -> Result<(BackgroundProcessLogsView, bool, bool), ToolError> {
        let entry = self.get_entry(process_id)?;
        let secs = timeout_secs
            .unwrap_or(DEFAULT_BG_WAIT_SECS)
            .clamp(1, MAX_BG_WAIT_SECS);
        let deadline = tokio::time::Instant::now() + Duration::from_secs(secs);
        let needle = wait_for_text.map(str::trim).filter(|s| !s.is_empty());

        loop {
            let notified = entry.notify.notified();
            {
                let guard = entry.state.lock().map_err(|_| {
                    ToolError::Execution("background process lock poisoned".to_string())
                })?;
                let matched_text = needle.is_some_and(|text| {
                    guard.output.read_tail(MAX_TAIL_LINES, None).contains(text)
                });
                if !guard.status.is_running() || matched_text {
                    let view = BackgroundProcessLogsView {
                        summary: guard.summary(),
                        logs: guard.output.read_tail(DEFAULT_TAIL_LINES, None),
                        truncated: guard.output.truncated,
                    };
                    return Ok((view, matched_text, false));
                }
            }

            let now = tokio::time::Instant::now();
            if now >= deadline {
                let view = self.get_logs(process_id, Some(DEFAULT_TAIL_LINES))?;
                return Ok((view, false, false));
            }

            if let Some(wake) = early_wake {
                let early_notified = wake.notified();
                tokio::select! {
                    biased;
                    () = cancel.cancelled() => return Err(ToolError::Cancelled),
                    () = early_notified => {
                        let view = self.get_logs(process_id, Some(DEFAULT_TAIL_LINES))?;
                        return Ok((view, false, true));
                    }
                    () = notified => {}
                    () = tokio::time::sleep_until(deadline) => {
                        let view = self.get_logs(process_id, Some(DEFAULT_TAIL_LINES))?;
                        return Ok((view, false, false));
                    }
                }
            } else {
                tokio::select! {
                    biased;
                    () = cancel.cancelled() => return Err(ToolError::Cancelled),
                    () = notified => {}
                    () = tokio::time::sleep_until(deadline) => {
                        let view = self.get_logs(process_id, Some(DEFAULT_TAIL_LINES))?;
                        return Ok((view, false, false));
                    }
                }
            }
        }
    }

    pub fn stop(&self, process_id: &str) -> Result<BackgroundProcessSummary, ToolError> {
        let entry = self.get_entry(process_id)?;
        let summary = {
            let guard = entry.state.lock().map_err(|_| {
                ToolError::Execution("background process lock poisoned".to_string())
            })?;
            if guard.status.is_running() {
                if let Some(tg) = &guard.tree_guard {
                    tg.kill_tree();
                }
                guard.stop_token.cancel();
            }
            guard.summary()
        };
        entry.notify.notify_waiters();
        self.emit_changed();
        Ok(summary)
    }

    pub fn dismiss(&self, process_id: &str) -> Result<bool, ToolError> {
        let removed = {
            let mut map = self.entries.lock().map_err(|_| {
                ToolError::Execution("background process lock poisoned".to_string())
            })?;
            if let Some(entry) = map.get(process_id) {
                let is_running = entry
                    .state
                    .lock()
                    .map(|s| s.status.is_running())
                    .unwrap_or(false);
                if is_running {
                    return Err(ToolError::InvalidInput(
                        "Stop the running process before dismissing it.".to_string(),
                    ));
                }
            }
            map.remove(process_id).is_some()
        };
        if removed {
            self.emit_changed();
        }
        Ok(removed)
    }

    pub fn stop_all(&self) {
        let entries: Vec<Arc<ManagedProcessEntry>> = self
            .entries
            .lock()
            .ok()
            .map(|map| map.values().cloned().collect())
            .unwrap_or_default();
        for entry in entries {
            if let Ok(guard) = entry.state.lock() {
                if guard.status.is_running() {
                    if let Some(tg) = &guard.tree_guard {
                        tg.kill_tree();
                    }
                    guard.stop_token.cancel();
                }
            }
            entry.notify.notify_waiters();
        }
    }

    fn get_entry(&self, process_id: &str) -> Result<Arc<ManagedProcessEntry>, ToolError> {
        let trimmed = process_id.trim();
        let map = self
            .entries
            .lock()
            .map_err(|_| ToolError::Execution("background process lock poisoned".to_string()))?;
        map.get(trimmed).cloned().ok_or_else(|| {
            ToolError::InvalidInput(format!(
                "Background process '{trimmed}' was not found (it may have ended before an app restart)."
            ))
        })
    }

    fn emit_changed(&self) {
        self.state_version.fetch_add(1, Ordering::AcqRel);
        let cb = self.on_change.read().ok().and_then(|slot| slot.clone());
        if let Some(cb) = cb {
            cb(self.list());
        }
    }
}

impl Drop for BackgroundProcessManager {
    fn drop(&mut self) {
        self.stop_all();
    }
}

async fn pump_stream_to_entry<R>(mut reader: R, entry: Arc<ManagedProcessEntry>)
where
    R: AsyncRead + Unpin,
{
    let mut buf = [0u8; 4096];
    loop {
        match reader.read(&mut buf).await {
            Ok(0) | Err(_) => break,
            Ok(n) => {
                if let Ok(mut guard) = entry.state.lock() {
                    guard.output.push(&buf[..n]);
                }
                entry.notify.notify_waiters();
            }
        }
    }
}

fn prune_finished_locked(map: &mut HashMap<String, Arc<ManagedProcessEntry>>) {
    let mut finished: Vec<(String, i64)> = map
        .iter()
        .filter_map(|(id, entry)| {
            let guard = entry.state.lock().ok()?;
            if !guard.status.is_running() {
                Some((
                    id.clone(),
                    guard.finished_at_ms.unwrap_or(guard.started_at_ms),
                ))
            } else {
                None
            }
        })
        .collect();
    if finished.len() <= MAX_RETAINED_FINISHED_BG_PROCESSES {
        return;
    }
    finished.sort_by_key(|(_, ts)| *ts);
    let to_drop = finished.len() - MAX_RETAINED_FINISHED_BG_PROCESSES;
    for (id, _) in finished.into_iter().take(to_drop) {
        map.remove(&id);
    }
}

fn derive_process_label(command: &str) -> String {
    let single = command.split_whitespace().collect::<Vec<_>>().join(" ");
    if single.chars().count() <= 42 {
        single
    } else {
        let prefix: String = single.chars().take(41).collect();
        format!("{prefix}…")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn start_wait_for_text_and_clean_exit_work_end_to_end() {
        let dir = tempfile::TempDir::new().unwrap();
        let manager = Arc::new(BackgroundProcessManager::new());

        let cmd = if cfg!(windows) {
            "Write-Output 'READY_TOKEN'; Start-Sleep -Milliseconds 150; Write-Output 'DONE_TOKEN'"
        } else {
            "echo READY_TOKEN; sleep 0.15; echo DONE_TOKEN"
        };

        let started = manager
            .start(BackgroundStartRequest {
                session_id: "s1".to_string(),
                project_id: "general".to_string(),
                command: cmd.to_string(),
                working_dir: dir.path().to_path_buf(),
                label: Some("Build check".to_string()),
            })
            .unwrap();
        assert_eq!(started.label, "Build check");

        let (waited, matched) = manager
            .wait_for(
                &started.id,
                Some(30),
                Some("READY_TOKEN"),
                CancellationToken::new(),
            )
            .await
            .unwrap();
        assert!(matched);
        assert!(waited.logs.contains("READY_TOKEN"));

        let (finished, _) = manager
            .wait_for(&started.id, Some(30), None, CancellationToken::new())
            .await
            .unwrap();
        assert_eq!(finished.summary.status, BackgroundProcessStatus::Exited);
        assert_eq!(finished.summary.exit_code, Some(0));
        assert!(finished.logs.contains("DONE_TOKEN"));

        assert!(manager.dismiss(&started.id).unwrap());
        assert!(manager.list().is_empty());
    }

    #[tokio::test]
    async fn stop_terminates_running_process_tree() {
        let dir = tempfile::TempDir::new().unwrap();
        let manager = Arc::new(BackgroundProcessManager::new());

        let cmd = if cfg!(windows) {
            "Start-Sleep -Seconds 30"
        } else {
            "sleep 30"
        };

        let started = manager
            .start(BackgroundStartRequest {
                session_id: "s1".to_string(),
                project_id: "general".to_string(),
                command: cmd.to_string(),
                working_dir: dir.path().to_path_buf(),
                label: None,
            })
            .unwrap();

        let _ = manager.stop(&started.id).unwrap();
        let (done, _) = manager
            .wait_for(&started.id, Some(5), None, CancellationToken::new())
            .await
            .unwrap();
        assert_eq!(done.summary.status, BackgroundProcessStatus::Stopped);
    }

    #[tokio::test]
    async fn early_wake_returns_immediately_without_stopping_background_process() {
        let dir = tempfile::TempDir::new().unwrap();
        let manager = Arc::new(BackgroundProcessManager::new());

        let cmd = if cfg!(windows) {
            "Start-Sleep -Seconds 30"
        } else {
            "sleep 30"
        };

        let started = manager
            .start(BackgroundStartRequest {
                session_id: "s1".to_string(),
                project_id: "general".to_string(),
                command: cmd.to_string(),
                working_dir: dir.path().to_path_buf(),
                label: Some("Long timer".to_string()),
            })
            .unwrap();

        let wake = Arc::new(Notify::new());
        let wake_trigger = Arc::clone(&wake);
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(60)).await;
            wake_trigger.notify_waiters();
        });

        let (view, matched, woken_early) = manager
            .wait_for_with_wake(
                &started.id,
                Some(30),
                None,
                CancellationToken::new(),
                Some(wake.as_ref()),
            )
            .await
            .unwrap();
        assert!(!matched);
        assert!(woken_early);
        assert_eq!(view.summary.status, BackgroundProcessStatus::Running);

        let _ = manager.stop(&started.id);
    }
}
