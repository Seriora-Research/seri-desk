//! Agent loop, compaction, interrupt gate, subagents, plan mode, and scheduler for Seri.

pub mod compaction;
pub mod error;
pub mod events;
pub mod history;
pub mod prompt;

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
pub use prompt::{
    build_session_context_tier, build_stable_tier, build_system_prompt, build_volatile_tier,
    load_agents_md, PromptTiers,
};
