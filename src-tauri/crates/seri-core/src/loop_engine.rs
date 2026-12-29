use std::collections::{BTreeMap, HashMap, HashSet};
use std::future::Future;
use std::path::PathBuf;
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use futures_util::future::join_all;
use futures_util::stream::BoxStream;
use futures_util::StreamExt;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use seri_providers::{
    aggregate_costs, compute_cost, ChatMessage, ContentPart, CostReport, FinishReason, MessageRole,
    ModelPricing, ProtocolAdapterKind, ProviderClient, ProviderError, StreamChunk, StreamRequest,
    TokenUsage, ToolDefinition,
};
use seri_storage::Database;
use tokio::sync::{Mutex as AsyncMutex, OwnedMutexGuard};
use tokio_util::sync::CancellationToken;

use crate::compaction::{
    compact_conversation, CompactionHold, CompactionOutcome, SummaryGenerator,
    DEFAULT_PRESERVE_RECENT_TOKENS,
};
use crate::error::CoreError;
use crate::events::{DenialKind, DoneReason, TurnEvent};
use crate::harness::{
    build_loop_break_message, build_recovery_hint, classify_tool_failure,
    format_unknown_tool_error, is_logical_tool_failure, repair_tool_arguments_json,
    repair_tool_arguments_value, resolve_tool_name_alias, CompletionRatchetState, FailureClass,
};
use crate::history::{
    is_incomplete_tool_call_arguments, strip_unsupported_images, ConversationArchive,
};
use crate::queue::{
    format_mid_turn_steering_envelope, EarlySteerMessage, MidTurnContextSnapshot,
    TurnSteeringHandle,
};
use crate::todo::todo_list_from_messages;

pub const DEFAULT_MAX_ITERATIONS: u32 = 500;
pub const DEFAULT_COMPACTION_THRESHOLD: f32 = 0.78;
pub const DEFAULT_CONTEXT_WINDOW: u32 = 131_072;
pub const DEFAULT_MAX_CONSECUTIVE_DENIALS: u32 = 3;
pub const DEFAULT_MAX_TRANSIENT_RETRIES: u32 = 2;
pub const DEFAULT_TRANSIENT_RETRY_BASE_MS: u64 = 500;
pub const DEFAULT_DOOM_LOOP_THRESHOLD: u32 = 3;
pub const MAX_DURATION_MIN_SECS: u64 = 1;
pub const MAX_DURATION_MAX_SECS: u64 = 86_400;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct MaxDuration(u64);

impl MaxDuration {
    pub fn new(seconds: u64) -> Result<Self, CoreError> {
        if !(MAX_DURATION_MIN_SECS..=MAX_DURATION_MAX_SECS).contains(&seconds) {
            return Err(CoreError::InvalidState(format!(
                "max_duration must be between {MAX_DURATION_MIN_SECS} and {MAX_DURATION_MAX_SECS} seconds, got {seconds}"
            )));
        }
        Ok(Self(seconds))
    }

    pub const fn as_secs(self) -> u64 {
        self.0
    }

    pub const fn as_duration(self) -> Duration {
        Duration::from_secs(self.0)
    }
}

#[derive(Debug, Clone)]
pub struct TurnConfig {
    pub max_iterations: u32,
    pub compaction_threshold: f32,
    pub preserve_recent_tokens: u32,
    pub context_window: u32,
    pub max_output_tokens: Option<u32>,
    pub max_duration: Option<MaxDuration>,
    pub pricing: Option<ModelPricing>,
    pub max_consecutive_denials: u32,
    pub max_transient_retries: u32,
    pub transient_retry_base_ms: u64,
    pub doom_loop_threshold: u32,
    pub enable_completion_ratchet: bool,
}

impl Default for TurnConfig {
    fn default() -> Self {
        Self {
            max_iterations: DEFAULT_MAX_ITERATIONS,
            compaction_threshold: DEFAULT_COMPACTION_THRESHOLD,
            preserve_recent_tokens: DEFAULT_PRESERVE_RECENT_TOKENS,
            context_window: DEFAULT_CONTEXT_WINDOW,
            max_output_tokens: None,
            max_duration: None,
            pricing: None,
            max_consecutive_denials: DEFAULT_MAX_CONSECUTIVE_DENIALS,
            max_transient_retries: DEFAULT_MAX_TRANSIENT_RETRIES,
            transient_retry_base_ms: DEFAULT_TRANSIENT_RETRY_BASE_MS,
            doom_loop_threshold: DEFAULT_DOOM_LOOP_THRESHOLD,
            enable_completion_ratchet: true,
        }
    }
}

impl TurnConfig {
    pub fn usable_input_tokens(&self) -> u32 {
        let window = self.context_window.max(1);
        match self.max_output_tokens {
            Some(out) if out > 0 && out < window => window - out,
            _ => window,
        }
    }
}

#[derive(Debug, Clone)]
pub struct ToolCallContext {
    pub project_id: String,
    pub session_id: String,
    pub workspace_roots: Vec<PathBuf>,
    pub tool_call_id: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ToolUsageRollup {
    pub usage: TokenUsage,
    pub cost: CostReport,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ToolImageAttachment {
    pub media_type: String,
    pub base64_data: String,
}

#[derive(Debug, Clone, PartialEq)]
pub enum ToolExecutionOutcome {
    Ok {
        output: String,
        output_preview: String,
    },
    OkWithImages {
        output: String,
        output_preview: String,
        images: Vec<ToolImageAttachment>,
    },
    OkWithUsage {
        output: String,
        output_preview: String,
        rollup: Box<ToolUsageRollup>,
    },
    Error {
        message: String,
    },
    Denied {
        kind: DenialKind,
        reason: String,
        is_destructive: bool,
        withhold_arguments: bool,
    },
    PlanSubmitted {
        output: String,
        output_preview: String,
    },
}

pub trait ToolExecutor: Send + Sync {
    fn definitions(&self) -> Vec<ToolDefinition>;

    fn definitions_version(&self) -> u64 {
        0
    }

    fn is_read_only(&self, name: &str) -> bool;

    fn execute<'a>(
        &'a self,
        name: &'a str,
        arguments: &'a Value,
        ctx: ToolCallContext,
        cancel: CancellationToken,
    ) -> Pin<Box<dyn Future<Output = ToolExecutionOutcome> + Send + 'a>>;
}

#[derive(Debug, Default, Clone, Copy)]
pub struct NoopToolExecutor;

impl ToolExecutor for NoopToolExecutor {
    fn definitions(&self) -> Vec<ToolDefinition> {
        Vec::new()
    }

    fn is_read_only(&self, _name: &str) -> bool {
        false
    }

    fn execute<'a>(
        &'a self,
        name: &'a str,
        _arguments: &'a Value,
        _ctx: ToolCallContext,
        _cancel: CancellationToken,
    ) -> Pin<Box<dyn Future<Output = ToolExecutionOutcome> + Send + 'a>> {
        let message = format!("Unknown tool \"{name}\": no matching tool definition.");
        Box::pin(async move { ToolExecutionOutcome::Error { message } })
    }
}

pub type ProviderChunkStream = BoxStream<'static, Result<StreamChunk, ProviderError>>;
pub type StreamFuture<'a> =
    Pin<Box<dyn Future<Output = Result<ProviderChunkStream, ProviderError>> + Send + 'a>>;

pub trait ModelStreamer: Send + Sync {
    fn stream<'a>(&'a self, request: StreamRequest, cancel: CancellationToken) -> StreamFuture<'a>;
}

#[derive(Debug, Clone)]
pub struct ProviderModelStreamer {
    client: ProviderClient,
    adapter: ProtocolAdapterKind,
}

impl ProviderModelStreamer {
    pub fn new(client: ProviderClient, adapter: ProtocolAdapterKind) -> Self {
        Self { client, adapter }
    }
}

impl ModelStreamer for ProviderModelStreamer {
    fn stream<'a>(&'a self, request: StreamRequest, cancel: CancellationToken) -> StreamFuture<'a> {
        Box::pin(async move { self.client.stream(self.adapter, request, cancel).await })
    }
}

struct SessionSlot {
    turn_lock: Arc<AsyncMutex<()>>,
    active_cancel: Option<(u64, CancellationToken)>,
}

#[derive(Clone, Default)]
pub struct SessionTurnRegistry {
    inner: Arc<Mutex<RegistryState>>,
}

#[derive(Default)]
struct RegistryState {
    next_guard_id: u64,
    slots: HashMap<String, SessionSlot>,
}

impl std::fmt::Debug for SessionTurnRegistry {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SessionTurnRegistry")
            .finish_non_exhaustive()
    }
}

pub struct SessionTurnGuard {
    registry: SessionTurnRegistry,
    session_id: String,
    guard_id: u64,
    turn_cancel: CancellationToken,
    _lock_guard: OwnedMutexGuard<()>,
}

impl SessionTurnGuard {
    pub fn cancel_token(&self) -> CancellationToken {
        self.turn_cancel.clone()
    }
}

impl Drop for SessionTurnGuard {
    fn drop(&mut self) {
        if let Ok(mut state) = self.registry.inner.lock() {
            if let Some(slot) = state.slots.get_mut(&self.session_id) {
                if slot
                    .active_cancel
                    .as_ref()
                    .is_some_and(|(id, _)| *id == self.guard_id)
                {
                    slot.active_cancel = None;
                }
            }
        }
    }
}

impl SessionTurnRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    pub async fn acquire(
        &self,
        session_id: impl Into<String>,
        caller_cancel: CancellationToken,
    ) -> Option<SessionTurnGuard> {
        let session_id = session_id.into();
        let turn_lock = {
            let mut state = self.inner.lock().ok()?;
            let slot = state
                .slots
                .entry(session_id.clone())
                .or_insert_with(|| SessionSlot {
                    turn_lock: Arc::new(AsyncMutex::new(())),
                    active_cancel: None,
                });
            Arc::clone(&slot.turn_lock)
        };

        let lock_guard = tokio::select! {
            biased;
            () = caller_cancel.cancelled() => return None,
            guard = turn_lock.lock_owned() => guard,
        };

        let turn_cancel = caller_cancel.child_token();
        let guard_id = {
            let mut state = self.inner.lock().ok()?;
            state.next_guard_id = state.next_guard_id.wrapping_add(1);
            let id = state.next_guard_id;
            if let Some(slot) = state.slots.get_mut(&session_id) {
                slot.active_cancel = Some((id, turn_cancel.clone()));
            }
            id
        };

        Some(SessionTurnGuard {
            registry: self.clone(),
            session_id,
            guard_id,
            turn_cancel,
            _lock_guard: lock_guard,
        })
    }

    pub fn cancel_session(&self, session_id: &str) -> bool {
        let token = {
            let Ok(state) = self.inner.lock() else {
                return false;
            };
            state
                .slots
                .get(session_id)
                .and_then(|slot| slot.active_cancel.as_ref().map(|(_, t)| t.clone()))
        };
        if let Some(token) = token {
            token.cancel();
            true
        } else {
            false
        }
    }

    pub fn is_session_active(&self, session_id: &str) -> bool {
        let Ok(state) = self.inner.lock() else {
            return false;
        };
        state
            .slots
            .get(session_id)
            .and_then(|slot| slot.active_cancel.as_ref())
            .is_some()
    }
}

