//! Agent loop, compaction, interrupt gate, subagents, plan mode, and scheduler for Seri.

pub mod error;
pub mod events;
pub mod history;

pub use error::CoreError;
pub use events::{DenialKind, DoneReason, TurnEvent};
pub use history::{
    close_unanswered_tool_calls, drop_incomplete_tool_calls, estimate_tokens,
    estimate_window_tokens, strip_unsupported_images, trim_oversized_messages, CompactCursor,
    ConversationArchive, COMPACT_HISTORY_PREFIX,
};
