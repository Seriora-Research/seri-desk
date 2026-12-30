use std::any::Any;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, RwLock};
use std::thread::JoinHandle;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use base64::Engine as _;
use regex::Regex;
use seri_core::ChildEnvMode;
use tokio::sync::Notify;
use tokio_util::sync::CancellationToken;

use crate::detector::{
    classify_activity, is_loopback_port_open, ClassifierInput, CPU_DELTA_SAMPLE_WINDOW,
    QUIET_PROMPT_THRESHOLD,
};
use crate::emulator::{ShellIntegrationPhase, TerminalEmulator};
use crate::error::TerminalError;
use crate::pty::{spawn_native_pty, OsForegroundInfo, PtyController, PtyReader, PtySpawnSpec};
use crate::shell_detect::ShellDetector;
use crate::shell_integration::prepare_shell_launch;
use crate::types::{
    CreateTerminalRequest, CustomShellConfig, ShellFamily, ShellProfile, TerminalActivityState,
    TerminalCommandZone, TerminalHandoffReason, TerminalKind, TerminalLeaseState, TerminalMeta,
    TerminalReadRequest, TerminalReadSnapshot, TerminalReadView, TerminalScope, TerminalSignal,
    TerminalSize, TerminalStreamEvent, TerminalWaitOutcome, TerminalWaitRequest,
    TerminalWaitTrigger,
};

pub const MAX_CONCURRENT_TERMINALS_GLOBAL: usize = 16;
pub const MAX_CONCURRENT_TERMINALS_PER_SESSION: usize = 6;
pub const MAX_RETAINED_EXITED_TERMINALS: usize = 20;
pub const DEFAULT_WAIT_SECS: u64 = 30;
pub const MAX_WAIT_SECS: u64 = 300;
pub const AGENT_IDLE_SHELL_REAP_AFTER: Duration = Duration::from_secs(15 * 60);

const COALESCE_WINDOW: Duration = Duration::from_millis(10);
const COALESCE_FLUSH_BYTES: usize = 32 * 1024;
const MAX_FRAME_BYTES: usize = 64 * 1024;
pub const STREAM_HIGH_WATER_BYTES: u64 = 256 * 1024;
pub const STREAM_LOW_WATER_BYTES: u64 = 64 * 1024;
const FLOOD_WINDOW_BYTES: u64 = 1_600 * 1024; // ~16 MiB/s over 100ms
const FLOOD_THROTTLE_SLEEP: Duration = Duration::from_millis(25);
const RESIZE_COALESCE_INTERVAL: Duration = Duration::from_millis(40);
const REAPER_TICK: Duration = Duration::from_secs(60);

pub type OnTerminalsChanged = Arc<dyn Fn(Vec<TerminalMeta>) + Send + Sync>;
pub type OnTaskGuardHook = Arc<dyn Fn() -> Box<dyn Any + Send + Sync> + Send + Sync>;

/// Abstract event sink for attached terminal streams (implemented by Tauri `Channel` in `src-tauri`).
pub trait TerminalStreamSink: Send + Sync + 'static {
    fn send(&self, event: TerminalStreamEvent) -> Result<(), TerminalError>;
}

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| i64::try_from(d.as_millis()).unwrap_or(i64::MAX))
        .unwrap_or(0)
}

struct AttachedStream {
    sink: Arc<dyn TerminalStreamSink>,
    seq: u64,
    in_flight_bytes: u64,
    needs_resync: bool,
    dropped_bytes: u64,
    pending_bytes: Vec<u8>,
    utf8_carry: Vec<u8>,
    last_flush: Instant,
    flush_scheduled: bool,
}

impl AttachedStream {
    fn new(sink: Arc<dyn TerminalStreamSink>) -> Self {
        Self {
            sink,
            seq: 0,
            in_flight_bytes: 0,
            needs_resync: false,
            dropped_bytes: 0,
            pending_bytes: Vec::with_capacity(COALESCE_FLUSH_BYTES),
            utf8_carry: Vec::with_capacity(4),
            last_flush: Instant::now(),
            flush_scheduled: false,
        }
    }

    fn next_seq(&mut self) -> u64 {
        self.seq = self.seq.saturating_add(1);
        self.seq
    }

    /// Returns `(immediate_events, should_schedule_delayed_flush)`.
    fn enqueue_ui_bytes(&mut self, bytes: &[u8]) -> (Vec<TerminalStreamEvent>, bool) {
        if bytes.is_empty() {
            return (Vec::new(), false);
        }
        if self.in_flight_bytes >= STREAM_HIGH_WATER_BYTES {
            self.needs_resync = true;
            self.dropped_bytes = self.dropped_bytes.saturating_add(bytes.len() as u64);
            self.pending_bytes.clear();
            self.utf8_carry.clear();
            self.flush_scheduled = false;
            return (Vec::new(), false);
        }
        self.pending_bytes.extend_from_slice(bytes);
        if self.pending_bytes.len() >= COALESCE_FLUSH_BYTES
            || self.last_flush.elapsed() >= COALESCE_WINDOW
        {
            self.flush_scheduled = false;
            (self.flush_pending(), false)
        } else if !self.flush_scheduled {
            self.flush_scheduled = true;
            (Vec::new(), true)
        } else {
            (Vec::new(), false)
        }
    }

    fn flush_pending(&mut self) -> Vec<TerminalStreamEvent> {
        self.flush_scheduled = false;
        if self.pending_bytes.is_empty() || self.needs_resync {
            return Vec::new();
        }
        self.last_flush = Instant::now();
        let mut combined = Vec::with_capacity(self.utf8_carry.len() + self.pending_bytes.len());
        combined.extend_from_slice(&self.utf8_carry);
        combined.extend_from_slice(&self.pending_bytes);
        self.utf8_carry.clear();
        self.pending_bytes.clear();

        let mut events = Vec::new();
        let mut offset = 0usize;
        while offset < combined.len() {
            let end = (offset + MAX_FRAME_BYTES).min(combined.len());
            let mut slice = &combined[offset..end];

            // Keep trailing incomplete UTF-8 sequence (at most 3 bytes) in carry buffer.
            if end == combined.len() {
                let tail_incomplete = trailing_incomplete_utf8_len(slice);
                if tail_incomplete > 0 && tail_incomplete < slice.len() {
                    let split = slice.len() - tail_incomplete;
                    self.utf8_carry.extend_from_slice(&slice[split..]);
                    slice = &slice[..split];
                } else if tail_incomplete == slice.len() {
                    self.utf8_carry.extend_from_slice(slice);
                    break;
                }
            }

            if slice.is_empty() {
                break;
            }

            let byte_len = u32::try_from(slice.len()).unwrap_or(u32::MAX);
            self.in_flight_bytes = self.in_flight_bytes.saturating_add(u64::from(byte_len));
            let seq = self.next_seq();
            let ev = match std::str::from_utf8(slice) {
                Ok(text) => TerminalStreamEvent::DeltaUtf8 {
                    seq,
                    data: text.to_string(),
                    byte_len,
                },
                Err(_) => TerminalStreamEvent::DeltaB64 {
                    seq,
                    data_b64: base64::engine::general_purpose::STANDARD.encode(slice),
                    byte_len,
                },
            };
            events.push(ev);
            offset = end;

            if self.in_flight_bytes >= STREAM_HIGH_WATER_BYTES {
                if offset < combined.len() {
                    self.needs_resync = true;
                    self.dropped_bytes = self
                        .dropped_bytes
                        .saturating_add((combined.len() - offset) as u64);
                }
                break;
            }
        }
        events
    }
}

