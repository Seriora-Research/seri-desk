//! Permission gate, safety rails, workspace tools, and BLAKE3 checkpoints for Seri.

pub mod error;
pub mod policy;

pub use error::ToolError;
pub use policy::{
    can_grant_project_tool, is_shell_tool, match_shell_prefix, parse_deny_rule,
    suggest_shell_prefix, CategoryAction, ParsedDenyRule, PermissionCategory, PermissionMode,
    PermissionPolicy,
};
