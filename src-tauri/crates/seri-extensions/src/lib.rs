//! Plugins, MCP clients, skills, rules, memory, and hooks for Seri.

pub mod archivist;
pub mod error;
pub(crate) mod frontmatter;
pub mod injection_scan;
pub mod mcp;
pub mod memory;
pub mod review;
pub mod rules;
pub mod skills;

pub use archivist::{
    memory_write_tool_definition, run_archivist_pass, should_trigger_archivist,
    skill_write_tool_definition, truncate_transcript, ArchivistConfig, ArchivistModelContext,
    ArchivistRunReport, ArchivistStagedItem, ArchivistToolExecutor, ArchivistTrigger,
    ARCHIVIST_NEAR_COMPACTION_FRACTION, ARCHIVIST_SYSTEM_PROMPT, DEFAULT_ARCHIVIST_MAX_ITERATIONS,
    DEFAULT_ARCHIVIST_TOOL_THRESHOLD, MAX_ARCHIVIST_TRANSCRIPT_CHARS, MEMORY_WRITE_TOOL_NAME,
    SKILL_WRITE_TOOL_NAME,
};
pub use error::ExtensionError;
pub use injection_scan::{scan_for_injection, InjectionCategory, InjectionHit};
pub use memory::{
    compute_operation, format_archivist_memory, format_memory_tier, LoadedMemories, MemoryDocument,
    MemoryEntry, MemoryOperation, MemoryScope, MemoryStore, GLOBAL_MEMORY_CAP, PROJECT_MEMORY_CAP,
    USER_MEMORY_CAP,
};
pub use review::{
    approve_proposal, hash_file_on_disk, list_pending_views, normalize_lf, read_file_normalized,
    reject_proposal, sha256_hex, ReviewInbox, ReviewProposalView,
};
pub use rules::{
    discover_rules, normalize_posix_relative_path, parse_rule_mdc, render_always_rules_tier,
    RuleDiscoveryResult, RuleEntry, RuleInjector, RuleTrigger, RULE_MARKER_OPEN,
};
pub use skills::{
    discover_skills, format_skill_markdown, is_reserved_skill_name, is_valid_skill_name,
    model_invocable_skills, parse_skill_markdown, render_skill_invocation, render_skills_tier,
    skill_tool_definition, stage_skill_proposal, substitute_skill_args, SkillDiscoveryResult,
    SkillEntry, MAX_SKILL_BODY_CHARS, MAX_SKILL_DESCRIPTION_CHARS, SKILL_FILENAME, SKILL_TOOL_NAME,
};
