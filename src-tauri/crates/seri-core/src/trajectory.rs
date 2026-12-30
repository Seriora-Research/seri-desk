use std::sync::atomic::{AtomicBool, AtomicI64, AtomicU64, Ordering};
use std::sync::{Arc, Mutex as StdMutex, RwLock};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use seri_providers::{CostReport, CostStatus, CredentialKind, ModelTier, TokenUsage};
use seri_storage::models::NewTrajectoryEventInput;
use seri_storage::Database;
use tokio::sync::{mpsc, oneshot};

use crate::events::{DenialKind, DoneReason, TurnEvent};
use crate::subagents::SubagentStatus;

pub const TRAJECTORY_SCHEMA_VERSION: u32 = 1;
pub const TRAJECTORY_CONFIG_SETTING_KEY: &str = "trajectory.config";
pub const DEFAULT_TRAJECTORY_RETENTION_DAYS: u32 = 30;
pub const MIN_TRAJECTORY_RETENTION_DAYS: u32 = 1;
pub const MAX_TRAJECTORY_RETENTION_DAYS: u32 = 365;

const PRUNE_INTERVAL_MS: i64 = 15 * 60 * 1_000;
const PRUNE_TURN_CADENCE: u64 = 16;
const TRAJECTORY_QUEUE_CAPACITY: usize = 2_048;
const TRAJECTORY_BATCH_MAX_EVENTS: usize = 64;
const TRAJECTORY_BATCH_FLUSH_INTERVAL: Duration = Duration::from_millis(100);
const TRAJECTORY_SYNC_FLUSH_TIMEOUT: Duration = Duration::from_secs(5);
const MS_PER_DAY: i64 = 86_400_000;
const MAX_GENERIC_JSON_BYTES: usize = 4_096;
const MAX_COMMAND_CHARS: usize = 512;
const MAX_ERROR_SUMMARY_CHARS: usize = 320;
const FILE_DIFF_MARKER: &str = "\n\n__SERI_FILE_DIFF__";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct TrajectoryConfig {
    pub enabled: bool,
    pub retention_days: u32,
}

impl Default for TrajectoryConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            retention_days: DEFAULT_TRAJECTORY_RETENTION_DAYS,
        }
    }
}

impl TrajectoryConfig {
    pub fn normalized(self) -> Self {
        Self {
            enabled: self.enabled,
            retention_days: self
                .retention_days
                .clamp(MIN_TRAJECTORY_RETENTION_DAYS, MAX_TRAJECTORY_RETENTION_DAYS),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum EditOutcomeStatus {
    Ok,
    NearMiss,
    Ambiguous,
    NotFound,
    Validation,
    Error,
}

impl EditOutcomeStatus {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Ok => "ok",
            Self::NearMiss => "near-miss",
            Self::Ambiguous => "ambiguous",
            Self::NotFound => "not-found",
            Self::Validation => "validation",
            Self::Error => "error",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrajectoryTurnMeta {
    pub session_id: String,
    pub project_id: String,
    pub provider_id: String,
    pub model_id: String,
    pub model_tier: ModelTier,
    pub credential_kind: CredentialKind,
    pub mode: Option<String>,
}

impl TrajectoryTurnMeta {
    pub fn with_mode(mut self, mode: impl Into<String>) -> Self {
        let trimmed = mode.into().trim().to_string();
        self.mode = if trimmed.is_empty() {
            None
        } else {
            Some(trimmed)
        };
        self
    }
}

fn attach_mode(mut payload: Value, mode: Option<&str>) -> String {
    if let Some(m) = mode.map(str::trim).filter(|s| !s.is_empty()) {
        if let Some(obj) = payload.as_object_mut() {
            obj.insert("mode".to_string(), Value::String(m.to_string()));
        }
    }
    payload.to_string()
}

fn credential_kind_str(kind: CredentialKind) -> &'static str {
    match kind {
        CredentialKind::ApiKey => "api-key",
        CredentialKind::Subscription => "subscription",
        CredentialKind::Local => "local",
    }
}

fn done_reason_str(reason: DoneReason) -> &'static str {
    match reason {
        DoneReason::NoToolCall => "no-tool-call",
        DoneReason::MaxIterations => "max-iterations",
        DoneReason::Aborted => "aborted",
        DoneReason::TimedOut => "timed-out",
        DoneReason::RepeatedDenials => "repeated-denials",
        DoneReason::DestructiveDenied => "destructive-denied",
        DoneReason::PlanSubmitted => "plan-submitted",
        DoneReason::ModelRefusal => "model-refusal",
    }
}

fn denial_kind_str(kind: DenialKind) -> &'static str {
    match kind {
        DenialKind::Blocked => "blocked",
        DenialKind::Declined => "declined",
        DenialKind::Hook => "hook",
        DenialKind::Containment => "containment",
    }
}

fn cost_status_str(status: CostStatus) -> &'static str {
    match status {
        CostStatus::Actual => "actual",
        CostStatus::Estimated => "estimated",
        CostStatus::Included => "included",
        CostStatus::Local => "local",
        CostStatus::Unknown => "unknown",
    }
}

fn subagent_status_str(status: SubagentStatus) -> Option<&'static str> {
    match status {
        SubagentStatus::Succeeded => Some("succeeded"),
        SubagentStatus::Failed => Some("failed"),
        SubagentStatus::Cancelled => Some("cancelled"),
        SubagentStatus::NotRun => Some("not-run"),
        SubagentStatus::Started => None,
    }
}

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

fn truncate_chars(input: &str, max_chars: usize) -> (String, bool) {
    let mut chars = input.chars();
    let truncated: String = chars.by_ref().take(max_chars).collect();
    let was_truncated = chars.next().is_some();
    (truncated, was_truncated)
}

fn cap_json_value(value: Value, max_bytes: usize) -> Value {
    let Ok(serialized) = serde_json::to_string(&value) else {
        return json!({ "elided": { "reason": "unserializable" } });
    };
    if serialized.len() <= max_bytes {
        return value;
    }
    let (preview, _) = truncate_chars(&serialized, 256);
    json!({
        "preview": preview,
        "elided": {
            "originalBytes": serialized.len(),
            "reason": "size-cap"
        }
    })
}

pub fn classify_edit_error(message: &str) -> EditOutcomeStatus {
    let lower = message.to_ascii_lowercase();
    if lower.contains("near miss")
        || lower.contains("near-miss")
        || lower.contains("closest match")
        || lower.contains("not found in")
        || lower.contains("did not match")
        || lower.contains("no match")
    {
        EditOutcomeStatus::NearMiss
    } else if lower.contains("ambiguous")
        || lower.contains("multiple matches")
        || lower.contains("matched ")
        || lower.contains("occurrences")
    {
        EditOutcomeStatus::Ambiguous
    } else if lower.contains("no such file")
        || lower.contains("does not exist")
        || lower.contains("file not found")
    {
        EditOutcomeStatus::NotFound
    } else if lower.contains("invalid")
        || lower.contains("empty")
        || lower.contains("identical")
        || lower.contains("disproportionate")
    {
        EditOutcomeStatus::Validation
    } else {
        EditOutcomeStatus::Error
    }
}

