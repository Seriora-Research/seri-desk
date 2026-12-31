use std::path::PathBuf;

pub mod containment;
pub mod fs_boundary;
pub mod shell_analyzer;

pub use containment::{
    is_mcp_tool_name, is_web_tool_name, screen_containment, ContainmentClass, ContainmentHit,
    CONTAINMENT_SCAN_LIMIT,
};
pub use fs_boundary::{
    canonicalize_against_root, canonicalize_entry_against_root, folds_case, is_entry_inside_roots,
    is_inside_roots, is_reparse_link, match_path_denial, normalize_lexical, path_is_contained,
    paths_equal, resolve_against_root, walk_symlink_dual, windows_short_path, DualPathForms,
    MAX_SYMLINK_HOPS,
};
pub use shell_analyzer::{
    analyze_shell_command, analyze_shell_command_in_dir, catastrophic_deny_reason,
    follow_up_blocked, mask_heredoc_bodies, trees_overlap, CatastrophicClass, CatastrophicHit,
    DestructiveKind, ShellAnalysis,
};

pub fn general_workspace_fallback_dir() -> Option<PathBuf> {
    #[cfg(windows)]
    let candidate = std::env::var_os("USERPROFILE").or_else(|| std::env::var_os("HOME"));
    #[cfg(not(windows))]
    let candidate = std::env::var_os("HOME");
    candidate.map(PathBuf::from).filter(|p| p.is_dir())
}