#[derive(Debug, Clone)]
pub struct TurnContext {
    pub project_id: String,
    pub session_id: String,
    pub workspace_roots: Vec<PathBuf>,
    pub base_request: StreamRequest,
    pub config: TurnConfig,
    pub compaction_hold: Option<CompactionHold>,
    pub steering: Option<TurnSteeringHandle>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct TurnOutcome {
    pub reason: DoneReason,
    pub total_usage: TokenUsage,
    pub total_cost: CostReport,
    pub compaction_hold: Option<CompactionHold>,
    pub iterations: u32,
}

struct TimerDisarm(CancellationToken);

impl Drop for TimerDisarm {
    fn drop(&mut self) {
        self.0.cancel();
    }
}

#[derive(Debug, Clone)]
struct PlannedToolCall {
    id: String,
    name: String,
    arguments: Value,
    parse_error: Option<String>,
}

#[derive(Debug, Default)]
struct PartialToolCall {
    id: Option<String>,
    name: Option<String>,
    arguments_raw: String,
}

struct StreamStepOutput {
    text: String,
    tool_calls: Vec<PlannedToolCall>,
    usage: TokenUsage,
    cost: CostReport,
    served_provider: String,
    latency_ms: u32,
    refusal: Option<String>,
}

#[allow(clippy::too_many_arguments)]
pub async fn run_turn<F>(
    ctx: TurnContext,
    archive: &mut ConversationArchive,
    db: &Database,
    registry: &SessionTurnRegistry,
    streamer: &dyn ModelStreamer,
    summarizer: &dyn SummaryGenerator,
    tools: &dyn ToolExecutor,
    cancel: CancellationToken,
    mut on_event: F,
) -> Result<TurnOutcome, CoreError>
where
    F: FnMut(TurnEvent) + Send,
{
    let Some(turn_guard) = registry.acquire(&ctx.session_id, cancel).await else {
        let total_usage = TokenUsage::default();
        let total_cost = aggregate_costs(&[]);
        on_event(TurnEvent::Done {
            reason: DoneReason::Aborted,
            total_usage,
            total_cost: total_cost.clone(),
        });
        return Ok(TurnOutcome {
            reason: DoneReason::Aborted,
            total_usage,
            total_cost,
            compaction_hold: ctx.compaction_hold,
            iterations: 0,
        });
    };

    run_turn_with_guard(
        turn_guard, ctx, archive, db, streamer, summarizer, tools, on_event,
    )
    .await
}

#[allow(clippy::too_many_arguments)]
pub async fn run_turn_with_guard<F>(
    turn_guard: SessionTurnGuard,
    ctx: TurnContext,
    archive: &mut ConversationArchive,
    db: &Database,
    streamer: &dyn ModelStreamer,
    summarizer: &dyn SummaryGenerator,
    tools: &dyn ToolExecutor,
    on_event: F,
) -> Result<TurnOutcome, CoreError>
where
    F: FnMut(TurnEvent) + Send,
{
    let turn_cancel = turn_guard.cancel_token();
    let result = run_turn_inner(
        ctx,
        archive,
        Some(db),
        streamer,
        summarizer,
        tools,
        turn_cancel,
        on_event,
    )
    .await;
    drop(turn_guard);
    result
}

#[allow(clippy::too_many_arguments)]
pub async fn run_ephemeral_loop<F>(
    ctx: TurnContext,
    archive: &mut ConversationArchive,
    streamer: &dyn ModelStreamer,
    summarizer: &dyn SummaryGenerator,
    tools: &dyn ToolExecutor,
    cancel: CancellationToken,
    on_event: F,
) -> Result<TurnOutcome, CoreError>
where
    F: FnMut(TurnEvent) + Send,
{
    run_turn_inner(
        ctx, archive, None, streamer, summarizer, tools, cancel, on_event,
    )
    .await
}

#[allow(clippy::too_many_arguments)]
async fn run_turn_inner<F>(
    ctx: TurnContext,
    archive: &mut ConversationArchive,
    db: Option<&Database>,
    streamer: &dyn ModelStreamer,
    summarizer: &dyn SummaryGenerator,
    tools: &dyn ToolExecutor,
    turn_cancel: CancellationToken,
    mut on_event: F,
) -> Result<TurnOutcome, CoreError>
where
    F: FnMut(TurnEvent) + Send,
{
    let timed_out = Arc::new(AtomicBool::new(false));
    let _timer_disarm = arm_duration_timer(
        ctx.config.max_duration,
        turn_cancel.clone(),
        Arc::clone(&timed_out),
    );

    let usable_input = ctx.config.usable_input_tokens();
    let mut compaction_hold = ctx.compaction_hold;
    let mut total_usage = TokenUsage::default();
    let mut step_costs: Vec<CostReport> = Vec::new();
    let mut withheld_tool_call_ids: HashSet<String> = HashSet::new();
    let mut last_input_tokens: u32 = 0;
    let mut consecutive_denials: u32 = 0;
    let mut consecutive_tool_errors: u32 = 0;
    let mut iterations_run: u32 = 0;
    let mut last_step_tool_signature: Option<String> = None;
    let mut identical_tool_streak: u32 = 0;
    let mut recent_step_signatures: Vec<String> = Vec::with_capacity(4);
    let mut ping_pong_streak: u32 = 0;
    let mut ratchet = CompletionRatchetState::default();
    let mut pending_ephemeral_nudge: Option<String> = None;
    let initial_task_text = extract_latest_user_text(&archive.messages);
    let mut ephemeral_user_overlays: HashMap<usize, String> = HashMap::new();

    archive.drop_incomplete_tool_calls();
    archive.close_unanswered_tool_calls();

    let mut cached_tool_version = tools.definitions_version();
    let mut cached_tool_definitions = tools.definitions();

    for iteration in 0..ctx.config.max_iterations {
        ratchet.tick_iteration();
        if turn_cancel.is_cancelled() {
            return finish_and_persist(
                stop_reason(&timed_out),
                archive,
                db,
                &ctx.session_id,
                &withheld_tool_call_ids,
                total_usage,
                &step_costs,
                compaction_hold,
                iterations_run,
                &mut on_event,
            );
        }
        iterations_run = iteration + 1;

        emit_live_trims(archive, usable_input, &mut on_event);

        let mut estimated_tokens = archive.estimate_active_window_tokens();
        if let Some(hold) = compaction_hold {
            compaction_hold = hold.tick(estimated_tokens, usable_input);
        }

        let mut compacted_this_iteration = false;
        let effective_tokens = last_input_tokens.max(estimated_tokens);
        let threshold_tokens =
            ((f64::from(usable_input) * f64::from(ctx.config.compaction_threshold)).floor())
                .max(1.0) as u32;

        if effective_tokens >= threshold_tokens && compaction_hold.is_none() {
            match compact_conversation(
                archive,
                summarizer,
                usable_input,
                ctx.config.preserve_recent_tokens,
                None,
                turn_cancel.clone(),
            )
            .await
            {
                Ok(CompactionOutcome::Compacted {
                    window_start,
                    tokens_before,
                    tokens_after,
                    usage,
                    actual_cost_usd,
                    trimmed,
                    ..
                }) => {
                    for (seq, after) in trimmed {
                        on_event(TurnEvent::MessageTrimmed {
                            seq: u32::try_from(seq).unwrap_or(u32::MAX),
                            tokens_after: after,
                        });
                    }
                    total_usage = add_usage(total_usage, usage);
                    step_costs.push(compute_cost(
                        ctx.base_request.credential_kind,
                        ctx.config.pricing.as_ref(),
                        &usage,
                        actual_cost_usd,
                    ));
                    estimated_tokens = tokens_after;
                    compacted_this_iteration = true;
                    on_event(TurnEvent::Compacted {
                        window_start: u32::try_from(window_start).unwrap_or(u32::MAX),
                        tokens_before,
                        tokens_after,
                    });
                    if let Some(hold) = CompactionHold::arm_if_low_yield(
                        tokens_after,
                        usable_input,
                        ctx.config.compaction_threshold,
                    ) {
                        compaction_hold = Some(hold);
                        on_event(TurnEvent::CompactionHeld {
                            remaining_turns: hold.remaining_turns,
                        });
                    }
                }
                Ok(CompactionOutcome::Skipped { trimmed }) => {
                    for (seq, after) in trimmed {
                        on_event(TurnEvent::MessageTrimmed {
                            seq: u32::try_from(seq).unwrap_or(u32::MAX),
                            tokens_after: after,
                        });
                    }
                }
                Err(CoreError::Cancelled) => {
                    return finish_and_persist(
                        stop_reason(&timed_out),
                        archive,
                        db,
                        &ctx.session_id,
                        &withheld_tool_call_ids,
                        total_usage,
                        &step_costs,
                        compaction_hold,
                        iterations_run,
                        &mut on_event,
                    );
                }
                Err(err) => {
                    on_event(TurnEvent::Warning {
                        message: format!("Proactive compaction skipped: {err}"),
                    });
                }
            }
        }

        let mut overflow_retried = false;
        let mut credit_retried = false;
        let mut transient_retries: u32 = 0;
        let mut retry_attempt: u32 = 0;
        let mut current_max_output = ctx
            .config
            .max_output_tokens
            .or(ctx.base_request.max_output_tokens);

        let mut step = loop {
            if turn_cancel.is_cancelled() {
                return finish_and_persist(
                    stop_reason(&timed_out),
                    archive,
                    db,
                    &ctx.session_id,
                    &withheld_tool_call_ids,
                    total_usage,
                    &step_costs,
                    compaction_hold,
                    iterations_run,
                    &mut on_event,
                );
            }

            let mut outbound = archive.active_window();
            apply_ephemeral_user_overlays(&mut outbound, archive, &ephemeral_user_overlays);
            if let Some(ref nudge) = pending_ephemeral_nudge {
                outbound.push(ChatMessage {
                    role: MessageRole::User,
                    parts: vec![ContentPart::Text {
                        text: nudge.clone(),
                    }],
                });
            }
            let removed_images = strip_unsupported_images(
                &mut outbound,
                ctx.base_request.capabilities.supports_vision,
            );
            if removed_images > 0 {
                on_event(TurnEvent::Warning {
                    message: format!(
                        "Removed {removed_images} image(s) because model '{}' does not support vision.",
                        ctx.base_request.model_id
                    ),
                });
            }

            let current_tool_version = tools.definitions_version();
            if current_tool_version != cached_tool_version {
                cached_tool_definitions = tools.definitions();
                cached_tool_version = current_tool_version;
            }

            let request = build_step_request(
                &ctx.base_request,
                outbound,
                cached_tool_definitions.clone(),
                current_max_output,
            );

            match execute_stream_step(
                streamer,
                request,
                &ctx.base_request.provider_id,
                ctx.config.pricing.as_ref(),
                turn_cancel.clone(),
                &mut on_event,
            )
            .await
            {
                Ok(step) => break step,
                Err((ProviderError::Cancelled, _)) => {
                    return finish_and_persist(
                        stop_reason(&timed_out),
                        archive,
                        db,
                        &ctx.session_id,
                        &withheld_tool_call_ids,
                        total_usage,
                        &step_costs,
                        compaction_hold,
                        iterations_run,
                        &mut on_event,
                    );
                }
                Err((
                    ProviderError::InsufficientCredits {
                        affordable_output_tokens: Some(affordable),
                        ..
                    },
                    _,
                )) if !credit_retried && current_max_output.is_none_or(|cur| affordable < cur) => {
                    credit_retried = true;
                    retry_attempt += 1;
                    current_max_output = Some(affordable);
                    on_event(TurnEvent::Retry {
                        attempt: retry_attempt,
                        reason: format!(
                            "Reducing max_output_tokens to {affordable} after insufficient credits"
                        ),
                    });
                    continue;
                }
                Err((ProviderError::ContextOverflow(detail), _)) if !overflow_retried => {
                    overflow_retried = true;
                    retry_attempt += 1;
                    on_event(TurnEvent::Retry {
                        attempt: retry_attempt,
                        reason: format!("Compacting context after overflow: {detail}"),
                    });
                    match compact_conversation(
                        archive,
                        summarizer,
                        usable_input,
                        ctx.config.preserve_recent_tokens,
                        None,
                        turn_cancel.clone(),
                    )
                    .await
                    {
                        Ok(CompactionOutcome::Compacted {
                            window_start,
                            tokens_before,
                            tokens_after,
                            usage,
                            actual_cost_usd,
                            trimmed,
                            ..
                        }) => {
                            for (seq, after) in trimmed {
                                on_event(TurnEvent::MessageTrimmed {
                                    seq: u32::try_from(seq).unwrap_or(u32::MAX),
                                    tokens_after: after,
                                });
                            }
                            total_usage = add_usage(total_usage, usage);
                            step_costs.push(compute_cost(
                                ctx.base_request.credential_kind,
                                ctx.config.pricing.as_ref(),
                                &usage,
                                actual_cost_usd,
                            ));
                            estimated_tokens = tokens_after;
                            compacted_this_iteration = true;
                            on_event(TurnEvent::Compacted {
                                window_start: u32::try_from(window_start).unwrap_or(u32::MAX),
                                tokens_before,
                                tokens_after,
                            });
                            if let Some(hold) = CompactionHold::arm_if_low_yield(
                                tokens_after,
                                usable_input,
                                ctx.config.compaction_threshold,
                            ) {
                                compaction_hold = Some(hold);
                                on_event(TurnEvent::CompactionHeld {
                                    remaining_turns: hold.remaining_turns,
                                });
                            }
                            continue;
                        }
                        Ok(CompactionOutcome::Skipped { .. }) => {
                            let err = ProviderError::ContextOverflow(detail);
                            on_event(TurnEvent::Error {
                                message: err.to_string(),
                            });
                            if let Some(db) = db {
                                if archive
                                    .persist_to_db(db, &ctx.session_id, &withheld_tool_call_ids)
                                    .is_ok()
                                {
                                    archive.mark_persisted();
                                }
                            }
                            return Err(CoreError::Provider(err));
                        }
                        Err(CoreError::Cancelled) => {
                            return finish_and_persist(
                                stop_reason(&timed_out),
                                archive,
                                db,
                                &ctx.session_id,
                                &withheld_tool_call_ids,
                                total_usage,
                                &step_costs,
                                compaction_hold,
                                iterations_run,
                                &mut on_event,
                            );
                        }
                        Err(compaction_err) => {
                            on_event(TurnEvent::Error {
                                message: compaction_err.to_string(),
                            });
                            if let Some(db) = db {
                                if archive
                                    .persist_to_db(db, &ctx.session_id, &withheld_tool_call_ids)
                                    .is_ok()
                                {
                                    archive.mark_persisted();
                                }
                            }
                            return Err(compaction_err);
                        }
                    }
                }
                Err((err, emitted_output))
                    if is_transient_provider_error(&err, emitted_output)
                        && transient_retries < ctx.config.max_transient_retries =>
                {
                    transient_retries += 1;
                    retry_attempt += 1;
                    let delay_ms = ctx
                        .config
                        .transient_retry_base_ms
                        .saturating_mul(3u64.saturating_pow(transient_retries - 1))
                        .min(10_000);
                    on_event(TurnEvent::Retry {
                        attempt: retry_attempt,
                        reason: format!(
                            "Transient provider error ({err}); retrying in {delay_ms}ms"
                        ),
                    });
                    if delay_ms > 0 {
                        tokio::select! {
                            biased;
                            () = turn_cancel.cancelled() => {
                                return finish_and_persist(
                                    stop_reason(&timed_out),
                                    archive,
                                    db,
                                    &ctx.session_id,
                                    &withheld_tool_call_ids,
                                    total_usage,
                                    &step_costs,
                                    compaction_hold,
                                    iterations_run,
                                    &mut on_event,
                                );
                            }
                            () = tokio::time::sleep(Duration::from_millis(delay_ms)) => {}
                        }
                    }
                    continue;
                }
                Err((err, _)) => {
                    if turn_cancel.is_cancelled() {
                        return finish_and_persist(
                            stop_reason(&timed_out),
                            archive,
                            db,
                            &ctx.session_id,
                            &withheld_tool_call_ids,
                            total_usage,
                            &step_costs,
                            compaction_hold,
                            iterations_run,
                            &mut on_event,
                        );
                    }
                    on_event(TurnEvent::Error {
                        message: err.to_string(),
                    });
                    if let Some(db) = db {
                        if archive
                            .persist_to_db(db, &ctx.session_id, &withheld_tool_call_ids)
                            .is_ok()
                        {
                            archive.mark_persisted();
                        }
                    }
                    return Err(CoreError::Provider(err));
                }
            }
        };

        total_usage = add_usage(total_usage, step.usage);
        step_costs.push(step.cost.clone());
        last_input_tokens = u32::try_from(step.usage.input_tokens).unwrap_or(u32::MAX);
        if compacted_this_iteration && compaction_hold.is_none() {
            if let Some(hold) = CompactionHold::arm_if_low_yield_with_baseline(
                last_input_tokens.max(estimated_tokens),
                estimated_tokens,
                usable_input,
                ctx.config.compaction_threshold,
            ) {
                compaction_hold = Some(hold);
                on_event(TurnEvent::CompactionHeld {
                    remaining_turns: hold.remaining_turns,
                });
            }
        }
        on_event(TurnEvent::Usage {
            usage: step.usage,
            cost: step.cost,
            served_provider: step.served_provider,
            latency_ms: step.latency_ms,
        });

        let had_ephemeral_nudge = pending_ephemeral_nudge.take().is_some();

        if let Some(refusal_text) = step.refusal {
            archive.push(ChatMessage {
                role: MessageRole::Assistant,
                parts: vec![ContentPart::Text { text: refusal_text }],
            });
            return finish_and_persist(
                DoneReason::ModelRefusal,
                archive,
                db,
                &ctx.session_id,
                &withheld_tool_call_ids,
                total_usage,
                &step_costs,
                compaction_hold,
                iterations_run,
                &mut on_event,
            );
        }

        for call in &mut step.tool_calls {
            if let Some(canonical) = resolve_tool_name_alias(&call.name, &cached_tool_definitions) {
                call.name = canonical;
            }
        }

        if step.tool_calls.is_empty() {
            if !step.text.is_empty() {
                if had_ephemeral_nudge
                    && archive
                        .messages
                        .last()
                        .is_some_and(|m| m.role == MessageRole::Assistant)
                {
                    let last_idx = archive.messages.len() - 1;
                    let text_to_append = step.text;
                    archive.mutate_message(last_idx, |msg| {
                        append_text_to_assistant_parts(&mut msg.parts, text_to_append);
                    });
                } else {
                    archive.push(ChatMessage {
                        role: MessageRole::Assistant,
                        parts: vec![ContentPart::Text { text: step.text }],
                    });
                }
            }

            if ctx.config.enable_completion_ratchet && !turn_cancel.is_cancelled() {
                if let Some(nudge) = ratchet.evaluate_completion_nudge(&cached_tool_definitions) {
                    pending_ephemeral_nudge = Some(nudge);
                    continue;
                }
            }

            if !turn_cancel.is_cancelled() {
                if let Some(ref steering) = ctx.steering {
                    let drained = steering.drain_pending();
                    if !drained.is_empty() {
                        inject_steering_messages(
                            drained,
                            initial_task_text.as_deref(),
                            &[],
                            steering,
                            archive,
                            db,
                            &ctx.session_id,
                            &withheld_tool_call_ids,
                            &mut ephemeral_user_overlays,
                            &mut on_event,
                        );
                        identical_tool_streak = 0;
                        ping_pong_streak = 0;
                        recent_step_signatures.clear();
                        last_step_tool_signature = None;
                        consecutive_denials = 0;
                        continue;
                    }
                }
            }

            return finish_and_persist(
                DoneReason::NoToolCall,
                archive,
                db,
                &ctx.session_id,
                &withheld_tool_call_ids,
                total_usage,
                &step_costs,
                compaction_hold,
                iterations_run,
                &mut on_event,
            );
        }

        let merge_into_prev_assistant = had_ephemeral_nudge
            && archive.messages.last().is_some_and(|m| {
                m.role == MessageRole::Assistant
                    && !m
                        .parts
                        .iter()
                        .any(|p| matches!(p, ContentPart::ToolCall { .. }))
            });
        if merge_into_prev_assistant {
            let last_idx = archive.messages.len() - 1;
            let extra_text = step.text;
            let calls_clone = step.tool_calls.clone();
            archive.mutate_message(last_idx, |msg| {
                if !extra_text.is_empty() {
                    append_text_to_assistant_parts(&mut msg.parts, extra_text);
                }
                for call in calls_clone {
                    msg.parts.push(ContentPart::ToolCall {
                        id: call.id,
                        name: call.name,
                        arguments: call.arguments,
                    });
                }
            });
        } else {
            let mut assistant_parts = Vec::with_capacity(step.tool_calls.len() + 1);
            if !step.text.is_empty() {
                assistant_parts.push(ContentPart::Text { text: step.text });
            }
            for call in &step.tool_calls {
                assistant_parts.push(ContentPart::ToolCall {
                    id: call.id.clone(),
                    name: call.name.clone(),
                    arguments: call.arguments.clone(),
                });
            }
            archive.push(ChatMessage {
                role: MessageRole::Assistant,
                parts: assistant_parts,
            });
        }

        let (doom_loop_hit, is_ping_pong_loop) = if ctx.config.doom_loop_threshold > 0 {
            let sig = step_tool_signature(&step.tool_calls);
            if last_step_tool_signature.as_deref() == Some(sig.as_str()) {
                identical_tool_streak = identical_tool_streak.saturating_add(1);
            } else {
                last_step_tool_signature = Some(sig.clone());
                identical_tool_streak = 1;
            }
            if recent_step_signatures.len() == 4 {
                recent_step_signatures.remove(0);
            }
            recent_step_signatures.push(sig);
            let ping_pong = recent_step_signatures.len() == 4
                && recent_step_signatures[0] == recent_step_signatures[2]
                && recent_step_signatures[1] == recent_step_signatures[3]
                && recent_step_signatures[0] != recent_step_signatures[1];
            if ping_pong {
                ping_pong_streak = ping_pong_streak.saturating_add(1);
            } else {
                ping_pong_streak = 0;
            }
            let identical_hit = identical_tool_streak >= ctx.config.doom_loop_threshold;
            (identical_hit || ping_pong, ping_pong && !identical_hit)
        } else {
            (false, false)
        };

        if doom_loop_hit {
            let repeated_count = if is_ping_pong_loop {
                ping_pong_streak + 1
            } else {
                identical_tool_streak
            };
            let hard_stop = if is_ping_pong_loop {
                ping_pong_streak >= 2
            } else {
                repeated_count > ctx.config.doom_loop_threshold
            };
            on_event(TurnEvent::Warning {
                message: if is_ping_pong_loop {
                    "Loop detected: alternating tool calls repeated without progress.".to_string()
                } else {
                    format!(
                        "Loop detected: identical tool call(s) repeated {repeated_count} consecutive times."
                    )
                },
            });
            let has_ask_user = cached_tool_definitions.iter().any(|d| d.name == "ask_user");
            let has_browser = cached_tool_definitions
                .iter()
                .any(|d| d.name.starts_with("browser_"));
            let mut loop_results = Vec::with_capacity(step.tool_calls.len());
            for call in &step.tool_calls {
                let message = build_loop_break_message(
                    &call.name,
                    repeated_count,
                    is_ping_pong_loop,
                    has_ask_user,
                    has_browser,
                );
                on_event(TurnEvent::ToolCall {
                    call_id: call.id.clone(),
                    name: call.name.clone(),
                    arguments_json: serde_json::to_string(&call.arguments).unwrap_or_default(),
                });
                on_event(TurnEvent::ToolResult {
                    call_id: call.id.clone(),
                    name: call.name.clone(),
                    output_preview: message.clone(),
                    is_error: true,
                });
                loop_results.push(ContentPart::ToolResult {
                    tool_call_id: call.id.clone(),
                    content: message,
                    is_error: true,
                });
            }
            archive.push(ChatMessage {
                role: MessageRole::Tool,
                parts: loop_results,
            });
            if hard_stop {
                return finish_and_persist(
                    DoneReason::RepeatedDenials,
                    archive,
                    db,
                    &ctx.session_id,
                    &withheld_tool_call_ids,
                    total_usage,
                    &step_costs,
                    compaction_hold,
                    iterations_run,
                    &mut on_event,
                );
            }
            continue;
        }

        let mut tool_results: Vec<ContentPart> = Vec::with_capacity(step.tool_calls.len());
        let mut step_images: Vec<ToolImageAttachment> = Vec::new();
        let mut answered_ids: HashSet<String> = HashSet::with_capacity(step.tool_calls.len());
        let mut read_batch: Vec<&PlannedToolCall> = Vec::new();
        let mut plan_submitted = false;
        let mut stop_after_destructive = false;
        let mut steering_deferred = false;

        for call in &step.tool_calls {
            if turn_cancel.is_cancelled() || plan_submitted || steering_deferred {
                break;
            }
            if let Some(parse_err) = &call.parse_error {
                if !read_batch.is_empty() {
                    flush_read_batch(
                        &mut read_batch,
                        &ctx,
                        tools,
                        &cached_tool_definitions,
                        turn_cancel.clone(),
                        &mut tool_results,
                        &mut step_images,
                        &mut answered_ids,
                        &mut withheld_tool_call_ids,
                        &mut consecutive_denials,
                        &mut consecutive_tool_errors,
                        &mut stop_after_destructive,
                        &mut plan_submitted,
                        &mut ratchet,
                        &mut total_usage,
                        &mut step_costs,
                        &mut on_event,
                    )
                    .await;
                    if turn_cancel.is_cancelled() || plan_submitted {
                        break;
                    }
                }
                on_event(TurnEvent::ToolCall {
                    call_id: call.id.clone(),
                    name: call.name.clone(),
                    arguments_json: "{}".to_string(),
                });
                apply_tool_outcome(
                    call,
                    ToolExecutionOutcome::Error {
                        message: parse_err.clone(),
                    },
                    &cached_tool_definitions,
                    &mut tool_results,
                    &mut step_images,
                    &mut answered_ids,
                    &mut withheld_tool_call_ids,
                    &mut consecutive_denials,
                    &mut consecutive_tool_errors,
                    &mut stop_after_destructive,
                    &mut plan_submitted,
                    &mut ratchet,
                    &mut total_usage,
                    &mut step_costs,
                    &mut on_event,
                );
                continue;
            }
            if tools.is_read_only(&call.name) {
                read_batch.push(call);
                continue;
            }

            if !read_batch.is_empty() {
                flush_read_batch(
                    &mut read_batch,
                    &ctx,
                    tools,
                    &cached_tool_definitions,
                    turn_cancel.clone(),
                    &mut tool_results,
                    &mut step_images,
                    &mut answered_ids,
                    &mut withheld_tool_call_ids,
                    &mut consecutive_denials,
                    &mut consecutive_tool_errors,
                    &mut stop_after_destructive,
                    &mut plan_submitted,
                    &mut ratchet,
                    &mut total_usage,
                    &mut step_costs,
                    &mut on_event,
                )
                .await;
                if turn_cancel.is_cancelled() || plan_submitted {
                    break;
                }
            }

            if ctx
                .steering
                .as_ref()
                .is_some_and(TurnSteeringHandle::has_pending)
            {
                steering_deferred = true;
                break;
            }

            on_event(TurnEvent::ToolCall {
                call_id: call.id.clone(),
                name: call.name.clone(),
                arguments_json: serde_json::to_string(&call.arguments).unwrap_or_default(),
            });

            let call_ctx = ToolCallContext {
                project_id: ctx.project_id.clone(),
                session_id: ctx.session_id.clone(),
                workspace_roots: ctx.workspace_roots.clone(),
                tool_call_id: call.id.clone(),
            };
            let outcome = tools
                .execute(&call.name, &call.arguments, call_ctx, turn_cancel.clone())
                .await;

            if turn_cancel.is_cancelled() {
                break;
            }

            apply_tool_outcome(
                call,
                outcome,
                &cached_tool_definitions,
                &mut tool_results,
                &mut step_images,
                &mut answered_ids,
                &mut withheld_tool_call_ids,
                &mut consecutive_denials,
                &mut consecutive_tool_errors,
                &mut stop_after_destructive,
                &mut plan_submitted,
                &mut ratchet,
                &mut total_usage,
                &mut step_costs,
                &mut on_event,
            );
        }

        if !read_batch.is_empty() && !turn_cancel.is_cancelled() && !plan_submitted {
            flush_read_batch(
                &mut read_batch,
                &ctx,
                tools,
                &cached_tool_definitions,
                turn_cancel.clone(),
                &mut tool_results,
                &mut step_images,
                &mut answered_ids,
                &mut withheld_tool_call_ids,
                &mut consecutive_denials,
                &mut consecutive_tool_errors,
                &mut stop_after_destructive,
                &mut plan_submitted,
                &mut ratchet,
                &mut total_usage,
                &mut step_costs,
                &mut on_event,
            )
            .await;
        }

        if plan_submitted {
            for call in &step.tool_calls {
                if !answered_ids.contains(&call.id) {
                    tool_results.push(ContentPart::ToolResult {
                        tool_call_id: call.id.clone(),
                        content: "Skipped because a plan was submitted.".to_string(),
                        is_error: false,
                    });
                    answered_ids.insert(call.id.clone());
                }
            }
        }

        let mut deferred_tools: Vec<String> = Vec::new();
        if steering_deferred && !turn_cancel.is_cancelled() && !plan_submitted {
            for call in &step.tool_calls {
                if !answered_ids.contains(&call.id) {
                    deferred_tools.push(call.name.clone());
                    tool_results.push(ContentPart::ToolResult {
                        tool_call_id: call.id.clone(),
                        content: format!(
                            "Paused before executing \"{}\" because the user sent an early mid-turn message. Read the user's message below and decide whether to resume this call, adjust it, parallelize, or pivot.",
                            call.name
                        ),
                        is_error: false,
                    });
                    answered_ids.insert(call.id.clone());
                }
            }
        }

        let mut had_unanswered = false;
        for call in &step.tool_calls {
            if !answered_ids.contains(&call.id) {
                had_unanswered = true;
                let reason = if timed_out.load(Ordering::SeqCst) {
                    format!(
                        "Tool \"{}\" was cancelled because the run reached its time limit before it completed.",
                        call.name
                    )
                } else {
                    format!("Tool \"{}\" was cancelled before completion.", call.name)
                };
                tool_results.push(ContentPart::ToolResult {
                    tool_call_id: call.id.clone(),
                    content: reason,
                    is_error: true,
                });
            }
        }

        if !had_unanswered && !turn_cancel.is_cancelled() && !plan_submitted {
            if let Some(reminder) = ratchet.take_long_turn_todo_reminder() {
                if let Some(ContentPart::ToolResult { content, .. }) = tool_results
                    .iter_mut()
                    .rev()
                    .find(|p| matches!(p, ContentPart::ToolResult { .. }))
                {
                    if !content.is_empty() {
                        content.push_str("\n\n");
                    }
                    content.push_str(&reminder);
                }
            }
        }

        if ctx.base_request.capabilities.supports_vision {
            for img in step_images {
                tool_results.push(ContentPart::Image {
                    media_type: img.media_type,
                    base64_data: img.base64_data,
                });
            }
        }

        archive.push(ChatMessage {
            role: MessageRole::Tool,
            parts: tool_results,
        });

        if had_unanswered || turn_cancel.is_cancelled() {
            return finish_and_persist(
                stop_reason(&timed_out),
                archive,
                db,
                &ctx.session_id,
                &withheld_tool_call_ids,
                total_usage,
                &step_costs,
                compaction_hold,
                iterations_run,
                &mut on_event,
            );
        }
        if plan_submitted {
            return finish_and_persist(
                DoneReason::PlanSubmitted,
                archive,
                db,
                &ctx.session_id,
                &withheld_tool_call_ids,
                total_usage,
                &step_costs,
                compaction_hold,
                iterations_run,
                &mut on_event,
            );
        }
        if stop_after_destructive {
            return finish_and_persist(
                DoneReason::DestructiveDenied,
                archive,
                db,
                &ctx.session_id,
                &withheld_tool_call_ids,
                total_usage,
                &step_costs,
                compaction_hold,
                iterations_run,
                &mut on_event,
            );
        }
        if consecutive_denials >= ctx.config.max_consecutive_denials {
            return finish_and_persist(
                DoneReason::RepeatedDenials,
                archive,
                db,
                &ctx.session_id,
                &withheld_tool_call_ids,
                total_usage,
                &step_costs,
                compaction_hold,
                iterations_run,
                &mut on_event,
            );
        }

        if let Some(ref steering) = ctx.steering {
            let drained = steering.drain_pending();
            if !drained.is_empty() {
                inject_steering_messages(
                    drained,
                    initial_task_text.as_deref(),
                    &deferred_tools,
                    steering,
                    archive,
                    db,
                    &ctx.session_id,
                    &withheld_tool_call_ids,
                    &mut ephemeral_user_overlays,
                    &mut on_event,
                );
                identical_tool_streak = 0;
                ping_pong_streak = 0;
                recent_step_signatures.clear();
                last_step_tool_signature = None;
                consecutive_denials = 0;
            }
        }
    }

    let final_reason = if turn_cancel.is_cancelled() {
        stop_reason(&timed_out)
    } else {
        DoneReason::MaxIterations
    };
    finish_and_persist(
        final_reason,
        archive,
        db,
        &ctx.session_id,
        &withheld_tool_call_ids,
        total_usage,
        &step_costs,
        compaction_hold,
        iterations_run,
        &mut on_event,
    )
}

fn arm_duration_timer(
    max_duration: Option<MaxDuration>,
    turn_cancel: CancellationToken,
    timed_out: Arc<AtomicBool>,
) -> Option<TimerDisarm> {
    let limit = max_duration?;
    let disarm = CancellationToken::new();
    let disarm_child = disarm.clone();
    tokio::spawn(async move {
        tokio::select! {
            biased;
            () = disarm_child.cancelled() => {}
            () = tokio::time::sleep(limit.as_duration()) => {
                timed_out.store(true, Ordering::SeqCst);
                turn_cancel.cancel();
            }
        }
    });
    Some(TimerDisarm(disarm))
}

fn stop_reason(timed_out: &AtomicBool) -> DoneReason {
    if timed_out.load(Ordering::SeqCst) {
        DoneReason::TimedOut
    } else {
        DoneReason::Aborted
    }
}

fn extract_latest_user_text(messages: &[ChatMessage]) -> Option<String> {
    messages.iter().rev().find_map(|msg| {
        if msg.role != MessageRole::User {
            return None;
        }
        let text = msg
            .parts
            .iter()
            .filter_map(|part| match part {
                ContentPart::Text { text } if !text.trim().is_empty() => Some(text.trim()),
                _ => None,
            })
            .collect::<Vec<_>>()
            .join("\n");
        (!text.is_empty()).then_some(text)
    })
}

fn apply_ephemeral_user_overlays(
    outbound: &mut [ChatMessage],
    archive: &ConversationArchive,
    overlays: &HashMap<usize, String>,
) {
    if overlays.is_empty() {
        return;
    }
    let window_start = if archive.compact.is_compacted() {
        archive.compact.window_start.min(archive.messages.len())
    } else {
        0
    };
    let recap_offset = if archive.compact.is_compacted()
        && archive.compact.recap_message().ok().flatten().is_some()
    {
        1
    } else {
        0
    };

    for (win_idx, msg) in outbound.iter_mut().enumerate().skip(recap_offset) {
        let archive_idx = window_start + (win_idx - recap_offset);
        let Some(overlay_text) = overlays.get(&archive_idx) else {
            continue;
        };
        if let Some(ContentPart::Text { text }) = msg
            .parts
            .iter_mut()
            .find(|p| matches!(p, ContentPart::Text { .. }))
        {
            *text = overlay_text.clone();
        } else {
            msg.parts.insert(
                0,
                ContentPart::Text {
                    text: overlay_text.clone(),
                },
            );
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn inject_steering_messages<F>(
    drained: Vec<EarlySteerMessage>,
    original_task: Option<&str>,
    deferred_tools: &[String],
    steering: &TurnSteeringHandle,
    archive: &mut ConversationArchive,
    db: Option<&Database>,
    session_id: &str,
    withheld_tool_call_ids: &HashSet<String>,
    ephemeral_user_overlays: &mut HashMap<usize, String>,
    on_event: &mut F,
) where
    F: FnMut(TurnEvent),
{
    if drained.is_empty() {
        return;
    }
    let todos = todo_list_from_messages(&archive.messages);
    let running_bg = steering.running_background_tasks();
    let snapshot = MidTurnContextSnapshot {
        original_task,
        todos: &todos,
        running_bg_tasks: &running_bg,
        deferred_tools,
        mode_label: steering.mode_label(),
    };

    for msg in drained {
        let envelope = format_mid_turn_steering_envelope(&msg.text, &snapshot);
        let mut parts = Vec::with_capacity(msg.attachments.len() + 1);
        if !msg.text.is_empty() {
            parts.push(ContentPart::Text {
                text: msg.text.clone(),
            });
        }
        for att in &msg.attachments {
            parts.push(ContentPart::Artifact {
                sha256: att.sha256.clone(),
                mime: att.mime.clone(),
                bytes: u64::from(att.bytes),
            });
        }
        let idx = archive.messages.len();
        archive.push(ChatMessage {
            role: MessageRole::User,
            parts,
        });
        ephemeral_user_overlays.insert(idx, envelope);
        on_event(TurnEvent::UserMessageInjected {
            id: msg.id,
            text: msg.text,
            attachments: msg.attachments,
        });
    }

    if let Some(db) = db {
        if archive
            .persist_to_db(db, session_id, withheld_tool_call_ids)
            .is_ok()
        {
            archive.mark_persisted();
        }
    }
}

fn emit_live_trims<F>(archive: &mut ConversationArchive, usable_input: u32, on_event: &mut F)
where
    F: FnMut(TurnEvent),
{
    for (seq, tokens_after) in archive.trim_live_oversized(usable_input) {
        on_event(TurnEvent::MessageTrimmed {
            seq: u32::try_from(seq).unwrap_or(u32::MAX),
            tokens_after,
        });
    }
}

fn build_step_request(
    base: &StreamRequest,
    messages: Vec<ChatMessage>,
    tools: Vec<ToolDefinition>,
    max_output_tokens: Option<u32>,
) -> StreamRequest {
    StreamRequest {
        provider_id: base.provider_id.clone(),
        model_id: base.model_id.clone(),
        credential_kind: base.credential_kind,
        base_url: base.base_url.clone(),
        api_key: base.api_key.clone(),
        extra_headers: base.extra_headers.clone(),
        system_prompt: base.system_prompt.clone(),
        messages,
        tools,
        max_output_tokens,
        temperature: base.temperature,
        seed: base.seed,
        reasoning_effort: base.reasoning_effort,
        capabilities: base.capabilities.clone(),
        reasoning_support: base.reasoning_support.clone(),
        openrouter: base.openrouter.clone(),
        service_tier: base.service_tier.clone(),
        ollama_num_ctx: base.ollama_num_ctx,
        openrouter_sort: base.openrouter_sort.clone(),
        stall: base.stall,
    }
}

#[allow(clippy::too_many_arguments)]
fn finish_and_persist<F>(
    reason: DoneReason,
    archive: &mut ConversationArchive,
    db: Option<&Database>,
    session_id: &str,
    withheld_tool_call_ids: &HashSet<String>,
    total_usage: TokenUsage,
    step_costs: &[CostReport],
    compaction_hold: Option<CompactionHold>,
    iterations: u32,
    on_event: &mut F,
) -> Result<TurnOutcome, CoreError>
where
    F: FnMut(TurnEvent),
{
    if let Some(db) = db {
        archive.persist_to_db(db, session_id, withheld_tool_call_ids)?;
        archive.mark_persisted();
    }
    let total_cost = aggregate_costs(step_costs);
    on_event(TurnEvent::Done {
        reason,
        total_usage,
        total_cost: total_cost.clone(),
    });
    Ok(TurnOutcome {
        reason,
        total_usage,
        total_cost,
        compaction_hold,
        iterations,
    })
}

fn is_transient_provider_error(err: &ProviderError, emitted_output: bool) -> bool {
    if emitted_output {
        return false;
    }
    match err {
        ProviderError::HttpStatus { status, .. } => {
            *status == 429 || *status == 408 || (500..=599).contains(status)
        }
        ProviderError::Http(_) | ProviderError::Stalled { .. } => true,
        _ => false,
    }
}

fn step_tool_signature(calls: &[PlannedToolCall]) -> String {
    let mut out = String::new();
    for (idx, call) in calls.iter().enumerate() {
        if idx > 0 {
            out.push('\n');
        }
        out.push_str(&call.name);
        out.push(':');
        out.push_str(&serde_json::to_string(&call.arguments).unwrap_or_default());
    }
    out
}

async fn execute_stream_step<F>(
    streamer: &dyn ModelStreamer,
    request: StreamRequest,
    default_provider: &str,
    pricing: Option<&ModelPricing>,
    cancel: CancellationToken,
    on_event: &mut F,
) -> Result<StreamStepOutput, (ProviderError, bool)>
where
    F: FnMut(TurnEvent),
{
    let credential_kind = request.credential_kind;
    let started = Instant::now();
    let mut stream = streamer
        .stream(request, cancel.clone())
        .await
        .map_err(|err| (err, false))?;

    let mut text = String::new();
    let mut emitted_output = false;
    let mut tool_calls: Vec<PlannedToolCall> = Vec::new();
    let mut seen_call_ids: HashSet<String> = HashSet::new();
    let mut partial_calls: BTreeMap<usize, PartialToolCall> = BTreeMap::new();
    let mut usage = TokenUsage::default();
    let mut actual_cost_usd: Option<f64> = None;
    let mut served_provider: Option<String> = None;
    let mut refusal: Option<String> = None;

    while let Some(item) = stream.next().await {
        if cancel.is_cancelled() {
            return Err((ProviderError::Cancelled, emitted_output));
        }
        match item.map_err(|err| (err, emitted_output))? {
            StreamChunk::Hold => {}
            StreamChunk::TextDelta(delta) => {
                if !delta.is_empty() {
                    emitted_output = true;
                    text.push_str(&delta);
                    on_event(TurnEvent::TextDelta { text: delta });
                }
            }
            StreamChunk::ReasoningDelta(delta) => {
                if !delta.is_empty() {
                    emitted_output = true;
                    on_event(TurnEvent::ReasoningDelta { text: delta });
                }
            }
            StreamChunk::ToolCallDelta {
                index,
                id,
                name,
                arguments_delta,
            } => {
                emitted_output = true;
                let entry = partial_calls.entry(index).or_default();
                if let Some(call_id) = id.filter(|s| !s.is_empty()) {
                    entry.id = Some(call_id);
                }
                if let Some(tool_name) = name.filter(|s| !s.is_empty()) {
                    entry.name = Some(tool_name);
                }
                entry.arguments_raw.push_str(&arguments_delta);
            }
            StreamChunk::ToolCallComplete {
                id,
                name,
                arguments,
            } => {
                emitted_output = true;
                if seen_call_ids.insert(id.clone()) {
                    if is_incomplete_tool_call_arguments(&arguments) {
                        if let Some(repaired) = repair_tool_arguments_value(&arguments) {
                            tool_calls.push(PlannedToolCall {
                                id,
                                name,
                                arguments: repaired,
                                parse_error: None,
                            });
                        } else {
                            let raw_preview: String =
                                arguments.as_str().unwrap_or("").chars().take(180).collect();
                            tool_calls.push(PlannedToolCall {
                                id,
                                name,
                                arguments: Value::Object(serde_json::Map::new()),
                                parse_error: Some(format!(
                                    "Malformed or truncated JSON arguments for tool call (expected a valid JSON object). Fragment: {raw_preview}. Retry with valid, complete JSON arguments."
                                )),
                            });
                        }
                    } else {
                        tool_calls.push(PlannedToolCall {
                            id,
                            name,
                            arguments,
                            parse_error: None,
                        });
                    }
                }
            }
            StreamChunk::Usage {
                usage: chunk_usage,
                actual_cost_usd: chunk_cost,
                served_provider: chunk_provider,
            } => {
                usage = chunk_usage;
                if chunk_cost.is_some() {
                    actual_cost_usd = chunk_cost;
                }
                if chunk_provider.is_some() {
                    served_provider = chunk_provider;
                }
            }
            StreamChunk::Refusal(msg) => {
                refusal = Some(msg);
            }
            StreamChunk::Done { finish_reason } => {
                if finish_reason == FinishReason::Refusal && refusal.is_none() {
                    refusal = Some(if text.is_empty() {
                        "Model refused the request.".to_string()
                    } else {
                        text.clone()
                    });
                }
            }
        }
    }

    for (_, partial) in partial_calls {
        let (Some(id), Some(name)) = (partial.id, partial.name) else {
            continue;
        };
        if seen_call_ids.contains(&id) {
            continue;
        }
        let parsed = repair_tool_arguments_json(&partial.arguments_raw);
        if seen_call_ids.insert(id.clone()) {
            match parsed {
                Ok(val) if !is_incomplete_tool_call_arguments(&val) => {
                    tool_calls.push(PlannedToolCall {
                        id,
                        name,
                        arguments: val,
                        parse_error: None,
                    });
                }
                Ok(_) => {
                    let raw_preview: String = partial.arguments_raw.chars().take(180).collect();
                    tool_calls.push(PlannedToolCall {
                        id,
                        name,
                        arguments: Value::Object(serde_json::Map::new()),
                        parse_error: Some(format!(
                            "Tool call arguments must be a JSON object. Fragment: {raw_preview}. Retry with a valid JSON object."
                        )),
                    });
                }
                Err(err) => {
                    let raw_preview: String = partial.arguments_raw.chars().take(180).collect();
                    tool_calls.push(PlannedToolCall {
                        id,
                        name,
                        arguments: Value::Object(serde_json::Map::new()),
                        parse_error: Some(format!(
                            "Malformed or truncated JSON arguments ({err}). Fragment: {raw_preview}. Retry with valid, complete JSON arguments."
                        )),
                    });
                }
            }
        }
    }

    let latency_ms = u32::try_from(started.elapsed().as_millis()).unwrap_or(u32::MAX);
    let cost = compute_cost(credential_kind, pricing, &usage, actual_cost_usd);

    Ok(StreamStepOutput {
        text,
        tool_calls,
        usage,
        cost,
        served_provider: served_provider.unwrap_or_else(|| default_provider.to_string()),
        latency_ms,
        refusal,
    })
}

#[allow(clippy::too_many_arguments)]
async fn flush_read_batch<F>(
    read_batch: &mut Vec<&PlannedToolCall>,
    ctx: &TurnContext,
    tools: &dyn ToolExecutor,
    cached_tool_definitions: &[ToolDefinition],
    cancel: CancellationToken,
    tool_results: &mut Vec<ContentPart>,
    step_images: &mut Vec<ToolImageAttachment>,
    answered_ids: &mut HashSet<String>,
    withheld_tool_call_ids: &mut HashSet<String>,
    consecutive_denials: &mut u32,
    consecutive_tool_errors: &mut u32,
    stop_after_destructive: &mut bool,
    plan_submitted: &mut bool,
    ratchet: &mut CompletionRatchetState,
    total_usage: &mut TokenUsage,
    step_costs: &mut Vec<CostReport>,
    on_event: &mut F,
) where
    F: FnMut(TurnEvent),
{
    let batch = std::mem::take(read_batch);
    if batch.is_empty() {
        return;
    }

    for call in &batch {
        on_event(TurnEvent::ToolCall {
            call_id: call.id.clone(),
            name: call.name.clone(),
            arguments_json: serde_json::to_string(&call.arguments).unwrap_or_default(),
        });
    }

    let futures: Vec<_> = batch
        .iter()
        .map(|call| {
            let call_ctx = ToolCallContext {
                project_id: ctx.project_id.clone(),
                session_id: ctx.session_id.clone(),
                workspace_roots: ctx.workspace_roots.clone(),
                tool_call_id: call.id.clone(),
            };
            tools.execute(&call.name, &call.arguments, call_ctx, cancel.clone())
        })
        .collect();

    let outcomes = join_all(futures).await;
    if cancel.is_cancelled() {
        return;
    }

    for (call, outcome) in batch.iter().zip(outcomes) {
        apply_tool_outcome(
            call,
            outcome,
            cached_tool_definitions,
            tool_results,
            step_images,
            answered_ids,
            withheld_tool_call_ids,
            consecutive_denials,
            consecutive_tool_errors,
            stop_after_destructive,
            plan_submitted,
            ratchet,
            total_usage,
            step_costs,
            on_event,
        );
    }
}

fn append_text_to_assistant_parts(parts: &mut Vec<ContentPart>, extra: String) {
    if extra.is_empty() {
        return;
    }
    if let Some(ContentPart::Text { text }) = parts.last_mut() {
        if !text.is_empty() {
            text.push_str("\n\n");
        }
        text.push_str(&extra);
    } else {
        parts.push(ContentPart::Text { text: extra });
    }
}

#[allow(clippy::too_many_arguments)]
fn apply_tool_outcome<F>(
    call: &PlannedToolCall,
    outcome: ToolExecutionOutcome,
    cached_tool_definitions: &[ToolDefinition],
    tool_results: &mut Vec<ContentPart>,
    step_images: &mut Vec<ToolImageAttachment>,
    answered_ids: &mut HashSet<String>,
    withheld_tool_call_ids: &mut HashSet<String>,
    consecutive_denials: &mut u32,
    consecutive_tool_errors: &mut u32,
    stop_after_destructive: &mut bool,
    plan_submitted: &mut bool,
    ratchet: &mut CompletionRatchetState,
    total_usage: &mut TokenUsage,
    step_costs: &mut Vec<CostReport>,
    on_event: &mut F,
) where
    F: FnMut(TurnEvent),
{
    let has_ask_user = cached_tool_definitions.iter().any(|d| d.name == "ask_user");
    let has_browser = cached_tool_definitions
        .iter()
        .any(|d| d.name.starts_with("browser_"));

    match outcome {
        ToolExecutionOutcome::Ok {
            mut output,
            output_preview,
        } => {
            *consecutive_denials = 0;
            if is_logical_tool_failure(&call.name, &output, false) {
                *consecutive_tool_errors = consecutive_tool_errors.saturating_add(1);
                if let Some(class) = classify_tool_failure(&call.name, &output, false) {
                    if let Some(hint) = build_recovery_hint(
                        &call.name,
                        class,
                        *consecutive_tool_errors,
                        has_ask_user,
                        has_browser,
                    ) {
                        output.push('\n');
                        output.push_str(&hint);
                    }
                }
            } else {
                *consecutive_tool_errors = 0;
            }
            ratchet.record_tool_outcome(&call.name, &call.arguments, &output, false);
            on_event(TurnEvent::ToolResult {
                call_id: call.id.clone(),
                name: call.name.clone(),
                output_preview,
                is_error: false,
            });
            tool_results.push(ContentPart::ToolResult {
                tool_call_id: call.id.clone(),
                content: output,
                is_error: false,
            });
            answered_ids.insert(call.id.clone());
        }
        ToolExecutionOutcome::OkWithImages {
            output,
            output_preview,
            images,
        } => {
            *consecutive_denials = 0;
            *consecutive_tool_errors = 0;
            ratchet.record_tool_outcome(&call.name, &call.arguments, &output, false);
            on_event(TurnEvent::ToolResult {
                call_id: call.id.clone(),
                name: call.name.clone(),
                output_preview,
                is_error: false,
            });
            tool_results.push(ContentPart::ToolResult {
                tool_call_id: call.id.clone(),
                content: output,
                is_error: false,
            });
            step_images.extend(images);
            answered_ids.insert(call.id.clone());
        }
        ToolExecutionOutcome::OkWithUsage {
            output,
            output_preview,
            rollup,
        } => {
            *consecutive_denials = 0;
            *consecutive_tool_errors = 0;
            ratchet.record_tool_outcome(&call.name, &call.arguments, &output, false);
            *total_usage = add_usage(*total_usage, rollup.usage);
            step_costs.push(rollup.cost);
            on_event(TurnEvent::ToolResult {
                call_id: call.id.clone(),
                name: call.name.clone(),
                output_preview,
                is_error: false,
            });
            tool_results.push(ContentPart::ToolResult {
                tool_call_id: call.id.clone(),
                content: output,
                is_error: false,
            });
            answered_ids.insert(call.id.clone());
        }
        ToolExecutionOutcome::PlanSubmitted {
            output,
            output_preview,
        } => {
            *consecutive_denials = 0;
            *consecutive_tool_errors = 0;
            *plan_submitted = true;
            on_event(TurnEvent::ToolResult {
                call_id: call.id.clone(),
                name: call.name.clone(),
                output_preview,
                is_error: false,
            });
            tool_results.push(ContentPart::ToolResult {
                tool_call_id: call.id.clone(),
                content: output,
                is_error: false,
            });
            answered_ids.insert(call.id.clone());
        }
        ToolExecutionOutcome::Error { message } => {
            *consecutive_tool_errors = consecutive_tool_errors.saturating_add(1);
            let enriched_message =
                if message.starts_with("Unknown tool ") && !cached_tool_definitions.is_empty() {
                    format_unknown_tool_error(&call.name, cached_tool_definitions)
                } else {
                    message
                };
            on_event(TurnEvent::ToolResult {
                call_id: call.id.clone(),
                name: call.name.clone(),
                output_preview: enriched_message.clone(),
                is_error: true,
            });
            let class = classify_tool_failure(&call.name, &enriched_message, true)
                .unwrap_or(FailureClass::Other);
            let content = match build_recovery_hint(
                &call.name,
                class,
                *consecutive_tool_errors,
                has_ask_user,
                has_browser,
            ) {
                Some(hint) => format!("{enriched_message}\n{hint}"),
                None => enriched_message,
            };
            ratchet.record_tool_outcome(&call.name, &call.arguments, &content, true);
            tool_results.push(ContentPart::ToolResult {
                tool_call_id: call.id.clone(),
                content,
                is_error: true,
            });
            answered_ids.insert(call.id.clone());
        }
        ToolExecutionOutcome::Denied {
            kind,
            reason,
            is_destructive,
            withhold_arguments,
        } => {
            ratchet.record_denial();
            if withhold_arguments {
                withheld_tool_call_ids.insert(call.id.clone());
            }
            if kind == DenialKind::Declined {
                *consecutive_denials = consecutive_denials.saturating_add(1);
            }
            if is_destructive {
                *stop_after_destructive = true;
            }
            on_event(TurnEvent::PermissionDenied {
                call_id: call.id.clone(),
                name: call.name.clone(),
                kind,
                reason: reason.clone(),
            });
            tool_results.push(ContentPart::ToolResult {
                tool_call_id: call.id.clone(),
                content: reason,
                is_error: true,
            });
            answered_ids.insert(call.id.clone());
        }
    }
}

fn add_usage(a: TokenUsage, b: TokenUsage) -> TokenUsage {
    TokenUsage {
        input_tokens: a.input_tokens.saturating_add(b.input_tokens),
        output_tokens: a.output_tokens.saturating_add(b.output_tokens),
        cache_read_tokens: a.cache_read_tokens.saturating_add(b.cache_read_tokens),
        cache_write_tokens: a.cache_write_tokens.saturating_add(b.cache_write_tokens),
    }
}

#[cfg(test)]
mod tests {
    use std::collections::VecDeque;
    use std::sync::atomic::AtomicUsize;

    use futures_util::stream;
    use serde_json::json;
    use seri_providers::{
        CredentialKind, ProviderCapabilities, ReasoningSupport, ReasoningWireFormat, StallConfig,
    };
    use seri_storage::models::{CreateSessionInput, GENERAL_PROJECT_ID};
    use tokio::sync::Notify;

    use super::*;
    use crate::compaction::{SummaryReply, SummaryRequest};

    fn test_capabilities(supports_vision: bool) -> ProviderCapabilities {
        ProviderCapabilities {
            requires_streaming: true,
            supports_max_output_tokens: true,
            supports_temperature: true,
            supports_seed: true,
            supports_vision,
            supports_tool_calling: true,
            reasoning_wire_format: ReasoningWireFormat::None,
            needs_refusal_recovery: false,
            supports_prompt_cache_pinning: false,
        }
    }

    fn base_request(provider_id: &str, supports_vision: bool) -> StreamRequest {
        StreamRequest {
            provider_id: provider_id.to_string(),
            model_id: "test-model".to_string(),
            credential_kind: CredentialKind::ApiKey,
            base_url: "https://example.invalid".to_string(),
            api_key: None,
            extra_headers: BTreeMap::new(),
            system_prompt: Some("You are Seri.".to_string()),
            messages: Vec::new(),
            tools: Vec::new(),
            max_output_tokens: Some(4_096),
            temperature: None,
            seed: None,
            reasoning_effort: None,
            capabilities: test_capabilities(supports_vision),
            reasoning_support: ReasoningSupport::None,
            openrouter: None,
            service_tier: None,
            ollama_num_ctx: None,
            openrouter_sort: None,
            stall: StallConfig::default(),
        }
    }

    fn text_msg(role: MessageRole, text: &str) -> ChatMessage {
        ChatMessage {
            role,
            parts: vec![ContentPart::Text {
                text: text.to_string(),
            }],
        }
    }

    fn setup_db_session() -> (Database, String) {
        let db = Database::open_in_memory().unwrap();
        let session = db
            .create_session(CreateSessionInput {
                project_id: GENERAL_PROJECT_ID.to_string(),
                title: Some("Loop test".to_string()),
            })
            .unwrap();
        (db, session.id)
    }

    type MockStreamFactory = Box<
        dyn Fn(
                StreamRequest,
                CancellationToken,
            ) -> Pin<
                Box<
                    dyn Future<
                            Output = Result<
                                BoxStream<'static, Result<StreamChunk, ProviderError>>,
                                ProviderError,
                            >,
                        > + Send,
                >,
            > + Send
            + Sync,
    >;

    struct ScriptedStreamer {
        steps: Mutex<VecDeque<MockStreamFactory>>,
        seen_requests: Arc<Mutex<Vec<StreamRequest>>>,
    }

    impl ScriptedStreamer {
        fn from_results(
            results: Vec<Result<Vec<Result<StreamChunk, ProviderError>>, ProviderError>>,
        ) -> (Self, Arc<Mutex<Vec<StreamRequest>>>) {
            let seen = Arc::new(Mutex::new(Vec::new()));
            let mut steps: VecDeque<MockStreamFactory> = VecDeque::new();
            for result in results {
                let result = Arc::new(Mutex::new(Some(result)));
                steps.push_back(Box::new(move |_req, _cancel| {
                    let item = result.lock().unwrap().take().unwrap();
                    Box::pin(async move {
                        match item {
                            Ok(chunks) => Ok(stream::iter(chunks).boxed()),
                            Err(err) => Err(err),
                        }
                    })
                }));
            }
            (
                Self {
                    steps: Mutex::new(steps),
                    seen_requests: Arc::clone(&seen),
                },
                seen,
            )
        }

        fn with_factories(
            factories: Vec<MockStreamFactory>,
        ) -> (Self, Arc<Mutex<Vec<StreamRequest>>>) {
            let seen = Arc::new(Mutex::new(Vec::new()));
            (
                Self {
                    steps: Mutex::new(factories.into()),
                    seen_requests: Arc::clone(&seen),
                },
                seen,
            )
        }
    }

    impl ModelStreamer for ScriptedStreamer {
        fn stream<'a>(
            &'a self,
            request: StreamRequest,
            cancel: CancellationToken,
        ) -> StreamFuture<'a> {
            self.seen_requests.lock().unwrap().push(request.clone());
            let factory = self
                .steps
                .lock()
                .unwrap()
                .pop_front()
                .expect("unexpected extra model stream call");
            factory(request, cancel)
        }
    }

    struct StubSummarizer {
        calls: Arc<AtomicUsize>,
        summary_json: String,
    }

    impl StubSummarizer {
        fn new(summary_json: &str) -> (Self, Arc<AtomicUsize>) {
            let calls = Arc::new(AtomicUsize::new(0));
            (
                Self {
                    calls: Arc::clone(&calls),
                    summary_json: summary_json.to_string(),
                },
                calls,
            )
        }
    }

    impl SummaryGenerator for StubSummarizer {
        fn generate<'a>(
            &'a self,
            _req: SummaryRequest,
            _cancel: CancellationToken,
        ) -> Pin<Box<dyn Future<Output = Result<SummaryReply, CoreError>> + Send + 'a>> {
            self.calls.fetch_add(1, Ordering::SeqCst);
            let text = self.summary_json.clone();
            Box::pin(async move {
                Ok(SummaryReply {
                    text,
                    reasoned: false,
                    usage: TokenUsage {
                        input_tokens: 50,
                        output_tokens: 20,
                        ..Default::default()
                    },
                    actual_cost_usd: None,
                    served_provider: Some("test-summarizer".to_string()),
                })
            })
        }
    }