pub fn summarize_tool_args(name: &str, arguments_json: &str) -> Value {
    let parsed: Value = serde_json::from_str(arguments_json).unwrap_or(Value::Null);
    let obj = parsed.as_object();

    match name {
        "write_file" => {
            let path = obj
                .and_then(|m| m.get("path"))
                .and_then(Value::as_str)
                .unwrap_or("");
            let content_bytes = obj
                .and_then(|m| m.get("content"))
                .and_then(Value::as_str)
                .map(str::len)
                .unwrap_or(0);
            json!({
                "path": path,
                "contentBytes": content_bytes,
                "elided": { "field": "content", "originalBytes": content_bytes }
            })
        }
        "edit" => {
            let path = obj
                .and_then(|m| m.get("path"))
                .and_then(Value::as_str)
                .unwrap_or("");
            let old_bytes = obj
                .and_then(|m| m.get("old_string").or_else(|| m.get("oldString")))
                .and_then(Value::as_str)
                .map(str::len)
                .unwrap_or(0);
            let new_bytes = obj
                .and_then(|m| m.get("new_string").or_else(|| m.get("newString")))
                .and_then(Value::as_str)
                .map(str::len)
                .unwrap_or(0);
            let replace_all = obj
                .and_then(|m| m.get("replace_all").or_else(|| m.get("replaceAll")))
                .and_then(Value::as_bool)
                .unwrap_or(false);
            json!({
                "path": path,
                "oldBytes": old_bytes,
                "newBytes": new_bytes,
                "replaceAll": replace_all,
                "elided": { "fields": ["old_string", "new_string"], "originalBytes": old_bytes + new_bytes }
            })
        }
        "read_file" => {
            let path = obj
                .and_then(|m| m.get("path"))
                .and_then(Value::as_str)
                .unwrap_or("");
            let offset = obj
                .and_then(|m| m.get("offset").or_else(|| m.get("start_line")))
                .and_then(Value::as_u64);
            let limit = obj
                .and_then(|m| m.get("limit").or_else(|| m.get("end_line")))
                .and_then(Value::as_u64);
            json!({
                "path": path,
                "offset": offset,
                "limit": limit,
            })
        }
        "grep" | "glob" => {
            let pattern = obj
                .and_then(|m| m.get("pattern"))
                .and_then(Value::as_str)
                .map(|s| truncate_chars(s, 256).0)
                .unwrap_or_default();
            let path = obj
                .and_then(|m| m.get("path"))
                .and_then(Value::as_str)
                .map(ToOwned::to_owned);
            let glob = obj
                .and_then(|m| m.get("glob"))
                .and_then(Value::as_str)
                .map(ToOwned::to_owned);
            json!({
                "pattern": pattern,
                "path": path,
                "glob": glob,
            })
        }
        "shell" | "terminal_exec" => {
            let raw_cmd = obj
                .and_then(|m| m.get("command"))
                .and_then(Value::as_str)
                .unwrap_or("");
            let (cmd, truncated) = truncate_chars(raw_cmd, MAX_COMMAND_CHARS);
            let cwd = obj
                .and_then(|m| m.get("cwd").or_else(|| m.get("working_dir")))
                .and_then(Value::as_str)
                .map(ToOwned::to_owned);
            let mut summary = json!({
                "command": cmd,
                "cwd": cwd,
            });
            if truncated {
                summary["elided"] = json!({ "field": "command", "originalBytes": raw_cmd.len() });
            }
            summary
        }
        "terminal_send_input" => {
            let terminal_id = obj
                .and_then(|m| m.get("terminal_id"))
                .and_then(Value::as_str)
                .unwrap_or("");
            let sensitive = obj
                .and_then(|m| m.get("sensitive"))
                .and_then(Value::as_bool)
                .unwrap_or(false);
            let key = obj
                .and_then(|m| m.get("key"))
                .and_then(Value::as_str)
                .map(ToOwned::to_owned);
            let raw_text = obj
                .and_then(|m| m.get("text"))
                .and_then(Value::as_str)
                .unwrap_or("");
            if sensitive || raw_text.len() > 128 {
                json!({
                    "terminalId": terminal_id,
                    "key": key,
                    "elided": { "field": "text", "originalBytes": raw_text.len(), "sensitive": sensitive }
                })
            } else {
                json!({
                    "terminalId": terminal_id,
                    "key": key,
                    "text": raw_text,
                })
            }
        }
        "web_fetch" | "web_search" => {
            let target = obj
                .and_then(|m| m.get("url").or_else(|| m.get("query")))
                .and_then(Value::as_str)
                .unwrap_or("");
            let (capped, truncated) = truncate_chars(target, MAX_COMMAND_CHARS);
            let mut summary = json!({ "target": capped });
            if truncated {
                summary["elided"] = json!({ "originalBytes": target.len() });
            }
            summary
        }
        _ => cap_json_value(parsed, MAX_GENERIC_JSON_BYTES),
    }
}

pub fn summarize_tool_result(
    name: &str,
    output_preview: &str,
    is_error: bool,
) -> (Value, Option<EditOutcomeStatus>) {
    let clean = output_preview
        .split(FILE_DIFF_MARKER)
        .next()
        .unwrap_or(output_preview);
    let bytes = clean.len();
    let lines = if clean.is_empty() {
        0
    } else {
        clean.lines().count()
    };

    let edit_outcome = if name == "edit" {
        if is_error {
            Some(classify_edit_error(clean))
        } else {
            Some(EditOutcomeStatus::Ok)
        }
    } else {
        None
    };

    let mut value = match name {
        "read_file" => json!({
            "bytes": bytes,
            "lines": lines,
            "isError": is_error,
            "elided": { "originalBytes": bytes }
        }),
        "grep" | "glob" => json!({
            "bytes": bytes,
            "matchLines": lines,
            "isError": is_error,
            "elided": { "originalBytes": bytes }
        }),
        _ => json!({
            "bytes": bytes,
            "lines": lines,
            "isError": is_error,
        }),
    };

    if is_error {
        let (summary, truncated) = truncate_chars(clean.trim(), MAX_ERROR_SUMMARY_CHARS);
        value["errorSummary"] = Value::String(summary);
        if truncated {
            value["errorElidedBytes"] = json!(bytes);
        }
    }

    (value, edit_outcome)
}

enum WriterCommand {
    Event(Box<NewTrajectoryEventInput>),
    TriggerFlush,
    Flush(oneshot::Sender<()>),
    FlushSync(std::sync::mpsc::SyncSender<()>),
    Prune {
        now_ms: i64,
        retention_days: u32,
        keep_session_id: Option<String>,
    },
    Shutdown(oneshot::Sender<()>),
}

#[derive(Clone)]
pub struct TrajectoryRecorder {
    db: Database,
    config: Arc<RwLock<TrajectoryConfig>>,
    enabled: Arc<AtomicBool>,
    last_prune_ms: Arc<AtomicI64>,
    turns_since_prune: Arc<AtomicU64>,
    writer: Arc<StdMutex<Option<mpsc::Sender<WriterCommand>>>>,
}

impl std::fmt::Debug for TrajectoryRecorder {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TrajectoryRecorder")
            .field("config", &self.config())
            .finish_non_exhaustive()
    }
}

impl TrajectoryRecorder {
    pub fn new(db: Database) -> Self {
        let initial = load_config_from_db(&db);
        let enabled = initial.enabled;
        let recorder = Self {
            db,
            config: Arc::new(RwLock::new(initial)),
            enabled: Arc::new(AtomicBool::new(enabled)),
            last_prune_ms: Arc::new(AtomicI64::new(now_ms())),
            turns_since_prune: Arc::new(AtomicU64::new(0)),
            writer: Arc::new(StdMutex::new(None)),
        };
        recorder.ensure_background_writer();
        recorder
    }

    /// Starts the bounded background batch writer if a Tokio runtime is active
    /// and the writer is not already running.
    pub fn ensure_background_writer(&self) {
        if let Ok(handle) = tokio::runtime::Handle::try_current() {
            self.start_background_writer(&handle);
        }
    }

    /// Starts the bounded background batch writer on the supplied Tokio runtime
    /// handle if not already running.
    pub fn start_background_writer(&self, handle: &tokio::runtime::Handle) {
        let mut guard = match self.writer.lock() {
            Ok(g) => g,
            Err(poisoned) => poisoned.into_inner(),
        };
        if guard.as_ref().is_some_and(|tx| !tx.is_closed()) {
            return;
        }
        let (tx, rx) = mpsc::channel(TRAJECTORY_QUEUE_CAPACITY);
        let db = self.db.clone();
        handle.spawn(async move {
            run_trajectory_writer(db, rx).await;
        });
        *guard = Some(tx);
    }