fn trailing_incomplete_utf8_len(bytes: &[u8]) -> usize {
    let check = bytes.len().min(3);
    for back in 1..=check {
        let idx = bytes.len() - back;
        let b = bytes[idx];
        if (b & 0b1100_0000) != 0b1000_0000 {
            // Leading byte found; determine expected codepoint width.
            let expected = if b < 0x80 {
                1
            } else if (b & 0b1110_0000) == 0b1100_0000 {
                2
            } else if (b & 0b1111_0000) == 0b1110_0000 {
                3
            } else if (b & 0b1111_1000) == 0b1111_0000 {
                4
            } else {
                // Invalid leading byte; let caller fall back to DeltaB64.
                return 0;
            };
            return if back < expected { back } else { 0 };
        }
    }
    0
}

struct ManagedTerminalInner {
    label: String,
    lease: TerminalLeaseState,
    activity: TerminalActivityState,
    emulator: TerminalEmulator,
    stream: Option<AttachedStream>,
    exited: Option<i32>,
    stopped: bool,
    started_at: Instant,
    started_at_ms: i64,
    finished_at_ms: Option<i64>,
    last_activity_at: Instant,
    last_activity_at_ms: i64,
    last_resize_at: Option<Instant>,
    exec_cancel: CancellationToken,
    wake_guard: Option<Box<dyn Any + Send + Sync>>,
    cleanup_paths: Vec<PathBuf>,
}

struct ManagedTerminal {
    id: String,
    project_id: String,
    session_id: Option<String>,
    subagent_run_id: Option<String>,
    scope: TerminalScope,
    kind: TerminalKind,
    shell_id: String,
    shell_label: String,
    shell_family: ShellFamily,
    supports_osc133: bool,
    initial_cwd: PathBuf,
    command: Option<String>,
    worker_label: Option<String>,
    worktree_branch: Option<String>,
    controller: Arc<dyn PtyController>,
    closing: Arc<AtomicBool>,
    notify: Arc<Notify>,
    reader_thread: Mutex<Option<JoinHandle<()>>>,
    inner: Mutex<ManagedTerminalInner>,
}

impl ManagedTerminal {
    fn meta_snapshot(&self) -> TerminalMeta {
        let guard = self.inner.lock().expect("terminal inner lock");
        self.meta_from_guard(&guard)
    }

    fn meta_from_guard(&self, guard: &ManagedTerminalInner) -> TerminalMeta {
        let title = if !guard.emulator.title().is_empty() {
            guard.emulator.title().to_string()
        } else {
            guard.label.clone()
        };
        TerminalMeta {
            id: self.id.clone(),
            project_id: self.project_id.clone(),
            session_id: self.session_id.clone(),
            subagent_run_id: self.subagent_run_id.clone(),
            scope: self.scope,
            kind: self.kind,
            label: guard.label.clone(),
            title,
            shell_id: self.shell_id.clone(),
            shell_label: self.shell_label.clone(),
            shell_family: self.shell_family,
            initial_cwd: self.initial_cwd.to_string_lossy().into_owned(),
            current_cwd: guard.emulator.current_cwd().to_string(),
            command: self.command.clone(),
            worker_label: self.worker_label.clone(),
            worktree_branch: self.worktree_branch.clone(),
            size: guard.emulator.size(),
            lease: guard.lease.clone(),
            activity: guard.activity.clone(),
            alt_screen: guard.emulator.alt_screen(),
            exit_code: guard.exited,
            started_at_ms: guard.started_at_ms,
            finished_at_ms: guard.finished_at_ms,
            last_activity_at_ms: guard.last_activity_at_ms,
            output_bytes: guard.emulator.total_output_bytes(),
            unread_lines: guard.emulator.unread_lines(),
            tail_preview: guard.emulator.tail_preview(),
        }
    }

    fn refresh_activity_sync(&self, cpu_delta_us: Option<u64>) -> TerminalActivityState {
        let os_info = self.controller.inspect_foreground();
        let exit_probe = self.controller.try_exit_code();
        let mut guard = self.inner.lock().expect("terminal inner lock");
        if let Some(ref live_cwd) = os_info.live_cwd {
            guard
                .emulator
                .set_live_cwd(live_cwd.to_string_lossy().into_owned());
        }
        if guard.exited.is_none() {
            if let Some(code) = exit_probe {
                guard.exited = Some(code);
                guard.finished_at_ms = Some(now_ms());
                guard.wake_guard = None;
            }
        }
        let last_line = guard.emulator.last_non_empty_visible_line();
        let quiet = guard.emulator.last_output_elapsed();
        let state = classify_activity(&ClassifierInput {
            kind: self.kind,
            exited: guard.exited,
            stopped: guard.stopped,
            alt_screen: guard.emulator.alt_screen(),
            shell_phase: guard.emulator.shell_phase(),
            supports_osc133: self.supports_osc133,
            has_output: guard.emulator.total_output_bytes() > 0,
            os_info: &os_info,
            last_visible_line: &last_line,
            quiet_duration: quiet,
            cpu_delta_us,
            since_start: guard.started_at.elapsed(),
        });
        guard.activity = state.clone();
        state
    }

    fn cleanup_init_files(&self) {
        let paths = {
            let mut guard = self.inner.lock().expect("terminal inner lock");
            std::mem::take(&mut guard.cleanup_paths)
        };
        for path in paths {
            if path.is_dir() {
                let _ = std::fs::remove_dir_all(&path);
            } else {
                let _ = std::fs::remove_file(&path);
            }
        }
    }
}

/// Single authoritative native terminal supervisor for Seri Desktop.
/// - Zero background processes, threads, or timers at construction time.
/// - Self-extinguishing idle reaper starts lazily on first open and exits when empty.
pub struct TerminalManager {
    runtime_dir: PathBuf,
    detector: ShellDetector,
    entries: Mutex<HashMap<String, Arc<ManagedTerminal>>>,
    next_id: AtomicU64,
    state_version: AtomicU64,
    reaper_started: AtomicBool,
    on_change: RwLock<Option<OnTerminalsChanged>>,
    on_task_guard: RwLock<Option<OnTaskGuardHook>>,
}

impl TerminalManager {
    pub fn new(runtime_dir: PathBuf) -> Self {
        Self {
            runtime_dir,
            detector: ShellDetector::new(),
            entries: Mutex::new(HashMap::new()),
            next_id: AtomicU64::new(1),
            state_version: AtomicU64::new(0),
            reaper_started: AtomicBool::new(false),
            on_change: RwLock::new(None),
            on_task_guard: RwLock::new(None),
        }
    }

    pub fn state_version(&self) -> u64 {
        self.state_version.load(Ordering::Acquire)
    }

    pub fn set_on_change(&self, cb: Option<OnTerminalsChanged>) {
        if let Ok(mut guard) = self.on_change.write() {
            *guard = cb;
        }
    }

    pub fn set_on_task_guard(&self, hook: Option<OnTaskGuardHook>) {
        if let Ok(mut guard) = self.on_task_guard.write() {
            *guard = hook;
        }
    }

    pub fn list_available_shells(
        &self,
        include_wsl: bool,
        custom: Option<&CustomShellConfig>,
    ) -> Vec<ShellProfile> {
        self.detector.list_profiles(include_wsl, custom)
    }

    pub fn invalidate_shell_cache(&self) {
        self.detector.invalidate();
    }

