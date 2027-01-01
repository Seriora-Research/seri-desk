use std::collections::{HashMap, HashSet};
use std::future::Future;
use std::path::PathBuf;
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex as StdMutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use seri_core::persistent::{
    apply_audit_to_ledger, build_persistent_cycle_overlay, check_persistent_budget,
    evaluate_stagnation, format_duration_compact, parse_self_audit_response, CycleProgressMetrics,
    PersistentAuditDecision, PersistentClockSnapshot, DEFAULT_PERSISTENT_DEADLINE_SECS,
    DEFAULT_PERSISTENT_MAX_CYCLES, MAX_PERSISTENT_CYCLES, MAX_PERSISTENT_DEADLINE_SECS,
    MIN_PERSISTENT_DEADLINE_SECS, PERSISTENT_SELF_AUDIT_SYSTEM_PROMPT,
};
use seri_core::{
    build_stable_tier, build_system_prompt, build_volatile_tier, current_local_date,
    current_local_timezone_offset, detect_git_branch, run_ephemeral_loop, AcpPromptBlock,
    AcpSessionNewParams, AcpSessionUpdate, ConversationArchive, DoneReason, IsolationLevel,
    ModeLaneState, ModeLaneStatus, ModeProgressEvent, PromptMode, PromptTiers,
    ProviderModelStreamer, ProviderSummaryGenerator, RuntimePromptContext, SummaryGenerator,
    SummaryRequest, TrajectoryTurnMeta, TurnConfig, TurnContext, TurnEvent,
    DEFAULT_ACP_REQUEST_TIMEOUT,
};
use seri_extensions::load_sanitized_agents_md;
use seri_providers::{
    classify_model_tier, ChatMessage, ContentPart, CostReport, CostStatus, CredentialKind,
    MessageRole, StallConfig, StreamRequest, TokenUsage, TurnExecutionOptions,
};
use seri_storage::models::{
    CreatePersistentRunInput, PersistentAuditVerdict, PersistentCycleRecord, PersistentRunRecord,
    PersistentRunStatus, RecordPersistentCycleInput, UpdatePersistentRunPatch, WorkingLedger,
};
use seri_tools::{
    capture_directory_changes_into_overlay, FileDiff, LspSeverity, ToolSuite, VerifySlot,
    VerifySlotOutcome, WorkspaceOverlay,
};
use specta_typescript::Number;
use tauri::AppHandle;
use tokio_util::sync::CancellationToken;

use crate::acp::{format_acp_error, AcpSessionEvent, ExternalRuntimeHub};
use crate::chat::resolve_turn_target;
use crate::desktop::notify_if_unfocused;
use crate::mode_runner::{
    append_mode_session_message, emit_mode_progress, ensure_overlay_contained, evict_lru_inactive,
    extract_last_assistant_text, format_acp_activity, format_rel_display, format_tool_activity,
    is_acp_provider_id, is_readonly_acp_request, is_safe_isolated_acp_request,
    mode_permission_policy, mode_tool_definitions, next_lru_seq, post_tool_status_phrase,
    run_acp_single_prompt, run_codex_mode_turn, select_acp_permission_outcome, summarize_diffs,
    sync_workspace_into_slot, tool_may_mutate_overlay, truncate_chars, ArenaContenderSpec,
};
use crate::permissions::resolve_effective_policy;
use crate::state::AppState;

pub const PERSISTENT_DEFAULTS_SETTING_KEY: &str = "persistent.defaults";
const PERSISTENT_CYCLE_MAX_ITERATIONS: u32 = 24;
const PERSISTENT_DEFAULT_VERIFY_TIMEOUT_SECS: u64 = 120;
const PERSISTENT_ACP_CYCLE_TIMEOUT: Duration = Duration::from_secs(10 * 60);
const PERSISTENT_INTER_CYCLE_REST_MS: u64 = 150;
const PERSISTENT_LSP_DIAGNOSTIC_WAIT_MS: u64 = 600;
const PERSISTENT_MAX_LSP_OVERLAY_FILES: usize = 6;
const PERSISTENT_MAX_STORED_OVERLAYS: usize = 12;
const PERSISTENT_TRANSIENT_BACKOFF_SECS: &[u64] = &[15, 30, 60, 120];

fn is_transient_cycle_error(err: &str) -> bool {
    let lower = err.to_ascii_lowercase();
    const PATTERNS: &[&str] = &[
        "429",
        "too many requests",
        "rate limit",
        "rate_limit",
        "502",
        "503",
        "504",
        "529",
        "overloaded",
        "service unavailable",
        "bad gateway",
        "gateway timeout",
        "connection reset",
        "connection refused",
        "timed out",
        "timeout",
        "stream stalled",
        "dns error",
        "broken pipe",
        "unexpected eof",
        "network error",
    ];
    PATTERNS.iter().any(|p| lower.contains(p))
}

fn default_true() -> bool {
    true
}

fn default_deadline_secs() -> u64 {
    DEFAULT_PERSISTENT_DEADLINE_SECS
}

fn default_max_cycles() -> u32 {
    DEFAULT_PERSISTENT_MAX_CYCLES
}

fn default_isolation() -> IsolationLevel {
    IsolationLevel::OverlayCow
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct PersistentDefaultsConfig {
    #[serde(default)]
    pub model: Option<ArenaContenderSpec>,
    #[serde(default = "default_deadline_secs")]
    #[specta(type = Number)]
    pub deadline_secs: u64,
    #[serde(default = "default_max_cycles")]
    pub max_cycles: u32,
    #[serde(default)]
    #[specta(type = Option<Number>)]
    pub token_budget: Option<u64>,
    #[serde(default)]
    pub cost_budget_usd: Option<f64>,
    #[serde(default = "default_isolation")]
    pub isolation: IsolationLevel,
    #[serde(default)]
    pub default_verify_command: Option<String>,
    #[serde(default = "default_true")]
    pub enable_self_audit: bool,
}

impl Default for PersistentDefaultsConfig {
    fn default() -> Self {
        Self {
            model: None,
            deadline_secs: DEFAULT_PERSISTENT_DEADLINE_SECS,
            max_cycles: DEFAULT_PERSISTENT_MAX_CYCLES,
            token_budget: None,
            cost_budget_usd: None,
            isolation: IsolationLevel::OverlayCow,
            default_verify_command: None,
            enable_self_audit: true,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct StartPersistentRunInput {
    pub project_id: String,
    pub session_id: String,
    pub goal: String,
    #[serde(default)]
    pub done_criteria: Vec<String>,
    pub isolation: IsolationLevel,
    pub model: ArenaContenderSpec,
    pub verify_command: Option<String>,
    #[specta(type = Option<Number>)]
    pub deadline_secs: Option<u64>,
    pub max_cycles: Option<u32>,
    #[specta(type = Option<Number>)]
    pub token_budget: Option<u64>,
    pub cost_budget_usd: Option<f64>,
    pub enable_self_audit: Option<bool>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct PersistentRunView {
    pub run_id: String,
    pub project_id: String,
    pub session_id: String,
    pub goal: String,
    pub done_criteria: Vec<String>,
    pub status: PersistentRunStatus,
    pub isolation: IsolationLevel,
    pub model_provider: String,
    pub model_id: String,
    pub model_label: String,
    pub credential_kind: CredentialKind,
    pub credential_id: Option<String>,
    pub verify_command: Option<String>,
    #[specta(type = Number)]
    pub deadline_secs: u64,
    pub max_cycles: u32,
    #[specta(type = Option<Number>)]
    pub token_budget: Option<u64>,
    pub cost_budget_usd: Option<f64>,
    pub current_cycle: u32,
    #[specta(type = Number)]
    pub total_input_tokens: u64,
    #[specta(type = Number)]
    pub total_output_tokens: u64,
    pub total_cost_usd: Option<f64>,
    pub stagnation_count: u32,
    pub working_ledger: WorkingLedger,
    pub pending_steer_note: Option<String>,
    pub applied: bool,
    #[specta(type = Number)]
    pub started_at_ms: i64,
    #[specta(type = Number)]
    pub elapsed_active_ms: u64,
    #[specta(type = Option<Number>)]
    pub finished_at_ms: Option<i64>,
    pub error: Option<String>,
    pub cycles: Vec<PersistentCycleRecord>,
    pub diffs: Vec<FileDiff>,
    pub files_touched: u32,
    pub added_lines: u32,
    pub removed_lines: u32,
    pub can_resume: bool,
    pub can_apply: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct ApplyPersistentOutcome {
    pub run: PersistentRunView,
    pub applied_files: Vec<String>,
}

#[derive(Debug, Clone)]
pub struct PersistentRunControl {
    pub cancel: CancellationToken,
    pub pause_requested: Arc<AtomicBool>,
}

#[derive(Debug, Clone)]
pub struct StoredPersistentOverlay {
    pub workspace_roots: Vec<PathBuf>,
    pub overlay: Arc<WorkspaceOverlay>,
    pub model_spec: ArenaContenderSpec,
    pub enable_self_audit: bool,
    pub verify_slot: Arc<VerifySlot>,
    pub last_accessed_seq: u64,
}

#[derive(Debug, Clone)]
struct CycleTurnOutput {
    final_text: String,
    input_tokens: u64,
    output_tokens: u64,
    cost_usd: Option<f64>,
}

type CycleFuture<'a> = Pin<Box<dyn Future<Output = Result<CycleTurnOutput, String>> + Send + 'a>>;
type AuditFuture<'a> =
    Pin<Box<dyn Future<Output = Result<PersistentAuditDecision, String>> + Send + 'a>>;

trait PersistentCycleRunner: Send + Sync {
    #[allow(clippy::too_many_arguments)]
    fn run_cycle<'a>(
        &'a self,
        state: &'a AppState,
        run: &'a PersistentRunRecord,
        cycle_index: u32,
        cycle_overlay_prompt: String,
        spec: &'a ArenaContenderSpec,
        isolation: IsolationLevel,
        workspace_roots: &'a [PathBuf],
        overlay: Arc<WorkspaceOverlay>,
        cancel: CancellationToken,
    ) -> CycleFuture<'a>;
}

trait PersistentSelfAuditor: Send + Sync {
    fn audit<'a>(
        &'a self,
        state: &'a AppState,
        run_id: &'a str,
        spec: &'a ArenaContenderSpec,
        audit_prompt: String,
        cancel: CancellationToken,
    ) -> AuditFuture<'a>;
}

struct ProviderPersistentCycleRunner;

impl PersistentCycleRunner for ProviderPersistentCycleRunner {
    fn run_cycle<'a>(
        &'a self,
        state: &'a AppState,
        run: &'a PersistentRunRecord,
        cycle_index: u32,
        cycle_overlay_prompt: String,
        spec: &'a ArenaContenderSpec,
        isolation: IsolationLevel,
        workspace_roots: &'a [PathBuf],
        overlay: Arc<WorkspaceOverlay>,
        cancel: CancellationToken,
    ) -> CycleFuture<'a> {
        Box::pin(async move {
            if is_acp_provider_id(&spec.provider_id) {
                return run_acp_persistent_cycle(
                    state,
                    run,
                    cycle_index,
                    &cycle_overlay_prompt,
                    spec,
                    isolation,
                    workspace_roots,
                    overlay,
                    cancel,
                )
                .await;
            }
            run_http_persistent_cycle(
                state,
                run,
                cycle_index,
                &cycle_overlay_prompt,
                spec,
                isolation,
                workspace_roots,
                overlay,
                cancel,
            )
            .await
        })
    }
}

struct ProviderPersistentSelfAuditor;

impl PersistentSelfAuditor for ProviderPersistentSelfAuditor {
    fn audit<'a>(
        &'a self,
        state: &'a AppState,
        run_id: &'a str,
        spec: &'a ArenaContenderSpec,
        audit_prompt: String,
        cancel: CancellationToken,
    ) -> AuditFuture<'a> {
        Box::pin(async move {
            if is_acp_provider_id(&spec.provider_id) {
                let raw = run_acp_single_prompt(
                    state,
                    &spec.provider_id,
                    spec.credential_id.as_deref(),
                    &spec.model_id,
                    &format!(
                        "{PERSISTENT_SELF_AUDIT_SYSTEM_PROMPT}\n\nIMPORTANT: Do NOT call any tools and do NOT read or write files. Output ONLY the strict JSON object.\n\n{audit_prompt}"
                    ),
                    cancel,
                )
                .await?;
                return parse_self_audit_response(&raw);
            }

            let execution = TurnExecutionOptions::default();
            let target = resolve_turn_target(
                state,
                &format!("persistent-audit-{run_id}"),
                &spec.provider_id,
                &spec.model_id,
                spec.credential_kind,
                spec.credential_id.as_deref(),
                &execution,
                &cancel,
            )
            .await?;

            let base_request = StreamRequest {
                provider_id: target.provider_id.clone(),
                model_id: target.model_id.clone(),
                credential_kind: target.credential_kind,
                base_url: target.base_url.clone(),
                api_key: target.api_key.clone(),
                extra_headers: target.extra_headers.clone(),
                system_prompt: None,
                messages: Vec::new(),
                tools: Vec::new(),
                max_output_tokens: Some(1_024),
                temperature: Some(0.1),
                seed: None,
                reasoning_effort: None,
                capabilities: target.capabilities.clone(),
                reasoning_support: target.reasoning_support.clone(),
                openrouter: target.openrouter.clone(),
                service_tier: target.service_tier.clone(),
                ollama_num_ctx: target.ollama_num_ctx,
                openrouter_sort: target.openrouter_sort.clone(),
                stall: StallConfig::default(),
            };
            let summarizer = ProviderSummaryGenerator::new(
                state.provider_client.clone(),
                target.adapter,
                base_request,
            );
            let reply = summarizer
                .generate(
                    SummaryRequest {
                        system_prompt: PERSISTENT_SELF_AUDIT_SYSTEM_PROMPT.to_string(),
                        user_prompt: audit_prompt,
                    },
                    cancel,
                )
                .await
                .map_err(|err| err.to_string())?;
            parse_self_audit_response(&reply.text)
        })
    }
}

fn persistent_defaults_setting_key(project_id: Option<&str>) -> String {
    match project_id.map(str::trim).filter(|s| !s.is_empty()) {
        Some(pid) => format!("{PERSISTENT_DEFAULTS_SETTING_KEY}.{pid}"),
        None => PERSISTENT_DEFAULTS_SETTING_KEY.to_string(),
    }
}