    fn writer_sender(&self) -> Option<mpsc::Sender<WriterCommand>> {
        let guard = match self.writer.lock() {
            Ok(g) => g,
            Err(poisoned) => poisoned.into_inner(),
        };
        guard.as_ref().filter(|tx| !tx.is_closed()).cloned()
    }

    pub fn config(&self) -> TrajectoryConfig {
        self.config
            .read()
            .map(|guard| guard.clone())
            .unwrap_or_default()
    }

    pub fn set_config(&self, next: TrajectoryConfig) -> Result<TrajectoryConfig, String> {
        let normalized = next.normalized();
        let value = serde_json::to_value(&normalized).map_err(|err| err.to_string())?;
        self.db
            .set_setting(TRAJECTORY_CONFIG_SETTING_KEY, &value)
            .map_err(|err| err.to_string())?;
        self.enabled.store(normalized.enabled, Ordering::Release);
        if let Ok(mut guard) = self.config.write() {
            *guard = normalized.clone();
        }
        Ok(normalized)
    }

    pub fn is_enabled(&self) -> bool {
        self.enabled.load(Ordering::Acquire)
    }

    /// Deterministically flushes all queued trajectory events to SQLite and
    /// awaits completion. Safe to call when no background writer is active.
    pub async fn flush(&self) {
        let Some(tx) = self.writer_sender() else {
            return;
        };
        let (ack_tx, ack_rx) = oneshot::channel();
        if tx.send(WriterCommand::Flush(ack_tx)).await.is_ok() {
            let _ = ack_rx.await;
        }
    }

    /// Flushes all queued trajectory events and cleanly stops the background
    /// writer task.
    pub async fn shutdown(&self) {
        let tx = {
            let mut guard = match self.writer.lock() {
                Ok(g) => g,
                Err(poisoned) => poisoned.into_inner(),
            };
            guard.take()
        };
        let Some(tx) = tx else {
            return;
        };
        let (ack_tx, ack_rx) = oneshot::channel();
        if tx.send(WriterCommand::Shutdown(ack_tx)).await.is_ok() {
            let _ = ack_rx.await;
        }
    }

    /// Best-effort synchronous flush for callers running outside a Tokio
    /// runtime (such as synchronous Tauri commands on the UI thread).
    pub fn flush_blocking_if_outside_runtime(&self) {
        if tokio::runtime::Handle::try_current().is_ok() {
            return;
        }
        let Some(tx) = self.writer_sender() else {
            return;
        };
        let (ack_tx, ack_rx) = std::sync::mpsc::sync_channel(1);
        if tx.blocking_send(WriterCommand::FlushSync(ack_tx)).is_ok() {
            let _ = ack_rx.recv_timeout(TRAJECTORY_SYNC_FLUSH_TIMEOUT);
        }
    }

    fn trigger_flush(&self) {
        if let Some(tx) = self.writer_sender() {
            let _ = tx.try_send(WriterCommand::TriggerFlush);
        }
    }

    fn schedule_periodic_prune(&self, keep_session_id: Option<&str>) {
        let turns = self.turns_since_prune.fetch_add(1, Ordering::Relaxed) + 1;
        let now = now_ms();
        let prev = self.last_prune_ms.load(Ordering::Relaxed);
        let due_by_turns = turns >= PRUNE_TURN_CADENCE;
        let due_by_time = now.saturating_sub(prev) >= PRUNE_INTERVAL_MS;
        if !due_by_turns && !due_by_time {
            return;
        }
        let Some(tx) = self.writer_sender() else {
            return;
        };
        if self
            .last_prune_ms
            .compare_exchange(prev, now, Ordering::SeqCst, Ordering::Relaxed)
            .is_err()
        {
            return;
        }
        self.turns_since_prune.store(0, Ordering::Relaxed);
        let retention_days = self.config().retention_days;
        let _ = tx.try_send(WriterCommand::Prune {
            now_ms: now,
            retention_days,
            keep_session_id: keep_session_id.map(ToOwned::to_owned),
        });
    }

    pub fn prune_if_due(&self, keep_session_id: Option<&str>) {
        let cfg = self.config();
        if !cfg.enabled {
            return;
        }
        let now = now_ms();
        let prev = self.last_prune_ms.load(Ordering::Relaxed);
        if prev != 0 && now.saturating_sub(prev) < PRUNE_INTERVAL_MS {
            return;
        }
        if self
            .last_prune_ms
            .compare_exchange(prev, now, Ordering::SeqCst, Ordering::Relaxed)
            .is_err()
        {
            return;
        }
        let _ = self.prune_now(now, keep_session_id);
    }

    pub fn prune_now(&self, now_ms_val: i64, keep_session_id: Option<&str>) -> u64 {
        let cfg = self.config();
        let cutoff = now_ms_val.saturating_sub(i64::from(cfg.retention_days) * MS_PER_DAY);
        match self.db.prune_trajectory_events(cutoff, keep_session_id) {
            Ok(deleted) => deleted,
            Err(err) => {
                eprintln!("[seri:trajectory] prune failed: {err}");
                0
            }
        }
    }

    fn emit(&self, mut input: NewTrajectoryEventInput) {
        if !self.is_enabled() {
            return;
        }
        if input.created_at_ms.is_none() {
            input.created_at_ms = Some(now_ms());
        }
        if let Some(tx) = self.writer_sender() {
            match tx.try_send(WriterCommand::Event(Box::new(input))) {
                Ok(()) => return,
                Err(mpsc::error::TrySendError::Full(WriterCommand::Event(ev))) => {
                    eprintln!("[seri:trajectory] queue full; persisting event directly");
                    if let Err(err) = self
                        .db
                        .insert_trajectory_events_batch(std::slice::from_ref(ev.as_ref()))
                    {
                        eprintln!("[seri:trajectory] fallback insert failed: {err}");
                    }
                    return;
                }
                Err(mpsc::error::TrySendError::Closed(WriterCommand::Event(ev))) => {
                    if let Err(err) = self
                        .db
                        .insert_trajectory_events_batch(std::slice::from_ref(ev.as_ref()))
                    {
                        eprintln!("[seri:trajectory] closed-writer insert failed: {err}");
                    }
                    return;
                }
                Err(_) => return,
            }
        }
        if let Err(err) = self
            .db
            .insert_trajectory_events_batch(std::slice::from_ref(&input))
        {
            eprintln!("[seri:trajectory] insert failed: {err}");
        }
    }

    pub fn record_turn_start(
        &self,
        meta: &TrajectoryTurnMeta,
        plan_mode: bool,
        reasoning_effort: Option<&str>,
        speed_mode: &str,
    ) {
        if !self.is_enabled() {
            return;
        }
        self.schedule_periodic_prune(Some(&meta.session_id));
        self.emit(NewTrajectoryEventInput {
            v: TRAJECTORY_SCHEMA_VERSION,
            session_id: meta.session_id.clone(),
            project_id: meta.project_id.clone(),
            kind: "turn_start".to_string(),
            actor: "parent".to_string(),
            provider_id: Some(meta.provider_id.clone()),
            model_id: Some(meta.model_id.clone()),
            model_tier: Some(meta.model_tier.as_str().to_string()),
            credential_kind: Some(credential_kind_str(meta.credential_kind).to_string()),
            payload_json: attach_mode(
                json!({
                    "planMode": plan_mode,
                    "reasoningEffort": reasoning_effort,
                    "speedMode": speed_mode,
                }),
                meta.mode.as_deref(),
            ),
            created_at_ms: None,
        });
    }