    pub fn has_terminals_for_session(&self, session_id: &str) -> bool {
        let guard = self.entries.lock().expect("terminals map lock");
        guard.values().any(|entry| {
            entry.session_id.as_deref() == Some(session_id)
                || entry.meta_snapshot().lease.allows_agent_read(session_id)
        })
    }

    pub fn list(&self, project_id: Option<&str>) -> Vec<TerminalMeta> {
        let entries: Vec<Arc<ManagedTerminal>> = {
            let guard = self.entries.lock().expect("terminals map lock");
            guard
                .values()
                .filter(|e| project_id.is_none_or(|pid| e.project_id == pid))
                .cloned()
                .collect()
        };
        let mut out: Vec<TerminalMeta> = entries.iter().map(|e| e.meta_snapshot()).collect();
        out.sort_by_key(|m| m.started_at_ms);
        out
    }

    pub fn list_for_session(&self, session_id: &str) -> Vec<TerminalMeta> {
        let entries: Vec<Arc<ManagedTerminal>> = {
            let guard = self.entries.lock().expect("terminals map lock");
            guard.values().cloned().collect()
        };
        let mut out: Vec<TerminalMeta> = entries
            .iter()
            .filter_map(|e| {
                let meta = e.meta_snapshot();
                if meta.lease.allows_agent_read(session_id) {
                    Some(meta)
                } else {
                    None
                }
            })
            .collect();
        out.sort_by_key(|m| m.started_at_ms);
        out
    }

    pub fn get_meta(&self, terminal_id: &str) -> Result<TerminalMeta, TerminalError> {
        let entry = self.get_entry(terminal_id)?;
        let _ = entry.refresh_activity_sync(None);
        Ok(entry.meta_snapshot())
    }

    pub fn open(
        self: &Arc<Self>,
        req: CreateTerminalRequest,
    ) -> Result<TerminalMeta, TerminalError> {
        if !req.working_dir.is_dir() {
            return Err(TerminalError::InvalidInput(format!(
                "working directory does not exist: \"{}\"",
                req.working_dir.display()
            )));
        }

        // Check concurrency limits before allocating OS PTY handles.
        {
            let guard = self.entries.lock().expect("terminals map lock");
            let alive_global = guard
                .values()
                .filter(|e| e.meta_snapshot().activity.is_alive())
                .count();
            if alive_global >= MAX_CONCURRENT_TERMINALS_GLOBAL {
                return Err(TerminalError::CapacityExceeded(format!(
                    "global terminal limit ({MAX_CONCURRENT_TERMINALS_GLOBAL}) reached"
                )));
            }
            if let Some(ref sid) = req.session_id {
                let alive_session = guard
                    .values()
                    .filter(|e| {
                        e.session_id.as_deref() == Some(sid.as_str())
                            && e.meta_snapshot().activity.is_alive()
                    })
                    .count();
                if alive_session >= MAX_CONCURRENT_TERMINALS_PER_SESSION {
                    return Err(TerminalError::CapacityExceeded(format!(
                        "session terminal limit ({MAX_CONCURRENT_TERMINALS_PER_SESSION}) reached"
                    )));
                }
            }
        }

        let for_agent = !req.user_owned;
        let profile = self
            .detector
            .resolve_profile(
                req.shell_id.as_deref(),
                for_agent,
                req.allow_wsl_for_agent,
                req.custom_shell.as_ref(),
            )
            .ok_or_else(|| {
                TerminalError::SpawnFailed("no compatible shell found on host OS".to_string())
            })?;

        let seq = self.next_id.fetch_add(1, Ordering::Relaxed);
        let id = format!("term-{seq}");
        let clean_mode = !req.user_owned && !req.load_user_profile;
        let prepared = prepare_shell_launch(
            &profile,
            req.command.as_deref(),
            clean_mode,
            &self.runtime_dir,
            &id,
        )?;

        let mut extra_env = prepared.extra_env;
        for (k, v) in req.extra_env {
            extra_env.insert(k, v);
        }

        let env_mode = if req.user_owned {
            ChildEnvMode::UserInteractivePty
        } else {
            ChildEnvMode::SanitizedAgentPty
        };

        let sandbox_policy = if !req.user_owned && req.os_containment_enabled {
            let mut roots = req.workspace_roots.clone();
            if roots.is_empty() {
                roots.push(req.working_dir.clone());
            }
            Some(crate::sandbox::OsSandboxPolicy {
                enabled: true,
                workspace_roots: roots,
                protected_system_roots: req.protected_system_roots.clone(),
                runtime_dir: self.runtime_dir.clone(),
                deny_cloud_imds: true,
            })
        } else {
            None
        };

        let (launch_program, launch_args, cleanup_paths) = {
            #[cfg(target_os = "macos")]
            {
                let mut prog = prepared.program;
                let mut args = prepared.args;
                let mut cleanup = prepared.cleanup_paths;
                if let Some(ref sb_policy) = sandbox_policy {
                    if let Some((wrapped_prog, wrapped_args, sb_file)) =
                        crate::sandbox::macos::prepare_macos_sandbox_wrap(
                            sb_policy, &prog, &args, &id,
                        )
                    {
                        prog = wrapped_prog;
                        args = wrapped_args;
                        cleanup.push(sb_file);
                    }
                }
                (prog, args, cleanup)
            }
            #[cfg(not(target_os = "macos"))]
            {
                (prepared.program, prepared.args, prepared.cleanup_paths)
            }
        };

        let size = req.size.clamped();
        let spawned = spawn_native_pty(&PtySpawnSpec {
            program: launch_program,
            args: launch_args,
            working_dir: req.working_dir.clone(),
            size,
            env_mode,
            extra_env,
            restrict_ui: !req.user_owned && req.os_containment_enabled,
            sandbox: sandbox_policy,
        })?;

        let label = req
            .label
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(ToString::to_string)
            .unwrap_or_else(|| {
                if let Some(ref cmd) = req.command {
                    truncate_label(cmd, 36)
                } else {
                    profile.label.clone()
                }
            });

        let lease = if req.user_owned {
            TerminalLeaseState::UserOwned {
                allow_agent_observe: false,
                lease_epoch: 1,
            }
        } else {
            TerminalLeaseState::AgentOwned {
                session_id: req.session_id.clone().unwrap_or_default(),
                turn_id: None,
                active_call_id: None,
                lease_epoch: 1,
            }
        };

        let wake_guard = if req.kind == TerminalKind::Task {
            self.on_task_guard
                .read()
                .ok()
                .and_then(|g| g.as_ref().map(|hook| hook()))
        } else {
            None
        };

        let now_instant = Instant::now();
        let now_millis = now_ms();
        let initial_cwd_str = req.working_dir.to_string_lossy().into_owned();
        let emulator = TerminalEmulator::new(size, prepared.osc_nonce, initial_cwd_str);

        let initial_activity = if req.kind == TerminalKind::Task {
            TerminalActivityState::Running {
                foreground_process: None,
            }
        } else {
            TerminalActivityState::Starting
        };

        let entry = Arc::new(ManagedTerminal {
            id: id.clone(),
            project_id: req.project_id,
            session_id: req.session_id,
            subagent_run_id: req.subagent_run_id,
            scope: req.scope,
            kind: req.kind,
            shell_id: profile.id,
            shell_label: profile.label,
            shell_family: profile.family,
            supports_osc133: profile.supports_osc133,
            initial_cwd: req.working_dir,
            command: req.command,
            worker_label: req.worker_label,
            worktree_branch: req.worktree_branch,
            controller: spawned.controller,
            closing: Arc::new(AtomicBool::new(false)),
            notify: Arc::new(Notify::new()),
            reader_thread: Mutex::new(None),
            inner: Mutex::new(ManagedTerminalInner {
                label,
                lease,
                activity: initial_activity,
                emulator,
                stream: None,
                exited: None,
                stopped: false,
                started_at: now_instant,
                started_at_ms: now_millis,
                finished_at_ms: None,
                last_activity_at: now_instant,
                last_activity_at_ms: now_millis,
                last_resize_at: None,
                exec_cancel: CancellationToken::new(),
                wake_guard,
                cleanup_paths,
            }),
        });

        let handle = spawn_reader_thread(Arc::clone(self), Arc::clone(&entry), spawned.reader)?;
        *entry.reader_thread.lock().expect("reader thread lock") = Some(handle);

        let meta = entry.meta_snapshot();
        {
            let mut guard = self.entries.lock().expect("terminals map lock");
            guard.insert(id, entry);
            prune_finished_locked(&mut guard);
        }

        self.bump_version_and_notify();
        self.ensure_reaper_started();
        Ok(meta)
    }