pub fn get_persistent_defaults_impl(
    state: &AppState,
    project_id: Option<&str>,
) -> Result<PersistentDefaultsConfig, String> {
    if let Some(pid) = project_id.map(str::trim).filter(|s| !s.is_empty()) {
        let key = persistent_defaults_setting_key(Some(pid));
        if let Some(value) = state.db.get_setting(&key).map_err(|e| e.to_string())? {
            if let Ok(cfg) = serde_json::from_value::<PersistentDefaultsConfig>(value) {
                return Ok(normalize_defaults(cfg));
            }
        }
    }
    if let Some(value) = state
        .db
        .get_setting(PERSISTENT_DEFAULTS_SETTING_KEY)
        .map_err(|e| e.to_string())?
    {
        if let Ok(cfg) = serde_json::from_value::<PersistentDefaultsConfig>(value) {
            return Ok(normalize_defaults(cfg));
        }
    }
    Ok(PersistentDefaultsConfig::default())
}

pub fn save_persistent_defaults_impl(
    state: &AppState,
    project_id: Option<&str>,
    config: PersistentDefaultsConfig,
) -> Result<PersistentDefaultsConfig, String> {
    let normalized = normalize_defaults(config);
    let value = serde_json::to_value(&normalized).map_err(|e| e.to_string())?;
    let key = persistent_defaults_setting_key(project_id);
    state
        .db
        .set_setting(&key, &value)
        .map_err(|e| e.to_string())?;
    if project_id.is_some() {
        let _ = state
            .db
            .set_setting(PERSISTENT_DEFAULTS_SETTING_KEY, &value);
    }
    Ok(normalized)
}

fn normalize_defaults(mut cfg: PersistentDefaultsConfig) -> PersistentDefaultsConfig {
    cfg.deadline_secs = cfg
        .deadline_secs
        .clamp(MIN_PERSISTENT_DEADLINE_SECS, MAX_PERSISTENT_DEADLINE_SECS);
    cfg.max_cycles = cfg.max_cycles.clamp(1, MAX_PERSISTENT_CYCLES);
    cfg.token_budget = cfg.token_budget.filter(|v| *v > 0);
    cfg.cost_budget_usd = cfg.cost_budget_usd.filter(|v| v.is_finite() && *v > 0.0);
    cfg.default_verify_command = cfg
        .default_verify_command
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());
    cfg
}

pub fn get_persistent_run_by_session_impl(
    state: &AppState,
    session_id: &str,
) -> Result<Option<PersistentRunView>, String> {
    let Some(record) = state
        .db
        .get_latest_persistent_run_for_session(session_id)
        .map_err(|e| e.to_string())?
    else {
        return Ok(None);
    };
    Ok(Some(build_run_view(state, record)))
}

pub async fn start_persistent_run_impl(
    state: &AppState,
    app: Option<AppHandle>,
    input: StartPersistentRunInput,
) -> Result<PersistentRunView, String> {
    let goal = input.goal.trim().to_string();
    if goal.is_empty() {
        return Err("Persistent goal cannot be empty.".to_string());
    }
    if input.model.provider_id.trim().is_empty() || input.model.model_id.trim().is_empty() {
        return Err("Persistent mode requires a valid providerId and modelId.".to_string());
    }

    let project = state
        .db
        .get_project(&input.project_id)
        .map_err(|e| e.to_string())?
        .ok_or_else(|| format!("Project '{}' not found.", input.project_id))?;
    let workspace_roots: Vec<PathBuf> = project.roots.iter().map(PathBuf::from).collect();
    let effective_isolation = if workspace_roots.is_empty() {
        IsolationLevel::SharedReadOnly
    } else {
        input.isolation
    };

    let defaults = get_persistent_defaults_impl(state, Some(&input.project_id))?;
    let deadline_secs = input
        .deadline_secs
        .unwrap_or(defaults.deadline_secs)
        .clamp(MIN_PERSISTENT_DEADLINE_SECS, MAX_PERSISTENT_DEADLINE_SECS);
    let max_cycles = input
        .max_cycles
        .unwrap_or(defaults.max_cycles)
        .clamp(1, MAX_PERSISTENT_CYCLES);
    let token_budget = input
        .token_budget
        .or(defaults.token_budget)
        .filter(|v| *v > 0);
    let cost_budget_usd = input
        .cost_budget_usd
        .or(defaults.cost_budget_usd)
        .filter(|v| v.is_finite() && *v > 0.0);
    let verify_command = input
        .verify_command
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToString::to_string)
        .or(defaults.default_verify_command);
    let enable_self_audit = input
        .enable_self_audit
        .unwrap_or(defaults.enable_self_audit);

    let done_criteria: Vec<String> = input
        .done_criteria
        .into_iter()
        .map(|c| c.trim().to_string())
        .filter(|c| !c.is_empty())
        .collect();

    let working_ledger = WorkingLedger {
        goal: goal.clone(),
        done_criteria: done_criteria.clone(),
        ..Default::default()
    };

    let record = state
        .db
        .insert_persistent_run(CreatePersistentRunInput {
            project_id: input.project_id.clone(),
            session_id: input.session_id.clone(),
            goal: goal.clone(),
            done_criteria,
            isolation: isolation_to_str(effective_isolation).to_string(),
            model_provider: input.model.provider_id.clone(),
            model_id: input.model.model_id.clone(),
            credential_kind: credential_kind_to_str(input.model.credential_kind).to_string(),
            credential_id: input.model.credential_id.clone(),
            verify_command,
            deadline_secs,
            max_cycles,
            token_budget,
            cost_budget_usd,
            working_ledger,
        })
        .map_err(|e| e.to_string())?;
    let run_id = record.id.clone();

    append_mode_session_message(state, &input.session_id, MessageRole::User, &goal);

    let overlay = Arc::new(WorkspaceOverlay::new());
    let verify_slot = Arc::new(VerifySlot::new(
        state.data_dir.join("persistent-verify-slots"),
    ));
    register_persistent_overlay(
        state,
        &run_id,
        StoredPersistentOverlay {
            workspace_roots,
            overlay,
            model_spec: input.model.clone(),
            enable_self_audit,
            verify_slot,
            last_accessed_seq: next_lru_seq(),
        },
    );
    let control = register_persistent_control(state, &run_id);

    emit_persistent_progress(
        state,
        &record,
        "working",
        "Starting Cycle 1…",
        None,
        0,
        0,
        0,
        None,
    );

    let view = build_run_view(state, record);
    let state_bg = state.clone();
    let run_id_bg = run_id;
    tokio::spawn(async move {
        let runner = ProviderPersistentCycleRunner;
        let auditor = ProviderPersistentSelfAuditor;
        let _ = execute_persistent_loop(
            &state_bg,
            app.as_ref(),
            &run_id_bg,
            control,
            &runner,
            &auditor,
            PERSISTENT_INTER_CYCLE_REST_MS,
        )
        .await;
    });

    Ok(view)
}

pub async fn resume_persistent_run_impl(
    state: &AppState,
    app: Option<AppHandle>,
    run_id: &str,
    steer_note: Option<String>,
) -> Result<PersistentRunView, String> {
    let record = state
        .db
        .get_persistent_run(run_id)
        .map_err(|e| e.to_string())?
        .ok_or_else(|| format!("Persistent run '{run_id}' not found."))?;
    if record.status.is_active() {
        return Ok(build_run_view(state, record));
    }
    if let Some(note) = steer_note
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        state
            .db
            .set_persistent_steer_note(run_id, Some(note))
            .map_err(|e| e.to_string())?;
    }

    ensure_overlay_registered_from_record(state, &record)?;
    let updated = state
        .db
        .update_persistent_run(
            run_id,
            UpdatePersistentRunPatch {
                status: Some(PersistentRunStatus::Working),
                error: Some(None),
                finished_at_ms: Some(None),
                ..Default::default()
            },
        )
        .map_err(|e| e.to_string())?;

    let control = register_persistent_control(state, run_id);
    emit_persistent_progress(
        state,
        &updated,
        "working",
        &format!("Resuming at Cycle {}…", updated.current_cycle + 1),
        None,
        0,
        0,
        0,
        None,
    );

    let view = build_run_view(state, updated);
    let state_bg = state.clone();
    let run_id_bg = run_id.to_string();
    tokio::spawn(async move {
        let runner = ProviderPersistentCycleRunner;
        let auditor = ProviderPersistentSelfAuditor;
        let _ = execute_persistent_loop(
            &state_bg,
            app.as_ref(),
            &run_id_bg,
            control,
            &runner,
            &auditor,
            PERSISTENT_INTER_CYCLE_REST_MS,
        )
        .await;
    });

    Ok(view)
}

pub fn pause_persistent_run_impl(
    state: &AppState,
    run_id: &str,
) -> Result<PersistentRunView, String> {
    let signaled = if let Ok(guard) = state.persistent_cancels.lock() {
        if let Some(ctrl) = guard.get(run_id) {
            ctrl.pause_requested.store(true, Ordering::SeqCst);
            ctrl.cancel.cancel();
            true
        } else {
            false
        }
    } else {
        false
    };

    let record = state
        .db
        .get_persistent_run(run_id)
        .map_err(|e| e.to_string())?
        .ok_or_else(|| format!("Persistent run '{run_id}' not found."))?;
    let updated = if !signaled && record.status.is_active() {
        state
            .db
            .update_persistent_run(
                run_id,
                UpdatePersistentRunPatch {
                    status: Some(PersistentRunStatus::Paused),
                    ..Default::default()
                },
            )
            .map_err(|e| e.to_string())?
    } else {
        record
    };
    emit_persistent_progress(
        state,
        &updated,
        "paused",
        &format!(
            "Paused at Cycle {}/{}",
            updated.current_cycle, updated.max_cycles
        ),
        None,
        0,
        0,
        0,
        None,
    );
    Ok(build_run_view(state, updated))
}

pub fn steer_persistent_run_impl(
    state: &AppState,
    run_id: &str,
    message: &str,
) -> Result<PersistentRunView, String> {
    let trimmed = message.trim();
    if trimmed.is_empty() {
        return Err("Steering message cannot be empty.".to_string());
    }
    let updated = state
        .db
        .set_persistent_steer_note(run_id, Some(trimmed))
        .map_err(|e| e.to_string())?;
    emit_persistent_progress(
        state,
        &updated,
        updated.status.as_str(),
        &format!(
            "Queued steering note for Cycle {}",
            updated.current_cycle + 1
        ),
        None,
        0,
        0,
        0,
        None,
    );
    Ok(build_run_view(state, updated))
}

pub fn cancel_persistent_run_impl(
    state: &AppState,
    run_id: &str,
) -> Result<PersistentRunView, String> {
    let signaled = if let Ok(guard) = state.persistent_cancels.lock() {
        if let Some(ctrl) = guard.get(run_id) {
            ctrl.pause_requested.store(false, Ordering::SeqCst);
            ctrl.cancel.cancel();
            true
        } else {
            false
        }
    } else {
        false
    };

    let record = state
        .db
        .get_persistent_run(run_id)
        .map_err(|e| e.to_string())?
        .ok_or_else(|| format!("Persistent run '{run_id}' not found."))?;
    let updated = if !signaled && !record.status.is_terminal() {
        state
            .db
            .update_persistent_run(
                run_id,
                UpdatePersistentRunPatch {
                    status: Some(PersistentRunStatus::Cancelled),
                    finished_at_ms: Some(Some(now_ms())),
                    ..Default::default()
                },
            )
            .map_err(|e| e.to_string())?
    } else {
        record
    };
    emit_persistent_progress(
        state,
        &updated,
        "cancelled",
        "Cancelled",
        None,
        0,
        0,
        0,
        None,
    );
    Ok(build_run_view(state, updated))
}

pub fn apply_persistent_run_impl(
    state: &AppState,
    run_id: &str,
) -> Result<ApplyPersistentOutcome, String> {
    let record = state
        .db
        .get_persistent_run(run_id)
        .map_err(|e| e.to_string())?
        .ok_or_else(|| format!("Persistent run '{run_id}' not found."))?;
    if record.status.is_active() {
        return Err("Pause or finish the Persistent run before applying changes.".to_string());
    }
    let in_memory = state
        .persistent_overlays
        .lock()
        .map(|g| g.contains_key(run_id))
        .unwrap_or(false);
    if !in_memory && persistent_overlay_snapshot_path(state, run_id).is_file() {
        ensure_overlay_registered_from_record(state, &record)?;
    }

    let (overlay, roots) = {
        let mut guard = state
            .persistent_overlays
            .lock()
            .map_err(|_| "Persistent overlays lock poisoned.".to_string())?;
        let stored = guard
            .get_mut(run_id)
            .ok_or_else(|| "No staged overlay edits are available for this run.".to_string())?;
        stored.last_accessed_seq = next_lru_seq();
        (Arc::clone(&stored.overlay), stored.workspace_roots.clone())
    };
    if overlay.is_empty() {
        return Err("This Persistent run has no staged file edits to apply.".to_string());
    }

    ensure_overlay_contained(&overlay, &roots)?;
    let applied_paths = overlay
        .apply_to_disk(Some((
            state.checkpoints.as_ref(),
            &record.project_id,
            &record.session_id,
        )))
        .map_err(|err| err.to_string())?;
    delete_persistent_overlay_snapshot(state, run_id);

    let display_root = roots.first().map(PathBuf::as_path);
    let applied_files: Vec<String> = applied_paths
        .iter()
        .map(|p| format_rel_display(p, display_root))
        .collect();

    let updated = state
        .db
        .update_persistent_run(
            run_id,
            UpdatePersistentRunPatch {
                applied: Some(true),
                ..Default::default()
            },
        )
        .map_err(|e| e.to_string())?;

    let files_list = applied_files
        .iter()
        .map(|f| format!("`{f}`"))
        .collect::<Vec<_>>()
        .join(", ");
    let msg = format!(
        "**Persistent Changes Applied**\n\nUpdated {} file(s): {files_list}\n\nUse `/undo` anytime to revert.",
        applied_files.len()
    );
    append_mode_session_message(state, &updated.session_id, MessageRole::Assistant, &msg);

    let view = build_run_view(state, updated);
    Ok(ApplyPersistentOutcome {
        run: view,
        applied_files,
    })
}

pub fn discard_persistent_run_impl(state: &AppState, run_id: &str) -> Result<bool, String> {
    if let Ok(guard) = state.persistent_cancels.lock() {
        if let Some(ctrl) = guard.get(run_id) {
            ctrl.pause_requested.store(false, Ordering::SeqCst);
            ctrl.cancel.cancel();
        }
    }
    let removed_overlay = state
        .persistent_overlays
        .lock()
        .ok()
        .and_then(|mut g| g.remove(run_id))
        .is_some();
    let removed_snapshot = delete_persistent_overlay_snapshot(state, run_id);
    if let Ok(Some(rec)) = state.db.get_persistent_run(run_id) {
        if !rec.status.is_terminal() {
            let _ = state.db.update_persistent_run(
                run_id,
                UpdatePersistentRunPatch {
                    status: Some(PersistentRunStatus::Cancelled),
                    finished_at_ms: Some(Some(now_ms())),
                    ..Default::default()
                },
            );
        }
    }
    Ok(removed_overlay || removed_snapshot)
}

