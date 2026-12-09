//! Agent loop, compaction, interrupt gate, subagents, plan mode, and scheduler for Seri.

pub mod compaction;
pub mod error;
pub mod events;
pub mod history;
pub mod interrupt;
pub mod loop_engine;
pub mod prompt;
pub mod todo;

pub use compaction::{
    compact_conversation, elide_oversized_strings, extract_file_lists, find_safe_eviction_boundary,
    pin_latest_user_task, CompactionHold, CompactionOutcome, CompactionSummary,
    ProviderSummaryGenerator, SummaryGenerator, SummaryReply, SummaryRequest,
    DEFAULT_PRESERVE_RECENT_TOKENS, HISTORICAL_SOURCE_RULE,
};
pub use error::CoreError;
pub use events::{DenialKind, DoneReason, TurnEvent};
pub use history::{
    close_unanswered_tool_calls, drop_incomplete_tool_calls, estimate_tokens,
    estimate_window_tokens, strip_unsupported_images, trim_oversized_messages, CompactCursor,
    ConversationArchive, COMPACT_HISTORY_PREFIX,
};
pub use interrupt::{
    InterruptGate, InterruptRequest, InterruptResponse, PermissionDecisionKind, PlanQuestionAnswer,
    PlanQuestionPrompt, PlanReviewAction,
};
pub use loop_engine::{
    run_turn, run_turn_with_guard, MaxDuration, ModelStreamer, NoopToolExecutor,
    ProviderChunkStream, ProviderModelStreamer, SessionTurnGuard, SessionTurnRegistry,
    StreamFuture, ToolCallContext, ToolExecutionOutcome, ToolExecutor, TurnConfig, TurnContext,
    TurnOutcome, DEFAULT_COMPACTION_THRESHOLD, DEFAULT_CONTEXT_WINDOW,
    DEFAULT_MAX_CONSECUTIVE_DENIALS, DEFAULT_MAX_ITERATIONS, MAX_DURATION_MAX_SECS,
    MAX_DURATION_MIN_SECS,
};
pub use prompt::{
    build_session_context_tier, build_stable_tier, build_system_prompt, build_volatile_tier,
    load_agents_md, PromptTiers,
};
pub use todo::{
    execute_todo_tool, format_open_todo_lines, format_todo_lines, format_todo_tool_output,
    todo_list_from_messages, todo_tool_definition, validate_todo_items, TodoItem, TodoStatus,
    TODO_TOOL_NAME,
};