    pub fn attach_stream(
        &self,
        terminal_id: &str,
        size: TerminalSize,
        sink: Arc<dyn TerminalStreamSink>,
    ) -> Result<TerminalMeta, TerminalError> {
        let entry = self.get_entry(terminal_id)?;
        let clamped = size.clamped();

        // Only resize PTY when dimensions actually differ to avoid unnecessary SIGWINCH redraws.
        let needs_resize = {
            let guard = entry.inner.lock().expect("terminal inner lock");
            guard.emulator.size() != clamped && guard.exited.is_none() && !guard.stopped
        };
        if needs_resize {
            let _ = entry.controller.resize(clamped);
        }

        let (snapshot_event, meta) = {
            let mut guard = entry.inner.lock().expect("terminal inner lock");
            if needs_resize {
                guard.emulator.resize(clamped);
            }
            let mut attached = AttachedStream::new(Arc::clone(&sink));
            let seq = attached.next_seq();
            let ansi = guard.emulator.ui_snapshot_ansi();
            let actual_size = guard.emulator.size();
            guard.stream = Some(attached);
            let event = TerminalStreamEvent::Snapshot {
                seq,
                ansi,
                cols: actual_size.cols,
                rows: actual_size.rows,
                dropped_bytes: 0,
            };
            (event, entry.meta_from_guard(&guard))
        };

        let _ = sink.send(snapshot_event);
        Ok(meta)
    }

    pub fn detach_stream(&self, terminal_id: &str) -> Result<(), TerminalError> {
        let entry = self.get_entry(terminal_id)?;
        let mut guard = entry.inner.lock().expect("terminal inner lock");
        guard.stream = None;
        Ok(())
    }

    pub fn ack_stream(
        &self,
        terminal_id: &str,
        _seq: u64,
        acked_bytes: u32,
    ) -> Result<(), TerminalError> {
        let entry = self.get_entry(terminal_id)?;
        let maybe_resync: Option<(Arc<dyn TerminalStreamSink>, TerminalStreamEvent)> = {
            let mut guard = entry.inner.lock().expect("terminal inner lock");
            let mut resync_payload = None;
            if let Some(stream) = guard.stream.as_mut() {
                stream.in_flight_bytes = stream
                    .in_flight_bytes
                    .saturating_sub(u64::from(acked_bytes));
                if stream.needs_resync && stream.in_flight_bytes <= STREAM_LOW_WATER_BYTES {
                    let dropped = stream.dropped_bytes;
                    stream.dropped_bytes = 0;
                    stream.needs_resync = false;
                    let seq = stream.next_seq();
                    let sink = Arc::clone(&stream.sink);
                    resync_payload = Some((sink, seq, dropped));
                }
            }
            resync_payload.map(|(sink, seq, dropped)| {
                let ansi = guard.emulator.ui_snapshot_ansi();
                let sz = guard.emulator.size();
                (
                    sink,
                    TerminalStreamEvent::Snapshot {
                        seq,
                        ansi,
                        cols: sz.cols,
                        rows: sz.rows,
                        dropped_bytes: dropped,
                    },
                )
            })
        };

        if let Some((sink, event)) = maybe_resync {
            let _ = sink.send(event);
        }
        Ok(())
    }

    pub fn resize(&self, terminal_id: &str, size: TerminalSize) -> Result<(), TerminalError> {
        let entry = self.get_entry(terminal_id)?;
        let clamped = size.clamped();
        {
            let mut guard = entry.inner.lock().expect("terminal inner lock");
            if guard.emulator.size() == clamped {
                return Ok(());
            }
            if let Some(prev) = guard.last_resize_at {
                if prev.elapsed() < RESIZE_COALESCE_INTERVAL {
                    // Still update the emulator grid; caller's trailing resize will push to PTY.
                }
            }
            guard.last_resize_at = Some(Instant::now());
            guard.emulator.resize(clamped);
        }
        entry.controller.resize(clamped)
    }

    /// Direct user keystroke dispatch (never passes through agent ToolSuite or SQLite).
    pub fn dispatch_user_input(
        &self,
        terminal_id: &str,
        expected_epoch: Option<u64>,
        bytes: &[u8],
    ) -> Result<(), TerminalError> {
        let entry = self.get_entry(terminal_id)?;
        {
            let guard = entry.inner.lock().expect("terminal inner lock");
            if !guard.lease.is_user_writable() {
                return Err(TerminalError::LeaseConflict(
                    "terminal is currently controlled by the agent; click Take Control first"
                        .to_string(),
                ));
            }
            if let Some(expected) = expected_epoch {
                if guard.lease.epoch() != expected {
                    return Err(TerminalError::LeaseConflict(format!(
                        "stale lease epoch {expected} (current {})",
                        guard.lease.epoch()
                    )));
                }
            }
        }
        entry.controller.write_bytes(bytes)
    }

    /// Atomic human preemption: bumps `lease_epoch`, cancels active agent wait/exec, and gives user stdin.
    pub fn take_control(&self, terminal_id: &str) -> Result<TerminalMeta, TerminalError> {
        let entry = self.get_entry(terminal_id)?;
        let meta = {
            let mut guard = entry.inner.lock().expect("terminal inner lock");
            let next_epoch = guard.lease.epoch().saturating_add(1);
            let was_secret_blind = guard.lease.is_secret_blind();
            if was_secret_blind {
                guard.emulator.record_secret_handoff_marker();
            }
            guard.lease = TerminalLeaseState::UserOwned {
                allow_agent_observe: false,
                lease_epoch: next_epoch,
            };
            guard.exec_cancel.cancel();
            guard.exec_cancel = CancellationToken::new();
            entry.meta_from_guard(&guard)
        };
        entry.notify.notify_waiters();
        self.bump_version_and_notify();
        Ok(meta)
    }

    pub fn set_user_share_with_agent(
        &self,
        terminal_id: &str,
        allow: bool,
    ) -> Result<TerminalMeta, TerminalError> {
        let entry = self.get_entry(terminal_id)?;
        let meta = {
            let mut guard = entry.inner.lock().expect("terminal inner lock");
            match &mut guard.lease {
                TerminalLeaseState::UserOwned {
                    allow_agent_observe,
                    ..
                } => {
                    *allow_agent_observe = allow;
                }
                _ => {
                    return Err(TerminalError::LeaseConflict(
                        "share toggle only applies to user-owned terminals".to_string(),
                    ));
                }
            }
            entry.meta_from_guard(&guard)
        };
        self.bump_version_and_notify();
        Ok(meta)
    }