    pub fn record_turn_event(&self, meta: &TrajectoryTurnMeta, event: &TurnEvent) {
        // Zero-allocation fast-path: skip streamed deltas and non-persisted events
        // BEFORE checking config/locks or cloning any metadata strings.
        match event {
            TurnEvent::TextDelta { .. }
            | TurnEvent::ReasoningDelta { .. }
            | TurnEvent::InterruptRequested { .. }
            | TurnEvent::InterruptResolved { .. }
            | TurnEvent::PlanArtifact { .. }
            | TurnEvent::TodoUpdated { .. }
            | TurnEvent::CompactionHeld { .. }
            | TurnEvent::MessageTrimmed { .. }
            | TurnEvent::Warning { .. } => return,
            TurnEvent::SubagentEvent { status, .. } if subagent_status_str(*status).is_none() => {
                return;
            }
            _ => {}
        }

        if !self.is_enabled() {
            return;
        }
        let provider_id = Some(meta.provider_id.clone());
        let model_id = Some(meta.model_id.clone());
        let model_tier = Some(meta.model_tier.as_str().to_string());
        let credential_kind = Some(credential_kind_str(meta.credential_kind).to_string());

        match event {
            TurnEvent::ToolCall {
                call_id,
                name,
                arguments_json,
            } => {
                let args = summarize_tool_args(name, arguments_json);
                self.emit(NewTrajectoryEventInput {
                    v: TRAJECTORY_SCHEMA_VERSION,
                    session_id: meta.session_id.clone(),
                    project_id: meta.project_id.clone(),
                    kind: "tool_call".to_string(),
                    actor: "parent".to_string(),
                    provider_id,
                    model_id,
                    model_tier,
                    credential_kind,
                    payload_json: attach_mode(
                        json!({
                            "callId": call_id,
                            "name": name,
                            "args": args,
                        }),
                        meta.mode.as_deref(),
                    ),
                    created_at_ms: None,
                });
            }
            TurnEvent::ToolResult {
                call_id,
                name,
                output_preview,
                is_error,
            } => {
                let (result_summary, edit_outcome) =
                    summarize_tool_result(name, output_preview, *is_error);
                self.emit(NewTrajectoryEventInput {
                    v: TRAJECTORY_SCHEMA_VERSION,
                    session_id: meta.session_id.clone(),
                    project_id: meta.project_id.clone(),
                    kind: "tool_result".to_string(),
                    actor: "parent".to_string(),
                    provider_id: provider_id.clone(),
                    model_id: model_id.clone(),
                    model_tier: model_tier.clone(),
                    credential_kind: credential_kind.clone(),
                    payload_json: attach_mode(
                        json!({
                            "callId": call_id,
                            "name": name,
                            "result": result_summary,
                        }),
                        meta.mode.as_deref(),
                    ),
                    created_at_ms: None,
                });
                if let Some(status) = edit_outcome {
                    self.emit(NewTrajectoryEventInput {
                        v: TRAJECTORY_SCHEMA_VERSION,
                        session_id: meta.session_id.clone(),
                        project_id: meta.project_id.clone(),
                        kind: "edit_outcome".to_string(),
                        actor: "parent".to_string(),
                        provider_id,
                        model_id,
                        model_tier,
                        credential_kind,
                        payload_json: attach_mode(
                            json!({
                                "callId": call_id,
                                "status": status.as_str(),
                            }),
                            meta.mode.as_deref(),
                        ),
                        created_at_ms: None,
                    });
                }
            }
            TurnEvent::PermissionDenied {
                call_id,
                name,
                kind,
                reason,
            } => {
                let (capped_reason, _) = truncate_chars(reason, MAX_ERROR_SUMMARY_CHARS);
                self.emit(NewTrajectoryEventInput {
                    v: TRAJECTORY_SCHEMA_VERSION,
                    session_id: meta.session_id.clone(),
                    project_id: meta.project_id.clone(),
                    kind: "denial".to_string(),
                    actor: "parent".to_string(),
                    provider_id,
                    model_id,
                    model_tier,
                    credential_kind,
                    payload_json: attach_mode(
                        json!({
                            "callId": call_id,
                            "name": name,
                            "denialKind": denial_kind_str(*kind),
                            "reason": capped_reason,
                        }),
                        meta.mode.as_deref(),
                    ),
                    created_at_ms: None,
                });
            }
            TurnEvent::Usage {
                usage,
                cost,
                served_provider,
                latency_ms,
            } => {
                self.emit(NewTrajectoryEventInput {
                    v: TRAJECTORY_SCHEMA_VERSION,
                    session_id: meta.session_id.clone(),
                    project_id: meta.project_id.clone(),
                    kind: "usage".to_string(),
                    actor: "parent".to_string(),
                    provider_id,
                    model_id,
                    model_tier,
                    credential_kind,
                    payload_json: attach_mode(
                        json!({
                            "source": "turn",
                            "servedProvider": served_provider,
                            "latencyMs": latency_ms,
                            "inputTokens": usage.input_tokens,
                            "outputTokens": usage.output_tokens,
                            "cacheReadTokens": usage.cache_read_tokens,
                            "cacheWriteTokens": usage.cache_write_tokens,
                            "costUsd": cost.amount_usd,
                            "costStatus": cost_status_str(cost.status),
                        }),
                        meta.mode.as_deref(),
                    ),
                    created_at_ms: None,
                });
            }
            TurnEvent::SubagentEvent {
                subagent_id,
                role,
                status,
                usage,
                cost,
                ..
            } => {
                let Some(terminal_status) = subagent_status_str(*status) else {
                    return;
                };
                self.emit(NewTrajectoryEventInput {
                    v: TRAJECTORY_SCHEMA_VERSION,
                    session_id: meta.session_id.clone(),
                    project_id: meta.project_id.clone(),
                    kind: "subagent".to_string(),
                    actor: format!("child:{role}"),
                    provider_id,
                    model_id,
                    model_tier,
                    credential_kind,
                    payload_json: json!({
                        "subagentId": subagent_id,
                        "role": role,
                        "status": terminal_status,
                        "inputTokens": usage.input_tokens,
                        "outputTokens": usage.output_tokens,
                        "cacheReadTokens": usage.cache_read_tokens,
                        "cacheWriteTokens": usage.cache_write_tokens,
                        "costUsd": cost.amount_usd,
                        "costStatus": cost_status_str(cost.status),
                    })
                    .to_string(),
                    created_at_ms: None,
                });
            }
            TurnEvent::Compacted {
                window_start,
                tokens_before,
                tokens_after,
            } => {
                self.emit(NewTrajectoryEventInput {
                    v: TRAJECTORY_SCHEMA_VERSION,
                    session_id: meta.session_id.clone(),
                    project_id: meta.project_id.clone(),
                    kind: "compacted".to_string(),
                    actor: "parent".to_string(),
                    provider_id,
                    model_id,
                    model_tier,
                    credential_kind,
                    payload_json: json!({
                        "windowStart": window_start,
                        "tokensBefore": tokens_before,
                        "tokensAfter": tokens_after,
                    })
                    .to_string(),
                    created_at_ms: None,
                });
            }
            TurnEvent::Retry { attempt, reason } => {
                let (capped_reason, _) = truncate_chars(reason, MAX_ERROR_SUMMARY_CHARS);
                self.emit(NewTrajectoryEventInput {
                    v: TRAJECTORY_SCHEMA_VERSION,
                    session_id: meta.session_id.clone(),
                    project_id: meta.project_id.clone(),
                    kind: "retry".to_string(),
                    actor: "parent".to_string(),
                    provider_id,
                    model_id,
                    model_tier,
                    credential_kind,
                    payload_json: attach_mode(
                        json!({
                            "attempt": attempt,
                            "reason": capped_reason,
                        }),
                        meta.mode.as_deref(),
                    ),
                    created_at_ms: None,
                });
            }
            TurnEvent::Done {
                reason,
                total_usage,
                total_cost,
            } => {
                self.emit(NewTrajectoryEventInput {
                    v: TRAJECTORY_SCHEMA_VERSION,
                    session_id: meta.session_id.clone(),
                    project_id: meta.project_id.clone(),
                    kind: "done".to_string(),
                    actor: "parent".to_string(),
                    provider_id,
                    model_id,
                    model_tier,
                    credential_kind,
                    payload_json: attach_mode(
                        json!({
                            "reason": done_reason_str(*reason),
                            "inputTokens": total_usage.input_tokens,
                            "outputTokens": total_usage.output_tokens,
                            "cacheReadTokens": total_usage.cache_read_tokens,
                            "cacheWriteTokens": total_usage.cache_write_tokens,
                            "costUsd": total_cost.amount_usd,
                            "costStatus": cost_status_str(total_cost.status),
                        }),
                        meta.mode.as_deref(),
                    ),
                    created_at_ms: None,
                });
                self.trigger_flush();
            }
            TurnEvent::Error { message } => {
                let (capped, _) = truncate_chars(message, MAX_ERROR_SUMMARY_CHARS);
                self.emit(NewTrajectoryEventInput {
                    v: TRAJECTORY_SCHEMA_VERSION,
                    session_id: meta.session_id.clone(),
                    project_id: meta.project_id.clone(),
                    kind: "error".to_string(),
                    actor: "parent".to_string(),
                    provider_id,
                    model_id,
                    model_tier,
                    credential_kind,
                    payload_json: attach_mode(json!({ "message": capped }), meta.mode.as_deref()),
                    created_at_ms: None,
                });
                self.trigger_flush();
            }
            TurnEvent::TextDelta { .. }
            | TurnEvent::ReasoningDelta { .. }
            | TurnEvent::InterruptRequested { .. }
            | TurnEvent::InterruptResolved { .. }
            | TurnEvent::PlanArtifact { .. }
            | TurnEvent::TodoUpdated { .. }
            | TurnEvent::CompactionHeld { .. }
            | TurnEvent::MessageTrimmed { .. }
            | TurnEvent::Warning { .. }
            | TurnEvent::UserMessageInjected { .. } => {}
        }
    }

