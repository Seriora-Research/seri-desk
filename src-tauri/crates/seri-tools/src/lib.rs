//! Permission gate, safety rails, workspace tools, and BLAKE3 checkpoints for Seri.

pub mod error;
pub mod policy;
pub mod safety;

pub use error::ToolError;
pub use policy::{
    can_grant_project_tool, is_shell_tool, match_shell_prefix, parse_deny_rule,
    suggest_shell_prefix, CategoryAction, ParsedDenyRule, PermissionCategory, PermissionMode,
    PermissionPolicy,
};
pub use safety::{
    canonicalize_against_root, canonicalize_entry_against_root, folds_case, is_entry_inside_roots,
    is_inside_roots, match_path_denial, normalize_lexical, resolve_against_root, walk_symlink_dual,
    windows_short_path, DualPathForms, MAX_SYMLINK_HOPS,
};
