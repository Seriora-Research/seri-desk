//! Agent loop, compaction, interrupt gate, subagents, plan mode, and scheduler for Seri.

pub mod acp;
pub mod claude_cli;
pub mod coalescer;
pub mod codex_app_server;
pub mod compaction;
pub mod coordinator;
pub mod error;
pub mod events;
pub mod external_runtime;
pub mod harness;
pub mod history;
pub mod interrupt;
pub mod loop_engine;
pub mod modes;
pub mod persistent;
pub mod plan;
pub mod process;
pub mod prompt;
pub mod prompt_hygiene;
pub mod queue;
pub mod reflex;
pub mod scheduler;
pub mod subagents;
pub mod swarm;
pub mod todo;
pub mod trajectory;

pub use acp::{
    AcpAgentInfo, AcpAuthMethod, AcpClient, AcpClientInfo, AcpConfigOption, AcpConfigOptionValue,
    AcpError, AcpInboundEvent, AcpInitializeResult, AcpModeInfo, AcpModelInfo, AcpPermissionOption,
    AcpPermissionOutcome, AcpPermissionRequest, AcpPermissionResponder, AcpPlanEntry,
    AcpPromptBlock, AcpPromptResult, AcpSessionNewParams, AcpSessionNewResult, AcpSessionUpdate,
    AcpSpawnSpec, StderrRingBuffer, ACP_PROTOCOL_VERSION, DEFAULT_ACP_REQUEST_TIMEOUT,
    SERI_ACP_CLIENT_NAME,
};
pub use claude_cli::{
    build_claude_spawn_args, discover_claude_models_from_init, evaluate_claude_legal_gate,
    parse_claude_auth_status, probe_claude_auth_status, ClaudeAuthStatus, ClaudeError,
    ClaudeInboundEvent, ClaudeInitInfo, ClaudeLegalGateDecision, ClaudeModelInfo,
    ClaudePermissionDecision, ClaudePermissionRequest, ClaudePermissionResponder,
    ClaudeSpawnOptions, ClaudeStreamJsonClient, ClaudeTurnResult, DEFAULT_CLAUDE_AUTH_TIMEOUT,
    DEFAULT_CLAUDE_DISCOVERY_TIMEOUT,
};
pub use coalescer::{DeltaCoalescer, DeltaCoalescerHandle, DEFAULT_DELTA_COALESCE_WINDOW};
pub use codex_app_server::{
    CodexAccountInfo, CodexAppServerClient, CodexApprovalDecision, CodexApprovalKind,
    CodexApprovalPolicy, CodexApprovalRequest, CodexApprovalResponder, CodexClientInfo,
    CodexDynamicToolCallRequest, CodexDynamicToolCallResponder, CodexDynamicToolSpec, CodexError,
    CodexInboundEvent, CodexInitializeResult, CodexInputBlock, CodexLoginStartResult,
    CodexModelInfo, CodexModelListPage, CodexPlanEntry, CodexSandboxMode, CodexThreadHandle,
    CodexThreadStartParams, CodexTurnHandle, CodexTurnStartParams, DEFAULT_CODEX_REQUEST_TIMEOUT,
    SERI_CODEX_CLIENT_NAME, SERI_CODEX_CLIENT_TITLE,
};
pub use compaction::{
    compact_conversation, elide_oversized_strings, extract_file_lists, find_safe_eviction_boundary,
    pin_latest_user_task, CompactionHold, CompactionOutcome, CompactionSummary,
    ProviderSummaryGenerator, SummaryGenerator, SummaryReply, SummaryRequest,
    DEFAULT_PRESERVE_RECENT_TOKENS, HISTORICAL_SOURCE_RULE,
};
pub use coordinator::{
    coordinator_tool_definitions, evaluate_hop_guardrail, format_incoming_mailbox_block,
    is_coordinator_read_only_tool, is_coordinator_tool, parse_attach_integration_thread_args,
    parse_read_session_summary_args, parse_send_session_message_args,
    parse_spawn_agent_session_args, AttachIntegrationThreadArgs, HopCheckDecision,
    ReadSessionSummaryArgs, SendSessionMessageArgs, SessionCoordinator, SpawnAgentSessionArgs,
    ATTACH_INTEGRATION_THREAD_TOOL_NAME, COORDINATOR_TOOL_NAMES,
    DEFAULT_MAX_CONCURRENT_AGENT_TURNS, LIST_CONNECTED_INTEGRATIONS_TOOL_NAME,
    LIST_PROJECT_SESSIONS_TOOL_NAME, MAX_ACTIVE_AGENT_SESSIONS, MAX_AGENT_HOPS,
    MAX_INTEGRATION_THREADS_PER_PARENT, MAX_SPAWNS_PER_TURN, READ_SESSION_SUMMARY_TOOL_NAME,
    SEND_SESSION_MESSAGE_TOOL_NAME, SPAWN_AGENT_SESSION_TOOL_NAME,
};
pub use error::CoreError;
pub use events::{DenialKind, DoneReason, TurnEvent};
pub use external_runtime::{
    derive_custom_acp_slug, find_external_runtime_by_id, find_external_runtime_by_provider_id,
    is_external_runtime_provider, is_valid_custom_acp_id, validate_custom_acp_args,
    validate_custom_acp_command, validate_isolation_env_var, CustomAcpAgentRecord,
    ExternalRuntimeDescriptor, ExternalRuntimeProtocol, OwnedExternalRuntimeDescriptor,
    OwnedProfileIsolationMode, ProfileIsolationMode, ANTIGRAVITY_PROVIDER_ID,
    ANTIGRAVITY_RUNTIME_ID, BUILTIN_EXTERNAL_RUNTIMES, CLAUDE_CLI_PROVIDER_ID,
    CLAUDE_CLI_RUNTIME_ID, CODEX_PROVIDER_ID, CODEX_RUNTIME_ID, CUSTOM_ACP_PREFIX,
    GEMINI_CLI_PROVIDER_ID, GEMINI_CLI_RUNTIME_ID, GROK_BUILD_PROVIDER_ID, GROK_BUILD_RUNTIME_ID,
    KIRO_PROVIDER_ID, KIRO_RUNTIME_ID, OPENCODE_PROVIDER_ID, OPENCODE_RUNTIME_ID,
    QWEN_CODE_PROVIDER_ID, QWEN_CODE_RUNTIME_ID,
};
pub use harness::{
    build_loop_break_message, build_recovery_hint, classify_tool_failure,
    detect_browser_captcha_or_bot_wall, extract_shell_exit_code, format_active_todo_reminder,
    format_unknown_tool_error, is_code_file_path, is_logical_tool_failure,
    is_powershell_syntax_or_posix_error, is_web_fetch_blocked_output, output_has_lsp_errors,
    repair_tool_arguments_json, repair_tool_arguments_value, resolve_tool_name_alias,
    suggest_closest_tools, CompletionRatchetState, FailureClass, MAX_COMPLETION_NUDGES,
    TODO_RECITATION_INTERVAL_ITERS,
};
pub use history::{
    close_unanswered_tool_calls, drop_incomplete_tool_calls, estimate_tokens,
    estimate_window_tokens, strip_unsupported_images, trim_oversized_messages, CompactCursor,
    ConversationArchive, COMPACT_HISTORY_PREFIX,
};
pub use interrupt::{
    BrowserHandoffAction, BrowserHandoffReason, IntegrationProposalAccountOption,
    IntegrationProposalBridgeTarget, IntegrationThreadProposalSpec, InterruptGate,
    InterruptRequest, InterruptResponse, PermissionDecisionKind, PlanQuestionAnswer,
    PlanQuestionPrompt, PlanReviewAction, TerminalHandoffAction, TerminalHandoffReason,
};
pub use loop_engine::{
    run_ephemeral_loop, run_turn, run_turn_with_guard, MaxDuration, ModelStreamer,
    NoopToolExecutor, ProviderChunkStream, ProviderModelStreamer, SessionTurnGuard,
    SessionTurnRegistry, StreamFuture, ToolCallContext, ToolExecutionOutcome, ToolExecutor,
    ToolImageAttachment, ToolUsageRollup, TurnConfig, TurnContext, TurnOutcome,
    DEFAULT_COMPACTION_THRESHOLD, DEFAULT_CONTEXT_WINDOW, DEFAULT_MAX_CONSECUTIVE_DENIALS,
    DEFAULT_MAX_ITERATIONS, MAX_DURATION_MAX_SECS, MAX_DURATION_MIN_SECS,
};
pub use modes::{
    ExecutionModeRegistry, ExecutionModeSpec, IsolationLevel, ModeLaneState, ModeLaneStatus,
    ModeProgressEvent,
};
pub use persistent::{
    apply_audit_to_ledger, build_persistent_cycle_overlay, check_persistent_budget,
    evaluate_stagnation, format_duration_compact, format_persistent_clock_block,
    format_working_ledger_block, parse_self_audit_response, BudgetStopReason, CycleProgressMetrics,
    PersistentAuditDecision, PersistentClockSnapshot, DEFAULT_PERSISTENT_DEADLINE_SECS,
    DEFAULT_PERSISTENT_MAX_CYCLES, MAX_PERSISTENT_CYCLES, MAX_PERSISTENT_DEADLINE_SECS,
    MIN_PERSISTENT_DEADLINE_SECS, PERSISTENT_SELF_AUDIT_SYSTEM_PROMPT, STAGNATION_PIVOT_THRESHOLD,
};
pub use plan::{
    ask_user_tool_definition, execute_ask_user, execute_submit_plan, is_plan_mode_tool,
    parse_ask_user_args, parse_plan_questions_args, parse_submit_plan_args,
    plan_mode_tool_definitions, strip_mutating_tool_definitions, submit_plan_tool_definition,
    validate_ask_user_reply, validate_plan_questions_reply, AskUserArgs, AskUserOutcome,
    PlanQuestionsOutcome, SubmitPlanArgs, ValidatedPlanAnswer, ASK_USER_OVERLAY,
    ASK_USER_TOOL_NAME, MAX_ASK_CHOICES, MAX_PLAN_QUESTIONS, MIN_ASK_CHOICES, MIN_PLAN_QUESTIONS,
    PLAN_MODE_OVERLAY, SUBMIT_PLAN_TOOL_NAME,
};
pub use process::{
    apply_sanitized_env_to_std_command, apply_sanitized_env_to_tokio_command,
    build_sanitized_child_env, is_blocked_child_env_key, ChildEnvMode, ProcessJobOptions,
    ProcessTreeGuard, BLOCKED_CHILD_ENV_PREFIXES, DANGEROUS_CHILD_ENV_VARS,
};
pub use prompt::{
    build_session_context_tier, build_stable_tier, build_system_prompt, build_volatile_tier,
    current_local_date, current_local_timezone_offset, detect_git_branch, detect_user_home_dir,
    load_agents_md, PromptMode, PromptTiers, RuntimePromptContext,
};
pub use prompt_hygiene::{
    escape_xml_attr, is_invisible_or_bidi_scalar, neutralize_harness_control_tags,
    sanitize_untrusted_text, strip_invisible_unicode, strip_llm_special_tokens,
};
pub use queue::{
    extract_leading_mention, format_mid_turn_steering_envelope, EarlySteerMessage,
    MidTurnContextSnapshot, OnQueueChanged, QueuedAttachment, QueuedMessage, QueuedMessageStatus,
    SendEarlyDispatch, SendEarlyOutcome, SendEarlyResult, SessionMessageQueue,
    SessionQueueChangedPayload, TurnSteeringHandle, TurnSteeringRegistration,
    MAX_QUEUED_MESSAGES_PER_SESSION,
};
pub use reflex::{
    compile_reflex_from_messages, compute_reflex_signature, compute_step_sequence_signature,
    detect_hot_reflex_suggestions, detect_hot_reflex_suggestions_from_traces, evaluate_assertions,
    extract_tool_sequence_traces_from_raw, is_replayable_reflex_tool, render_step_arguments,
    AssertionReport, CompiledReflexDraft, HotTraceSessionInput, HotTraceSessionTraces,
    ReflexSuggestion, ToolSequenceTrace,
};
pub use scheduler::{
    claim_due_schedules, compute_backoff_delay_ms, compute_next_run_at_ms,
    create_validated_schedule, detect_wake_jump, filter_scheduled_tool_definitions,
    is_tool_allowed_for_schedule, mark_run_firing, normalize_cron_expression, parse_cadence,
    parse_timezone, pause_schedule, prune_old_runs, reconcile_missed_schedules, record_run_outcome,
    recover_and_skip_missed_schedules, recover_on_tick_if_wake_jump, resume_schedule,
    skip_missed_schedules, trigger_schedule_now, update_validated_schedule, Cadence,
    ClaimedScheduleRun, RecoveryReport, RunFailureKind, RunOutcome, RunTelemetry, ScheduleTimezone,
    ScheduledToolExecutor, AUTO_PAUSE_FAILURE_THRESHOLD, DEFAULT_BACKOFF_BASE_MS,
    DEFAULT_MAX_DURATION_SECONDS, DEFAULT_MISFIRE_WINDOW_SECONDS, DEFAULT_RETENTION_DAYS,
    DEFAULT_WAKE_JUMP_THRESHOLD_MS, INTERRUPTED_RUN_ERROR, MAX_BACKOFF_MS, MAX_INTERVAL_SECONDS,
    MAX_MISFIRE_WINDOW_SECONDS, MAX_RETENTION_DAYS, MAX_SCHEDULE_DURATION_SECONDS,
    MIN_INTERVAL_SECONDS, MIN_SCHEDULE_DURATION_SECONDS, MS_PER_DAY, SCHEDULED_READ_ONLY_TOOLS,
    SCHEDULED_WEB_TOOLS, SHORT_INTERVAL_SKIP_THRESHOLD_SECS, TRANSIENT_AUTO_PAUSE_THRESHOLD,
};
pub use subagents::{
    agent_is_readonly, builtin_explore_agent, builtin_plan_agent,
    dispatch_subagents_tool_definition, execute_dispatch_subagents, is_forbidden_child_tool,
    is_reserved_agent_name, is_valid_agent_name, load_workspace_agents, parse_agent_markdown,
    resolve_role_override, AgentDefinition, AgentMarkdownOutcome, AgentRegistry, ChildToolExecutor,
    DispatchSubagentsResult, ResolvedChildRoute, RoleRouteOverride, RoleRouteTable,
    SubagentDispatchContext, SubagentRouteResolver, SubagentStatus, SubagentTaskRow,
    TaskRouteRequest, BUILTIN_EXPLORE_ROLE, BUILTIN_PLAN_ROLE, DISPATCH_SUBAGENTS_TOOL_NAME,
    FORBIDDEN_CHILD_TOOLS, KNOWN_WORKSPACE_TOOLS, MAX_CHILD_ITERATIONS, MAX_TASKS_PER_DISPATCH,
    READ_ONLY_BUILTIN_TOOLS, RESERVED_AGENT_NAMES,
};
pub use todo::{
    execute_todo_tool, format_open_todo_lines, format_todo_lines, format_todo_tool_output,
    todo_list_from_messages, todo_tool_definition, validate_todo_items, TodoItem, TodoStatus,
    TODO_TOOL_NAME,
};
pub use trajectory::{
    classify_edit_error, summarize_tool_args, summarize_tool_result, EditOutcomeStatus,
    TrajectoryConfig, TrajectoryRecorder, TrajectoryTurnMeta, DEFAULT_TRAJECTORY_RETENTION_DAYS,
    MAX_TRAJECTORY_RETENTION_DAYS, MIN_TRAJECTORY_RETENTION_DAYS, TRAJECTORY_CONFIG_SETTING_KEY,
    TRAJECTORY_SCHEMA_VERSION,
};