    pub fn record_checkpoint(
        &self,
        session_id: &str,
        project_id: &str,
        op: &str,
        checkpoint_id: Option<&str>,
        files_affected: usize,
    ) {
        self.emit(NewTrajectoryEventInput {
            v: TRAJECTORY_SCHEMA_VERSION,
            session_id: session_id.to_string(),
            project_id: project_id.to_string(),
            kind: "checkpoint".to_string(),
            actor: "user".to_string(),
            provider_id: None,
            model_id: None,
            model_tier: None,
            credential_kind: None,
            payload_json: json!({
                "op": op,
                "checkpointId": checkpoint_id,
                "filesAffected": files_affected,
            })
            .to_string(),
            created_at_ms: None,
        });
    }

    pub fn record_user_action(
        &self,
        session_id: &str,
        project_id: &str,
        action: &str,
        detail: Value,
    ) {
        self.emit(NewTrajectoryEventInput {
            v: TRAJECTORY_SCHEMA_VERSION,
            session_id: session_id.to_string(),
            project_id: project_id.to_string(),
            kind: "user_action".to_string(),
            actor: "user".to_string(),
            provider_id: None,
            model_id: None,
            model_tier: None,
            credential_kind: None,
            payload_json: json!({
                "action": action,
                "detail": cap_json_value(detail, MAX_GENERIC_JSON_BYTES),
            })
            .to_string(),
            created_at_ms: None,
        });
    }

    #[allow(clippy::too_many_arguments)]
    pub fn record_archivist(
        &self,
        session_id: &str,
        project_id: &str,
        provider_id: &str,
        model_id: &str,
        model_tier: ModelTier,
        credential_kind: CredentialKind,
        usage: &TokenUsage,
        cost: &CostReport,
        proposals_created: usize,
    ) {
        self.emit(NewTrajectoryEventInput {
            v: TRAJECTORY_SCHEMA_VERSION,
            session_id: session_id.to_string(),
            project_id: project_id.to_string(),
            kind: "usage".to_string(),
            actor: "archivist".to_string(),
            provider_id: Some(provider_id.to_string()),
            model_id: Some(model_id.to_string()),
            model_tier: Some(model_tier.as_str().to_string()),
            credential_kind: Some(credential_kind_str(credential_kind).to_string()),
            payload_json: json!({
                "source": "archivist",
                "proposalsCreated": proposals_created,
                "inputTokens": usage.input_tokens,
                "outputTokens": usage.output_tokens,
                "cacheReadTokens": usage.cache_read_tokens,
                "cacheWriteTokens": usage.cache_write_tokens,
                "costUsd": cost.amount_usd,
                "costStatus": cost_status_str(cost.status),
            })
            .to_string(),
            created_at_ms: None,
        });
    }

    #[allow(clippy::too_many_arguments)]
    pub fn record_reflex_start(
        &self,
        session_id: &str,
        project_id: &str,
        run_id: &str,
        reflex_id: &str,
        reflex_name: &str,
        isolation: &str,
        total_steps: usize,
    ) {
        if !self.is_enabled() {
            return;
        }
        self.schedule_periodic_prune(Some(session_id));
        self.emit(NewTrajectoryEventInput {
            v: TRAJECTORY_SCHEMA_VERSION,
            session_id: session_id.to_string(),
            project_id: project_id.to_string(),
            kind: "turn_start".to_string(),
            actor: "reflex".to_string(),
            provider_id: Some("reflex".to_string()),
            model_id: None,
            model_tier: None,
            credential_kind: None,
            payload_json: json!({
                "mode": "reflex",
                "runId": run_id,
                "reflexId": reflex_id,
                "reflexName": reflex_name,
                "isolation": isolation,
                "totalSteps": total_steps,
            })
            .to_string(),
            created_at_ms: None,
        });
    }