    pub fn pause_for_human(
        &self,
        terminal_id: &str,
        session_id: &str,
        interrupt_id: String,
        reason: TerminalHandoffReason,
        secret_blind: bool,
    ) -> Result<TerminalMeta, TerminalError> {
        let entry = self.get_entry(terminal_id)?;
        let meta = {
            let mut guard = entry.inner.lock().expect("terminal inner lock");
            let next_epoch = guard.lease.epoch().saturating_add(1);
            guard.lease = TerminalLeaseState::PausedForInput {
                session_id: session_id.to_string(),
                interrupt_id,
                reason,
                secret_blind,
                lease_epoch: next_epoch,
            };
            entry.meta_from_guard(&guard)
        };
        entry.notify.notify_waiters();
        self.bump_version_and_notify();
        Ok(meta)
    }

    pub fn hand_back_to_agent(
        &self,
        terminal_id: &str,
        session_id: &str,
    ) -> Result<TerminalMeta, TerminalError> {
        let entry = self.get_entry(terminal_id)?;
        let meta = {
            let mut guard = entry.inner.lock().expect("terminal inner lock");
            let next_epoch = guard.lease.epoch().saturating_add(1);
            if guard.lease.is_secret_blind() {
                guard.emulator.record_secret_handoff_marker();
            }
            guard.lease = TerminalLeaseState::SharedObserve {
                owner_session_id: session_id.to_string(),
                lease_epoch: next_epoch,
            };
            entry.meta_from_guard(&guard)
        };
        entry.notify.notify_waiters();
        self.bump_version_and_notify();
        Ok(meta)
    }

    pub fn inspect_foreground(&self, terminal_id: &str) -> Result<OsForegroundInfo, TerminalError> {
        let entry = self.get_entry(terminal_id)?;
        Ok(entry.controller.inspect_foreground())
    }

    pub fn is_at_shell_prompt(&self, terminal_id: &str) -> Result<bool, TerminalError> {
        let entry = self.get_entry(terminal_id)?;
        let os_info = entry.controller.inspect_foreground();
        let guard = entry.inner.lock().expect("terminal inner lock");
        if guard.exited.is_some() || guard.stopped {
            return Ok(false);
        }
        if os_info.foreground_pid.is_some() {
            return Ok(false);
        }
        if guard.emulator.alt_screen() {
            return Ok(false);
        }
        Ok(matches!(
            guard.emulator.shell_phase(),
            ShellIntegrationPhase::PromptReady | ShellIntegrationPhase::Unknown
        ))
    }

    /// Structured command dispatch for `terminal_exec`:
    /// rejects raw control bytes/ESC/DEL, requires `PromptReady` with no foreground child,
    /// verifies agent session ownership, and dispatches atomically.
    pub fn dispatch_agent_command(
        &self,
        terminal_id: &str,
        session_id: &str,
        command: &str,
        turn_id: Option<String>,
        call_id: Option<String>,
    ) -> Result<(u64, CancellationToken), TerminalError> {
        validate_structured_command(command)?;
        let entry = self.get_entry(terminal_id)?;
        let os_info = entry.controller.inspect_foreground();
        if let Some(fg) = os_info.foreground_process {
            return Err(TerminalError::Busy(format!(
                "terminal is busy running '{fg}'; wait, send a signal, or open another terminal"
            )));
        }

        let (epoch, cancel) = {
            let mut guard = entry.inner.lock().expect("terminal inner lock");
            if guard.exited.is_some() || guard.stopped {
                return Err(TerminalError::Closed(format!(
                    "terminal '{terminal_id}' has already exited"
                )));
            }
            if entry.session_id.as_deref() != Some(session_id) {
                return Err(TerminalError::PermissionDenied(format!(
                    "session '{session_id}' does not own terminal '{terminal_id}'"
                )));
            }
            if guard.lease.is_user_writable() {
                return Err(TerminalError::LeaseConflict(
                    "terminal is currently controlled by the user".to_string(),
                ));
            }
            if !guard.lease.allows_agent_read(session_id) {
                return Err(TerminalError::PermissionDenied(format!(
                    "session '{session_id}' does not own terminal '{terminal_id}'"
                )));
            }
            if guard.emulator.alt_screen() {
                return Err(TerminalError::Busy(
                    "terminal is in alternate-screen TUI mode".to_string(),
                ));
            }
            let next_epoch = guard.lease.epoch().saturating_add(1);
            guard.lease = TerminalLeaseState::AgentOwned {
                session_id: session_id.to_string(),
                turn_id,
                active_call_id: call_id,
                lease_epoch: next_epoch,
            };
            guard.exec_cancel = CancellationToken::new();
            guard.activity = TerminalActivityState::Running {
                foreground_process: None,
            };
            guard.emulator.note_dispatched_command(command.to_string());
            (next_epoch, guard.exec_cancel.clone())
        };

        let mut payload = Vec::with_capacity(command.len() + 2);
        payload.extend_from_slice(command.as_bytes());
        payload.push(b'\r');
        entry.controller.write_bytes(&payload)?;
        entry.notify.notify_waiters();
        self.bump_version_and_notify();
        Ok((epoch, cancel))
    }

    /// Controlled interactive input dispatch for `terminal_send_input` (policy-gated by caller in `seri-tools`).
    pub fn dispatch_agent_input(
        &self,
        terminal_id: &str,
        session_id: &str,
        bytes: &[u8],
    ) -> Result<(), TerminalError> {
        let entry = self.get_entry(terminal_id)?;
        {
            let guard = entry.inner.lock().expect("terminal inner lock");
            if guard.exited.is_some() || guard.stopped {
                return Err(TerminalError::Closed(format!(
                    "terminal '{terminal_id}' is closed"
                )));
            }
            if !guard.lease.allows_agent_read(session_id) || guard.lease.is_user_writable() {
                return Err(TerminalError::LeaseConflict(
                    "agent does not hold write lease on terminal".to_string(),
                ));
            }
        }
        entry.controller.write_bytes(bytes)
    }

    pub fn send_signal(
        &self,
        terminal_id: &str,
        signal: TerminalSignal,
    ) -> Result<(), TerminalError> {
        let entry = self.get_entry(terminal_id)?;
        entry.controller.send_signal(signal)
    }

    pub fn command_zones(
        &self,
        terminal_id: &str,
    ) -> Result<Vec<TerminalCommandZone>, TerminalError> {
        let entry = self.get_entry(terminal_id)?;
        let guard = entry.inner.lock().expect("terminal inner lock");
        Ok(guard.emulator.command_zones())
    }

    pub fn read_snapshot(
        &self,
        terminal_id: &str,
        session_id: Option<&str>,
        req: &TerminalReadRequest,
        known_secret_literals: &[String],
    ) -> Result<TerminalReadSnapshot, TerminalError> {
        let entry = self.get_entry(terminal_id)?;
        let activity = entry.refresh_activity_sync(None);
        let mut guard = entry.inner.lock().expect("terminal inner lock");
        if let Some(sid) = session_id {
            if !guard.lease.allows_agent_read(sid) {
                return Err(TerminalError::PermissionDenied(format!(
                    "terminal '{terminal_id}' is private to the user"
                )));
            }
        }
        Ok(guard
            .emulator
            .read_snapshot(terminal_id, req, activity, known_secret_literals))
    }