    #[test]
    fn max_duration_validates_bounds() {
        assert!(MaxDuration::new(0).is_err());
        assert!(MaxDuration::new(MAX_DURATION_MAX_SECS + 1).is_err());
        assert_eq!(MaxDuration::new(1).unwrap().as_secs(), 1);
        assert_eq!(
            MaxDuration::new(MAX_DURATION_MAX_SECS).unwrap().as_secs(),
            MAX_DURATION_MAX_SECS
        );
    }

    #[tokio::test]
    async fn openrouter_402_retries_once_with_affordable_max_output_tokens() {
        let (db, session_id) = setup_db_session();
        let registry = SessionTurnRegistry::new();
        let (streamer, seen_requests) = ScriptedStreamer::from_results(vec![
            Err(ProviderError::InsufficientCredits {
                affordable_output_tokens: Some(1024),
                message: "can only afford 1024".to_string(),
            }),
            Ok(vec![
                Ok(StreamChunk::TextDelta("Recovered reply".to_string())),
                Ok(StreamChunk::Usage {
                    usage: TokenUsage {
                        input_tokens: 100,
                        output_tokens: 25,
                        ..Default::default()
                    },
                    actual_cost_usd: Some(0.001),
                    served_provider: Some("openrouter/anthropic".to_string()),
                }),
                Ok(StreamChunk::Done {
                    finish_reason: FinishReason::Stop,
                }),
            ]),
        ]);
        let (summarizer, _) =
            StubSummarizer::new(r#"{"goal":"g","progress":"p","blockers":"","next_steps":"n"}"#);
        let mut archive =
            ConversationArchive::from_messages(vec![text_msg(MessageRole::User, "Hello")]);

        let ctx = TurnContext {
            project_id: GENERAL_PROJECT_ID.to_string(),
            session_id: session_id.clone(),
            workspace_roots: Vec::new(),
            base_request: base_request("openrouter", true),
            config: TurnConfig {
                max_output_tokens: Some(8192),
                ..Default::default()
            },
            compaction_hold: None,
            steering: None,
        };

        let mut events = Vec::new();
        let outcome = run_turn(
            ctx,
            &mut archive,
            &db,
            &registry,
            &streamer,
            &summarizer,
            &NoopToolExecutor,
            CancellationToken::new(),
            |ev| events.push(ev),
        )
        .await
        .unwrap();

        assert_eq!(outcome.reason, DoneReason::NoToolCall);
        let requests = seen_requests.lock().unwrap();
        assert_eq!(requests.len(), 2);
        assert_eq!(requests[0].max_output_tokens, Some(8192));
        assert_eq!(requests[1].max_output_tokens, Some(1024));
        assert!(events
            .iter()
            .any(|ev| matches!(ev, TurnEvent::Retry { attempt: 1, .. })));
        assert_eq!(archive.messages.len(), 2);
    }

    #[tokio::test]
    async fn context_overflow_bypasses_compaction_hold_and_retries_once() {
        let (db, session_id) = setup_db_session();
        let registry = SessionTurnRegistry::new();
        let (streamer, seen_requests) = ScriptedStreamer::from_results(vec![
            Err(ProviderError::ContextOverflow(
                "maximum context length exceeded".to_string(),
            )),
            Ok(vec![
                Ok(StreamChunk::TextDelta("After compaction".to_string())),
                Ok(StreamChunk::Usage {
                    usage: TokenUsage {
                        input_tokens: 150,
                        output_tokens: 10,
                        ..Default::default()
                    },
                    actual_cost_usd: None,
                    served_provider: None,
                }),
                Ok(StreamChunk::Done {
                    finish_reason: FinishReason::Stop,
                }),
            ]),
        ]);
        let (summarizer, summary_calls) = StubSummarizer::new(
            r#"{"goal":"Keep coding","progress":"Done 1-4","blockers":"","next_steps":"Finish"}"#,
        );
        let mut archive = ConversationArchive::from_messages(vec![
            text_msg(MessageRole::User, "Turn 1: inspect architecture"),
            text_msg(MessageRole::Assistant, "Reply 1: read docs"),
            text_msg(MessageRole::User, "Turn 2: write implementation"),
            text_msg(MessageRole::Assistant, "Reply 2: wrote modules"),
            text_msg(MessageRole::User, "Turn 3: run verification checks"),
            text_msg(MessageRole::Assistant, "Reply 3: checks passed cleanly"),
        ]);

        let ctx = TurnContext {
            project_id: GENERAL_PROJECT_ID.to_string(),
            session_id: session_id.clone(),
            workspace_roots: Vec::new(),
            base_request: base_request("anthropic", true),
            config: TurnConfig {
                context_window: 10_000,
                preserve_recent_tokens: 10,
                ..Default::default()
            },
            compaction_hold: Some(CompactionHold {
                remaining_turns: 8,
                tokens_at_hold: 10,
            }),
            steering: None,
        };

        let mut events = Vec::new();
        let outcome = run_turn(
            ctx,
            &mut archive,
            &db,
            &registry,
            &streamer,
            &summarizer,
            &NoopToolExecutor,
            CancellationToken::new(),
            |ev| events.push(ev),
        )
        .await
        .unwrap();

        assert_eq!(outcome.reason, DoneReason::NoToolCall);
        assert_eq!(summary_calls.load(Ordering::SeqCst), 1);
        assert!(archive.compact.is_compacted());
        assert_eq!(archive.messages.len(), 7);
        assert_eq!(seen_requests.lock().unwrap().len(), 2);
        assert!(events
            .iter()
            .any(|ev| matches!(ev, TurnEvent::Compacted { .. })));

        let reloaded = ConversationArchive::load_from_db(&db, &session_id).unwrap();
        assert_eq!(reloaded.compact.window_start, archive.compact.window_start);
        assert_eq!(reloaded.messages.len(), 7);
    }

    #[tokio::test]
    async fn concurrent_read_tools_run_in_parallel_and_flush_before_mutating_write() {
        struct BarrierToolExecutor {
            in_flight_reads: AtomicUsize,
            max_concurrent_reads: AtomicUsize,
            read_gate: Arc<Notify>,
            order: Mutex<Vec<String>>,
        }

        impl ToolExecutor for BarrierToolExecutor {
            fn definitions(&self) -> Vec<ToolDefinition> {
                vec![
                    ToolDefinition {
                        name: "read_file".to_string(),
                        description: "read".to_string(),
                        parameters: json!({"type": "object"}),
                    },
                    ToolDefinition {
                        name: "write_file".to_string(),
                        description: "write".to_string(),
                        parameters: json!({"type": "object"}),
                    },
                ]
            }

            fn is_read_only(&self, name: &str) -> bool {
                name == "read_file"
            }

            fn execute<'a>(
                &'a self,
                name: &'a str,
                arguments: &'a Value,
                _ctx: ToolCallContext,
                _cancel: CancellationToken,
            ) -> Pin<Box<dyn Future<Output = ToolExecutionOutcome> + Send + 'a>> {
                let path = arguments["path"].as_str().unwrap_or("").to_string();
                let is_read = name == "read_file";
                Box::pin(async move {
                    if is_read {
                        let now = self.in_flight_reads.fetch_add(1, Ordering::SeqCst) + 1;
                        self.max_concurrent_reads.fetch_max(now, Ordering::SeqCst);
                        if now >= 2 {
                            self.read_gate.notify_waiters();
                        } else {
                            let _ = tokio::time::timeout(
                                Duration::from_millis(500),
                                self.read_gate.notified(),
                            )
                            .await;
                        }
                        self.in_flight_reads.fetch_sub(1, Ordering::SeqCst);
                        self.order.lock().unwrap().push(format!("read:{path}"));
                    } else {
                        assert_eq!(
                            self.in_flight_reads.load(Ordering::SeqCst),
                            0,
                            "write_file must not run while reads are still in flight"
                        );
                        self.order.lock().unwrap().push(format!("write:{path}"));
                    }
                    ToolExecutionOutcome::Ok {
                        output: format!("ok:{path}"),
                        output_preview: format!("ok:{path}"),
                    }
                })
            }
        }