    #[allow(clippy::too_many_arguments)]
    pub fn record_reflex_step(
        &self,
        session_id: &str,
        project_id: &str,
        run_id: &str,
        reflex_id: &str,
        step_id: &str,
        tool_name: &str,
        arguments_json: &str,
        output_preview: &str,
        is_error: bool,
    ) {
        if !self.is_enabled() {
            return;
        }
        let call_id = format!("{run_id}-{step_id}");
        let args = summarize_tool_args(tool_name, arguments_json);
        self.emit(NewTrajectoryEventInput {
            v: TRAJECTORY_SCHEMA_VERSION,
            session_id: session_id.to_string(),
            project_id: project_id.to_string(),
            kind: "tool_call".to_string(),
            actor: "reflex".to_string(),
            provider_id: Some("reflex".to_string()),
            model_id: None,
            model_tier: None,
            credential_kind: None,
            payload_json: json!({
                "mode": "reflex",
                "runId": run_id,
                "reflexId": reflex_id,
                "callId": call_id,
                "name": tool_name,
                "args": args,
            })
            .to_string(),
            created_at_ms: None,
        });
        let (result_summary, edit_outcome) =
            summarize_tool_result(tool_name, output_preview, is_error);
        self.emit(NewTrajectoryEventInput {
            v: TRAJECTORY_SCHEMA_VERSION,
            session_id: session_id.to_string(),
            project_id: project_id.to_string(),
            kind: "tool_result".to_string(),
            actor: "reflex".to_string(),
            provider_id: Some("reflex".to_string()),
            model_id: None,
            model_tier: None,
            credential_kind: None,
            payload_json: json!({
                "mode": "reflex",
                "runId": run_id,
                "reflexId": reflex_id,
                "callId": call_id,
                "name": tool_name,
                "result": result_summary,
            })
            .to_string(),
            created_at_ms: None,
        });
        if let Some(status) = edit_outcome {
            self.emit(NewTrajectoryEventInput {
                v: TRAJECTORY_SCHEMA_VERSION,
                session_id: session_id.to_string(),
                project_id: project_id.to_string(),
                kind: "edit_outcome".to_string(),
                actor: "reflex".to_string(),
                provider_id: Some("reflex".to_string()),
                model_id: None,
                model_tier: None,
                credential_kind: None,
                payload_json: json!({
                    "mode": "reflex",
                    "runId": run_id,
                    "reflexId": reflex_id,
                    "callId": call_id,
                    "status": status.as_str(),
                })
                .to_string(),
                created_at_ms: None,
            });
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn record_reflex_heal(
        &self,
        session_id: &str,
        project_id: &str,
        run_id: &str,
        reflex_id: &str,
        step_id: &str,
        tool_name: &str,
        succeeded: bool,
        failure_reason: &str,
        heal_reason: &str,
        tokens_used: u32,
    ) {
        if !self.is_enabled() {
            return;
        }
        let (capped_failure, _) = truncate_chars(failure_reason, MAX_ERROR_SUMMARY_CHARS);
        let (capped_reason, _) = truncate_chars(heal_reason, MAX_ERROR_SUMMARY_CHARS);
        self.emit(NewTrajectoryEventInput {
            v: TRAJECTORY_SCHEMA_VERSION,
            session_id: session_id.to_string(),
            project_id: project_id.to_string(),
            kind: "reflex_heal".to_string(),
            actor: "reflex".to_string(),
            provider_id: Some("reflex".to_string()),
            model_id: None,
            model_tier: None,
            credential_kind: None,
            payload_json: json!({
                "mode": "reflex",
                "runId": run_id,
                "reflexId": reflex_id,
                "stepId": step_id,
                "toolName": tool_name,
                "succeeded": succeeded,
                "failureReason": capped_failure,
                "healReason": capped_reason,
                "tokensUsed": tokens_used,
            })
            .to_string(),
            created_at_ms: None,
        });
    }

    #[allow(clippy::too_many_arguments)]
    pub fn record_reflex_done(
        &self,
        session_id: &str,
        project_id: &str,
        run_id: &str,
        reflex_id: &str,
        status: &str,
        isolation: &str,
        healed_steps: u32,
        total_tokens: u32,
        total_duration_ms: u64,
    ) {
        if !self.is_enabled() {
            return;
        }
        self.emit(NewTrajectoryEventInput {
            v: TRAJECTORY_SCHEMA_VERSION,
            session_id: session_id.to_string(),
            project_id: project_id.to_string(),
            kind: "done".to_string(),
            actor: "reflex".to_string(),
            provider_id: Some("reflex".to_string()),
            model_id: None,
            model_tier: None,
            credential_kind: None,
            payload_json: json!({
                "mode": "reflex",
                "runId": run_id,
                "reflexId": reflex_id,
                "reason": status,
                "isolation": isolation,
                "healedSteps": healed_steps,
                "totalTokens": total_tokens,
                "totalDurationMs": total_duration_ms,
            })
            .to_string(),
            created_at_ms: None,
        });
        self.trigger_flush();
    }
}

fn load_config_from_db(db: &Database) -> TrajectoryConfig {
    db.get_setting(TRAJECTORY_CONFIG_SETTING_KEY)
        .ok()
        .flatten()
        .and_then(|val| serde_json::from_value::<TrajectoryConfig>(val).ok())
        .map(TrajectoryConfig::normalized)
        .unwrap_or_default()
}

async fn flush_batch(db: &Database, batch: &mut Vec<NewTrajectoryEventInput>) {
    if batch.is_empty() {
        return;
    }
    let to_write = std::mem::take(batch);
    let db_clone = db.clone();
    let res = tokio::task::spawn_blocking(move || {
        match db_clone.insert_trajectory_events_batch(&to_write) {
            Ok(_) => Ok(()),
            Err(err) if to_write.len() > 1 => {
                for event in &to_write {
                    if let Err(single_err) =
                        db_clone.insert_trajectory_events_batch(std::slice::from_ref(event))
                    {
                        eprintln!("[seri:trajectory] batch fallback insert failed: {single_err}");
                    }
                }
                Err(err)
            }
            Err(err) => Err(err),
        }
    })
    .await;

    match res {
        Ok(Ok(())) => {}
        Ok(Err(err)) => eprintln!("[seri:trajectory] batch insert failed: {err}"),
        Err(join_err) => eprintln!("[seri:trajectory] batch writer panicked: {join_err}"),
    }
}

async fn run_background_prune(
    db: &Database,
    now_ms_val: i64,
    retention_days: u32,
    keep_session_id: Option<String>,
) {
    let cutoff = now_ms_val.saturating_sub(i64::from(retention_days) * MS_PER_DAY);
    let db_clone = db.clone();
    let res = tokio::task::spawn_blocking(move || {
        db_clone.prune_trajectory_events(cutoff, keep_session_id.as_deref())
    })
    .await;
    match res {
        Ok(Ok(_)) => {}
        Ok(Err(err)) => eprintln!("[seri:trajectory] background prune failed: {err}"),
        Err(join_err) => eprintln!("[seri:trajectory] background prune panicked: {join_err}"),
    }
}

async fn handle_writer_command(
    db: &Database,
    cmd: WriterCommand,
    rx: &mut mpsc::Receiver<WriterCommand>,
    batch: &mut Vec<NewTrajectoryEventInput>,
    timer_armed: &mut bool,
    flush_sleep: &mut std::pin::Pin<&mut tokio::time::Sleep>,
) -> bool {
    let mut current = Some(cmd);
    while let Some(next_cmd) = current.take() {
        match next_cmd {
            WriterCommand::Event(ev) => {
                batch.push(*ev);
                while batch.len() < TRAJECTORY_BATCH_MAX_EVENTS {
                    match rx.try_recv() {
                        Ok(WriterCommand::Event(extra)) => batch.push(*extra),
                        Ok(control) => {
                            current = Some(control);
                            break;
                        }
                        Err(_) => break,
                    }
                }
                if batch.len() >= TRAJECTORY_BATCH_MAX_EVENTS {
                    *timer_armed = false;
                    flush_batch(db, batch).await;
                } else if !*timer_armed && !batch.is_empty() && current.is_none() {
                    flush_sleep
                        .as_mut()
                        .reset(tokio::time::Instant::now() + TRAJECTORY_BATCH_FLUSH_INTERVAL);
                    *timer_armed = true;
                }
            }
            WriterCommand::TriggerFlush => {
                *timer_armed = false;
                flush_batch(db, batch).await;
            }
            WriterCommand::Flush(ack) => {
                *timer_armed = false;
                flush_batch(db, batch).await;
                let _ = ack.send(());
            }
            WriterCommand::FlushSync(ack) => {
                *timer_armed = false;
                flush_batch(db, batch).await;
                let _ = ack.send(());
            }
            WriterCommand::Prune {
                now_ms: prune_now_ms,
                retention_days,
                keep_session_id,
            } => {
                *timer_armed = false;
                flush_batch(db, batch).await;
                run_background_prune(db, prune_now_ms, retention_days, keep_session_id).await;
            }
            WriterCommand::Shutdown(ack) => {
                *timer_armed = false;
                let mut pending_acks = vec![ack];
                let mut pending_sync_acks = Vec::new();
                while let Ok(rem) = rx.try_recv() {
                    match rem {
                        WriterCommand::Event(ev) => {
                            batch.push(*ev);
                            if batch.len() >= TRAJECTORY_BATCH_MAX_EVENTS {
                                flush_batch(db, batch).await;
                            }
                        }
                        WriterCommand::Flush(a) | WriterCommand::Shutdown(a) => {
                            pending_acks.push(a);
                        }
                        WriterCommand::FlushSync(a) => {
                            pending_sync_acks.push(a);
                        }
                        WriterCommand::TriggerFlush | WriterCommand::Prune { .. } => {}
                    }
                }
                flush_batch(db, batch).await;
                for a in pending_acks {
                    let _ = a.send(());
                }
                for a in pending_sync_acks {
                    let _ = a.send(());
                }
                return true;
            }
        }
    }
    false
}

async fn run_trajectory_writer(db: Database, mut rx: mpsc::Receiver<WriterCommand>) {
    let mut batch: Vec<NewTrajectoryEventInput> = Vec::with_capacity(TRAJECTORY_BATCH_MAX_EVENTS);
    let flush_sleep = tokio::time::sleep(TRAJECTORY_BATCH_FLUSH_INTERVAL);
    tokio::pin!(flush_sleep);
    let mut timer_armed = false;

    loop {
        tokio::select! {
            maybe_cmd = rx.recv() => {
                let Some(cmd) = maybe_cmd else {
                    flush_batch(&db, &mut batch).await;
                    break;
                };
                if handle_writer_command(
                    &db,
                    cmd,
                    &mut rx,
                    &mut batch,
                    &mut timer_armed,
                    &mut flush_sleep,
                )
                .await
                {
                    break;
                }
            }
            () = &mut flush_sleep, if timer_armed => {
                timer_armed = false;
                flush_batch(&db, &mut batch).await;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use seri_storage::models::{CreateProjectInput, CreateSessionInput};

    fn test_meta(session_id: &str, project_id: &str) -> TrajectoryTurnMeta {
        TrajectoryTurnMeta {
            session_id: session_id.to_string(),
            project_id: project_id.to_string(),
            provider_id: "openrouter".to_string(),
            model_id: "anthropic/claude-opus-4-6".to_string(),
            model_tier: ModelTier::Frontier,
            credential_kind: CredentialKind::ApiKey,
            mode: Some("chat".to_string()),
        }
    }

    #[test]
    fn summarize_elides_file_bodies_and_classifies_edit_errors() {
        let huge = "x".repeat(50_000);
        let write_args = json!({ "path": "src/main.rs", "content": huge }).to_string();
        let summarized_write = summarize_tool_args("write_file", &write_args);
        assert_eq!(summarized_write["path"], "src/main.rs");
        assert_eq!(summarized_write["contentBytes"], 50_000);
        assert!(!summarized_write.to_string().contains("xxxx"));

        let edit_args = json!({
            "path": "src/lib.rs",
            "old_string": "a".repeat(2_000),
            "new_string": "b".repeat(3_000),
        })
        .to_string();
        let summarized_edit = summarize_tool_args("edit", &edit_args);
        assert_eq!(summarized_edit["oldBytes"], 2_000);
        assert_eq!(summarized_edit["newBytes"], 3_000);
        assert!(!summarized_edit.to_string().contains("aaaa"));

        let (read_summary, edit_status) = summarize_tool_result("read_file", &huge, false);
        assert_eq!(read_summary["bytes"], 50_000);
        assert!(edit_status.is_none());
        assert!(!read_summary.to_string().contains("xxxx"));

        assert_eq!(
            classify_edit_error("old_string not found in file; closest match at line 12"),
            EditOutcomeStatus::NearMiss
        );
        assert_eq!(
            classify_edit_error("edit is ambiguous: matched 3 occurrences"),
            EditOutcomeStatus::Ambiguous
        );
        assert_eq!(
            classify_edit_error("No such file or directory"),
            EditOutcomeStatus::NotFound
        );
    }

    #[test]
    fn recorder_tracks_model_tier_skips_deltas_and_respects_disabled_flag() {
        let db = Database::open_in_memory().unwrap();
        let project = db
            .create_project(CreateProjectInput {
                name: "Test".to_string(),
                roots: Vec::new(),
            })
            .unwrap();
        let session = db
            .create_session(CreateSessionInput {
                project_id: project.id.clone(),
                title: Some("Session".to_string()),
            })
            .unwrap();

        let recorder = TrajectoryRecorder::new(db.clone());
        let meta = test_meta(&session.id, &project.id);

        recorder.record_turn_start(&meta, false, Some("high"), "standard");
        recorder.record_turn_event(
            &meta,
            &TurnEvent::TextDelta {
                text: "streaming text".to_string(),
            },
        );
        recorder.record_turn_event(
            &meta,
            &TurnEvent::ToolCall {
                call_id: "c1".to_string(),
                name: "edit".to_string(),
                arguments_json: json!({
                    "path": "a.rs",
                    "old_string": "old",
                    "new_string": "new"
                })
                .to_string(),
            },
        );
        recorder.record_turn_event(
            &meta,
            &TurnEvent::ToolResult {
                call_id: "c1".to_string(),
                name: "edit".to_string(),
                output_preview: "old_string not found in a.rs".to_string(),
                is_error: true,
            },
        );
        recorder.record_turn_event(
            &meta,
            &TurnEvent::Done {
                reason: DoneReason::NoToolCall,
                total_usage: TokenUsage {
                    input_tokens: 100,
                    output_tokens: 25,
                    cache_read_tokens: 0,
                    cache_write_tokens: 0,
                },
                total_cost: CostReport {
                    amount_usd: Some(0.003),
                    status: CostStatus::Actual,
                    source: "openrouter".to_string(),
                },
            },
        );
        recorder.record_checkpoint(&session.id, &project.id, "undo", Some("cp-1"), 2);

        let events = db.list_trajectory_events(&session.id).unwrap();
        let kinds: Vec<&str> = events.iter().map(|e| e.kind.as_str()).collect();
        assert_eq!(
            kinds,
            vec![
                "turn_start",
                "tool_call",
                "tool_result",
                "edit_outcome",
                "done",
                "checkpoint",
            ]
        );
        assert_eq!(events[0].model_tier.as_deref(), Some("frontier"));
        let edit_payload: Value = serde_json::from_str(&events[3].payload_json).unwrap();
        assert_eq!(edit_payload["status"], "near-miss");

        recorder
            .set_config(TrajectoryConfig {
                enabled: false,
                retention_days: 14,
            })
            .unwrap();
        recorder.record_checkpoint(&session.id, &project.id, "restore", Some("cp-2"), 1);
        assert_eq!(
            db.list_trajectory_events(&session.id).unwrap().len(),
            6,
            "disabled recorder must not append events"
        );
    }

    #[tokio::test]
    async fn async_batch_writer_flushes_deterministically_on_done_flush_and_shutdown() {
        let db = Database::open_in_memory().unwrap();
        let project = db
            .create_project(CreateProjectInput {
                name: "AsyncProj".to_string(),
                roots: Vec::new(),
            })
            .unwrap();
        let session = db
            .create_session(CreateSessionInput {
                project_id: project.id.clone(),
                title: Some("AsyncSession".to_string()),
            })
            .unwrap();

        let recorder = TrajectoryRecorder::new(db.clone());
        let meta = test_meta(&session.id, &project.id);

        recorder.record_turn_start(&meta, false, Some("medium"), "standard");
        for i in 0..500 {
            recorder.record_turn_event(
                &meta,
                &TurnEvent::TextDelta {
                    text: format!("chunk-{i}"),
                },
            );
            recorder.record_turn_event(
                &meta,
                &TurnEvent::ReasoningDelta {
                    text: format!("thought-{i}"),
                },
            );
        }
        let secret = "sk-ant-api03-1234567890abcdefghijklmnopqrstuvwxyzABCD";
        recorder.record_turn_event(
            &meta,
            &TurnEvent::ToolCall {
                call_id: "call-1".to_string(),
                name: "shell".to_string(),
                arguments_json: json!({ "command": format!("echo {secret}") }).to_string(),
            },
        );
        recorder.record_turn_event(
            &meta,
            &TurnEvent::ToolResult {
                call_id: "call-1".to_string(),
                name: "shell".to_string(),
                output_preview: "ok".to_string(),
                is_error: false,
            },
        );
        recorder.record_turn_event(
            &meta,
            &TurnEvent::Usage {
                usage: TokenUsage {
                    input_tokens: 40,
                    output_tokens: 10,
                    cache_read_tokens: 0,
                    cache_write_tokens: 0,
                },
                cost: CostReport {
                    amount_usd: Some(0.001),
                    status: CostStatus::Actual,
                    source: "openrouter".to_string(),
                },
                served_provider: "openrouter".to_string(),
                latency_ms: 120,
            },
        );
        recorder.record_turn_event(
            &meta,
            &TurnEvent::Done {
                reason: DoneReason::NoToolCall,
                total_usage: TokenUsage {
                    input_tokens: 40,
                    output_tokens: 10,
                    cache_read_tokens: 0,
                    cache_write_tokens: 0,
                },
                total_cost: CostReport {
                    amount_usd: Some(0.001),
                    status: CostStatus::Actual,
                    source: "openrouter".to_string(),
                },
            },
        );

        recorder.flush().await;

        let events = db.list_trajectory_events(&session.id).unwrap();
        let kinds: Vec<&str> = events.iter().map(|e| e.kind.as_str()).collect();
        assert_eq!(
            kinds,
            vec!["turn_start", "tool_call", "tool_result", "usage", "done"]
        );
        assert_eq!(
            events.iter().map(|e| e.seq).collect::<Vec<_>>(),
            vec![1, 2, 3, 4, 5]
        );
        assert!(
            !events[1].payload_json.contains(secret),
            "async batch writer must redact secrets off-lock"
        );

        // Queue trailing error + checkpoint events right before shutdown and verify zero loss.
        recorder.record_turn_event(
            &meta,
            &TurnEvent::Error {
                message: "simulated tail error".to_string(),
            },
        );
        recorder.record_checkpoint(&session.id, &project.id, "undo", Some("cp-9"), 1);
        recorder.shutdown().await;

        let final_events = db.list_trajectory_events(&session.id).unwrap();
        let final_kinds: Vec<&str> = final_events.iter().map(|e| e.kind.as_str()).collect();
        assert_eq!(
            final_kinds,
            vec![
                "turn_start",
                "tool_call",
                "tool_result",
                "usage",
                "done",
                "error",
                "checkpoint",
            ]
        );
    }

    #[tokio::test]
    async fn turn_start_defers_prune_until_periodic_cadence() {
        let db = Database::open_in_memory().unwrap();
        let project = db
            .create_project(CreateProjectInput {
                name: "PruneProj".to_string(),
                roots: Vec::new(),
            })
            .unwrap();
        let old_session = db
            .create_session(CreateSessionInput {
                project_id: project.id.clone(),
                title: Some("Old".to_string()),
            })
            .unwrap();
        let active_session = db
            .create_session(CreateSessionInput {
                project_id: project.id.clone(),
                title: Some("Active".to_string()),
            })
            .unwrap();

        // Seed an expired event from 90 days ago.
        db.insert_trajectory_event(NewTrajectoryEventInput {
            v: TRAJECTORY_SCHEMA_VERSION,
            session_id: old_session.id.clone(),
            project_id: project.id.clone(),
            kind: "turn_start".to_string(),
            actor: "parent".to_string(),
            provider_id: None,
            model_id: None,
            model_tier: None,
            credential_kind: None,
            payload_json: "{}".to_string(),
            created_at_ms: Some(1_000),
        })
        .unwrap();

        let recorder = TrajectoryRecorder::new(db.clone());
        let meta = test_meta(&active_session.id, &project.id);

        // Turn 1 must NOT run a synchronous prune.
        recorder.record_turn_start(&meta, false, None, "standard");
        recorder.flush().await;
        assert_eq!(
            db.list_trajectory_events(&old_session.id).unwrap().len(),
            1,
            "first turn should not stall on a full-table prune"
        );

        // Reaching PRUNE_TURN_CADENCE schedules an async background prune.
        for _ in 1..PRUNE_TURN_CADENCE {
            recorder.record_turn_start(&meta, false, None, "standard");
        }
        recorder.flush().await;
        assert!(
            db.list_trajectory_events(&old_session.id)
                .unwrap()
                .is_empty(),
            "periodic cadence should prune expired trajectory sessions in background"
        );
        assert_eq!(
            db.list_trajectory_events(&active_session.id).unwrap().len(),
            PRUNE_TURN_CADENCE as usize
        );

        recorder.shutdown().await;
    }

    #[tokio::test]
    async fn trajectory_recorder_tags_modes_across_acp_arena_persistent_swarm_and_reflex() {
        let db = Database::open_in_memory().unwrap();
        let project = db
            .create_project(CreateProjectInput {
                name: "ModesTrajProj".to_string(),
                roots: Vec::new(),
            })
            .unwrap();
        let session = db
            .create_session(CreateSessionInput {
                project_id: project.id.clone(),
                title: Some("All Modes".to_string()),
            })
            .unwrap();

        let recorder = TrajectoryRecorder::new(db.clone());
        for mode in ["acp", "arena", "persistent", "swarm"] {
            let meta = test_meta(&session.id, &project.id).with_mode(mode);
            recorder.record_turn_start(&meta, false, None, "standard");
            recorder.record_turn_event(
                &meta,
                &TurnEvent::ToolCall {
                    call_id: format!("c-{mode}"),
                    name: "read_file".to_string(),
                    arguments_json: r#"{"path":"README.md"}"#.to_string(),
                },
            );
            recorder.record_turn_event(
                &meta,
                &TurnEvent::Done {
                    reason: DoneReason::NoToolCall,
                    total_usage: TokenUsage {
                        input_tokens: 100,
                        output_tokens: 50,
                        ..Default::default()
                    },
                    total_cost: CostReport {
                        amount_usd: None,
                        status: CostStatus::Unknown,
                        source: "test".to_string(),
                    },
                },
            );
        }

        recorder.record_reflex_start(
            &session.id,
            &project.id,
            "run-1",
            "rx-1",
            "Check",
            "overlay-cow",
            1,
        );
        recorder.record_reflex_step(
            &session.id,
            &project.id,
            "run-1",
            "rx-1",
            "step-1",
            "shell",
            r#"{"command":"echo ghp_1234567890abcdefghijklmnopWXYZ"}"#,
            "ok",
            false,
        );
        recorder.record_reflex_heal(
            &session.id,
            &project.id,
            "run-1",
            "rx-1",
            "step-1",
            "shell",
            true,
            "bad flag",
            "fixed flag",
            42,
        );
        recorder.record_reflex_done(
            &session.id,
            &project.id,
            "run-1",
            "rx-1",
            "healed",
            "overlay-cow",
            1,
            42,
            120,
        );
        recorder.flush().await;

        let events = db.list_trajectory_events(&session.id).unwrap();
        for mode in ["acp", "arena", "persistent", "swarm", "reflex"] {
            let needle = format!("\"mode\":\"{mode}\"");
            assert!(
                events
                    .iter()
                    .any(|e| e.kind == "turn_start" && e.payload_json.contains(&needle)),
                "missing turn_start for mode {mode}"
            );
            assert!(
                events
                    .iter()
                    .any(|e| e.kind == "done" && e.payload_json.contains(&needle)),
                "missing done for mode {mode}"
            );
        }
        assert!(events
            .iter()
            .any(|e| e.kind == "reflex_heal" && e.payload_json.contains("\"mode\":\"reflex\"")));
        assert!(
            events
                .iter()
                .all(|e| !e.payload_json.contains("ghp_1234567890")),
            "secrets must be redacted in reflex trajectory events"
        );
        recorder.shutdown().await;
    }
}