    /// Reactive zero-polling wait (`tokio::sync::Notify` + `steering_wake` + optional TCP port probe).
    pub async fn wait_for(
        &self,
        terminal_id: &str,
        session_id: Option<&str>,
        req: TerminalWaitRequest,
        cancel: CancellationToken,
        steering_wake: Option<Arc<Notify>>,
        known_secret_literals: &[String],
    ) -> Result<TerminalWaitOutcome, TerminalError> {
        let entry = self.get_entry(terminal_id)?;
        if let Some(sid) = session_id {
            let guard = entry.inner.lock().expect("terminal inner lock");
            if !guard.lease.allows_agent_read(sid) {
                return Err(TerminalError::PermissionDenied(format!(
                    "terminal '{terminal_id}' is private to the user"
                )));
            }
        }

        let pattern = match &req.until_pattern {
            Some(raw) if !raw.trim().is_empty() => Some(
                Regex::new(raw)
                    .map_err(|err| TerminalError::InvalidInput(format!("invalid regex: {err}")))?,
            ),
            _ => None,
        };

        let timeout_secs = req
            .timeout_secs
            .unwrap_or(DEFAULT_WAIT_SECS)
            .clamp(1, MAX_WAIT_SECS);
        let deadline = tokio::time::Instant::now() + Duration::from_secs(timeout_secs);
        let exec_cancel = entry
            .inner
            .lock()
            .expect("terminal inner lock")
            .exec_cancel
            .clone();

        loop {
            // Check OS + emulator conditions before sleeping.
            let cpu_delta = sample_cpu_delta_if_quiet(&entry).await;
            let activity = entry.refresh_activity_sync(cpu_delta);

            let (exited, matched_line, quiet_elapsed, alt_screen) = {
                let mut guard = entry.inner.lock().expect("terminal inner lock");
                let matched = pattern.as_ref().and_then(|re| {
                    guard
                        .emulator
                        .recent_clean_lines(400)
                        .into_iter()
                        .rev()
                        .find(|line| re.is_match(line))
                });
                (
                    guard.exited,
                    matched,
                    guard.emulator.last_output_elapsed(),
                    guard.emulator.alt_screen(),
                )
            };

            let auto_read = TerminalReadRequest::default();
            let screen_read = TerminalReadRequest {
                view: TerminalReadView::Screen,
                advance_cursor: false,
                ..Default::default()
            };

            if let Some(line) = matched_line {
                let snap =
                    self.read_snapshot(terminal_id, session_id, &auto_read, known_secret_literals)?;
                return Ok(TerminalWaitOutcome {
                    trigger: TerminalWaitTrigger::PatternMatched,
                    activity,
                    exit_code: exited,
                    matched_line: Some(line),
                    snapshot: snap,
                });
            }

            if let Some(port) = req.until_port_open {
                if is_loopback_port_open(port).await {
                    let snap = self.read_snapshot(
                        terminal_id,
                        session_id,
                        &auto_read,
                        known_secret_literals,
                    )?;
                    return Ok(TerminalWaitOutcome {
                        trigger: TerminalWaitTrigger::PortOpen,
                        activity,
                        exit_code: exited,
                        matched_line: None,
                        snapshot: snap,
                    });
                }
            }

            if exited.is_some() {
                let snap =
                    self.read_snapshot(terminal_id, session_id, &auto_read, known_secret_literals)?;
                return Ok(TerminalWaitOutcome {
                    trigger: TerminalWaitTrigger::Exited,
                    activity,
                    exit_code: exited,
                    matched_line: None,
                    snapshot: snap,
                });
            }

            if req.until_prompt && matches!(activity, TerminalActivityState::PromptReady) {
                let snap =
                    self.read_snapshot(terminal_id, session_id, &auto_read, known_secret_literals)?;
                return Ok(TerminalWaitOutcome {
                    trigger: TerminalWaitTrigger::PromptReady,
                    activity,
                    exit_code: None,
                    matched_line: None,
                    snapshot: snap,
                });
            }

            if req.until_prompt && matches!(activity, TerminalActivityState::AwaitingInput { .. }) {
                let snap = self.read_snapshot(
                    terminal_id,
                    session_id,
                    &screen_read,
                    known_secret_literals,
                )?;
                return Ok(TerminalWaitOutcome {
                    trigger: TerminalWaitTrigger::AwaitingInput,
                    activity,
                    exit_code: None,
                    matched_line: None,
                    snapshot: snap,
                });
            }

            if req.until_prompt && alt_screen {
                let snap = self.read_snapshot(
                    terminal_id,
                    session_id,
                    &screen_read,
                    known_secret_literals,
                )?;
                return Ok(TerminalWaitOutcome {
                    trigger: TerminalWaitTrigger::AltScreen,
                    activity,
                    exit_code: None,
                    matched_line: None,
                    snapshot: snap,
                });
            }

            if let Some(idle_ms) = req.until_idle_ms {
                if quiet_elapsed >= Duration::from_millis(idle_ms) {
                    let snap = self.read_snapshot(
                        terminal_id,
                        session_id,
                        &auto_read,
                        known_secret_literals,
                    )?;
                    return Ok(TerminalWaitOutcome {
                        trigger: TerminalWaitTrigger::Idle,
                        activity,
                        exit_code: None,
                        matched_line: None,
                        snapshot: snap,
                    });
                }
            }

            if tokio::time::Instant::now() >= deadline {
                let snap =
                    self.read_snapshot(terminal_id, session_id, &auto_read, known_secret_literals)?;
                return Ok(TerminalWaitOutcome {
                    trigger: TerminalWaitTrigger::TimedOut,
                    activity,
                    exit_code: None,
                    matched_line: None,
                    snapshot: snap,
                });
            }

            // Compute next wake interval (short only when polling TCP port or idle deadline).
            let poll_step = if req.until_port_open.is_some() {
                Duration::from_millis(150)
            } else if let Some(idle_ms) = req.until_idle_ms {
                Duration::from_millis(idle_ms)
                    .saturating_sub(quiet_elapsed)
                    .clamp(Duration::from_millis(50), Duration::from_millis(250))
            } else {
                Duration::from_millis(250)
            };
            let sleep_until = (tokio::time::Instant::now() + poll_step).min(deadline);

            let notified = entry.notify.notified();
            tokio::select! {
                biased;
                () = cancel.cancelled() => return Err(TerminalError::Cancelled),
                () = exec_cancel.cancelled() => {
                    return Err(TerminalError::LeaseConflict(
                        "user took control of terminal".to_string(),
                    ));
                }
                () = async {
                    if let Some(ref sw) = steering_wake {
                        sw.notified().await;
                    } else {
                        std::future::pending::<()>().await;
                    }
                } => {
                    let snap = self.read_snapshot(
                        terminal_id,
                        session_id,
                        &auto_read,
                        known_secret_literals,
                    )?;
                    return Ok(TerminalWaitOutcome {
                        trigger: TerminalWaitTrigger::UserSteering,
                        activity,
                        exit_code: None,
                        matched_line: None,
                        snapshot: snap,
                    });
                }
                () = notified => {}
                () = tokio::time::sleep_until(sleep_until) => {}
            }
        }
    }

    pub async fn close_terminal(&self, terminal_id: &str) -> Result<(), TerminalError> {
        let entry = {
            let mut guard = self.entries.lock().expect("terminals map lock");
            guard
                .remove(terminal_id)
                .ok_or_else(|| TerminalError::NotFound(terminal_id.to_string()))?
        };
        teardown_entry(entry).await;
        self.bump_version_and_notify();
        Ok(())
    }