        let (db, session_id) = setup_db_session();
        let registry = SessionTurnRegistry::new();
        let (streamer, _) = ScriptedStreamer::from_results(vec![
            Ok(vec![
                Ok(StreamChunk::ToolCallComplete {
                    id: "r1".to_string(),
                    name: "read_file".to_string(),
                    arguments: json!({"path": "a.rs"}),
                }),
                Ok(StreamChunk::ToolCallComplete {
                    id: "r2".to_string(),
                    name: "read_file".to_string(),
                    arguments: json!({"path": "b.rs"}),
                }),
                Ok(StreamChunk::ToolCallComplete {
                    id: "w1".to_string(),
                    name: "write_file".to_string(),
                    arguments: json!({"path": "out.rs"}),
                }),
                Ok(StreamChunk::Done {
                    finish_reason: FinishReason::ToolCalls,
                }),
            ]),
            Ok(vec![
                Ok(StreamChunk::TextDelta("All done".to_string())),
                Ok(StreamChunk::Done {
                    finish_reason: FinishReason::Stop,
                }),
            ]),
        ]);
        let (summarizer, _) =
            StubSummarizer::new(r#"{"goal":"g","progress":"p","blockers":"","next_steps":"n"}"#);
        let tools = BarrierToolExecutor {
            in_flight_reads: AtomicUsize::new(0),
            max_concurrent_reads: AtomicUsize::new(0),
            read_gate: Arc::new(Notify::new()),
            order: Mutex::new(Vec::new()),
        };

        let mut archive = ConversationArchive::from_messages(vec![text_msg(
            MessageRole::User,
            "Inspect & write",
        )]);
        let ctx = TurnContext {
            project_id: GENERAL_PROJECT_ID.to_string(),
            session_id: session_id.clone(),
            workspace_roots: Vec::new(),
            base_request: base_request("anthropic", true),
            config: TurnConfig::default(),
            compaction_hold: None,
            steering: None,
        };

        let mut result_ids = Vec::new();
        let outcome = run_turn(
            ctx,
            &mut archive,
            &db,
            &registry,
            &streamer,
            &summarizer,
            &tools,
            CancellationToken::new(),
            |ev| {
                if let TurnEvent::ToolResult { call_id, .. } = ev {
                    result_ids.push(call_id);
                }
            },
        )
        .await
        .unwrap();

        assert_eq!(outcome.reason, DoneReason::NoToolCall);
        assert_eq!(tools.max_concurrent_reads.load(Ordering::SeqCst), 2);
        assert_eq!(result_ids, vec!["r1", "r2", "w1"]);
        let order = tools.order.lock().unwrap();
        assert_eq!(order.last().map(String::as_str), Some("write:out.rs"));
    }