#[allow(clippy::too_many_arguments)]
async fn execute_persistent_loop(
    state: &AppState,
    app: Option<&AppHandle>,
    run_id: &str,
    control: PersistentRunControl,
    runner: &dyn PersistentCycleRunner,
    auditor: &dyn PersistentSelfAuditor,
    rest_ms: u64,
) -> Result<PersistentRunView, String> {
    let _wake_guard = state.wake_lock.acquire();
    let result =
        execute_persistent_loop_inner(state, app, run_id, &control, runner, auditor, rest_ms).await;

    if let Ok(mut guard) = state.persistent_cancels.lock() {
        guard.remove(run_id);
    }
    if !state.quitting.load(Ordering::SeqCst) {
        state
            .recovery
            .remove_task(state, &crate::recovery::persistent_run_task_id(run_id));
    }

    result
}

#[allow(clippy::too_many_arguments)]
async fn execute_persistent_loop_inner(
    state: &AppState,
    app: Option<&AppHandle>,
    run_id: &str,
    control: &PersistentRunControl,
    runner: &dyn PersistentCycleRunner,
    auditor: &dyn PersistentSelfAuditor,
    rest_ms: u64,
) -> Result<PersistentRunView, String> {
    let mut prev_files_touched: u32 = 0;
    let mut prev_added_lines: u32 = 0;
    let mut prev_removed_lines: u32 = 0;
    let mut prev_verify_passed: Option<bool> = None;
    let mut prev_lsp_errors: Option<u32> = None;
    let mut consecutive_transient_errors: usize = 0;

    loop {
        let mut record = state
            .db
            .get_persistent_run(run_id)
            .map_err(|e| e.to_string())?
            .ok_or_else(|| format!("Persistent run '{run_id}' disappeared."))?;

        if control.cancel.is_cancelled() {
            return finalize_pause_or_cancel(state, &record, control).await;
        }

        let stored = get_stored_overlay(state, &record)?;
        let isolation = str_to_isolation(&record.isolation);
        let elapsed_secs = record.elapsed_active_ms / 1_000;
        let total_tokens = record
            .total_input_tokens
            .saturating_add(record.total_output_tokens);

        let clock = PersistentClockSnapshot {
            cycle: record.current_cycle,
            max_cycles: record.max_cycles,
            elapsed_secs,
            deadline_secs: record.deadline_secs,
            tokens_used: total_tokens,
            token_budget: record.token_budget,
            cost_usd: record.total_cost_usd,
            cost_budget_usd: record.cost_budget_usd,
            consecutive_no_progress: record.stagnation_count,
        };

        if let Some(stop_reason) = check_persistent_budget(&clock) {
            let reason_text = stop_reason.message();
            record = state
                .db
                .update_persistent_run(
                    run_id,
                    UpdatePersistentRunPatch {
                        status: Some(PersistentRunStatus::BudgetReached),
                        finished_at_ms: Some(Some(now_ms())),
                        error: Some(Some(reason_text.clone())),
                        ..Default::default()
                    },
                )
                .map_err(|e| e.to_string())?;
            persist_final_report_and_notify(state, app, &record, Some(&reason_text));
            let (f, a, r) = overlay_stats(&stored.overlay, &stored.workspace_roots);
            emit_persistent_progress(
                state,
                &record,
                "budget-reached",
                &reason_text,
                None,
                f,
                a,
                r,
                Some(reason_text.clone()),
            );
            return Ok(build_run_view(state, record));
        }

        let next_cycle = record.current_cycle.saturating_add(1);
        let db_steer_note = state
            .db
            .take_persistent_steer_note(run_id)
            .map_err(|e| e.to_string())?;
        let queued_items = state.message_queue.drain_all_queued(&record.session_id);
        let mut combined_steer_parts = Vec::new();
        if let Some(note) = db_steer_note
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            if queued_items.is_empty() {
                combined_steer_parts.push(note.to_string());
            }
        }
        for item in &queued_items {
            if !item.text.trim().is_empty() {
                combined_steer_parts.push(item.text.trim().to_string());
                append_mode_session_message(
                    state,
                    &record.session_id,
                    MessageRole::User,
                    &item.text,
                );
            }
        }
        let steer_note =
            (!combined_steer_parts.is_empty()).then(|| combined_steer_parts.join("\n\n"));
        let force_pivot = record.stagnation_count >= 2;

        let cycle_overlay_prompt = build_persistent_cycle_overlay(
            &clock,
            &record.working_ledger,
            force_pivot,
            steer_note.as_deref(),
            isolation != IsolationLevel::SharedReadOnly,
        );

        record = state
            .db
            .update_persistent_run(
                run_id,
                UpdatePersistentRunPatch {
                    status: Some(PersistentRunStatus::Working),
                    current_cycle: Some(next_cycle),
                    ..Default::default()
                },
            )
            .map_err(|e| e.to_string())?;

        let (f0, a0, r0) = overlay_stats(&stored.overlay, &stored.workspace_roots);
        emit_persistent_progress(
            state,
            &record,
            "working",
            &format!("Cycle {next_cycle}/{} — working…", record.max_cycles),
            None,
            f0,
            a0,
            r0,
            None,
        );

        let cycle_started = Instant::now();
        let turn_outcome = runner
            .run_cycle(
                state,
                &record,
                next_cycle,
                cycle_overlay_prompt,
                &stored.model_spec,
                isolation,
                &stored.workspace_roots,
                Arc::clone(&stored.overlay),
                control.cancel.clone(),
            )
            .await;

        if control.cancel.is_cancelled() {
            persist_persistent_overlay_snapshot(state, run_id, &stored.overlay);
            let elapsed_active_ms = record
                .elapsed_active_ms
                .saturating_add(cycle_started.elapsed().as_millis() as u64);
            let latest = state
                .db
                .update_persistent_run(
                    run_id,
                    UpdatePersistentRunPatch {
                        elapsed_active_ms: Some(elapsed_active_ms),
                        ..Default::default()
                    },
                )
                .unwrap_or(record);
            return finalize_pause_or_cancel(state, &latest, control).await;
        }

        let turn_output = match turn_outcome {
            Ok(out) => {
                consecutive_transient_errors = 0;
                out
            }
            Err(err) => {
                persist_persistent_overlay_snapshot(state, run_id, &stored.overlay);
                let elapsed_active_ms = record
                    .elapsed_active_ms
                    .saturating_add(cycle_started.elapsed().as_millis() as u64);

                if is_transient_cycle_error(&err)
                    && consecutive_transient_errors < PERSISTENT_TRANSIENT_BACKOFF_SECS.len()
                {
                    let backoff_secs =
                        PERSISTENT_TRANSIENT_BACKOFF_SECS[consecutive_transient_errors];
                    consecutive_transient_errors += 1;
                    let attempt = consecutive_transient_errors;
                    let max_attempts = PERSISTENT_TRANSIENT_BACKOFF_SECS.len();
                    let resting = state
                        .db
                        .update_persistent_run(
                            run_id,
                            UpdatePersistentRunPatch {
                                status: Some(PersistentRunStatus::Resting),
                                elapsed_active_ms: Some(elapsed_active_ms),
                                ..Default::default()
                            },
                        )
                        .map_err(|e| e.to_string())?;
                    let (f, a, r) = overlay_stats(&stored.overlay, &stored.workspace_roots);
                    emit_persistent_progress(
                        state,
                        &resting,
                        "resting",
                        &format!(
                            "Temporary connection issue — retrying Cycle {next_cycle} in {backoff_secs}s ({attempt}/{max_attempts})…"
                        ),
                        None,
                        f,
                        a,
                        r,
                        None,
                    );
                    let wait_dur = if rest_ms == 0 {
                        Duration::from_millis(1)
                    } else {
                        Duration::from_secs(backoff_secs)
                    };
                    tokio::select! {
                        biased;
                        () = control.cancel.cancelled() => {
                            return finalize_pause_or_cancel(state, &resting, control).await;
                        }
                        () = tokio::time::sleep(wait_dur) => {}
                    }
                    continue;
                }

                let updated = state
                    .db
                    .update_persistent_run(
                        run_id,
                        UpdatePersistentRunPatch {
                            status: Some(PersistentRunStatus::Failed),
                            elapsed_active_ms: Some(elapsed_active_ms),
                            finished_at_ms: Some(Some(now_ms())),
                            error: Some(Some(err.clone())),
                            ..Default::default()
                        },
                    )
                    .map_err(|e| e.to_string())?;
                persist_final_report_and_notify(state, app, &updated, Some(&err));
                let (f, a, r) = overlay_stats(&stored.overlay, &stored.workspace_roots);
                emit_persistent_progress(
                    state,
                    &updated,
                    "failed",
                    &truncate_chars(&err, 120),
                    None,
                    f,
                    a,
                    r,
                    Some(err),
                );
                return Ok(build_run_view(state, updated));
            }
        };

        let diffs = stored
            .overlay
            .compute_diffs(stored.workspace_roots.first().map(PathBuf::as_path));
        let (files_touched, added_lines, removed_lines) = summarize_diffs(&diffs);

        // Verification phase (0 tokens): VerifySlot + LSP diagnostics
        record = state
            .db
            .update_persistent_run(
                run_id,
                UpdatePersistentRunPatch {
                    status: Some(PersistentRunStatus::Verifying),
                    ..Default::default()
                },
            )
            .map_err(|e| e.to_string())?;
        emit_persistent_progress(
            state,
            &record,
            "verifying",
            &format!("Cycle {next_cycle} — verifying…"),
            None,
            files_touched,
            added_lines,
            removed_lines,
            None,
        );

        let verify_outcome = run_cycle_verify(
            &stored.verify_slot,
            record.verify_command.as_deref(),
            &stored.workspace_roots,
            &stored.overlay,
            control.cancel.clone(),
        )
        .await;
        let lsp_errors = count_lsp_errors_for_overlay(
            state,
            &stored.verify_slot,
            &stored.workspace_roots,
            &stored.overlay,
            &control.cancel,
        )
        .await;

        let verify_summary = format_verify_summary(verify_outcome.as_ref(), lsp_errors);

        let files_changed_delta = files_touched != prev_files_touched
            || added_lines != prev_added_lines
            || removed_lines != prev_removed_lines;
        let next_verify_passed = verify_outcome.as_ref().map(|v| v.passed);
        let (next_stagnation_count, should_pivot) = evaluate_stagnation(
            record.stagnation_count,
            &CycleProgressMetrics {
                prev_verify_passed,
                next_verify_passed,
                prev_lsp_errors,
                next_lsp_errors: Some(lsp_errors),
                files_changed_delta,
            },
        );
        prev_files_touched = files_touched;
        prev_added_lines = added_lines;
        prev_removed_lines = removed_lines;
        prev_verify_passed = next_verify_passed;
        prev_lsp_errors = Some(lsp_errors);

        // Self-Audit Critic phase
        record = state
            .db
            .update_persistent_run(
                run_id,
                UpdatePersistentRunPatch {
                    status: Some(PersistentRunStatus::Auditing),
                    ..Default::default()
                },
            )
            .map_err(|e| e.to_string())?;
        emit_persistent_progress(
            state,
            &record,
            "auditing",
            &format!("Cycle {next_cycle} — auditing progress…"),
            next_verify_passed,
            files_touched,
            added_lines,
            removed_lines,
            None,
        );

        let mut audit_decision = if stored.enable_self_audit {
            let audit_prompt = build_self_audit_prompt(
                &record.goal,
                &record.done_criteria,
                next_cycle,
                &turn_output.final_text,
                verify_summary.as_deref(),
                files_touched,
                added_lines,
                removed_lines,
                &record.working_ledger,
            );
            match auditor
                .audit(
                    state,
                    run_id,
                    &stored.model_spec,
                    audit_prompt,
                    control.cancel.clone(),
                )
                .await
            {
                Ok(decision) => decision,
                Err(_) => fallback_audit_decision(
                    &turn_output.final_text,
                    verify_outcome.as_ref(),
                    lsp_errors,
                ),
            }
        } else {
            fallback_audit_decision(&turn_output.final_text, verify_outcome.as_ref(), lsp_errors)
        };

        // Guardrail: never allow optimistic self-audit to declare `Done` if objective verification failed.
        if audit_decision.verdict == PersistentAuditVerdict::Done
            && (verify_outcome.as_ref().is_some_and(|v| !v.passed) || lsp_errors > 0)
        {
            audit_decision.verdict = PersistentAuditVerdict::Continue;
            audit_decision.reason = format!(
                "Objective verification did not pass yet ({}). Continuing.",
                verify_summary.as_deref().unwrap_or("verify failed")
            );
        }

        if audit_decision.verdict != PersistentAuditVerdict::Done {
            if next_stagnation_count >= 4 {
                audit_decision.verdict = PersistentAuditVerdict::AskHuman;
                audit_decision.reason =
                    "Repeated stagnation across cycles without measurable progress; requesting user guidance."
                        .to_string();
            } else if should_pivot {
                audit_decision.verdict = PersistentAuditVerdict::Pivot;
                if audit_decision.reason.is_empty() {
                    audit_decision.reason =
                        "No measurable progress in the last 2 cycles; pivoting strategy."
                            .to_string();
                }
            }
        }

        let mut ledger = record.working_ledger.clone();
        apply_audit_to_ledger(
            &mut ledger,
            next_cycle,
            &audit_decision,
            verify_summary.clone(),
        );

        let cycle_tokens = turn_output
            .input_tokens
            .saturating_add(turn_output.output_tokens);
        let cycle_duration_ms = cycle_started.elapsed().as_millis() as u64;
        let phase_summary = if !audit_decision.approach_summary.trim().is_empty() {
            audit_decision.approach_summary.trim().to_string()
        } else if !turn_output.final_text.trim().is_empty() {
            truncate_chars(turn_output.final_text.trim(), 200)
        } else {
            format!("Completed cycle {next_cycle}")
        };

        let _ = state
            .db
            .record_persistent_cycle(RecordPersistentCycleInput {
                run_id: run_id.to_string(),
                cycle_index: next_cycle,
                phase_summary: phase_summary.clone(),
                verify_passed: next_verify_passed,
                verify_exit_code: verify_outcome.as_ref().map(|v| v.exit_code),
                lsp_errors: Some(lsp_errors),
                files_touched,
                added_lines,
                removed_lines,
                audit_verdict: Some(audit_decision.verdict),
                audit_reason: Some(audit_decision.reason.clone()),
                tokens_used: cycle_tokens,
                duration_ms: cycle_duration_ms,
            });
        persist_persistent_overlay_snapshot(state, run_id, &stored.overlay);

        let total_input = record
            .total_input_tokens
            .saturating_add(turn_output.input_tokens);
        let total_output = record
            .total_output_tokens
            .saturating_add(turn_output.output_tokens);
        let total_cost = match (record.total_cost_usd, turn_output.cost_usd) {
            (Some(a), Some(b)) => Some(a + b),
            (Some(a), None) => Some(a),
            (None, Some(b)) => Some(b),
            (None, None) => None,
        };
        let elapsed_active_ms = record.elapsed_active_ms.saturating_add(cycle_duration_ms);

        let next_status = match audit_decision.verdict {
            PersistentAuditVerdict::Done => PersistentRunStatus::Completed,
            PersistentAuditVerdict::AskHuman => PersistentRunStatus::WaitingHuman,
            PersistentAuditVerdict::Continue | PersistentAuditVerdict::Pivot => {
                PersistentRunStatus::Resting
            }
        };
        let finished_at = if matches!(
            next_status,
            PersistentRunStatus::Completed | PersistentRunStatus::WaitingHuman
        ) {
            Some(Some(now_ms()))
        } else {
            None
        };

        record = state
            .db
            .update_persistent_run(
                run_id,
                UpdatePersistentRunPatch {
                    status: Some(next_status),
                    current_cycle: Some(next_cycle),
                    total_input_tokens: Some(total_input),
                    total_output_tokens: Some(total_output),
                    total_cost_usd: Some(total_cost),
                    stagnation_count: Some(next_stagnation_count),
                    working_ledger: Some(ledger),
                    elapsed_active_ms: Some(elapsed_active_ms),
                    finished_at_ms: finished_at,
                    ..Default::default()
                },
            )
            .map_err(|e| e.to_string())?;

        emit_persistent_progress(
            state,
            &record,
            next_status.as_str(),
            &phase_summary,
            next_verify_passed,
            files_touched,
            added_lines,
            removed_lines,
            None,
        );

        if matches!(
            next_status,
            PersistentRunStatus::Completed | PersistentRunStatus::WaitingHuman
        ) {
            persist_final_report_and_notify(state, app, &record, Some(&audit_decision.reason));
            if next_status == PersistentRunStatus::Completed {
                let archivist_messages = vec![
                    ChatMessage {
                        role: MessageRole::User,
                        parts: vec![ContentPart::Text {
                            text: format!("Persistent goal: {}", record.goal),
                        }],
                    },
                    ChatMessage {
                        role: MessageRole::Assistant,
                        parts: vec![ContentPart::Text {
                            text: format!(
                                "Completed after {} cycle(s).\nReason: {}\nSummary: {}\nKey discoveries:\n{}",
                                record.current_cycle,
                                audit_decision.reason,
                                phase_summary,
                                record
                                    .working_ledger
                                    .hypotheses_tried
                                    .iter()
                                    .map(|h| format!(
                                        "- [Cycle {}] {}: {} ({})",
                                        h.cycle, h.approach, h.outcome, h.evidence
                                    ))
                                    .collect::<Vec<_>>()
                                    .join("\n")
                            ),
                        }],
                    },
                ];
                crate::chat::maybe_spawn_archivist_for_session_completion(
                    state,
                    &record.session_id,
                    &record.project_id,
                    &stored.workspace_roots,
                    archivist_messages,
                    false,
                );
            }
            return Ok(build_run_view(state, record));
        }

        if rest_ms > 0 {
            tokio::select! {
                _ = control.cancel.cancelled() => {
                    return finalize_pause_or_cancel(state, &record, control).await;
                }
                _ = tokio::time::sleep(Duration::from_millis(rest_ms)) => {}
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn build_self_audit_prompt(
    goal: &str,
    done_criteria: &[String],
    cycle_index: u32,
    cycle_output: &str,
    verify_summary: Option<&str>,
    files_touched: u32,
    added_lines: u32,
    removed_lines: u32,
    ledger: &WorkingLedger,
) -> String {
    let mut out = format!("Goal:\n{goal}\n");
    if !done_criteria.is_empty() {
        out.push_str("\nDone Criteria:\n");
        for item in done_criteria {
            out.push_str(&format!("- {item}\n"));
        }
    }
    out.push_str(&format!(
        "\nCompleted Cycle: {cycle_index}\nDiff stats: {files_touched} file(s), +{added_lines} -{removed_lines}\n"
    ));
    if let Some(vs) = verify_summary {
        out.push_str(&format!("Verification evidence: {vs}\n"));
    } else {
        out.push_str("Verification evidence: no verify command configured.\n");
    }
    if !ledger.hypotheses_tried.is_empty() {
        out.push_str("\nPrior hypotheses:\n");
        for hyp in ledger.hypotheses_tried.iter().rev().take(6).rev() {
            out.push_str(&format!(
                "- [Cycle {}] {} -> {} ({})\n",
                hyp.cycle, hyp.approach, hyp.outcome, hyp.evidence
            ));
        }
    }
    out.push_str(&format!(
        "\nCycle {cycle_index} model summary:\n{}\n",
        truncate_chars(cycle_output.trim(), 2_400)
    ));
    out
}

async fn finalize_pause_or_cancel(
    state: &AppState,
    record: &PersistentRunRecord,
    control: &PersistentRunControl,
) -> Result<PersistentRunView, String> {
    let pause = control.pause_requested.load(Ordering::SeqCst);
    let next_status = if pause {
        PersistentRunStatus::Paused
    } else {
        PersistentRunStatus::Cancelled
    };
    let updated = state
        .db
        .update_persistent_run(
            &record.id,
            UpdatePersistentRunPatch {
                status: Some(next_status),
                finished_at_ms: if pause { None } else { Some(Some(now_ms())) },
                ..Default::default()
            },
        )
        .map_err(|e| e.to_string())?;
    if !pause {
        persist_final_report_and_notify(state, None, &updated, Some("Stopped by user."));
    }
    emit_persistent_progress(
        state,
        &updated,
        next_status.as_str(),
        if pause { "Paused" } else { "Stopped by user" },
        None,
        0,
        0,
        0,
        None,
    );
    Ok(build_run_view(state, updated))
}

#[allow(clippy::too_many_arguments)]
async fn run_http_persistent_cycle(
    state: &AppState,
    run: &PersistentRunRecord,
    cycle_index: u32,
    cycle_overlay_prompt: &str,
    spec: &ArenaContenderSpec,
    isolation: IsolationLevel,
    workspace_roots: &[PathBuf],
    overlay: Arc<WorkspaceOverlay>,
    cancel: CancellationToken,
) -> Result<CycleTurnOutput, String> {
    let execution = TurnExecutionOptions::default();
    let target = resolve_turn_target(
        state,
        &format!("{}:cycle-{cycle_index}", run.session_id),
        &spec.provider_id,
        &spec.model_id,
        spec.credential_kind,
        spec.credential_id.as_deref(),
        &execution,
        &cancel,
    )
    .await?;

    let system_prompt = build_persistent_system_prompt(
        &target.model_display_name,
        workspace_roots,
        isolation,
        cycle_overlay_prompt,
    );
    let tools = mode_tool_definitions(isolation);
    let base_request = StreamRequest {
        provider_id: target.provider_id.clone(),
        model_id: target.model_id.clone(),
        credential_kind: target.credential_kind,
        base_url: target.base_url.clone(),
        api_key: target.api_key.clone(),
        extra_headers: target.extra_headers.clone(),
        system_prompt: Some(system_prompt),
        messages: Vec::new(),
        tools,
        max_output_tokens: target.max_output_tokens,
        temperature: None,
        seed: None,
        reasoning_effort: spec.reasoning_effort,
        capabilities: target.capabilities.clone(),
        reasoning_support: target.reasoning_support.clone(),
        openrouter: target.openrouter.clone(),
        service_tier: target.service_tier.clone(),
        ollama_num_ctx: target.ollama_num_ctx,
        openrouter_sort: target.openrouter_sort.clone(),
        stall: StallConfig::default(),
    };

    let streamer = ProviderModelStreamer::new(state.provider_client.clone(), target.adapter);
    let summarizer = ProviderSummaryGenerator::new(
        state.provider_client.clone(),
        target.adapter,
        base_request.clone(),
    );
    let project_policy = resolve_effective_policy(&state.db, &run.project_id)?;
    let policy = mode_permission_policy(isolation, &project_policy);
    let offload_save_db = state.db.clone();
    let offload_save_artifacts = state.artifacts.clone();
    let offload_save_session_id = run.session_id.clone();
    let offload_read_db = state.db.clone();
    let offload_read_artifacts = state.artifacts.clone();
    let offload_read_session_id = run.session_id.clone();
    let steering_reg = state.message_queue.register_steering(&run.session_id, None);
    let bg_state_persistent = state.clone();
    let steering_handle = steering_reg
        .handle()
        .with_mode_label(format!(
            "Persistent Mode — Cycle {cycle_index}/{}",
            run.max_cycles
        ))
        .with_active_bg_provider(Arc::new(move |sid| {
            bg_state_persistent.running_bg_task_descriptions(sid)
        }));
    let steering_wake = steering_handle.notify_handle();

    let mut suite = ToolSuite::new_with_http_client(
        workspace_roots.to_vec(),
        policy,
        (*state.interrupts).clone(),
        state.web_http_client.clone(),
    )
    .with_terminal_manager(Arc::clone(&state.terminals))
    .with_terminal_config(crate::terminal::load_terminal_config(&state.db))
    .with_protected_system_roots(vec![state.data_dir.clone()])
    .with_steering_wake(steering_wake)
    .with_session_id(run.session_id.clone())
    .with_text_artifact_offloader(
        Arc::new(move |_call_ctx, text| {
            let redacted = seri_storage::redact::redact_text(text).text;
            let record = offload_save_artifacts
                .store_bytes(
                    &offload_save_db,
                    &offload_save_session_id,
                    "text/plain",
                    redacted.as_bytes(),
                )
                .map_err(|err| seri_tools::ToolError::Execution(err.to_string()))?;
            Ok(record.sha256)
        }),
        Arc::new(move |_call_ctx, artifact_id| {
            let (_mime, bytes) = offload_read_artifacts
                .read_artifact(&offload_read_db, &offload_read_session_id, artifact_id)
                .map_err(|err| seri_tools::ToolError::Execution(err.to_string()))?;
            Ok(String::from_utf8_lossy(&bytes).into_owned())
        }),
    );
    if isolation != IsolationLevel::SharedReadOnly {
        suite = suite.with_workspace_overlay(Arc::clone(&overlay));
    }

    let mut archive = ConversationArchive::default();
    archive.messages.push(ChatMessage {
        role: MessageRole::User,
        parts: vec![ContentPart::Text {
            text: format!(
                "Goal: {}\n\nExecute Cycle {cycle_index}/{}. Advance concretely toward the goal using your workspace tools and finish with a crisp summary of changes and findings.",
                run.goal, run.max_cycles
            ),
        }],
    });

    let ctx = TurnContext {
        project_id: run.project_id.clone(),
        session_id: format!("{}:cycle-{cycle_index}", run.session_id),
        workspace_roots: workspace_roots.to_vec(),
        base_request,
        config: TurnConfig {
            max_iterations: PERSISTENT_CYCLE_MAX_ITERATIONS,
            context_window: target.context_window,
            max_output_tokens: target.max_output_tokens,
            pricing: target.pricing,
            ..Default::default()
        },
        compaction_hold: None,
        steering: Some(steering_handle),
    };

    state.trajectories.ensure_background_writer();
    let trajectory_meta = TrajectoryTurnMeta {
        session_id: run.session_id.clone(),
        project_id: run.project_id.clone(),
        provider_id: target.provider_id.clone(),
        model_id: target.model_id.clone(),
        model_tier: target.model_tier,
        credential_kind: target.credential_kind,
        mode: Some("persistent".to_string()),
    };
    state.trajectories.record_turn_start(
        &trajectory_meta,
        false,
        spec.reasoning_effort.map(|e| e.as_str()),
        "standard",
    );
    let trajectory_recorder = state.trajectories.clone();
    let trajectory_meta_ev = trajectory_meta.clone();

    let final_text = Arc::new(StdMutex::new(String::new()));
    let final_text_ev = Arc::clone(&final_text);
    let state_ev = state.clone();
    let run_ev = run.clone();
    let overlay_ev = Arc::clone(&overlay);
    let roots_ev = workspace_roots.to_vec();
    let cached_stats = Arc::new(StdMutex::new(overlay_stats(&overlay, workspace_roots)));
    let cached_stats_ev = Arc::clone(&cached_stats);

    let turn_res = run_ephemeral_loop(
        ctx,
        &mut archive,
        &streamer,
        &summarizer,
        &suite,
        cancel,
        move |event| {
            trajectory_recorder.record_turn_event(&trajectory_meta_ev, &event);
            match event {
                TurnEvent::TextDelta { text } => {
                    if let Ok(mut buf) = final_text_ev.lock() {
                        buf.push_str(&text);
                    }
                }
                TurnEvent::UserMessageInjected { text, .. } => {
                    if !text.trim().is_empty() {
                        append_mode_session_message(
                            &state_ev,
                            &run_ev.session_id,
                            MessageRole::User,
                            &text,
                        );
                    }
                    let (f, a, r) = cached_stats_ev.lock().map(|g| *g).unwrap_or((0, 0, 0));
                    emit_persistent_progress(
                        &state_ev,
                        &run_ev,
                        "working",
                        &format!("Cycle {cycle_index} · Applied early steering mid-cycle"),
                        None,
                        f,
                        a,
                        r,
                        None,
                    );
                }
                TurnEvent::ToolCall {
                    name,
                    arguments_json,
                    ..
                } => {
                    let activity = format_tool_activity(&name, &arguments_json);
                    let (f, a, r) = cached_stats_ev.lock().map(|g| *g).unwrap_or((0, 0, 0));
                    emit_persistent_progress(
                        &state_ev,
                        &run_ev,
                        "working",
                        &format!("Cycle {cycle_index} · {activity}"),
                        None,
                        f,
                        a,
                        r,
                        None,
                    );
                }
                TurnEvent::ToolResult { name, .. } => {
                    let activity = post_tool_status_phrase(&name);
                    let (f, a, r) = if tool_may_mutate_overlay(&name) {
                        let stats = overlay_stats(&overlay_ev, &roots_ev);
                        if let Ok(mut guard) = cached_stats_ev.lock() {
                            *guard = stats;
                        }
                        stats
                    } else {
                        cached_stats_ev.lock().map(|g| *g).unwrap_or((0, 0, 0))
                    };
                    emit_persistent_progress(
                        &state_ev,
                        &run_ev,
                        "working",
                        &format!("Cycle {cycle_index} · {activity}"),
                        None,
                        f,
                        a,
                        r,
                        None,
                    );
                }
                _ => {}
            }
        },
    )
    .await;
    state.trajectories.flush().await;
    let turn = turn_res.map_err(|err| err.to_string())?;

    let captured = final_text
        .lock()
        .map(|g| g.trim().to_string())
        .unwrap_or_default();
    let text = if captured.is_empty() {
        extract_last_assistant_text(&archive)
    } else {
        captured
    };

    Ok(CycleTurnOutput {
        final_text: text,
        input_tokens: turn.total_usage.input_tokens,
        output_tokens: turn.total_usage.output_tokens,
        cost_usd: turn.total_cost.amount_usd,
    })
}

#[allow(clippy::too_many_arguments)]
async fn run_acp_persistent_cycle(
    state: &AppState,
    run: &PersistentRunRecord,
    cycle_index: u32,
    cycle_overlay_prompt: &str,
    spec: &ArenaContenderSpec,
    isolation: IsolationLevel,
    workspace_roots: &[PathBuf],
    overlay: Arc<WorkspaceOverlay>,
    cancel: CancellationToken,
) -> Result<CycleTurnOutput, String> {
    let primary_root = workspace_roots.first().cloned();
    let mut shadow_dir: Option<PathBuf> = None;

    let effective_cwd = match (isolation, primary_root.as_deref()) {
        (IsolationLevel::OverlayCow, Some(root)) => {
            let dir = state
                .data_dir
                .join("persistent-acp-shadows")
                .join(format!("{}-c{cycle_index}", run.id));
            let root_owned = root.to_path_buf();
            let dir_owned = dir.clone();
            let overlay_sync = Arc::clone(&overlay);
            tokio::task::spawn_blocking(move || -> Result<(), String> {
                std::fs::create_dir_all(&dir_owned)
                    .map_err(|err| format!("Failed to create ACP shadow dir: {err}"))?;
                if let Err(err) = sync_workspace_into_slot(&root_owned, &dir_owned) {
                    let _ = std::fs::remove_dir_all(&dir_owned);
                    return Err(format!("Failed to sync ACP shadow workspace: {err}"));
                }
                for (abs_path, bytes) in overlay_sync.entries_snapshot() {
                    if let Ok(rel) = abs_path.strip_prefix(&root_owned) {
                        let target = dir_owned.join(rel);
                        if let Some(parent) = target.parent() {
                            let _ = std::fs::create_dir_all(parent);
                        }
                        let _ = std::fs::write(target, bytes);
                    }
                }
                Ok(())
            })
            .await
            .map_err(|err| format!("ACP shadow sync task failed: {err}"))??;
            shadow_dir = Some(dir.clone());
            dir
        }
        (_, Some(root)) => root.to_path_buf(),
        (_, None) => state.data_dir.clone(),
    };

    let outcome = async {
        let desc = ExternalRuntimeHub::resolve_runtime_by_provider_id(&state.db, &spec.provider_id)
            .ok_or_else(|| format!("Unknown external runtime provider '{}'.", spec.provider_id))?;
        let account_id =
            ExternalRuntimeHub::resolve_account_id(&state.db, &desc, spec.credential_id.as_deref());

        if matches!(
            desc.protocol,
            seri_core::ExternalRuntimeProtocol::CodexAppServer
                | seri_core::ExternalRuntimeProtocol::ClaudeStreamJson
        ) {
            let is_readonly = isolation == IsolationLevel::SharedReadOnly;
            let codex_prompt = format!(
                "Goal: {}\n\n{cycle_overlay_prompt}\n\nExecute Cycle {cycle_index}/{} inside {}. Summarize your concrete progress and verification findings.",
                run.goal,
                run.max_cycles,
                effective_cwd.display()
            );
            let out = if desc.protocol == seri_core::ExternalRuntimeProtocol::CodexAppServer {
                run_codex_mode_turn(
                    state,
                    &account_id,
                    &effective_cwd,
                    &spec.model_id,
                    &codex_prompt,
                    is_readonly,
                    PERSISTENT_ACP_CYCLE_TIMEOUT,
                    cancel,
                )
                .await?
            } else {
                crate::mode_runner::run_claude_cli_mode_turn(
                    state,
                    &account_id,
                    &effective_cwd,
                    &spec.model_id,
                    &codex_prompt,
                    is_readonly,
                    PERSISTENT_ACP_CYCLE_TIMEOUT,
                    cancel,
                )
                .await?
            };
            return Ok(CycleTurnOutput {
                final_text: out.text.trim().to_string(),
                input_tokens: out.input_tokens,
                output_tokens: out.output_tokens,
                cost_usd: None,
            });
        }

        let slot = state.acp.acp_slot(&state.db, &desc.id, &account_id)?;
        let client = slot.ensure_connected(&state.db, &state.data_dir).await?;
        let created = client
            .session_new(
                AcpSessionNewParams {
                    cwd: effective_cwd.to_string_lossy().into_owned(),
                    mcp_servers: Vec::new(),
                },
                DEFAULT_ACP_REQUEST_TIMEOUT,
            )
            .await
            .map_err(|err| {
                format_acp_error(
                    &desc.display_name,
                    "session/new",
                    &err,
                    &client.stderr_tail(),
                )
            })?;
        slot.mark_session_known(&created.session_id);

        if !spec.model_id.trim().is_empty()
            && client
                .session_set_config_option(
                    &created.session_id,
                    "model",
                    spec.model_id.trim(),
                    DEFAULT_ACP_REQUEST_TIMEOUT,
                )
                .await
                .is_err()
        {
            let _ = client
                .session_set_model(
                    &created.session_id,
                    spec.model_id.trim(),
                    DEFAULT_ACP_REQUEST_TIMEOUT,
                )
                .await;
        }

        let desired_mode = match isolation {
            IsolationLevel::SharedReadOnly => "default",
            IsolationLevel::OverlayCow => "auto",
        };
        let _ = client
            .session_set_mode(
                &created.session_id,
                desired_mode,
                DEFAULT_ACP_REQUEST_TIMEOUT,
            )
            .await;

        let prompt_text = format!(
            "Goal: {}\n\n{cycle_overlay_prompt}\n\nExecute Cycle {cycle_index}/{} inside {}. Summarize your concrete progress and verification findings.",
            run.goal,
            run.max_cycles,
            effective_cwd.display()
        );

        state.trajectories.ensure_background_writer();
        let trajectory_meta = TrajectoryTurnMeta {
            session_id: run.session_id.clone(),
            project_id: run.project_id.clone(),
            provider_id: spec.provider_id.clone(),
            model_id: spec.model_id.clone(),
            model_tier: classify_model_tier(
                &spec.provider_id,
                &spec.model_id,
                spec.credential_kind,
            ),
            credential_kind: spec.credential_kind,
            mode: Some("persistent".to_string()),
        };
        state.trajectories.record_turn_start(
            &trajectory_meta,
            false,
            spec.reasoning_effort.map(|e| e.as_str()),
            "standard",
        );
        let traj_pump = state.trajectories.clone();
        let traj_meta_pump = trajectory_meta.clone();
        let started_acp = Instant::now();

        let (_reg, mut rx) = slot.register_turn_listener(&created.session_id);
        let state_ev = state.clone();
        let run_ev = run.clone();
        let is_readonly = isolation == IsolationLevel::SharedReadOnly;
        let project_policy = resolve_effective_policy(&state.db, &run.project_id)?;
        let acp_allowed_roots: Vec<PathBuf> = if let Some(ref dir) = shadow_dir {
            vec![dir.clone()]
        } else {
            workspace_roots.to_vec()
        };

        let pump = tokio::spawn(async move {
            let mut text = String::new();
            let mut tool_names: HashMap<String, String> = HashMap::new();
            while let Some(ev) = rx.recv().await {
                match ev {
                    AcpSessionEvent::SessionUpdate(AcpSessionUpdate::AgentMessageChunk {
                        text: chunk,
                    }) => text.push_str(&chunk),
                    AcpSessionEvent::SessionUpdate(AcpSessionUpdate::ToolCall {
                        tool_call_id,
                        title,
                        kind,
                        raw_input,
                        ..
                    }) => {
                        let call_id = if tool_call_id.is_empty() {
                            format!("persistent-acp-{}", uuid::Uuid::new_v4())
                        } else {
                            tool_call_id
                        };
                        let args_json = raw_input
                            .as_ref()
                            .and_then(|v| serde_json::to_string(v).ok())
                            .unwrap_or_else(|| "{}".to_string());
                        tool_names.insert(call_id.clone(), title.clone());
                        traj_pump.record_turn_event(
                            &traj_meta_pump,
                            &TurnEvent::ToolCall {
                                call_id,
                                name: title.clone(),
                                arguments_json: args_json,
                            },
                        );
                        let activity =
                            format_acp_activity(&title, kind.as_deref(), raw_input.as_ref());
                        emit_persistent_progress(
                            &state_ev,
                            &run_ev,
                            "working",
                            &format!("Cycle {cycle_index} · {activity}"),
                            None,
                            0,
                            0,
                            0,
                            None,
                        );
                    }
                    AcpSessionEvent::SessionUpdate(AcpSessionUpdate::ToolCallUpdate {
                        tool_call_id,
                        title,
                        status,
                        content,
                        raw_output,
                        is_error,
                    }) => {
                        if matches!(
                            status.as_deref(),
                            Some("completed" | "failed" | "error" | "rejected")
                        ) {
                            let name = title
                                .or_else(|| tool_names.get(&tool_call_id).cloned())
                                .unwrap_or_else(|| "ACP tool".to_string());
                            let preview = content
                                .or_else(|| raw_output.and_then(|v| serde_json::to_string(&v).ok()))
                                .unwrap_or_else(|| {
                                    status.clone().unwrap_or_else(|| "completed".to_string())
                                });
                            traj_pump.record_turn_event(
                                &traj_meta_pump,
                                &TurnEvent::ToolResult {
                                    call_id: tool_call_id,
                                    name,
                                    output_preview: preview,
                                    is_error,
                                },
                            );
                        }
                    }
                    AcpSessionEvent::PermissionRequest { request, responder } => {
                        let allow = if is_readonly {
                            is_readonly_acp_request(&request, &acp_allowed_roots, &project_policy)
                        } else {
                            is_safe_isolated_acp_request(
                                &request,
                                &acp_allowed_roots,
                                &project_policy,
                            )
                        };
                        let outcome = select_acp_permission_outcome(allow, &request.options);
                        let _ = responder.respond(outcome);
                    }
                    AcpSessionEvent::TransportClosed { .. } => break,
                    _ => {}
                }
            }
            text
        });

        let prompt_res = match client
            .session_prompt(
                &created.session_id,
                vec![AcpPromptBlock::Text { text: prompt_text }],
                cancel,
                PERSISTENT_ACP_CYCLE_TIMEOUT,
            )
            .await
        {
            Ok(res) => res,
            Err(err) => {
                let msg = format_acp_error(
                    &desc.display_name,
                    "session/prompt",
                    &err,
                    &client.stderr_tail(),
                );
                state.trajectories.record_turn_event(
                    &trajectory_meta,
                    &TurnEvent::Error {
                        message: msg.clone(),
                    },
                );
                state.trajectories.flush().await;
                return Err(msg);
            }
        };
        tokio::time::sleep(Duration::from_millis(150)).await;
        drop(_reg);
        let assistant_text = pump.await.unwrap_or_default();
        let usage = TokenUsage {
            input_tokens: prompt_res.input_tokens,
            output_tokens: prompt_res.output_tokens,
            ..Default::default()
        };
        let cost = CostReport {
            amount_usd: None,
            status: CostStatus::Included,
            source: spec.provider_id.clone(),
        };
        state.trajectories.record_turn_event(
            &trajectory_meta,
            &TurnEvent::Usage {
                usage,
                cost: cost.clone(),
                served_provider: spec.provider_id.clone(),
                latency_ms: u32::try_from(started_acp.elapsed().as_millis()).unwrap_or(u32::MAX),
            },
        );
        state.trajectories.record_turn_event(
            &trajectory_meta,
            &TurnEvent::Done {
                reason: DoneReason::NoToolCall,
                total_usage: usage,
                total_cost: cost,
            },
        );
        state.trajectories.flush().await;
        Ok(CycleTurnOutput {
            final_text: assistant_text.trim().to_string(),
            input_tokens: prompt_res.input_tokens,
            output_tokens: prompt_res.output_tokens,
            cost_usd: None,
        })
    }
    .await;

    if let (Some(root), Some(dir)) = (primary_root.clone(), shadow_dir.take()) {
        let overlay_capture = Arc::clone(&overlay);
        let _ = tokio::task::spawn_blocking(move || {
            let _ = capture_directory_changes_into_overlay(&root, &dir, &overlay_capture);
            let _ = std::fs::remove_dir_all(&dir);
        })
        .await;
    }

    outcome
}

async fn run_cycle_verify(
    verify_slot: &VerifySlot,
    verify_command: Option<&str>,
    workspace_roots: &[PathBuf],
    overlay: &Arc<WorkspaceOverlay>,
    cancel: CancellationToken,
) -> Option<VerifySlotOutcome> {
    let cmd = verify_command.map(str::trim).filter(|s| !s.is_empty())?;
    let root = workspace_roots.first()?;
    match verify_slot
        .verify_overlay(
            root,
            overlay,
            cmd,
            PERSISTENT_DEFAULT_VERIFY_TIMEOUT_SECS,
            cancel,
        )
        .await
    {
        Ok(out) => Some(out),
        Err(err) => Some(VerifySlotOutcome {
            command: cmd.to_string(),
            exit_code: -1,
            passed: false,
            duration_ms: 0,
            output_preview: err.to_string(),
        }),
    }
}

async fn count_lsp_errors_with<F, Fut>(paths: Vec<PathBuf>, diagnose: F) -> u32
where
    F: Fn(PathBuf) -> Fut,
    Fut: Future<Output = u32> + Send + 'static,
{
    if paths.is_empty() {
        return 0;
    }

    let mut join_set = tokio::task::JoinSet::new();
    for path in paths.into_iter().take(PERSISTENT_MAX_LSP_OVERLAY_FILES) {
        join_set.spawn(diagnose(path));
    }

    let mut errors = 0u32;
    while let Some(res) = join_set.join_next().await {
        if let Ok(file_errors) = res {
            errors = errors.saturating_add(file_errors);
        }
    }
    errors
}

async fn count_lsp_errors_for_overlay_with<F, Fut>(
    verify_slot: &VerifySlot,
    workspace_roots: &[PathBuf],
    overlay: &Arc<WorkspaceOverlay>,
    diagnose: F,
) -> u32
where
    F: Fn(PathBuf, PathBuf) -> Fut,
    Fut: Future<Output = u32> + Send + 'static,
{
    let Some(root) = workspace_roots.first() else {
        return 0;
    };
    let written_paths: Vec<PathBuf> = overlay.entries_snapshot().into_keys().collect();
    if written_paths.is_empty() {
        return 0;
    }
    let Ok(slot_root) = verify_slot.materialize_overlay(root, overlay).await else {
        return 0;
    };
    let materialized_paths: Vec<PathBuf> = written_paths
        .iter()
        .filter_map(|abs_path| VerifySlot::map_overlay_path(abs_path, root, &slot_root))
        .collect();
    count_lsp_errors_with(materialized_paths, |slot_file| {
        diagnose(slot_root.clone(), slot_file)
    })
    .await
}

async fn count_lsp_errors_for_overlay(
    state: &AppState,
    verify_slot: &VerifySlot,
    workspace_roots: &[PathBuf],
    overlay: &Arc<WorkspaceOverlay>,
    cancel: &CancellationToken,
) -> u32 {
    if !state.lsp.config().enabled {
        return 0;
    }
    count_lsp_errors_for_overlay_with(
        verify_slot,
        workspace_roots,
        overlay,
        |slot_root, slot_file| {
            let lsp = Arc::clone(&state.lsp);
            let cancel = cancel.clone();
            async move {
                let Some((_server, diags)) = lsp
                    .post_edit_diagnostics(
                        &slot_root,
                        &slot_file,
                        Some(Duration::from_millis(PERSISTENT_LSP_DIAGNOSTIC_WAIT_MS)),
                        &cancel,
                    )
                    .await
                else {
                    return 0;
                };
                let count = diags
                    .into_iter()
                    .filter(|diag| diag.severity == LspSeverity::Error)
                    .count();
                u32::try_from(count).unwrap_or(u32::MAX)
            }
        },
    )
    .await
}

fn format_verify_summary(verify: Option<&VerifySlotOutcome>, lsp_errors: u32) -> Option<String> {
    let mut parts = Vec::new();
    if let Some(v) = verify {
        parts.push(format!(
            "verify `{}` {} (exit {}) — {}",
            v.command,
            if v.passed { "passed" } else { "failed" },
            v.exit_code,
            truncate_chars(&v.output_preview, 320)
        ));
    }
    if lsp_errors > 0 {
        parts.push(format!("LSP errors: {lsp_errors}"));
    }
    if parts.is_empty() {
        None
    } else {
        Some(parts.join(" | "))
    }
}

fn fallback_audit_decision(
    final_text: &str,
    verify: Option<&VerifySlotOutcome>,
    lsp_errors: u32,
) -> PersistentAuditDecision {
    let verify_ok = verify.map(|v| v.passed).unwrap_or(true) && lsp_errors == 0;
    PersistentAuditDecision {
        verdict: if verify_ok {
            PersistentAuditVerdict::Done
        } else {
            PersistentAuditVerdict::Continue
        },
        reason: if verify_ok {
            "Cycle finished with no failing checks.".to_string()
        } else {
            "Verification checks have remaining failures.".to_string()
        },
        approach_summary: truncate_chars(final_text.trim(), 160),
        verified_facts: Vec::new(),
        next_plan: None,
    }
}

fn build_persistent_system_prompt(
    model_display_name: &str,
    workspace_roots: &[PathBuf],
    isolation: IsolationLevel,
    cycle_overlay: &str,
) -> String {
    let agents_md = load_sanitized_agents_md(workspace_roots);
    let git_branch = detect_git_branch(workspace_roots);
    let local_date = current_local_date();
    let local_tz = current_local_timezone_offset();
    let mode = match isolation {
        IsolationLevel::SharedReadOnly => PromptMode::ReadOnly,
        IsolationLevel::OverlayCow => PromptMode::Interactive,
    };
    let ctx = RuntimePromptContext {
        model_display_name,
        model_tier: None,
        platform: std::env::consts::OS,
        local_date: Some(local_date.as_str()),
        local_timezone: Some(local_tz.as_str()),
        project_name: None,
        project_kind: None,
        workspace_roots,
        user_home_dir: None,
        git_branch: git_branch.as_deref(),
        permission_mode: Some(match isolation {
            IsolationLevel::SharedReadOnly => "read-only",
            IsolationLevel::OverlayCow => "auto",
        }),
        memory: agents_md.as_deref(),
        policy: None,
        overlay: Some(cycle_overlay),
    };
    let stable = build_stable_tier(mode);
    let volatile = build_volatile_tier(&ctx);
    build_system_prompt(&PromptTiers {
        stable,
        volatile,
        session_context: String::new(),
    })
}

fn persist_final_report_and_notify(
    state: &AppState,
    app: Option<&AppHandle>,
    record: &PersistentRunRecord,
    reason: Option<&str>,
) {
    let md = format_persistent_report_markdown(state, record, reason);
    append_mode_session_message(state, &record.session_id, MessageRole::Assistant, &md);

    if let Some(handle) = app {
        let title = match record.status {
            PersistentRunStatus::Completed => "Seri Persistent completed",
            PersistentRunStatus::WaitingHuman => "Seri Persistent needs your input",
            PersistentRunStatus::BudgetReached => "Seri Persistent reached budget",
            PersistentRunStatus::Failed => "Seri Persistent failed",
            _ => "Seri Persistent updated",
        };
        let body = format!(
            "{} ({}/{} cycles)",
            truncate_chars(&record.goal, 90),
            record.current_cycle,
            record.max_cycles
        );
        notify_if_unfocused(handle, state, title, &body);
    }
}

fn model_label_for(state: &AppState, record: &PersistentRunRecord) -> String {
    state
        .persistent_overlays
        .lock()
        .ok()
        .and_then(|g| g.get(&record.id).map(|s| s.model_spec.label.clone()))
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| record.model_id.clone())
}

fn format_persistent_report_markdown(
    state: &AppState,
    record: &PersistentRunRecord,
    reason: Option<&str>,
) -> String {
    let status_label = match record.status {
        PersistentRunStatus::Completed => "Completed",
        PersistentRunStatus::WaitingHuman => "Waiting for guidance",
        PersistentRunStatus::BudgetReached => "Budget reached",
        PersistentRunStatus::Cancelled => "Cancelled",
        PersistentRunStatus::Failed => "Failed",
        PersistentRunStatus::Paused => "Paused",
        _ => record.status.as_str(),
    };
    let elapsed_label = format_duration_compact(record.elapsed_active_ms / 1_000);
    let deadline_label = format_duration_compact(record.deadline_secs);
    let total_tokens = record
        .total_input_tokens
        .saturating_add(record.total_output_tokens);
    let label = model_label_for(state, record);

    let mut md = format!(
        "### Persistent Goal Report\n\n- **Status:** {status_label}\n- **Model:** {label}\n- **Progress:** {}/{} cycles · {} / {} · {} tokens\n",
        record.current_cycle, record.max_cycles, elapsed_label, deadline_label, total_tokens
    );
    if let Some(note) = reason.map(str::trim).filter(|s| !s.is_empty()) {
        md.push_str(&format!("- **Outcome:** {note}\n"));
    }
    if let Some(verify_summary) = record
        .working_ledger
        .last_verify_summary
        .as_deref()
        .filter(|s| !s.is_empty())
    {
        md.push_str(&format!("- **Last Verification:** {verify_summary}\n"));
    }

    if !record.cycles.is_empty() {
        md.push_str("\n| Cycle | Summary | Diff | Verify | Verdict |\n");
        md.push_str("| --- | --- | --- | --- | --- |\n");
        for cyc in &record.cycles {
            let verify_str = match cyc.verify_passed {
                Some(true) => "Passed",
                Some(false) => "Failed",
                None => "—",
            };
            let diff_str = if cyc.files_touched > 0 {
                format!(
                    "{}f (+{} -{})",
                    cyc.files_touched, cyc.added_lines, cyc.removed_lines
                )
            } else {
                "—".to_string()
            };
            let summary = cyc.phase_summary.replace('|', "\\|").replace('\n', " ");
            let verdict = cyc.audit_verdict.map(|v| v.as_str()).unwrap_or("—");
            md.push_str(&format!(
                "| {} | {} | {} | {} | {} |\n",
                cyc.cycle_index,
                truncate_chars(&summary, 110),
                diff_str,
                verify_str,
                verdict
            ));
        }
    }

    if !record.working_ledger.verified_facts.is_empty() {
        md.push_str("\n**Verified Findings**\n");
        for fact in record.working_ledger.verified_facts.iter().take(8) {
            md.push_str(&format!("- {fact}\n"));
        }
    }
    md
}

#[allow(clippy::too_many_arguments)]
fn emit_persistent_progress(
    state: &AppState,
    record: &PersistentRunRecord,
    phase: &str,
    activity: &str,
    verify_passed: Option<bool>,
    files_touched: u32,
    added_lines: u32,
    removed_lines: u32,
    error: Option<String>,
) {
    let lane_status = match record.status {
        PersistentRunStatus::Completed => ModeLaneState::Succeeded,
        PersistentRunStatus::Failed => ModeLaneState::Failed,
        PersistentRunStatus::Cancelled => ModeLaneState::Cancelled,
        PersistentRunStatus::Verifying | PersistentRunStatus::Auditing => ModeLaneState::Verifying,
        _ => ModeLaneState::Running,
    };
    let isolation = str_to_isolation(&record.isolation);
    let label = model_label_for(state, record);
    emit_mode_progress(
        state,
        &ModeProgressEvent {
            mode_id: "persistent".to_string(),
            run_id: record.id.clone(),
            phase: phase.to_string(),
            isolation,
            lanes: vec![ModeLaneStatus {
                lane_id: format!("cycle-{}", record.current_cycle.max(1)),
                label,
                provider_id: record.model_provider.clone(),
                model_id: record.model_id.clone(),
                status: lane_status,
                current_activity: activity.to_string(),
                files_touched,
                added_lines,
                removed_lines,
                verify_passed,
                lsp_errors: None,
                elapsed_ms: record.elapsed_active_ms,
                input_tokens: record.total_input_tokens,
                output_tokens: record.total_output_tokens,
                cost_usd: record.total_cost_usd,
                preview_text: format!(
                    "Cycle {}/{} · {}",
                    record.current_cycle,
                    record.max_cycles,
                    format_duration_compact(record.deadline_secs)
                ),
                error,
            }],
            summary: Some(activity.to_string()),
        },
    );
}

fn build_run_view(state: &AppState, record: PersistentRunRecord) -> PersistentRunView {
    let in_memory = state
        .persistent_overlays
        .lock()
        .map(|g| g.contains_key(&record.id))
        .unwrap_or(false);
    if !in_memory
        && !record.applied
        && record.status != PersistentRunStatus::Cancelled
        && persistent_overlay_snapshot_path(state, &record.id).is_file()
    {
        let _ = ensure_overlay_registered_from_record(state, &record);
    }

    let overlay_snapshot = state.persistent_overlays.lock().ok().and_then(|mut g| {
        g.get_mut(&record.id).map(|stored| {
            stored.last_accessed_seq = next_lru_seq();
            let label = if stored.model_spec.label.trim().is_empty() {
                record.model_id.clone()
            } else {
                stored.model_spec.label.clone()
            };
            (
                Arc::clone(&stored.overlay),
                stored.workspace_roots.first().cloned(),
                label,
            )
        })
    });
    let (diffs, files_touched, added_lines, removed_lines, model_label) =
        if let Some((overlay, primary_root, label)) = overlay_snapshot {
            let d = overlay.compute_diffs(primary_root.as_deref());
            let (f, a, r) = summarize_diffs(&d);
            (d, f, a, r, label)
        } else {
            (Vec::new(), 0, 0, 0, record.model_id.clone())
        };

    let isolation = str_to_isolation(&record.isolation);
    let credential_kind = str_to_credential_kind(&record.credential_kind);
    let can_resume = matches!(
        record.status,
        PersistentRunStatus::Paused
            | PersistentRunStatus::WaitingHuman
            | PersistentRunStatus::BudgetReached
            | PersistentRunStatus::Failed
    );
    let can_apply = !record.status.is_active()
        && !record.applied
        && isolation != IsolationLevel::SharedReadOnly
        && !diffs.is_empty();

    PersistentRunView {
        run_id: record.id,
        project_id: record.project_id,
        session_id: record.session_id,
        goal: record.goal,
        done_criteria: record.done_criteria,
        status: record.status,
        isolation,
        model_provider: record.model_provider,
        model_id: record.model_id,
        model_label,
        credential_kind,
        credential_id: record.credential_id,
        verify_command: record.verify_command,
        deadline_secs: record.deadline_secs,
        max_cycles: record.max_cycles,
        token_budget: record.token_budget,
        cost_budget_usd: record.cost_budget_usd,
        current_cycle: record.current_cycle,
        total_input_tokens: record.total_input_tokens,
        total_output_tokens: record.total_output_tokens,
        total_cost_usd: record.total_cost_usd,
        stagnation_count: record.stagnation_count,
        working_ledger: record.working_ledger,
        pending_steer_note: record.pending_steer_note,
        applied: record.applied,
        started_at_ms: record.started_at_ms,
        elapsed_active_ms: record.elapsed_active_ms,
        finished_at_ms: record.finished_at_ms,
        error: record.error,
        cycles: record.cycles,
        diffs,
        files_touched,
        added_lines,
        removed_lines,
        can_resume,
        can_apply,
    }
}

fn register_persistent_control(state: &AppState, run_id: &str) -> PersistentRunControl {
    let ctrl = PersistentRunControl {
        cancel: CancellationToken::new(),
        pause_requested: Arc::new(AtomicBool::new(false)),
    };
    if let Ok(mut guard) = state.persistent_cancels.lock() {
        if let Some(prev) = guard.insert(run_id.to_string(), ctrl.clone()) {
            prev.cancel.cancel();
        }
    }
    ctrl
}

fn register_persistent_overlay(
    state: &AppState,
    run_id: &str,
    mut stored: StoredPersistentOverlay,
) {
    let active_ids: HashSet<String> = state
        .persistent_cancels
        .lock()
        .map(|g| g.keys().cloned().collect())
        .unwrap_or_default();
    if let Ok(mut guard) = state.persistent_overlays.lock() {
        evict_lru_inactive(
            &mut guard,
            PERSISTENT_MAX_STORED_OVERLAYS,
            run_id,
            |id, _| active_ids.contains(id),
            |entry| entry.last_accessed_seq,
        );
        stored.last_accessed_seq = next_lru_seq();
        guard.insert(run_id.to_string(), stored);
    }
}

fn persistent_overlay_snapshot_path(state: &AppState, run_id: &str) -> PathBuf {
    state
        .data_dir
        .join("overlays")
        .join(format!("persistent-{run_id}.json"))
}

fn persist_persistent_overlay_snapshot(state: &AppState, run_id: &str, overlay: &WorkspaceOverlay) {
    let path = persistent_overlay_snapshot_path(state, run_id);
    if overlay.is_empty() {
        let _ = std::fs::remove_file(path);
    } else {
        let _ = overlay.save_snapshot(&path);
    }
}

fn delete_persistent_overlay_snapshot(state: &AppState, run_id: &str) -> bool {
    std::fs::remove_file(persistent_overlay_snapshot_path(state, run_id)).is_ok()
}

fn ensure_overlay_registered_from_record(
    state: &AppState,
    record: &PersistentRunRecord,
) -> Result<(), String> {
    let exists = state
        .persistent_overlays
        .lock()
        .map(|g| g.contains_key(&record.id))
        .unwrap_or(false);
    if exists {
        return Ok(());
    }
    let project = state
        .db
        .get_project(&record.project_id)
        .map_err(|e| e.to_string())?
        .ok_or_else(|| format!("Project '{}' not found.", record.project_id))?;
    let defaults = get_persistent_defaults_impl(state, Some(&record.project_id))?;
    let snapshot_path = persistent_overlay_snapshot_path(state, &record.id);
    let overlay = if snapshot_path.is_file() {
        WorkspaceOverlay::load_snapshot(&snapshot_path).unwrap_or_else(|_| WorkspaceOverlay::new())
    } else {
        WorkspaceOverlay::new()
    };
    register_persistent_overlay(
        state,
        &record.id,
        StoredPersistentOverlay {
            workspace_roots: project.roots.iter().map(PathBuf::from).collect(),
            overlay: Arc::new(overlay),
            model_spec: ArenaContenderSpec {
                label: record.model_id.clone(),
                provider_id: record.model_provider.clone(),
                model_id: record.model_id.clone(),
                credential_kind: str_to_credential_kind(&record.credential_kind),
                credential_id: record.credential_id.clone(),
                reasoning_effort: None,
            },
            enable_self_audit: defaults.enable_self_audit,
            verify_slot: Arc::new(VerifySlot::new(
                state.data_dir.join("persistent-verify-slots"),
            )),
            last_accessed_seq: next_lru_seq(),
        },
    );
    Ok(())
}

fn get_stored_overlay(
    state: &AppState,
    record: &PersistentRunRecord,
) -> Result<StoredPersistentOverlay, String> {
    ensure_overlay_registered_from_record(state, record)?;
    let mut guard = state
        .persistent_overlays
        .lock()
        .map_err(|_| "Persistent overlays lock poisoned.".to_string())?;
    let stored = guard
        .get_mut(&record.id)
        .ok_or_else(|| format!("Overlay missing for Persistent run '{}'.", record.id))?;
    stored.last_accessed_seq = next_lru_seq();
    Ok(stored.clone())
}

fn overlay_stats(overlay: &WorkspaceOverlay, roots: &[PathBuf]) -> (u32, u32, u32) {
    let diffs = overlay.compute_diffs(roots.first().map(PathBuf::as_path));
    summarize_diffs(&diffs)
}

fn isolation_to_str(level: IsolationLevel) -> &'static str {
    match level {
        IsolationLevel::SharedReadOnly => "shared-read-only",
        IsolationLevel::OverlayCow => "overlay-cow",
    }
}

fn str_to_isolation(raw: &str) -> IsolationLevel {
    match raw {
        "shared-read-only" => IsolationLevel::SharedReadOnly,
        _ => IsolationLevel::OverlayCow,
    }
}

fn credential_kind_to_str(kind: CredentialKind) -> &'static str {
    match kind {
        CredentialKind::ApiKey => "api-key",
        CredentialKind::Subscription => "subscription",
        CredentialKind::Local => "local",
    }
}