    pub async fn close_for_session(&self, session_id: &str) {
        let targets: Vec<Arc<ManagedTerminal>> = {
            let mut guard = self.entries.lock().expect("terminals map lock");
            let ids: Vec<String> = guard
                .iter()
                .filter(|(_, e)| {
                    e.session_id.as_deref() == Some(session_id) && e.scope == TerminalScope::Session
                })
                .map(|(k, _)| k.clone())
                .collect();
            ids.into_iter().filter_map(|id| guard.remove(&id)).collect()
        };
        for entry in targets {
            teardown_entry(entry).await;
        }
        self.bump_version_and_notify();
    }

    pub async fn close_for_subagent(&self, subagent_run_id: &str) {
        let targets: Vec<Arc<ManagedTerminal>> = {
            let mut guard = self.entries.lock().expect("terminals map lock");
            let ids: Vec<String> = guard
                .iter()
                .filter(|(_, e)| e.subagent_run_id.as_deref() == Some(subagent_run_id))
                .map(|(k, _)| k.clone())
                .collect();
            ids.into_iter().filter_map(|id| guard.remove(&id)).collect()
        };
        for entry in targets {
            teardown_entry(entry).await;
        }
        self.bump_version_and_notify();
    }

    pub async fn close_for_project(&self, project_id: &str) {
        let targets: Vec<Arc<ManagedTerminal>> = {
            let mut guard = self.entries.lock().expect("terminals map lock");
            let ids: Vec<String> = guard
                .iter()
                .filter(|(_, e)| e.project_id == project_id)
                .map(|(k, _)| k.clone())
                .collect();
            ids.into_iter().filter_map(|id| guard.remove(&id)).collect()
        };
        for entry in targets {
            teardown_entry(entry).await;
        }
        self.bump_version_and_notify();
    }

    /// Closes every terminal whose initial or current working directory is inside `root`.
    /// Required before `discard_session_worktree` / `apply_session_worktree` on Windows to
    /// release OS directory handle locks (`ERROR_SHARING_VIOLATION`).
    pub async fn close_all_under_root(&self, root: &Path) {
        let canon_root = std::fs::canonicalize(root).unwrap_or_else(|_| root.to_path_buf());
        let targets: Vec<Arc<ManagedTerminal>> = {
            let mut guard = self.entries.lock().expect("terminals map lock");
            let ids: Vec<String> = guard
                .iter()
                .filter(|(_, e)| {
                    let init_canon = std::fs::canonicalize(&e.initial_cwd)
                        .unwrap_or_else(|_| e.initial_cwd.clone());
                    let cur_path = PathBuf::from(e.meta_snapshot().current_cwd);
                    let cur_canon = std::fs::canonicalize(&cur_path).unwrap_or(cur_path);
                    init_canon.starts_with(&canon_root) || cur_canon.starts_with(&canon_root)
                })
                .map(|(k, _)| k.clone())
                .collect();
            ids.into_iter().filter_map(|id| guard.remove(&id)).collect()
        };
        for entry in targets {
            teardown_entry(entry).await;
        }
        self.bump_version_and_notify();
    }

    pub fn has_running_agent_command(&self, session_id: &str) -> bool {
        let guard = self.entries.lock().expect("terminals map lock");
        guard.values().any(|e| {
            let meta = e.meta_snapshot();
            matches!(
                meta.lease,
                TerminalLeaseState::AgentOwned {
                    session_id: ref sid,
                    ..
                } if sid == session_id
            ) && meta.activity.is_running_command()
        })
    }

    pub async fn shutdown_all(&self) {
        let targets: Vec<Arc<ManagedTerminal>> = {
            let mut guard = self.entries.lock().expect("terminals map lock");
            guard.drain().map(|(_, v)| v).collect()
        };
        for entry in targets {
            teardown_entry(entry).await;
        }
        self.bump_version_and_notify();
    }

    fn get_entry(&self, terminal_id: &str) -> Result<Arc<ManagedTerminal>, TerminalError> {
        let guard = self.entries.lock().expect("terminals map lock");
        guard
            .get(terminal_id)
            .cloned()
            .ok_or_else(|| TerminalError::NotFound(terminal_id.to_string()))
    }

    fn bump_version_and_notify(&self) {
        self.state_version.fetch_add(1, Ordering::Release);
        let cb = self.on_change.read().ok().and_then(|g| g.clone());
        if let Some(callback) = cb {
            callback(self.list(None));
        }
    }

    fn ensure_reaper_started(self: &Arc<Self>) {
        if self
            .reaper_started
            .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
            .is_err()
        {
            return;
        }
        let Ok(handle) = tokio::runtime::Handle::try_current() else {
            self.reaper_started.store(false, Ordering::Release);
            return;
        };
        let weak = Arc::downgrade(self);
        handle.spawn(async move {
            loop {
                tokio::time::sleep(REAPER_TICK).await;
                let Some(mgr) = weak.upgrade() else {
                    break;
                };
                let (idle_ids, is_empty) = {
                    let guard = mgr.entries.lock().expect("terminals map lock");
                    if guard.is_empty() {
                        (Vec::new(), true)
                    } else {
                        let ids = guard
                            .iter()
                            .filter(|(_, e)| should_idle_reap(e))
                            .map(|(id, _)| id.clone())
                            .collect();
                        (ids, false)
                    }
                };
                if is_empty {
                    mgr.reaper_started.store(false, Ordering::Release);
                    break;
                }
                for id in idle_ids {
                    let _ = mgr.close_terminal(&id).await;
                }
            }
        });
    }
}

fn should_idle_reap(entry: &ManagedTerminal) -> bool {
    if entry.kind != TerminalKind::Shell {
        return false;
    }
    let guard = entry.inner.lock().expect("terminal inner lock");
    if guard.stream.is_some() {
        return false;
    }
    if matches!(guard.lease, TerminalLeaseState::UserOwned { .. }) {
        return false;
    }
    if !matches!(guard.activity, TerminalActivityState::PromptReady) {
        return false;
    }
    guard.last_activity_at.elapsed() >= AGENT_IDLE_SHELL_REAP_AFTER
}

async fn sample_cpu_delta_if_quiet(entry: &Arc<ManagedTerminal>) -> Option<u64> {
    let should_sample = {
        let guard = entry.inner.lock().expect("terminal inner lock");
        guard.exited.is_none()
            && !guard.stopped
            && !guard.emulator.alt_screen()
            && guard.emulator.last_output_elapsed() >= QUIET_PROMPT_THRESHOLD
    };
    if !should_sample {
        return None;
    }
    let first = entry.controller.inspect_foreground();
    let (Some(pid1), Some(cpu1)) = (first.foreground_pid, first.foreground_cpu_us) else {
        return None;
    };
    tokio::time::sleep(CPU_DELTA_SAMPLE_WINDOW).await;
    let second = entry.controller.inspect_foreground();
    if second.foreground_pid == Some(pid1) {
        second
            .foreground_cpu_us
            .map(|cpu2| cpu2.saturating_sub(cpu1))
    } else {
        None
    }
}

async fn teardown_entry(entry: Arc<ManagedTerminal>) {
    {
        let mut guard = entry.inner.lock().expect("terminal inner lock");
        guard.stopped = true;
        guard.exec_cancel.cancel();
        guard.wake_guard = None;
        if let Some(stream) = guard.stream.take() {
            let _ = stream.sink.send(TerminalStreamEvent::Closed {
                exit_code: guard.exited,
            });
        }
    }
    entry.notify.notify_waiters();

    // Run blocking ConPTY / Unix process-tree shutdown off Tokio worker threads.
    let entry_clone = Arc::clone(&entry);
    let _ = tokio::task::spawn_blocking(move || {
        entry_clone
            .controller
            .terminate_and_close(&entry_clone.closing);
        if let Some(handle) = entry_clone
            .reader_thread
            .lock()
            .expect("reader thread lock")
            .take()
        {
            let _ = handle.join();
        }
        entry_clone.cleanup_init_files();
    })
    .await;
}

