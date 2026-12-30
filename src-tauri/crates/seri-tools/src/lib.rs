//! Permission gate, safety rails, workspace tools, and BLAKE3 checkpoints for Seri.

pub mod browser;
pub mod checkpoint;
pub mod diff;
pub mod eol;
pub mod error;
pub mod gate;
pub mod lsp;
pub mod overlay;
pub mod policy;
pub mod safety;
pub mod suite;
pub mod tools;
pub mod truncate;
pub mod worktree;

pub use browser::{
    build_ax_snapshot, detect_chromium_browser, install_hint_for_platform, is_localhost_url,
    is_sensitive_auth_or_payment_url, validate_browser_url, ActiveBrowserSessionView,
    BrowserActionCallback, BrowserActionEvent, BrowserConfig, BrowserInputEvent, BrowserKind,
    BrowserManager, BrowserNavDirection, BrowserPageSummary, BrowserProfileMode,
    BrowserRuntimeStatus, BrowserScreencastFrame, BrowserScreenshot, BrowserScrollResult,
    BrowserSnapshot, BrowserUrlCallback, BrowserViewportState, CdpClient, CdpScreencastFrame,
    ScrollDirection, DEFAULT_AX_SNAPSHOT_MAX_CHARS, DEFAULT_CDP_REQUEST_TIMEOUT,
    DEFAULT_VIEWPORT_HEIGHT, DEFAULT_VIEWPORT_WIDTH, MAX_CONCURRENT_BROWSER_SESSIONS,
};
pub use checkpoint::{
    normalize_checkpoint_path, CheckpointStore, CheckpointWarningCallback, DEFAULT_KEEP_SESSIONS,
    MAX_SHELL_SNAPSHOT_FILES, MAX_SHELL_SNAPSHOT_FILE_BYTES,
};
pub use diff::{
    compute_file_diff, parse_unified_file_diff, DiffHunk, DiffLine, DiffLineKind, FileDiff,
    DEFAULT_DIFF_CONTEXT_LINES,
};
pub use eol::{EolCache, EolKind};
pub use error::ToolError;
pub use gate::{
    evaluate_connector_tool_call, evaluate_tool_call, GateContext, GateVerdict, OutsideConsent,
    PreToolUseDecision, PreToolUseHook, TurnOrigin,
};
pub use lsp::{
    file_uri_to_path, format_diagnostics_block, normalize_uri_key, path_to_file_uri,
    read_lsp_frame, resolve_binary_for_language, LspClient, LspConfig, LspDiagnostic, LspLanguage,
    LspLocation, LspManager, LspServerStatusView, LspSeverity, LspStatusOverview,
    DEFAULT_LSP_REQUEST_TIMEOUT, DEFAULT_POST_EDIT_DIAGNOSTIC_WAIT_MS, MAX_DIAGNOSTICS_PER_FILE,
};
pub use overlay::{
    capture_directory_changes_into_overlay, sync_workspace_into_slot, VerifySlot,
    VerifySlotOutcome, WorkspaceOverlay,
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
pub use suite::{
    builtin_tool_definitions, builtin_tool_definitions_for_session, BeforeMutationFuture,
    BeforeMutationHook, BrowserScreenshotSaver, BrowserStateCallback, BrowserTextSanitizer,
    FileDiffCallback, InterruptEventCallback, InterruptLifecycleEvent, MutationTarget,
    PolicyLoaderCallback, PolicyUpdatedCallback, PostToolHook, PostToolHookFuture, PostWriteFuture,
    PostWriteHook, PreToolHook, PreToolHookDecision, PreToolHookFuture, TextArtifactReader,
    TextArtifactSaver, ToolSuite, TOOL_OFFLOAD_PREVIEW_UTF16, TOOL_OFFLOAD_THRESHOLD_UTF16,
};
pub use tools::background::{
    BackgroundProcessLogsView, BackgroundProcessManager, BackgroundProcessStatus,
    BackgroundProcessSummary, BackgroundStartRequest, MAX_CONCURRENT_BG_PROCESSES,
};
pub use tools::terminal::{
    command_fetches_untrusted_remote, format_terminal_output_envelope,
    is_class_r_interactive_process, is_shell_process_name, map_allowed_special_key,
    terminal_meta_to_bg_summary, terminal_tool_definitions, validate_interactive_input_text,
    RollingInputAccumulator, TerminalToolConfig, VerifyTerminalGuard,
};
pub use tools::{
    apply_edit_str, build_web_http_client, describe_near_miss, edit_file, glob_files, grep_files,
    html_to_readable_text, is_blocked_ip, is_windows_reserved_device_name, parse_brave_json,
    parse_duckduckgo_html, parse_searxng_json, parse_tavily_json, read_file, run_shell, web_fetch,
    web_search, write_file, EditFileOutput, GlobOutput, GrepContentMatch, GrepMode, GrepOptions,
    GrepOutput, ReadFileOutput, ShellOptions, ShellOutput, WebFetchOutput, WebSearchConfig,
    WebSearchProvider, WebSearchResult, WriteFileOutput, DEFAULT_SHELL_TIMEOUT_SECS,
    DISPROPORTIONATE_MATCH_RATIO, LARGE_TEXT_FILE_BYTES, MAX_FILE_RESULTS, MAX_MATCHES,
    MAX_SHELL_TIMEOUT_SECS,
};
pub use truncate::{
    cap_from_bounded_windows, cap_head_tail, cap_tool_result, omission_marker, utf16_len,
    BoundedHeadTailSink, DEFAULT_MAX_TOOL_RESULT_UTF16,
};
pub use worktree::{
    apply_worktree_to_base, create_session_worktree, discard_session_worktree,
    inspect_worktree_status, prune_orphan_worktrees, resolve_git_toplevel, scan_orphan_worktrees,
    session_worktree_branch, session_worktree_dir, CreatedWorktree, OrphanWorktreeEntry,
    WorktreeApplyOutcome, WorktreeFileChange, WorktreeStatusView, WORKTREE_BRANCH_PREFIX,
};