fn str_to_credential_kind(raw: &str) -> CredentialKind {
    match raw {
        "subscription" => CredentialKind::Subscription,
        "local" => CredentialKind::Local,
        _ => CredentialKind::ApiKey,
    }
}

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| i64::try_from(d.as_millis()).unwrap_or(i64::MAX))
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::AtomicU32;

    use seri_storage::models::{CreateProjectInput, CreateSessionInput};
    use seri_storage::secrets::MemorySecretStore;
    use tempfile::tempdir;

    use super::*;

    struct ScriptedCycleRunner {
        seen_overlays: Arc<StdMutex<Vec<String>>>,
        write_good_on_cycle: u32,
        tokens_per_cycle: u64,
    }

    impl PersistentCycleRunner for ScriptedCycleRunner {
        fn run_cycle<'a>(
            &'a self,
            _state: &'a AppState,
            _run: &'a PersistentRunRecord,
            cycle_index: u32,
            cycle_overlay_prompt: String,
            _spec: &'a ArenaContenderSpec,
            _isolation: IsolationLevel,
            workspace_roots: &'a [PathBuf],
            overlay: Arc<WorkspaceOverlay>,
            _cancel: CancellationToken,
        ) -> CycleFuture<'a> {
            Box::pin(async move {
                self.seen_overlays
                    .lock()
                    .unwrap()
                    .push(cycle_overlay_prompt);
                if cycle_index >= self.write_good_on_cycle {
                    if let Some(root) = workspace_roots.first() {
                        overlay.write_bytes(
                            &root.join("solution.txt"),
                            b"fixed-with-pivot\n".to_vec(),
                        );
                    }
                }
                Ok(CycleTurnOutput {
                    final_text: format!("Finished work for cycle {cycle_index}"),
                    input_tokens: self.tokens_per_cycle / 2,
                    output_tokens: self.tokens_per_cycle / 2,
                    cost_usd: Some(0.01),
                })
            })
        }
    }

    struct ScriptedSelfAuditor {
        approve_on_cycle: u32,
        calls: AtomicU32,
    }

    impl PersistentSelfAuditor for ScriptedSelfAuditor {
        fn audit<'a>(
            &'a self,
            _state: &'a AppState,
            _run_id: &'a str,
            _spec: &'a ArenaContenderSpec,
            _audit_prompt: String,
            _cancel: CancellationToken,
        ) -> AuditFuture<'a> {
            Box::pin(async move {
                let n = self.calls.fetch_add(1, Ordering::SeqCst) + 1;
                if n >= self.approve_on_cycle {
                    Ok(PersistentAuditDecision {
                        verdict: PersistentAuditVerdict::Done,
                        reason: "All criteria satisfied with concrete diff.".to_string(),
                        approach_summary: format!("Cycle {n} solved goal"),
                        verified_facts: vec!["solution.txt updated".to_string()],
                        next_plan: None,
                    })
                } else {
                    Ok(PersistentAuditDecision {
                        verdict: PersistentAuditVerdict::Continue,
                        reason: "Not ready yet.".to_string(),
                        approach_summary: format!("Cycle {n} explored"),
                        verified_facts: Vec::new(),
                        next_plan: Some("try another angle".to_string()),
                    })
                }
            })
        }
    }

    fn setup_state() -> (
        tempfile::TempDir,
        tempfile::TempDir,
        AppState,
        String,
        String,
    ) {
        let data_dir = tempdir().unwrap();
        let ws_dir = tempdir().unwrap();
        std::fs::write(ws_dir.path().join("solution.txt"), "initial\n").unwrap();
        let state = AppState::init_with_secrets(
            data_dir.path().to_path_buf(),
            Arc::new(MemorySecretStore::new()),
        )
        .unwrap();
        let project = state
            .db
            .create_project(CreateProjectInput {
                name: "Persistent Test".to_string(),
                roots: vec![ws_dir.path().to_string_lossy().into_owned()],
            })
            .unwrap();
        let session = state
            .db
            .create_session(CreateSessionInput {
                project_id: project.id.clone(),
                title: Some("Persistent · Goal".to_string()),
            })
            .unwrap();
        (data_dir, ws_dir, state, project.id, session.id)
    }

    #[tokio::test]
    async fn persistent_multi_cycle_pivot_complete_apply_and_undo() {
        let (_data_dir, ws_dir, state, project_id, session_id) = setup_state();
        let created = state
            .db
            .insert_persistent_run(CreatePersistentRunInput {
                project_id: project_id.clone(),
                session_id: session_id.clone(),
                goal: "Produce fixed solution.txt".to_string(),
                done_criteria: vec!["solution.txt contains fixed-with-pivot".to_string()],
                isolation: "overlay-cow".to_string(),
                model_provider: "openai".to_string(),
                model_id: "gpt-5.6-luna".to_string(),
                credential_kind: "api-key".to_string(),
                credential_id: None,
                verify_command: None,
                deadline_secs: 3600,
                max_cycles: 6,
                token_budget: None,
                cost_budget_usd: None,
                working_ledger: WorkingLedger {
                    goal: "Produce fixed solution.txt".to_string(),
                    ..Default::default()
                },
            })
            .unwrap();
        let run_id = created.id;
        let spec = ArenaContenderSpec {
            label: "GPT-5.6-Luna".to_string(),
            provider_id: "openai".to_string(),
            model_id: "gpt-5.6-luna".to_string(),
            credential_kind: CredentialKind::ApiKey,
            credential_id: None,
            reasoning_effort: None,
        };
        register_persistent_overlay(
            &state,
            &run_id,
            StoredPersistentOverlay {
                workspace_roots: vec![ws_dir.path().to_path_buf()],
                overlay: Arc::new(WorkspaceOverlay::new()),
                model_spec: spec,
                enable_self_audit: true,
                verify_slot: Arc::new(VerifySlot::new(
                    state.data_dir.join("persistent-verify-slots"),
                )),
                last_accessed_seq: next_lru_seq(),
            },
        );
        let control = register_persistent_control(&state, &run_id);

        let seen = Arc::new(StdMutex::new(Vec::new()));
        let runner = ScriptedCycleRunner {
            seen_overlays: Arc::clone(&seen),
            write_good_on_cycle: 3,
            tokens_per_cycle: 100,
        };
        let auditor = ScriptedSelfAuditor {
            approve_on_cycle: 3,
            calls: AtomicU32::new(0),
        };

        let view = execute_persistent_loop(&state, None, &run_id, control, &runner, &auditor, 0)
            .await
            .unwrap();
        assert_eq!(view.status, PersistentRunStatus::Completed);
        assert_eq!(view.current_cycle, 3);
        assert_eq!(view.cycles.len(), 3);
        assert_eq!(
            view.cycles[1].audit_verdict,
            Some(PersistentAuditVerdict::Pivot)
        );
        assert_eq!(
            view.cycles[2].audit_verdict,
            Some(PersistentAuditVerdict::Done)
        );
        assert!(view.can_apply);

        // Cycle 3 overlay must contain the stagnation pivot block after 2 flat cycles!
        let overlays = seen.lock().unwrap();
        assert!(overlays[2].contains("<stagnation_pivot>"));

        // Disk is untouched before Apply.
        assert_eq!(
            std::fs::read_to_string(ws_dir.path().join("solution.txt")).unwrap(),
            "initial\n"
        );

        let applied = apply_persistent_run_impl(&state, &run_id).unwrap();
        assert_eq!(applied.applied_files, vec!["solution.txt"]);
        assert_eq!(
            std::fs::read_to_string(ws_dir.path().join("solution.txt")).unwrap(),
            "fixed-with-pivot\n"
        );

        // Undo via CheckpointStore restores original content cleanly.
        let checkpoints = state.db.list_checkpoints(&session_id).unwrap();
        assert!(!checkpoints.is_empty());
        state
            .checkpoints
            .restore_checkpoint(
                &session_id,
                &project_id,
                &checkpoints[0].id,
                &state.eol_cache,
            )
            .unwrap();
        assert_eq!(
            std::fs::read_to_string(ws_dir.path().join("solution.txt")).unwrap(),
            "initial\n"
        );

        // Audit trail report persisted in session transcript.
        let archive = ConversationArchive::load_from_db(&state.db, &session_id).unwrap();
        let all_text = format!("{:?}", archive.messages);
        assert!(all_text.contains("Persistent Goal Report"));
        assert!(all_text.contains("Persistent Changes Applied"));
    }

    #[tokio::test]
    async fn persistent_enforces_hard_token_budget_and_supports_defaults_roundtrip() {
        let (_data_dir, ws_dir, state, project_id, session_id) = setup_state();
        let saved = save_persistent_defaults_impl(
            &state,
            Some(&project_id),
            PersistentDefaultsConfig {
                deadline_secs: 7200,
                max_cycles: 8,
                token_budget: Some(250),
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(saved.deadline_secs, 7200);
        assert_eq!(
            get_persistent_defaults_impl(&state, Some(&project_id))
                .unwrap()
                .max_cycles,
            8
        );

        let created = state
            .db
            .insert_persistent_run(CreatePersistentRunInput {
                project_id: project_id.clone(),
                session_id: session_id.clone(),
                goal: "Long task capped by token budget".to_string(),
                done_criteria: Vec::new(),
                isolation: "overlay-cow".to_string(),
                model_provider: "openai".to_string(),
                model_id: "gpt-5.6-luna".to_string(),
                credential_kind: "api-key".to_string(),
                credential_id: None,
                verify_command: None,
                deadline_secs: 3600,
                max_cycles: 10,
                token_budget: Some(200),
                cost_budget_usd: None,
                working_ledger: WorkingLedger {
                    goal: "Long task capped by token budget".to_string(),
                    ..Default::default()
                },
            })
            .unwrap();
        let run_id = created.id;
        register_persistent_overlay(
            &state,
            &run_id,
            StoredPersistentOverlay {
                workspace_roots: vec![ws_dir.path().to_path_buf()],
                overlay: Arc::new(WorkspaceOverlay::new()),
                model_spec: ArenaContenderSpec {
                    label: "GPT-5.6-Luna".to_string(),
                    provider_id: "openai".to_string(),
                    model_id: "gpt-5.6-luna".to_string(),
                    credential_kind: CredentialKind::ApiKey,
                    credential_id: None,
                    reasoning_effort: None,
                },
                enable_self_audit: true,
                verify_slot: Arc::new(VerifySlot::new(
                    state.data_dir.join("persistent-verify-slots"),
                )),
                last_accessed_seq: next_lru_seq(),
            },
        );
        let control = register_persistent_control(&state, &run_id);
        let runner = ScriptedCycleRunner {
            seen_overlays: Arc::new(StdMutex::new(Vec::new())),
            write_good_on_cycle: 99,
            tokens_per_cycle: 120,
        };
        let auditor = ScriptedSelfAuditor {
            approve_on_cycle: 99,
            calls: AtomicU32::new(0),
        };

        let view = execute_persistent_loop(&state, None, &run_id, control, &runner, &auditor, 0)
            .await
            .unwrap();
        assert_eq!(view.status, PersistentRunStatus::BudgetReached);
        assert_eq!(view.current_cycle, 2);
        assert!(view.can_resume);
    }

    #[tokio::test]
    async fn persistent_restart_recovery_and_steer_resume_work_cleanly() {
        let (_data_dir, ws_dir, state, project_id, session_id) = setup_state();
        let created = state
            .db
            .insert_persistent_run(CreatePersistentRunInput {
                project_id: project_id.clone(),
                session_id: session_id.clone(),
                goal: "Survive restart and apply steering".to_string(),
                done_criteria: Vec::new(),
                isolation: "overlay-cow".to_string(),
                model_provider: "openai".to_string(),
                model_id: "gpt-5.6-luna".to_string(),
                credential_kind: "api-key".to_string(),
                credential_id: None,
                verify_command: None,
                deadline_secs: 3600,
                max_cycles: 5,
                token_budget: None,
                cost_budget_usd: None,
                working_ledger: WorkingLedger {
                    goal: "Survive restart and apply steering".to_string(),
                    ..Default::default()
                },
            })
            .unwrap();
        let run_id = created.id;
        state
            .db
            .update_persistent_run(
                &run_id,
                UpdatePersistentRunPatch {
                    status: Some(PersistentRunStatus::Working),
                    current_cycle: Some(1),
                    ..Default::default()
                },
            )
            .unwrap();

        // Simulate app restart recovery.
        assert_eq!(
            state.db.mark_interrupted_persistent_runs_paused().unwrap(),
            1
        );
        let paused = get_persistent_run_by_session_impl(&state, &session_id)
            .unwrap()
            .unwrap();
        assert_eq!(paused.status, PersistentRunStatus::Paused);
        assert!(paused.can_resume);

        // Steer before resuming.
        let steered = steer_persistent_run_impl(&state, &run_id, "Focus on solution.txt").unwrap();
        assert_eq!(
            steered.pending_steer_note.as_deref(),
            Some("Focus on solution.txt")
        );

        let seen = Arc::new(StdMutex::new(Vec::new()));
        let runner = ScriptedCycleRunner {
            seen_overlays: Arc::clone(&seen),
            write_good_on_cycle: 2,
            tokens_per_cycle: 80,
        };
        let auditor = ScriptedSelfAuditor {
            approve_on_cycle: 1,
            calls: AtomicU32::new(0),
        };
        register_persistent_overlay(
            &state,
            &run_id,
            StoredPersistentOverlay {
                workspace_roots: vec![ws_dir.path().to_path_buf()],
                overlay: Arc::new(WorkspaceOverlay::new()),
                model_spec: ArenaContenderSpec {
                    label: "GPT-5.6-Luna".to_string(),
                    provider_id: "openai".to_string(),
                    model_id: "gpt-5.6-luna".to_string(),
                    credential_kind: CredentialKind::ApiKey,
                    credential_id: None,
                    reasoning_effort: None,
                },
                enable_self_audit: true,
                verify_slot: Arc::new(VerifySlot::new(
                    state.data_dir.join("persistent-verify-slots"),
                )),
                last_accessed_seq: next_lru_seq(),
            },
        );
        let control = register_persistent_control(&state, &run_id);
        let completed =
            execute_persistent_loop(&state, None, &run_id, control, &runner, &auditor, 0)
                .await
                .unwrap();
        assert_eq!(completed.status, PersistentRunStatus::Completed);
        assert_eq!(completed.current_cycle, 2);
        assert!(seen.lock().unwrap()[0].contains("Focus on solution.txt"));
    }

    #[test]
    fn persistent_overlay_lru_eviction_never_evicts_active_runs() {
        let (_data_dir, ws_dir, state, _project_id, _session_id) = setup_state();
        let make_overlay = || StoredPersistentOverlay {
            workspace_roots: vec![ws_dir.path().to_path_buf()],
            overlay: Arc::new(WorkspaceOverlay::new()),
            model_spec: ArenaContenderSpec {
                label: "GPT-5.6-Luna".to_string(),
                provider_id: "openai".to_string(),
                model_id: "gpt-5.6-luna".to_string(),
                credential_kind: CredentialKind::ApiKey,
                credential_id: None,
                reasoning_effort: None,
            },
            enable_self_audit: true,
            verify_slot: Arc::new(VerifySlot::new(
                state.data_dir.join("persistent-verify-slots"),
            )),
            last_accessed_seq: next_lru_seq(),
        };

        // Register oldest run as actively running.
        register_persistent_overlay(&state, "run-active-0", make_overlay());
        let _active_ctrl = register_persistent_control(&state, "run-active-0");

        // Fill remaining slots with idle/completed runs up to capacity (12).
        for idx in 1..PERSISTENT_MAX_STORED_OVERLAYS {
            register_persistent_overlay(&state, &format!("run-idle-{idx}"), make_overlay());
        }

        // Adding another run must evict the oldest idle run (`run-idle-1`), NOT `run-active-0`.
        register_persistent_overlay(&state, "run-new", make_overlay());
        let guard = state.persistent_overlays.lock().unwrap();
        assert!(guard.contains_key("run-active-0"));
        assert!(!guard.contains_key("run-idle-1"));
        assert!(guard.contains_key("run-new"));
        assert_eq!(guard.len(), PERSISTENT_MAX_STORED_OVERLAYS);
    }

    #[tokio::test]
    async fn count_lsp_errors_runs_up_to_six_overlay_files_in_parallel() {
        let paths: Vec<PathBuf> = (0..8)
            .map(|idx| PathBuf::from(format!("src/file_{idx}.rs")))
            .collect();
        let barrier = Arc::new(tokio::sync::Barrier::new(PERSISTENT_MAX_LSP_OVERLAY_FILES));
        let started_count = Arc::new(AtomicU32::new(0));

        let total = tokio::time::timeout(
            Duration::from_secs(2),
            count_lsp_errors_with(paths, |path| {
                let barrier = Arc::clone(&barrier);
                let started_count = Arc::clone(&started_count);
                async move {
                    started_count.fetch_add(1, Ordering::SeqCst);
                    barrier.wait().await;
                    if path.to_string_lossy().ends_with("0.rs") {
                        2
                    } else {
                        1
                    }
                }
            }),
        )
        .await
        .expect("all 6 overlay diagnostics must run concurrently to reach the barrier");

        assert_eq!(
            started_count.load(Ordering::SeqCst),
            PERSISTENT_MAX_LSP_OVERLAY_FILES as u32
        );
        assert_eq!(total, 7);

        let (_data_dir, ws_dir, state, _project_id, _session_id) = setup_state();
        let overlay = Arc::new(WorkspaceOverlay::new());
        for idx in 0..8 {
            overlay.write_bytes(
                &ws_dir.path().join(format!("notes_{idx}.txt")),
                b"hello\n".to_vec(),
            );
        }
        let verify_slot = VerifySlot::new(state.data_dir.join("persistent-verify-slots"));
        let errors = count_lsp_errors_for_overlay(
            &state,
            &verify_slot,
            &[ws_dir.path().to_path_buf()],
            &overlay,
            &CancellationToken::new(),
        )
        .await;
        assert_eq!(errors, 0);
    }

    #[tokio::test]
    async fn persistent_overlay_survives_simulated_restart_and_applies_cleanly() {
        let (_data_dir, ws_dir, state, project_id, session_id) = setup_state();
        let created = state
            .db
            .insert_persistent_run(CreatePersistentRunInput {
                project_id: project_id.clone(),
                session_id: session_id.clone(),
                goal: "Survive restart with staged edits".to_string(),
                done_criteria: vec!["solution.txt updated".to_string()],
                isolation: "overlay-cow".to_string(),
                model_provider: "openai".to_string(),
                model_id: "gpt-5.6-luna".to_string(),
                credential_kind: "api-key".to_string(),
                credential_id: None,
                verify_command: None,
                deadline_secs: 3600,
                max_cycles: 3,
                token_budget: None,
                cost_budget_usd: None,
                working_ledger: WorkingLedger {
                    goal: "Survive restart with staged edits".to_string(),
                    ..Default::default()
                },
            })
            .unwrap();
        let run_id = created.id;
        register_persistent_overlay(
            &state,
            &run_id,
            StoredPersistentOverlay {
                workspace_roots: vec![ws_dir.path().to_path_buf()],
                overlay: Arc::new(WorkspaceOverlay::new()),
                model_spec: ArenaContenderSpec {
                    label: "GPT-5.6-Luna".to_string(),
                    provider_id: "openai".to_string(),
                    model_id: "gpt-5.6-luna".to_string(),
                    credential_kind: CredentialKind::ApiKey,
                    credential_id: None,
                    reasoning_effort: None,
                },
                enable_self_audit: true,
                verify_slot: Arc::new(VerifySlot::new(
                    state.data_dir.join("persistent-verify-slots"),
                )),
                last_accessed_seq: next_lru_seq(),
            },
        );
        let control = register_persistent_control(&state, &run_id);
        let runner = ScriptedCycleRunner {
            seen_overlays: Arc::new(StdMutex::new(Vec::new())),
            write_good_on_cycle: 1,
            tokens_per_cycle: 80,
        };
        let auditor = ScriptedSelfAuditor {
            approve_on_cycle: 1,
            calls: AtomicU32::new(0),
        };

        let completed =
            execute_persistent_loop(&state, None, &run_id, control, &runner, &auditor, 0)
                .await
                .unwrap();
        assert_eq!(completed.status, PersistentRunStatus::Completed);
        let snapshot_path = persistent_overlay_snapshot_path(&state, &run_id);
        assert!(
            snapshot_path.is_file(),
            "overlay snapshot must be persisted to disk after cycle completion"
        );

        // Simulate full app restart by clearing RAM overlay map.
        state.persistent_overlays.lock().unwrap().clear();
        assert!(state.persistent_overlays.lock().unwrap().is_empty());

        // Reading the session view after restart rehydrates diffs and can_apply from disk.
        let restored_view = get_persistent_run_by_session_impl(&state, &session_id)
            .unwrap()
            .unwrap();
        assert!(restored_view.can_apply);
        assert_eq!(restored_view.files_touched, 1);

        // Simulate restart again right before Apply to verify apply_persistent_run_impl rehydrates too.
        state.persistent_overlays.lock().unwrap().clear();
        assert_eq!(
            std::fs::read_to_string(ws_dir.path().join("solution.txt")).unwrap(),
            "initial\n"
        );

        let applied = apply_persistent_run_impl(&state, &run_id).unwrap();
        assert_eq!(applied.applied_files, vec!["solution.txt"]);
        assert_eq!(
            std::fs::read_to_string(ws_dir.path().join("solution.txt")).unwrap(),
            "fixed-with-pivot\n"
        );
        assert!(
            !snapshot_path.exists(),
            "overlay snapshot must be deleted after apply"
        );

        // Verify discard removes a persisted snapshot even when RAM is empty.
        let discard_id = "run-discard-test";
        let overlay = WorkspaceOverlay::new();
        overlay.write_bytes(&ws_dir.path().join("extra.txt"), b"draft\n".to_vec());
        persist_persistent_overlay_snapshot(&state, discard_id, &overlay);
        assert!(persistent_overlay_snapshot_path(&state, discard_id).is_file());
        assert!(discard_persistent_run_impl(&state, discard_id).unwrap());
        assert!(!persistent_overlay_snapshot_path(&state, discard_id).exists());
    }

    #[tokio::test]
    async fn count_lsp_errors_for_overlay_inspects_materialized_overlay_files() {
        let (_data_dir, ws_dir, state, _project_id, _session_id) = setup_state();
        let clean_disk_file = ws_dir.path().join("main.rs");
        let deleted_disk_file = ws_dir.path().join("obsolete.rs");
        let new_overlay_file = ws_dir.path().join("created.rs");
        std::fs::write(&clean_disk_file, "fn main() {}\n").unwrap();
        std::fs::write(&deleted_disk_file, "SYNTAX_ERROR_ON_DISK\n").unwrap();

        let overlay = Arc::new(WorkspaceOverlay::new());
        overlay.write_bytes(
            &clean_disk_file,
            b"fn main() { SYNTAX_ERROR_IN_OVERLAY }\n".to_vec(),
        );
        overlay.write_bytes(
            &new_overlay_file,
            b"fn extra() { SYNTAX_ERROR_IN_NEW_FILE }\n".to_vec(),
        );
        overlay.delete_path(&deleted_disk_file);

        let verify_slot = VerifySlot::new(state.data_dir.join("persistent-verify-slots"));
        let inspected_roots = Arc::new(StdMutex::new(Vec::<PathBuf>::new()));
        let inspected_roots_cl = Arc::clone(&inspected_roots);

        let errors = count_lsp_errors_for_overlay_with(
            &verify_slot,
            &[ws_dir.path().to_path_buf()],
            &overlay,
            move |slot_root, slot_file| {
                let inspected_roots = Arc::clone(&inspected_roots_cl);
                async move {
                    inspected_roots.lock().unwrap().push(slot_root.clone());
                    let text = std::fs::read_to_string(&slot_file).unwrap_or_default();
                    if text.contains("SYNTAX_ERROR") {
                        1
                    } else {
                        0
                    }
                }
            },
        )
        .await;

        // Both modified and newly created overlay files contain errors; deleted base file is skipped.
        assert_eq!(errors, 2);
        // Diagnostics ran against the isolated VerifySlot root, never the untouched base workspace.
        let roots = inspected_roots.lock().unwrap();
        assert_eq!(roots.len(), 2);
        assert!(roots.iter().all(|r| r != ws_dir.path()));
        // Base disk file remains completely untouched.
        assert_eq!(
            std::fs::read_to_string(&clean_disk_file).unwrap(),
            "fn main() {}\n"
        );
        assert!(deleted_disk_file.exists());
    }

    #[test]
    fn transient_cycle_error_classifier_distinguishes_retryable_and_fatal_errors() {
        assert!(is_transient_cycle_error("HTTP 429 Too Many Requests"));
        assert!(is_transient_cycle_error(
            "Provider returned 529 overloaded_error"
        ));
        assert!(is_transient_cycle_error(
            "request timed out while streaming"
        ));
        assert!(is_transient_cycle_error("connection reset by peer"));
        assert!(!is_transient_cycle_error(
            "Invalid API key (HTTP 401 Unauthorized)"
        ));
        assert!(!is_transient_cycle_error("Model 'nonexistent' not found"));
    }
}
