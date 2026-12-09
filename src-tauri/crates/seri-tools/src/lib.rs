//! Permission gate, safety rails, workspace tools, and BLAKE3 checkpoints for Seri.

pub mod error;
pub mod gate;
pub mod policy;
pub mod safety;

pub use error::ToolError;
pub use gate::{
    evaluate_tool_call, GateContext, GateVerdict, OutsideConsent, PreToolUseDecision,
    PreToolUseHook,
};
pub use policy::{
    can_grant_project_tool, is_shell_tool, match_shell_prefix, parse_deny_rule,
    suggest_shell_prefix, CategoryAction, ParsedDenyRule, PermissionCategory, PermissionMode,
    PermissionPolicy,
};
pub use safety::{
    analyze_shell_command, canonicalize_against_root, canonicalize_entry_against_root,
    catastrophic_deny_reason, folds_case, follow_up_blocked, is_entry_inside_roots,
    is_inside_roots, is_mcp_tool_name, is_web_tool_name, mask_heredoc_bodies, match_path_denial,
    normalize_lexical, path_is_contained, paths_equal, resolve_against_root, screen_containment,
    trees_overlap, walk_symlink_dual, windows_short_path, CatastrophicClass, CatastrophicHit,
    ContainmentClass, ContainmentHit, DestructiveKind, DualPathForms, ShellAnalysis,
    CONTAINMENT_SCAN_LIMIT, MAX_SYMLINK_HOPS,
};