fn spawn_reader_thread(
    manager: Arc<TerminalManager>,
    entry: Arc<ManagedTerminal>,
    mut reader: Box<dyn PtyReader>,
) -> Result<JoinHandle<()>, TerminalError> {
    let runtime_handle = tokio::runtime::Handle::try_current().ok();
    let thread_name = format!("seri-pty-rd-{}", entry.id);
    std::thread::Builder::new()
        .name(thread_name)
        .spawn(move || {
            let mut buf = [0u8; 8192];
            let mut flood_window_start = Instant::now();
            let mut flood_bytes_in_window: u64 = 0;

            loop {
                match reader.read_chunk(&mut buf) {
                    Ok(0) => break,
                    Ok(n) => {
                        // During teardown, stay alive and discard bytes so Windows ClosePseudoConsole
                        // can flush and close the output pipe without deadlocking.
                        if entry.closing.load(Ordering::Acquire) {
                            continue;
                        }

                        // Soft runaway flood pacing (>16 MiB/s sustained) protects CPU without
                        // freezing WebView2 (which is independently watermark-decoupled).
                        if flood_window_start.elapsed() >= Duration::from_millis(100) {
                            flood_window_start = Instant::now();
                            flood_bytes_in_window = 0;
                        }
                        flood_bytes_in_window = flood_bytes_in_window.saturating_add(n as u64);
                        if flood_bytes_in_window > FLOOD_WINDOW_BYTES {
                            std::thread::sleep(FLOOD_THROTTLE_SLEEP);
                        }

                        let fg_child_active = entry
                            .controller
                            .inspect_foreground()
                            .foreground_pid
                            .is_some();

                        let (pty_replies, outgoing_stream, schedule_flush) = {
                            let mut guard = entry.inner.lock().expect("terminal inner lock");
                            let secret_blind = guard.lease.is_secret_blind();
                            let processed = guard.emulator.process_bytes(
                                &buf[..n],
                                secret_blind,
                                fg_child_active,
                            );
                            guard.last_activity_at = Instant::now();
                            guard.last_activity_at_ms = now_ms();

                            let mut need_delayed_flush = false;
                            let stream_batch = if let Some(stream) = guard.stream.as_mut() {
                                let sink = Arc::clone(&stream.sink);
                                let (events, schedule) =
                                    stream.enqueue_ui_bytes(&processed.ui_bytes);
                                need_delayed_flush = schedule;
                                if events.is_empty() {
                                    None
                                } else {
                                    Some((sink, events))
                                }
                            } else {
                                None
                            };
                            (processed.pty_replies, stream_batch, need_delayed_flush)
                        };

                        for reply in pty_replies {
                            let _ = entry.controller.write_bytes(&reply);
                        }

                        if let Some((sink, events)) = outgoing_stream {
                            for ev in events {
                                if sink.send(ev).is_err() {
                                    if let Ok(mut guard) = entry.inner.lock() {
                                        guard.stream = None;
                                    }
                                    break;
                                }
                            }
                        }

                        if schedule_flush {
                            if let Some(ref handle) = runtime_handle {
                                let weak_entry = Arc::downgrade(&entry);
                                handle.spawn(async move {
                                    tokio::time::sleep(COALESCE_WINDOW).await;
                                    let Some(live) = weak_entry.upgrade() else {
                                        return;
                                    };
                                    let batch = {
                                        let mut guard =
                                            live.inner.lock().expect("terminal inner lock");
                                        guard.stream.as_mut().and_then(|stream| {
                                            let events = stream.flush_pending();
                                            if events.is_empty() {
                                                None
                                            } else {
                                                Some((Arc::clone(&stream.sink), events))
                                            }
                                        })
                                    };
                                    if let Some((sink, events)) = batch {
                                        for ev in events {
                                            if sink.send(ev).is_err() {
                                                if let Ok(mut guard) = live.inner.lock() {
                                                    guard.stream = None;
                                                }
                                                break;
                                            }
                                        }
                                    }
                                });
                            }
                        }

                        // Refresh coarse state and wake any waiters.
                        let _ = entry.refresh_activity_sync(None);
                        entry.notify.notify_waiters();
                    }
                    Err(_) => break,
                }
            }

            // Flush any remaining buffered bytes and emit Closed on natural process exit.
            let exit_code = entry.controller.try_exit_code().or(Some(0));
            let final_flush = {
                let mut guard = entry.inner.lock().expect("terminal inner lock");
                if guard.exited.is_none() && !guard.stopped {
                    guard.exited = exit_code;
                    guard.finished_at_ms = Some(now_ms());
                    guard.activity = TerminalActivityState::Exited {
                        exit_code: exit_code.unwrap_or(0),
                    };
                }
                guard.wake_guard = None;
                let final_exit = guard.exited;
                guard.stream.as_mut().map(|stream| {
                    let mut events = stream.flush_pending();
                    events.push(TerminalStreamEvent::Closed {
                        exit_code: final_exit,
                    });
                    (Arc::clone(&stream.sink), events)
                })
            };

            if let Some((sink, events)) = final_flush {
                for ev in events {
                    let _ = sink.send(ev);
                }
            }

            entry.cleanup_init_files();
            entry.notify.notify_waiters();
            manager.bump_version_and_notify();
        })
        .map_err(|err| {
            TerminalError::SpawnFailed(format!("failed spawning PTY reader thread: {err}"))
        })
}

fn prune_finished_locked(entries: &mut HashMap<String, Arc<ManagedTerminal>>) {
    let mut finished: Vec<(String, i64)> = entries
        .iter()
        .filter_map(|(id, e)| {
            let meta = e.meta_snapshot();
            if !meta.activity.is_alive() {
                Some((
                    id.clone(),
                    meta.finished_at_ms.unwrap_or(meta.started_at_ms),
                ))
            } else {
                None
            }
        })
        .collect();
    if finished.len() <= MAX_RETAINED_EXITED_TERMINALS {
        return;
    }
    finished.sort_by_key(|(_, ts)| *ts);
    let drop_count = finished.len() - MAX_RETAINED_EXITED_TERMINALS;
    for (id, _) in finished.into_iter().take(drop_count) {
        entries.remove(&id);
    }
}

pub fn validate_structured_command(command: &str) -> Result<(), TerminalError> {
    if command.trim().is_empty() {
        return Err(TerminalError::InvalidInput(
            "terminal command must not be empty".to_string(),
        ));
    }
    for byte in command.bytes() {
        let forbidden = match byte {
            b'\n' | b'\t' => false,
            0x00..=0x1F | 0x7F => true,
            _ => false,
        };
        if forbidden {
            return Err(TerminalError::InvalidInput(format!(
                "structured command rejected forbidden control byte 0x{byte:02x}"
            )));
        }
    }
    Ok(())
}

fn truncate_label(input: &str, max_chars: usize) -> String {
    let trimmed = input.trim();
    if trimmed.chars().count() <= max_chars {
        trimmed.to_string()
    } else {
        let mut out: String = trimmed.chars().take(max_chars.saturating_sub(1)).collect();
        out.push('…');
        out
    }
}