    #[tokio::test]
    async fn max_duration_emits_timed_out_distinct_from_caller_aborted() {
        let (db, session_id) = setup_db_session();
        let registry = SessionTurnRegistry::new();

        let pending_factory = || -> MockStreamFactory {
            Box::new(|_req, cancel| {
                Box::pin(async move {
                    cancel.cancelled().await;
                    Err(ProviderError::Cancelled)
                })
            })
        };

        let (streamer_timeout, _) = ScriptedStreamer::with_factories(vec![pending_factory()]);
        let (summarizer, _) =
            StubSummarizer::new(r#"{"goal":"g","progress":"p","blockers":"","next_steps":"n"}"#);
        let mut archive =
            ConversationArchive::from_messages(vec![text_msg(MessageRole::User, "Wait")]);
        let ctx_timeout = TurnContext {
            project_id: GENERAL_PROJECT_ID.to_string(),
            session_id: session_id.clone(),
            workspace_roots: Vec::new(),
            base_request: base_request("anthropic", true),
            config: TurnConfig {
                max_duration: Some(MaxDuration::new(1).unwrap()),
                ..Default::default()
            },
            compaction_hold: None,
            steering: None,
        };
        let timeout_outcome = run_turn(
            ctx_timeout,
            &mut archive,
            &db,
            &registry,
            &streamer_timeout,
            &summarizer,
            &NoopToolExecutor,
            CancellationToken::new(),
            |_| {},
        )
        .await
        .unwrap();
        assert_eq!(timeout_outcome.reason, DoneReason::TimedOut);

        let (streamer_abort, _) = ScriptedStreamer::with_factories(vec![pending_factory()]);
        let cancel = CancellationToken::new();
        let cancel_trigger = cancel.clone();
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(100)).await;
            cancel_trigger.cancel();
        });
        let ctx_abort = TurnContext {
            project_id: GENERAL_PROJECT_ID.to_string(),
            session_id: session_id.clone(),
            workspace_roots: Vec::new(),
            base_request: base_request("anthropic", true),
            config: TurnConfig {
                max_duration: Some(MaxDuration::new(60).unwrap()),
                ..Default::default()
            },
            compaction_hold: None,
            steering: None,
        };
        let abort_outcome = run_turn(
            ctx_abort,
            &mut archive,
            &db,
            &registry,
            &streamer_abort,
            &summarizer,
            &NoopToolExecutor,
            cancel,
            |_| {},
        )
        .await
        .unwrap();
        assert_eq!(abort_outcome.reason, DoneReason::Aborted);
    }

    #[tokio::test]
    async fn persists_messages_and_compact_cursor_to_sqlite_before_emitting_done() {
        let (db, session_id) = setup_db_session();
        let registry = SessionTurnRegistry::new();
        let (streamer, _) = ScriptedStreamer::from_results(vec![Ok(vec![
            Ok(StreamChunk::ReasoningDelta("hidden thoughts".to_string())),
            Ok(StreamChunk::TextDelta("Persisted answer".to_string())),
            Ok(StreamChunk::Done {
                finish_reason: FinishReason::Stop,
            }),
        ])]);
        let (summarizer, _) =
            StubSummarizer::new(r#"{"goal":"g","progress":"p","blockers":"","next_steps":"n"}"#);
        let mut archive = ConversationArchive::from_messages(vec![text_msg(
            MessageRole::User,
            "My key is ghp_1234567890abcdefghijWXYZ",
        )]);

        let ctx = TurnContext {
            project_id: GENERAL_PROJECT_ID.to_string(),
            session_id: session_id.clone(),
            workspace_roots: Vec::new(),
            base_request: base_request("anthropic", true),
            config: TurnConfig::default(),
            compaction_hold: None,
            steering: None,
        };

        let db_check = db.clone();
        let sid_check = session_id.clone();
        let mut observed_persisted_on_done = false;
        let mut saw_reasoning = false;

        let outcome = run_turn(
            ctx,
            &mut archive,
            &db,
            &registry,
            &streamer,
            &summarizer,
            &NoopToolExecutor,
            CancellationToken::new(),
            |ev| match ev {
                TurnEvent::ReasoningDelta { .. } => saw_reasoning = true,
                TurnEvent::Done { reason, .. } => {
                    assert_eq!(reason, DoneReason::NoToolCall);
                    let persisted = db_check.load_session_messages(&sid_check).unwrap();
                    assert_eq!(persisted.len(), 2);
                    assert_eq!(
                        persisted[0].json["parts"][0]["text"],
                        "My key is [redacted:github-pat:WXYZ]"
                    );
                    assert_eq!(persisted[1].json["parts"][0]["text"], "Persisted answer");
                    observed_persisted_on_done = true;
                }
                _ => {}
            },
        )
        .await
        .unwrap();

        assert_eq!(outcome.reason, DoneReason::NoToolCall);
        assert!(saw_reasoning);
        assert!(observed_persisted_on_done);
    }

    #[tokio::test]
    async fn session_turn_registry_serializes_same_session_and_isolates_cancellation() {
        let registry = SessionTurnRegistry::new();
        let guard_a1 = registry
            .acquire("session-a", CancellationToken::new())
            .await
            .unwrap();
        assert!(registry.is_session_active("session-a"));

        let guard_b = registry
            .acquire("session-b", CancellationToken::new())
            .await
            .unwrap();
        assert!(registry.is_session_active("session-b"));

        assert!(registry.cancel_session("session-a"));
        assert!(guard_a1.cancel_token().is_cancelled());
        assert!(!guard_b.cancel_token().is_cancelled());

        let reg_clone = registry.clone();
        let acquired_flag = Arc::new(AtomicBool::new(false));
        let flag_clone = Arc::clone(&acquired_flag);
        let waiter = tokio::spawn(async move {
            let _guard_a2 = reg_clone
                .acquire("session-a", CancellationToken::new())
                .await
                .unwrap();
            flag_clone.store(true, Ordering::SeqCst);
        });

        tokio::task::yield_now().await;
        assert!(!acquired_flag.load(Ordering::SeqCst));

        drop(guard_a1);
        waiter.await.unwrap();
        assert!(acquired_flag.load(Ordering::SeqCst));
        assert!(!registry.is_session_active("session-a"));
        drop(guard_b);
        assert!(!registry.is_session_active("session-b"));
    }

    #[tokio::test]
    async fn strips_unsupported_images_with_warning_and_handles_model_refusal() {
        let (db, session_id) = setup_db_session();
        let registry = SessionTurnRegistry::new();
        let (streamer, seen_requests) = ScriptedStreamer::from_results(vec![Ok(vec![
            Ok(StreamChunk::Refusal("Cannot comply.".to_string())),
            Ok(StreamChunk::Done {
                finish_reason: FinishReason::Refusal,
            }),
        ])]);
        let (summarizer, _) =
            StubSummarizer::new(r#"{"goal":"g","progress":"p","blockers":"","next_steps":"n"}"#);
        let mut archive = ConversationArchive::from_messages(vec![ChatMessage {
            role: MessageRole::User,
            parts: vec![
                ContentPart::Text {
                    text: "Check image".to_string(),
                },
                ContentPart::Image {
                    media_type: "image/png".to_string(),
                    base64_data: "AAAA".to_string(),
                },
            ],
        }]);

        let ctx = TurnContext {
            project_id: GENERAL_PROJECT_ID.to_string(),
            session_id,
            workspace_roots: Vec::new(),
            base_request: base_request("openai", false),
            config: TurnConfig::default(),
            compaction_hold: None,
            steering: None,
        };

        let mut saw_warning = false;
        let outcome = run_turn(
            ctx,
            &mut archive,
            &db,
            &registry,
            &streamer,
            &summarizer,
            &NoopToolExecutor,
            CancellationToken::new(),
            |ev| {
                if let TurnEvent::Warning { message } = ev {
                    if message.contains("does not support vision") {
                        saw_warning = true;
                    }
                }
            },
        )
        .await
        .unwrap();

        assert!(saw_warning);
        assert_eq!(outcome.reason, DoneReason::ModelRefusal);
        let sent = &seen_requests.lock().unwrap()[0].messages[0].parts;
        assert_eq!(sent.len(), 1);
        assert!(matches!(&sent[0], ContentPart::Text { text } if text == "Check image"));
    }

    #[tokio::test]
    async fn withheld_denied_tool_call_is_redacted_in_sqlite_and_stops_on_destructive_deny() {
        struct DenyToolExecutor;

        impl ToolExecutor for DenyToolExecutor {
            fn definitions(&self) -> Vec<ToolDefinition> {
                vec![ToolDefinition {
                    name: "shell".to_string(),
                    description: "shell".to_string(),
                    parameters: json!({"type": "object"}),
                }]
            }

            fn is_read_only(&self, _name: &str) -> bool {
                false
            }

            fn execute<'a>(
                &'a self,
                _name: &'a str,
                _arguments: &'a Value,
                _ctx: ToolCallContext,
                _cancel: CancellationToken,
            ) -> Pin<Box<dyn Future<Output = ToolExecutionOutcome> + Send + 'a>> {
                Box::pin(async {
                    ToolExecutionOutcome::Denied {
                        kind: DenialKind::Blocked,
                        reason: "Catastrophic command blocked.".to_string(),
                        is_destructive: true,
                        withhold_arguments: true,
                    }
                })
            }
        }

        let (db, session_id) = setup_db_session();
        let registry = SessionTurnRegistry::new();
        let (streamer, _) = ScriptedStreamer::from_results(vec![Ok(vec![
            Ok(StreamChunk::ToolCallComplete {
                id: "call-bad".to_string(),
                name: "shell".to_string(),
                arguments: json!({"command": "rm -rf /secret-token"}),
            }),
            Ok(StreamChunk::Done {
                finish_reason: FinishReason::ToolCalls,
            }),
        ])]);
        let (summarizer, _) =
            StubSummarizer::new(r#"{"goal":"g","progress":"p","blockers":"","next_steps":"n"}"#);
        let mut archive =
            ConversationArchive::from_messages(vec![text_msg(MessageRole::User, "Clean up")]);
        let ctx = TurnContext {
            project_id: GENERAL_PROJECT_ID.to_string(),
            session_id: session_id.clone(),
            workspace_roots: Vec::new(),
            base_request: base_request("anthropic", true),
            config: TurnConfig::default(),
            compaction_hold: None,
            steering: None,
        };

        let mut events = Vec::new();
        let outcome = run_turn(
            ctx,
            &mut archive,
            &db,
            &registry,
            &streamer,
            &summarizer,
            &DenyToolExecutor,
            CancellationToken::new(),
            |ev| events.push(ev),
        )
        .await
        .unwrap();

        assert_eq!(outcome.reason, DoneReason::DestructiveDenied);
        assert!(events.iter().any(|ev| matches!(
            ev,
            TurnEvent::PermissionDenied {
                call_id,
                kind: DenialKind::Blocked,
                ..
            } if call_id == "call-bad"
        )));

        let stored = db.load_session_messages(&session_id).unwrap();
        assert_eq!(stored.len(), 3);
        assert_eq!(
            stored[1].json["parts"][0]["arguments"]["command"],
            "[redacted:withheld]"
        );
    }

    #[tokio::test]
    async fn proactive_compaction_arms_hold_when_yield_is_low_and_skips_next_turn() {
        let (db, session_id) = setup_db_session();
        let registry = SessionTurnRegistry::new();
        let (streamer, _) = ScriptedStreamer::from_results(vec![
            Ok(vec![
                Ok(StreamChunk::TextDelta("Step 1".to_string())),
                Ok(StreamChunk::Done {
                    finish_reason: FinishReason::Stop,
                }),
            ]),
            Ok(vec![
                Ok(StreamChunk::TextDelta("Step 2".to_string())),
                Ok(StreamChunk::Done {
                    finish_reason: FinishReason::Stop,
                }),
            ]),
        ]);
        let (summarizer, summary_calls) = StubSummarizer::new(
            r#"{"goal":"Keep all details","progress":"Lots of progress retained","blockers":"None","next_steps":"Continue"}"#,
        );
        let mut archive = ConversationArchive::from_messages(vec![
            text_msg(MessageRole::User, &"a".repeat(200)),
            text_msg(MessageRole::Assistant, &"b".repeat(200)),
            text_msg(MessageRole::User, &"c".repeat(200)),
            text_msg(MessageRole::Assistant, &"d".repeat(200)),
            text_msg(MessageRole::User, &"e".repeat(360)),
            text_msg(MessageRole::Assistant, &"f".repeat(360)),
        ]);

        let ctx1 = TurnContext {
            project_id: GENERAL_PROJECT_ID.to_string(),
            session_id: session_id.clone(),
            workspace_roots: Vec::new(),
            base_request: base_request("anthropic", true),
            config: TurnConfig {
                context_window: 400,
                max_output_tokens: None,
                compaction_threshold: 0.5,
                preserve_recent_tokens: 180,
                ..Default::default()
            },
            compaction_hold: None,
            steering: None,
        };

        let mut events1 = Vec::new();
        let outcome1 = run_turn(
            ctx1.clone(),
            &mut archive,
            &db,
            &registry,
            &streamer,
            &summarizer,
            &NoopToolExecutor,
            CancellationToken::new(),
            |ev| events1.push(ev),
        )
        .await
        .unwrap();

        assert_eq!(summary_calls.load(Ordering::SeqCst), 1);
        assert!(events1
            .iter()
            .any(|ev| matches!(ev, TurnEvent::Compacted { .. })));
        assert!(events1.iter().any(|ev| matches!(
            ev,
            TurnEvent::CompactionHeld {
                remaining_turns: 10
            }
        )));
        assert!(outcome1.compaction_hold.is_some());

        archive.push(text_msg(MessageRole::User, "follow up"));
        let ctx2 = TurnContext {
            compaction_hold: outcome1.compaction_hold,
            ..ctx1
        };
        let outcome2 = run_turn(
            ctx2,
            &mut archive,
            &db,
            &registry,
            &streamer,
            &summarizer,
            &NoopToolExecutor,
            CancellationToken::new(),
            |_| {},
        )
        .await
        .unwrap();

        assert_eq!(summary_calls.load(Ordering::SeqCst), 1);
        assert_eq!(outcome2.compaction_hold.map(|h| h.remaining_turns), Some(9));
    }

    #[tokio::test]
    async fn malformed_tool_call_json_returns_error_tool_result_and_lets_model_recover() {
        let (db, session_id) = setup_db_session();
        let registry = SessionTurnRegistry::new();
        let (streamer, seen) = ScriptedStreamer::from_results(vec![
            Ok(vec![
                Ok(StreamChunk::ToolCallComplete {
                    id: "call-bad-json".to_string(),
                    name: "read_file".to_string(),
                    arguments: Value::String("{\"path\": \"Cargo.toml".to_string()),
                }),
                Ok(StreamChunk::Done {
                    finish_reason: FinishReason::ToolCalls,
                }),
            ]),
            Ok(vec![
                Ok(StreamChunk::TextDelta("Recovered cleanly.".to_string())),
                Ok(StreamChunk::Done {
                    finish_reason: FinishReason::Stop,
                }),
            ]),
        ]);
        let (summarizer, _) =
            StubSummarizer::new(r#"{"goal":"g","progress":"p","blockers":"","next_steps":"n"}"#);
        let mut archive = ConversationArchive::from_messages(vec![text_msg(
            MessageRole::User,
            "Read Cargo.toml",
        )]);
        let ctx = TurnContext {
            project_id: GENERAL_PROJECT_ID.to_string(),
            session_id,
            workspace_roots: Vec::new(),
            base_request: base_request("anthropic", true),
            config: TurnConfig::default(),
            compaction_hold: None,
            steering: None,
        };

        let mut events = Vec::new();
        let outcome = run_turn(
            ctx,
            &mut archive,
            &db,
            &registry,
            &streamer,
            &summarizer,
            &NoopToolExecutor,
            CancellationToken::new(),
            |ev| events.push(ev),
        )
        .await
        .unwrap();

        assert_eq!(outcome.reason, DoneReason::NoToolCall);
        assert_eq!(outcome.iterations, 2);
        assert!(events.iter().any(|ev| matches!(
            ev,
            TurnEvent::ToolResult {
                call_id,
                is_error: true,
                output_preview,
                ..
            } if call_id == "call-bad-json" && output_preview.contains("Malformed or truncated JSON")
        )));
        let reqs = seen.lock().unwrap();
        assert_eq!(reqs.len(), 2);
        assert!(reqs[1].messages.iter().any(|m| {
            m.role == MessageRole::Tool
                && m.parts.iter().any(|p| {
                    matches!(p, ContentPart::ToolResult { tool_call_id, is_error: true, content }
                        if tool_call_id == "call-bad-json" && content.contains("Malformed or truncated JSON"))
                })
        }));
    }

    #[tokio::test]
    async fn transient_429_and_503_errors_retry_with_backoff_and_recover() {
        let (db, session_id) = setup_db_session();
        let registry = SessionTurnRegistry::new();
        let (streamer, seen) = ScriptedStreamer::from_results(vec![
            Err(ProviderError::HttpStatus {
                status: 429,
                message: "rate limited".to_string(),
            }),
            Err(ProviderError::HttpStatus {
                status: 503,
                message: "service unavailable".to_string(),
            }),
            Ok(vec![
                Ok(StreamChunk::TextDelta(
                    "Recovered after retries".to_string(),
                )),
                Ok(StreamChunk::Done {
                    finish_reason: FinishReason::Stop,
                }),
            ]),
        ]);
        let (summarizer, _) =
            StubSummarizer::new(r#"{"goal":"g","progress":"p","blockers":"","next_steps":"n"}"#);
        let mut archive =
            ConversationArchive::from_messages(vec![text_msg(MessageRole::User, "Hello")]);
        let ctx = TurnContext {
            project_id: GENERAL_PROJECT_ID.to_string(),
            session_id,
            workspace_roots: Vec::new(),
            base_request: base_request("anthropic", true),
            config: TurnConfig {
                transient_retry_base_ms: 1,
                ..Default::default()
            },
            compaction_hold: None,
            steering: None,
        };

        let mut retries = 0u32;
        let outcome = run_turn(
            ctx,
            &mut archive,
            &db,
            &registry,
            &streamer,
            &summarizer,
            &NoopToolExecutor,
            CancellationToken::new(),
            |ev| {
                if matches!(ev, TurnEvent::Retry { .. }) {
                    retries += 1;
                }
            },
        )
        .await
        .unwrap();

        assert_eq!(outcome.reason, DoneReason::NoToolCall);
        assert_eq!(retries, 2);
        assert_eq!(seen.lock().unwrap().len(), 3);
        assert!((DEFAULT_COMPACTION_THRESHOLD - 0.78).abs() < f32::EPSILON);
    }

    #[tokio::test]
    async fn doom_loop_detector_steers_on_third_repeat_and_stops_on_fourth() {
        let (db, session_id) = setup_db_session();
        let registry = SessionTurnRegistry::new();
        let identical_step = |id: &str| {
            Ok(vec![
                Ok(StreamChunk::ToolCallComplete {
                    id: id.to_string(),
                    name: "read_file".to_string(),
                    arguments: json!({"path": "same.rs"}),
                }),
                Ok(StreamChunk::Done {
                    finish_reason: FinishReason::ToolCalls,
                }),
            ])
        };
        let (streamer, _) = ScriptedStreamer::from_results(vec![
            identical_step("c1"),
            identical_step("c2"),
            identical_step("c3"),
            identical_step("c4"),
        ]);
        let (summarizer, _) =
            StubSummarizer::new(r#"{"goal":"g","progress":"p","blockers":"","next_steps":"n"}"#);
        let mut archive =
            ConversationArchive::from_messages(vec![text_msg(MessageRole::User, "Loop")]);
        let ctx = TurnContext {
            project_id: GENERAL_PROJECT_ID.to_string(),
            session_id,
            workspace_roots: Vec::new(),
            base_request: base_request("anthropic", true),
            config: TurnConfig::default(),
            compaction_hold: None,
            steering: None,
        };

        let mut warnings = Vec::new();
        let outcome = run_turn(
            ctx,
            &mut archive,
            &db,
            &registry,
            &streamer,
            &summarizer,
            &NoopToolExecutor,
            CancellationToken::new(),
            |ev| {
                if let TurnEvent::Warning { message } = ev {
                    warnings.push(message);
                }
            },
        )
        .await
        .unwrap();

        assert_eq!(outcome.reason, DoneReason::RepeatedDenials);
        assert_eq!(outcome.iterations, 4);
        assert_eq!(warnings.len(), 2);
        assert!(warnings[0].contains("Loop detected"));
    }

    #[tokio::test]
    async fn run_turn_caches_tool_definitions_and_refreshes_on_version_change() {
        use std::sync::atomic::AtomicU64;

        struct VersionedToolExecutor {
            version: AtomicU64,
            definitions_calls: AtomicUsize,
            execute_calls: AtomicUsize,
        }

        impl ToolExecutor for VersionedToolExecutor {
            fn definitions(&self) -> Vec<ToolDefinition> {
                self.definitions_calls.fetch_add(1, Ordering::SeqCst);
                let ver = self.version.load(Ordering::SeqCst);
                vec![ToolDefinition {
                    name: format!("tool_v{ver}"),
                    description: "versioned tool".to_string(),
                    parameters: json!({"type": "object"}),
                }]
            }

            fn definitions_version(&self) -> u64 {
                self.version.load(Ordering::SeqCst)
            }

            fn is_read_only(&self, _name: &str) -> bool {
                true
            }

            fn execute<'a>(
                &'a self,
                _name: &'a str,
                _arguments: &'a Value,
                _ctx: ToolCallContext,
                _cancel: CancellationToken,
            ) -> Pin<Box<dyn Future<Output = ToolExecutionOutcome> + Send + 'a>> {
                let call_num = self.execute_calls.fetch_add(1, Ordering::SeqCst);
                if call_num == 1 {
                    self.version.store(1, Ordering::SeqCst);
                }
                Box::pin(async {
                    ToolExecutionOutcome::Ok {
                        output: "ok".to_string(),
                        output_preview: "ok".to_string(),
                    }
                })
            }
        }

        let (db, session_id) = setup_db_session();
        let registry = SessionTurnRegistry::new();
        let (streamer, seen) = ScriptedStreamer::from_results(vec![
            Ok(vec![
                Ok(StreamChunk::ToolCallComplete {
                    id: "c1".to_string(),
                    name: "tool_v0".to_string(),
                    arguments: json!({"step": 1}),
                }),
                Ok(StreamChunk::Done {
                    finish_reason: FinishReason::ToolCalls,
                }),
            ]),
            Ok(vec![
                Ok(StreamChunk::ToolCallComplete {
                    id: "c2".to_string(),
                    name: "tool_v0".to_string(),
                    arguments: json!({"step": 2}),
                }),
                Ok(StreamChunk::Done {
                    finish_reason: FinishReason::ToolCalls,
                }),
            ]),
            Ok(vec![
                Ok(StreamChunk::TextDelta("All done.".to_string())),
                Ok(StreamChunk::Done {
                    finish_reason: FinishReason::Stop,
                }),
            ]),
        ]);
        let (summarizer, _) =
            StubSummarizer::new(r#"{"goal":"g","progress":"p","blockers":"","next_steps":"n"}"#);
        let tools = VersionedToolExecutor {
            version: AtomicU64::new(0),
            definitions_calls: AtomicUsize::new(0),
            execute_calls: AtomicUsize::new(0),
        };

        let mut archive =
            ConversationArchive::from_messages(vec![text_msg(MessageRole::User, "Run steps")]);
        let ctx = TurnContext {
            project_id: GENERAL_PROJECT_ID.to_string(),
            session_id,
            workspace_roots: Vec::new(),
            base_request: base_request("anthropic", true),
            config: TurnConfig::default(),
            compaction_hold: None,
            steering: None,
        };

        let outcome = run_turn(
            ctx,
            &mut archive,
            &db,
            &registry,
            &streamer,
            &summarizer,
            &tools,
            CancellationToken::new(),
            |_| {},
        )
        .await
        .unwrap();

        assert_eq!(outcome.reason, DoneReason::NoToolCall);
        assert_eq!(outcome.iterations, 3);
        // Built once initially (reused on iteration 2) and rebuilt once after version bumped to 1.
        assert_eq!(tools.definitions_calls.load(Ordering::SeqCst), 2);
        let requests = seen.lock().unwrap();
        assert_eq!(requests.len(), 3);
        assert_eq!(requests[0].tools[0].name, "tool_v0");
        assert_eq!(requests[1].tools[0].name, "tool_v0");
        assert_eq!(requests[2].tools[0].name, "tool_v1");
        // Token estimates cached for historical messages and persisted state marked clean.
        assert!(archive.cached_token_estimate(0).is_some());
        assert_eq!(archive.dirty_from(), archive.messages.len());
        assert_eq!(archive.persisted_len(), archive.messages.len());
    }

    #[tokio::test]
    async fn tool_image_attachments_consecutive_error_recovery_and_ping_pong_loop_detection() {
        struct RecoveryAndVisionTools;
        impl ToolExecutor for RecoveryAndVisionTools {
            fn definitions(&self) -> Vec<ToolDefinition> {
                vec![
                    ToolDefinition {
                        name: "snap_img".to_string(),
                        description: "Return image".to_string(),
                        parameters: json!({ "type": "object" }),
                    },
                    ToolDefinition {
                        name: "flaky_op".to_string(),
                        description: "Fails".to_string(),
                        parameters: json!({ "type": "object" }),
                    },
                ]
            }

            fn is_read_only(&self, name: &str) -> bool {
                name == "snap_img"
            }

            fn execute<'a>(
                &'a self,
                name: &'a str,
                _arguments: &'a Value,
                _ctx: ToolCallContext,
                _cancel: CancellationToken,
            ) -> Pin<Box<dyn Future<Output = ToolExecutionOutcome> + Send + 'a>> {
                let name = name.to_string();
                Box::pin(async move {
                    if name == "snap_img" {
                        ToolExecutionOutcome::OkWithImages {
                            output: r#"{"kind":"browser_screenshot","attachedForVision":true}"#
                                .to_string(),
                            output_preview: "Captured PNG".to_string(),
                            images: vec![ToolImageAttachment {
                                media_type: "image/png".to_string(),
                                base64_data: "iVBORw0KGgo=".to_string(),
                            }],
                        }
                    } else {
                        ToolExecutionOutcome::Error {
                            message: "element not found".to_string(),
                        }
                    }
                })
            }
        }

        let (db, session_id) = setup_db_session();
        let registry = SessionTurnRegistry::new();
        let (streamer, seen) = ScriptedStreamer::from_results(vec![
            Ok(vec![
                Ok(StreamChunk::ToolCallComplete {
                    id: "c-img".to_string(),
                    name: "snap_img".to_string(),
                    arguments: json!({}),
                }),
                Ok(StreamChunk::Done {
                    finish_reason: FinishReason::ToolCalls,
                }),
            ]),
            Ok(vec![
                Ok(StreamChunk::ToolCallComplete {
                    id: "c-err-1".to_string(),
                    name: "flaky_op".to_string(),
                    arguments: json!({ "try": 1 }),
                }),
                Ok(StreamChunk::Done {
                    finish_reason: FinishReason::ToolCalls,
                }),
            ]),
            Ok(vec![
                Ok(StreamChunk::ToolCallComplete {
                    id: "c-err-2".to_string(),
                    name: "flaky_op".to_string(),
                    arguments: json!({ "try": 2 }),
                }),
                Ok(StreamChunk::Done {
                    finish_reason: FinishReason::ToolCalls,
                }),
            ]),
            // Trigger 2-step ping-pong: snap_img -> flaky_op(try:2) -> snap_img -> flaky_op(try:2)
            Ok(vec![
                Ok(StreamChunk::ToolCallComplete {
                    id: "c-pp-1".to_string(),
                    name: "snap_img".to_string(),
                    arguments: json!({}),
                }),
                Ok(StreamChunk::Done {
                    finish_reason: FinishReason::ToolCalls,
                }),
            ]),
            Ok(vec![
                Ok(StreamChunk::ToolCallComplete {
                    id: "c-pp-2".to_string(),
                    name: "flaky_op".to_string(),
                    arguments: json!({ "try": 2 }),
                }),
                Ok(StreamChunk::Done {
                    finish_reason: FinishReason::ToolCalls,
                }),
            ]),
            Ok(vec![
                Ok(StreamChunk::ToolCallComplete {
                    id: "c-pp-3".to_string(),
                    name: "snap_img".to_string(),
                    arguments: json!({}),
                }),
                Ok(StreamChunk::Done {
                    finish_reason: FinishReason::ToolCalls,
                }),
            ]),
            Ok(vec![
                Ok(StreamChunk::TextDelta("Recovered and solved.".to_string())),
                Ok(StreamChunk::Done {
                    finish_reason: FinishReason::Stop,
                }),
            ]),
        ]);
        let (summarizer, _) =
            StubSummarizer::new(r#"{"goal":"g","progress":"p","blockers":"","next_steps":"n"}"#);
        let tools = RecoveryAndVisionTools;
        let mut archive =
            ConversationArchive::from_messages(vec![text_msg(MessageRole::User, "Solve it")]);
        let ctx = TurnContext {
            project_id: GENERAL_PROJECT_ID.to_string(),
            session_id,
            workspace_roots: Vec::new(),
            base_request: base_request("openai", true),
            config: TurnConfig::default(),
            compaction_hold: None,
            steering: None,
        };

        let mut warnings = Vec::new();
        let outcome = run_turn(
            ctx,
            &mut archive,
            &db,
            &registry,
            &streamer,
            &summarizer,
            &tools,
            CancellationToken::new(),
            |evt| {
                if let TurnEvent::Warning { message } = evt {
                    warnings.push(message);
                }
            },
        )
        .await
        .unwrap();

        assert_eq!(outcome.reason, DoneReason::NoToolCall);
        let requests = seen.lock().unwrap();
        // Second LLM request must receive the attached ContentPart::Image inside the Tool message.
        let tool_msg_after_snap = requests[1]
            .messages
            .iter()
            .find(|m| m.role == MessageRole::Tool)
            .expect("expected tool message");
        assert!(
            tool_msg_after_snap.parts.iter().any(
                |p| matches!(p, ContentPart::Image { media_type, .. } if media_type == "image/png")
            ),
            "expected attached vision image in tool message"
        );
        // After 2 consecutive errors, recovery pivot hint must be injected.
        let err2_result = requests[3]
            .messages
            .iter()
            .flat_map(|m| m.parts.iter())
            .find_map(|p| match p {
                ContentPart::ToolResult {
                    tool_call_id,
                    content,
                    ..
                } if tool_call_id == "c-err-2" => Some(content.as_str()),
                _ => None,
            })
            .expect("expected c-err-2 tool result");
        assert!(
            err2_result.contains("Recovery hint:"),
            "expected recovery hint on second consecutive error: {err2_result}"
        );
        // Alternating ping-pong loop warning fired without aborting recovery.
        assert!(
            warnings
                .iter()
                .any(|w| w.contains("alternating tool calls")),
            "expected ping-pong loop warning, got: {warnings:?}"
        );
    }

    #[tokio::test]
    async fn self_healing_json_aliases_fuzzy_unknown_and_shell_failure_escalation_end_to_end() {
        struct RealisticTools {
            seen_calls: Arc<Mutex<Vec<(String, Value)>>>,
        }

        impl ToolExecutor for RealisticTools {
            fn definitions(&self) -> Vec<ToolDefinition> {
                ["read_file", "shell", "ask_user"]
                    .into_iter()
                    .map(|name| ToolDefinition {
                        name: name.to_string(),
                        description: name.to_string(),
                        parameters: json!({"type": "object"}),
                    })
                    .collect()
            }

            fn is_read_only(&self, name: &str) -> bool {
                name == "read_file"
            }

            fn execute<'a>(
                &'a self,
                name: &'a str,
                arguments: &'a Value,
                _ctx: ToolCallContext,
                _cancel: CancellationToken,
            ) -> Pin<Box<dyn Future<Output = ToolExecutionOutcome> + Send + 'a>> {
                let name = name.to_string();
                let args = arguments.clone();
                self.seen_calls
                    .lock()
                    .unwrap()
                    .push((name.clone(), args.clone()));
                Box::pin(async move {
                    match name.as_str() {
                        "read_file" => ToolExecutionOutcome::Ok {
                            output: "1| fn main() {}".to_string(),
                            output_preview: "fn main() {}".to_string(),
                        },
                        "shell" => {
                            let cmd = args.get("command").and_then(Value::as_str).unwrap_or("");
                            if cmd.contains("&&") {
                                ToolExecutionOutcome::Ok {
                                    output: "exit_code: 1 (15ms)\n\nstderr:\nThe token '&&' is not a valid statement separator in this version.".to_string(),
                                    output_preview: "Exit 1 (15ms)".to_string(),
                                }
                            } else {
                                ToolExecutionOutcome::Ok {
                                    output: "exit_code: 1 (20ms)\n\nstderr:\ncommand failed"
                                        .to_string(),
                                    output_preview: "Exit 1 (20ms)".to_string(),
                                }
                            }
                        }
                        other => ToolExecutionOutcome::Error {
                            message: format!(
                                "Unknown tool \"{other}\": no matching tool definition."
                            ),
                        },
                    }
                })
            }
        }

        let (db, session_id) = setup_db_session();
        let registry = SessionTurnRegistry::new();
        let seen_calls = Arc::new(Mutex::new(Vec::new()));
        let tools = RealisticTools {
            seen_calls: Arc::clone(&seen_calls),
        };

        let (streamer, seen_reqs) = ScriptedStreamer::from_results(vec![
            // Step 1: Fenced JSON with trailing comma on alias "read" -> heals to read_file!
            Ok(vec![
                Ok(StreamChunk::ToolCallDelta {
                    index: 0,
                    id: Some("c-alias".to_string()),
                    name: Some("read".to_string()),
                    arguments_delta: "```json\n{\"path\": \"src/main.rs\",}\n```".to_string(),
                }),
                Ok(StreamChunk::Done {
                    finish_reason: FinishReason::ToolCalls,
                }),
            ]),
            // Step 2: Typo unknown tool -> gets fuzzy "Did you mean: read_file"
            Ok(vec![
                Ok(StreamChunk::ToolCallComplete {
                    id: "c-unknown".to_string(),
                    name: "read_fil".to_string(),
                    arguments: json!({}),
                }),
                Ok(StreamChunk::Done {
                    finish_reason: FinishReason::ToolCalls,
                }),
            ]),
            // Step 3: Failing shell (Windows PowerShell && error) via alias "bash" -> failure #2 -> Stage 1 hint!
            Ok(vec![
                Ok(StreamChunk::ToolCallComplete {
                    id: "c-sh-1".to_string(),
                    name: "bash".to_string(),
                    arguments: json!({"command": "echo a && echo b"}),
                }),
                Ok(StreamChunk::Done {
                    finish_reason: FinishReason::ToolCalls,
                }),
            ]),
            // Step 4: Failing shell #3
            Ok(vec![
                Ok(StreamChunk::ToolCallComplete {
                    id: "c-sh-2".to_string(),
                    name: "shell".to_string(),
                    arguments: json!({"command": "bad_cmd_1"}),
                }),
                Ok(StreamChunk::Done {
                    finish_reason: FinishReason::ToolCalls,
                }),
            ]),
            // Step 5: Failing shell #4 -> Stage 2 escalation check mentioning ask_user!
            Ok(vec![
                Ok(StreamChunk::ToolCallComplete {
                    id: "c-sh-3".to_string(),
                    name: "shell".to_string(),
                    arguments: json!({"command": "bad_cmd_2"}),
                }),
                Ok(StreamChunk::Done {
                    finish_reason: FinishReason::ToolCalls,
                }),
            ]),
            // Step 6: Clean finish
            Ok(vec![
                Ok(StreamChunk::TextDelta("Done after escalating.".to_string())),
                Ok(StreamChunk::Done {
                    finish_reason: FinishReason::Stop,
                }),
            ]),
        ]);

        let (summarizer, _) =
            StubSummarizer::new(r#"{"goal":"g","progress":"p","blockers":"","next_steps":"n"}"#);
        let mut archive = ConversationArchive::from_messages(vec![text_msg(
            MessageRole::User,
            "Inspect and run",
        )]);
        let ctx = TurnContext {
            project_id: GENERAL_PROJECT_ID.to_string(),
            session_id,
            workspace_roots: Vec::new(),
            base_request: base_request("openai", false),
            config: TurnConfig::default(),
            compaction_hold: None,
            steering: None,
        };

        let outcome = run_turn(
            ctx,
            &mut archive,
            &db,
            &registry,
            &streamer,
            &summarizer,
            &tools,
            CancellationToken::new(),
            |_| {},
        )
        .await
        .unwrap();

        assert_eq!(outcome.reason, DoneReason::NoToolCall);
        let executed = seen_calls.lock().unwrap();
        assert_eq!(executed[0].0, "read_file");
        assert_eq!(executed[0].1, json!({"path": "src/main.rs"}));
        assert_eq!(executed[2].0, "shell");

        let reqs = seen_reqs.lock().unwrap();
        let find_result = |call_id: &str| -> String {
            reqs.last()
                .unwrap()
                .messages
                .iter()
                .flat_map(|m| m.parts.iter())
                .find_map(|p| match p {
                    ContentPart::ToolResult {
                        tool_call_id,
                        content,
                        ..
                    } if tool_call_id == call_id => Some(content.clone()),
                    _ => None,
                })
                .unwrap_or_default()
        };
        let unknown_res = find_result("c-unknown");
        assert!(
            unknown_res.contains("Did you mean: read_file"),
            "{unknown_res}"
        );
        let sh1_res = find_result("c-sh-1");
        assert!(sh1_res.contains("Recovery hint:"), "{sh1_res}");
        assert!(sh1_res.contains("Windows PowerShell 5.1"), "{sh1_res}");
        let sh3_res = find_result("c-sh-3");
        assert!(sh3_res.contains("escalation check after 4"), "{sh3_res}");
        assert!(sh3_res.contains("ask_user"), "{sh3_res}");
    }

    #[tokio::test]
    async fn completion_ratchet_nudges_once_for_lsp_errors_and_keeps_sqlite_transcript_clean() {
        struct EditAndVerifyTools {
            edit_count: AtomicUsize,
        }

        impl ToolExecutor for EditAndVerifyTools {
            fn definitions(&self) -> Vec<ToolDefinition> {
                ["edit", "shell", "ask_user"]
                    .into_iter()
                    .map(|name| ToolDefinition {
                        name: name.to_string(),
                        description: name.to_string(),
                        parameters: json!({"type": "object"}),
                    })
                    .collect()
            }

            fn is_read_only(&self, _name: &str) -> bool {
                false
            }

            fn execute<'a>(
                &'a self,
                name: &'a str,
                _arguments: &'a Value,
                _ctx: ToolCallContext,
                _cancel: CancellationToken,
            ) -> Pin<Box<dyn Future<Output = ToolExecutionOutcome> + Send + 'a>> {
                let name = name.to_string();
                let count = if name == "edit" {
                    self.edit_count.fetch_add(1, Ordering::SeqCst)
                } else {
                    0
                };
                Box::pin(async move {
                    if name == "edit" && count == 0 {
                        ToolExecutionOutcome::Ok {
                            output: "Edited src/lib.rs (+1 -1)\n\n[LSP diagnostics for src/lib.rs (rust-analyzer)]\nerror[E0308]: mismatched types".to_string(),
                            output_preview: "Edited src/lib.rs".to_string(),
                        }
                    } else if name == "edit" {
                        ToolExecutionOutcome::Ok {
                            output: "Edited src/lib.rs (+1 -1)".to_string(),
                            output_preview: "Edited src/lib.rs".to_string(),
                        }
                    } else {
                        ToolExecutionOutcome::Ok {
                            output: "exit_code: 0 (120ms)\n\nstdout:\ntest result: ok".to_string(),
                            output_preview: "Exit 0 (120ms)".to_string(),
                        }
                    }
                })
            }
        }

        let (db, session_id) = setup_db_session();
        let registry = SessionTurnRegistry::new();
        let tools = EditAndVerifyTools {
            edit_count: AtomicUsize::new(0),
        };
        let (streamer, seen_reqs) = ScriptedStreamer::from_results(vec![
            // Step 1: Edit introduces LSP error.
            Ok(vec![
                Ok(StreamChunk::ToolCallComplete {
                    id: "c-edit-1".to_string(),
                    name: "edit".to_string(),
                    arguments: json!({"path": "src/lib.rs"}),
                }),
                Ok(StreamChunk::Done {
                    finish_reason: FinishReason::ToolCalls,
                }),
            ]),
            // Step 2: Model prematurely tries to finish ignoring LSP error.
            Ok(vec![
                Ok(StreamChunk::TextDelta("All set!".to_string())),
                Ok(StreamChunk::Done {
                    finish_reason: FinishReason::Stop,
                }),
            ]),
            // Step 3: After ephemeral ratchet nudge, model fixes edit + runs shell verification.
            Ok(vec![
                Ok(StreamChunk::ToolCallComplete {
                    id: "c-edit-2".to_string(),
                    name: "edit".to_string(),
                    arguments: json!({"path": "src/lib.rs"}),
                }),
                Ok(StreamChunk::ToolCallComplete {
                    id: "c-test".to_string(),
                    name: "shell".to_string(),
                    arguments: json!({"command": "cargo test"}),
                }),
                Ok(StreamChunk::Done {
                    finish_reason: FinishReason::ToolCalls,
                }),
            ]),
            // Step 4: Clean verified finish.
            Ok(vec![
                Ok(StreamChunk::TextDelta(
                    "Fixed type error and verified tests.".to_string(),
                )),
                Ok(StreamChunk::Done {
                    finish_reason: FinishReason::Stop,
                }),
            ]),
        ]);

        let (summarizer, _) =
            StubSummarizer::new(r#"{"goal":"g","progress":"p","blockers":"","next_steps":"n"}"#);
        let mut archive =
            ConversationArchive::from_messages(vec![text_msg(MessageRole::User, "Fix src/lib.rs")]);
        let ctx = TurnContext {
            project_id: GENERAL_PROJECT_ID.to_string(),
            session_id: session_id.clone(),
            workspace_roots: Vec::new(),
            base_request: base_request("anthropic", false),
            config: TurnConfig::default(),
            compaction_hold: None,
            steering: None,
        };

        let outcome = run_turn(
            ctx,
            &mut archive,
            &db,
            &registry,
            &streamer,
            &summarizer,
            &tools,
            CancellationToken::new(),
            |_| {},
        )
        .await
        .unwrap();

        assert_eq!(outcome.reason, DoneReason::NoToolCall);
        assert_eq!(outcome.iterations, 4);

        // Request 3 must have received the ephemeral Harness verification check.
        let reqs = seen_reqs.lock().unwrap();
        assert_eq!(reqs.len(), 4);
        assert!(reqs[2].messages.last().is_some_and(|m| {
            m.role == MessageRole::User
                && m.parts.iter().any(|p| {
                    matches!(
                        p,
                        ContentPart::Text { text } if text.contains("[Harness verification check]")
                    )
                })
        }));

        // Persisted SQLite archive must contain ONLY the original user message (zero fake user nudges)
        // and zero adjacent Assistant messages!
        let persisted = ConversationArchive::load_from_db(&db, &session_id).unwrap();
        let user_count = persisted
            .messages
            .iter()
            .filter(|m| m.role == MessageRole::User)
            .count();
        assert_eq!(
            user_count, 1,
            "ephemeral ratchet nudge must never persist as user message"
        );
        for pair in persisted.messages.windows(2) {
            assert!(
                !(pair[0].role == MessageRole::Assistant && pair[1].role == MessageRole::Assistant),
                "must never persist adjacent Assistant messages"
            );
        }
    }

    #[tokio::test]
    async fn mid_turn_early_steering_defers_remaining_mutating_tools_and_preserves_clean_history() {
        use crate::queue::SessionMessageQueue;

        let (db, session_id) = setup_db_session();
        let registry = SessionTurnRegistry::new();
        let queue = SessionMessageQueue::new();
        let steering_reg = queue.register_steering(&session_id, None);
        let steering_handle = steering_reg
            .handle()
            .with_active_bg_provider(Arc::new(|_| vec!["bg-1: cargo test (running)".to_string()]));

        // Enqueue early message that will be triggered during the first mutating tool execution.
        let queued = queue
            .enqueue(
                &session_id,
                "Also check auth tests in parallel".to_string(),
                Vec::new(),
            )
            .unwrap();

        struct SteerTriggerTools {
            queue: SessionMessageQueue,
            session_id: String,
            queued_id: String,
            executed: Arc<Mutex<Vec<String>>>,
        }

        impl ToolExecutor for SteerTriggerTools {
            fn definitions(&self) -> Vec<ToolDefinition> {
                vec![
                    ToolDefinition {
                        name: "edit".to_string(),
                        description: "Edit".to_string(),
                        parameters: serde_json::json!({ "type": "object" }),
                    },
                    ToolDefinition {
                        name: "shell".to_string(),
                        description: "Shell".to_string(),
                        parameters: serde_json::json!({ "type": "object" }),
                    },
                ]
            }

            fn is_read_only(&self, _name: &str) -> bool {
                false
            }

            fn execute<'a>(
                &'a self,
                name: &'a str,
                _arguments: &'a Value,
                _ctx: ToolCallContext,
                _cancel: CancellationToken,
            ) -> Pin<Box<dyn Future<Output = ToolExecutionOutcome> + Send + 'a>> {
                let name_owned = name.to_string();
                self.executed.lock().unwrap().push(name_owned.clone());
                if name_owned == "edit" {
                    let _ = self
                        .queue
                        .request_send_early(&self.session_id, &self.queued_id);
                }
                Box::pin(async move {
                    ToolExecutionOutcome::Ok {
                        output: format!("executed {name_owned}"),
                        output_preview: format!("executed {name_owned}"),
                    }
                })
            }
        }

        let executed = Arc::new(Mutex::new(Vec::new()));
        let tools = SteerTriggerTools {
            queue: queue.clone(),
            session_id: session_id.clone(),
            queued_id: queued.id.clone(),
            executed: Arc::clone(&executed),
        };

        let (streamer, seen_reqs) = ScriptedStreamer::from_results(vec![
            Ok(vec![
                Ok(StreamChunk::TextDelta("Updating file now.".to_string())),
                Ok(StreamChunk::ToolCallComplete {
                    id: "call_1".to_string(),
                    name: "edit".to_string(),
                    arguments: serde_json::json!({ "path": "a.rs" }),
                }),
                Ok(StreamChunk::ToolCallComplete {
                    id: "call_2".to_string(),
                    name: "shell".to_string(),
                    arguments: serde_json::json!({ "command": "cargo check" }),
                }),
                Ok(StreamChunk::Done {
                    finish_reason: FinishReason::ToolCalls,
                }),
            ]),
            Ok(vec![
                Ok(StreamChunk::TextDelta(
                    "Finished both tasks cleanly.".to_string(),
                )),
                Ok(StreamChunk::Done {
                    finish_reason: FinishReason::Stop,
                }),
            ]),
        ]);

        let (summarizer, _) =
            StubSummarizer::new(r#"{"goal":"g","progress":"p","blockers":"","next_steps":"n"}"#);
        let mut archive = ConversationArchive::from_messages(vec![text_msg(
            MessageRole::User,
            "Refactor token refresh",
        )]);
        let ctx = TurnContext {
            project_id: GENERAL_PROJECT_ID.to_string(),
            session_id: session_id.clone(),
            workspace_roots: Vec::new(),
            base_request: base_request("anthropic", false),
            config: TurnConfig {
                enable_completion_ratchet: false,
                ..TurnConfig::default()
            },
            compaction_hold: None,
            steering: Some(steering_handle),
        };

        let mut injected_events = Vec::new();
        let outcome = run_turn(
            ctx,
            &mut archive,
            &db,
            &registry,
            &streamer,
            &summarizer,
            &tools,
            CancellationToken::new(),
            |ev| {
                if let TurnEvent::UserMessageInjected { text, .. } = ev {
                    injected_events.push(text);
                }
            },
        )
        .await
        .unwrap();

        assert_eq!(outcome.reason, DoneReason::NoToolCall);
        assert_eq!(
            *executed.lock().unwrap(),
            vec!["edit".to_string()],
            "second mutating tool must be deferred once early steer arrives"
        );
        assert_eq!(
            injected_events,
            vec!["Also check auth tests in parallel".to_string()]
        );
        assert!(queue.list(&session_id).is_empty());

        // Outbound LLM request #2 must contain the structured continuity envelope with ongoing task, bg task, and deferred tool.
        let reqs = seen_reqs.lock().unwrap();
        assert_eq!(reqs.len(), 2);
        let last_user_text = reqs[1]
            .messages
            .iter()
            .rev()
            .find(|m| m.role == MessageRole::User)
            .and_then(|m| {
                m.parts.iter().find_map(|p| match p {
                    ContentPart::Text { text } => Some(text.as_str()),
                    _ => None,
                })
            })
            .expect("injected user message in outbound request");
        assert!(last_user_text.contains("<mid_turn_user_message>"));
        assert!(last_user_text.contains("Refactor token refresh"));
        assert!(last_user_text.contains("bg-1: cargo test (running)"));
        assert!(last_user_text.contains("shell"));
        assert!(last_user_text.contains("Also check auth tests in parallel"));

        // Persisted SQLite history must store ONLY the clean user text without XML wrapper tags.
        let persisted = ConversationArchive::load_from_db(&db, &session_id).unwrap();
        let user_texts: Vec<String> = persisted
            .messages
            .iter()
            .filter(|m| m.role == MessageRole::User)
            .map(|m| {
                m.parts
                    .iter()
                    .filter_map(|p| match p {
                        ContentPart::Text { text } => Some(text.as_str()),
                        _ => None,
                    })
                    .collect::<String>()
            })
            .collect();
        assert_eq!(
            user_texts,
            vec![
                "Refactor token refresh".to_string(),
                "Also check auth tests in parallel".to_string(),
            ]
        );
    }

    #[tokio::test]
    async fn early_steering_arriving_on_final_text_continues_same_turn() {
        use crate::queue::SessionMessageQueue;

        let (db, session_id) = setup_db_session();
        let registry = SessionTurnRegistry::new();
        let queue = SessionMessageQueue::new();
        let steering_reg = queue.register_steering(&session_id, None);
        let queued = queue
            .enqueue(&session_id, "One more quick thing".to_string(), Vec::new())
            .unwrap();
        queue.request_send_early(&session_id, &queued.id).unwrap();

        let (streamer, _) = ScriptedStreamer::from_results(vec![
            Ok(vec![
                Ok(StreamChunk::TextDelta("First answer.".to_string())),
                Ok(StreamChunk::Done {
                    finish_reason: FinishReason::Stop,
                }),
            ]),
            Ok(vec![
                Ok(StreamChunk::TextDelta("Second answer.".to_string())),
                Ok(StreamChunk::Done {
                    finish_reason: FinishReason::Stop,
                }),
            ]),
        ]);

        let (summarizer, _) =
            StubSummarizer::new(r#"{"goal":"g","progress":"p","blockers":"","next_steps":"n"}"#);
        let mut archive =
            ConversationArchive::from_messages(vec![text_msg(MessageRole::User, "Initial ask")]);
        let ctx = TurnContext {
            project_id: GENERAL_PROJECT_ID.to_string(),
            session_id: session_id.clone(),
            workspace_roots: Vec::new(),
            base_request: base_request("openai", false),
            config: TurnConfig {
                enable_completion_ratchet: false,
                ..TurnConfig::default()
            },
            compaction_hold: None,
            steering: Some(steering_reg.handle()),
        };

        let outcome = run_turn(
            ctx,
            &mut archive,
            &db,
            &registry,
            &streamer,
            &summarizer,
            &NoopToolExecutor,
            CancellationToken::new(),
            |_| {},
        )
        .await
        .unwrap();

        assert_eq!(outcome.reason, DoneReason::NoToolCall);
        assert_eq!(outcome.iterations, 2);
        assert!(queue.list(&session_id).is_empty());
    }
}
