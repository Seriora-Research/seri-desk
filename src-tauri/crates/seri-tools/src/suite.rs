use std::borrow::Cow;
use std::future::Future;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, RwLock};
use std::time::Duration;

use base64::Engine as _;
use reqwest::Client;
use serde_json::{json, Value};
use seri_core::{
    detect_browser_captcha_or_bot_wall, is_powershell_syntax_or_posix_error,
    is_web_fetch_blocked_output, BrowserHandoffAction, BrowserHandoffReason, CoreError, DenialKind,
    DoneReason, InterruptGate, InterruptRequest, InterruptResponse, PermissionDecisionKind,
    TerminalHandoffAction, TerminalHandoffReason, ToolCallContext, ToolExecutionOutcome,
    ToolExecutor, ToolImageAttachment,
};
use seri_providers::ToolDefinition;
use seri_terminal::detector::looks_like_secret_prompt;
use seri_terminal::{
    CreateTerminalRequest, TerminalActivityState, TerminalKind, TerminalManager,
    TerminalReadRequest, TerminalReadView, TerminalScope, TerminalSignal, TerminalSize,
    TerminalWaitRequest, TerminalWaitTrigger,
};
use tokio::sync::Mutex;
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

use crate::browser::{is_sensitive_auth_or_payment_url, BrowserManager, ScrollDirection};
use crate::checkpoint::CheckpointStore;
use crate::diff::{compute_file_diff, FileDiff, DEFAULT_DIFF_CONTEXT_LINES};
use crate::eol::{EolCache, EolKind};
use crate::error::ToolError;
use crate::gate::{
    evaluate_connector_tool_call, evaluate_tool_call, GateContext, GateVerdict, PreToolUseHook,
    TurnOrigin,
};
use crate::lsp::{
    format_diagnostics_block, LspLocation, LspManager, DEFAULT_POST_EDIT_DIAGNOSTIC_WAIT_MS,
    MAX_DIAGNOSTICS_PER_FILE,
};
use crate::overlay::WorkspaceOverlay;
use crate::policy::PermissionPolicy;
use crate::safety::{
    analyze_shell_command_in_dir, catastrophic_deny_reason, general_workspace_fallback_dir,
    is_inside_roots, normalize_lexical, resolve_against_root, screen_containment,
};
use crate::tools::background::{
    BackgroundProcessManager, BackgroundStartRequest, DEFAULT_BG_WAIT_SECS, MAX_BG_WAIT_SECS,
};
use crate::tools::terminal::{
    command_fetches_untrusted_remote, format_terminal_output_envelope,
    is_class_r_interactive_process, is_shell_process_name, map_allowed_special_key, parse_json_u16,
    parse_json_u32, parse_terminal_tool_dir, terminal_meta_to_bg_summary,
    terminal_tool_definitions, validate_interactive_input_text, RollingInputAccumulator,
    TerminalToolConfig,
};
use crate::tools::{
    apply_edit_str_with_options, build_web_http_client, edit_file_with_options, glob_files,
    grep_files, is_windows_reserved_device_name, read_file, run_shell, web_fetch, web_search,
    write_file, GrepMode, GrepOptions, GrepOutput, ReadFileOutput, ShellOptions, WebSearchConfig,
    MAX_FILE_RESULTS, MAX_MATCHES,
};
use crate::truncate::{cap_head_tail, cap_tool_result, utf16_len};

const PREVIEW_MAX_CHARS: usize = 240;
const MAX_LSP_REFERENCES: usize = 50;
pub const TOOL_OFFLOAD_THRESHOLD_UTF16: usize = 8_000;
pub const BROWSER_TOOL_OFFLOAD_THRESHOLD_UTF16: usize = 16_000;
pub const TOOL_OFFLOAD_PREVIEW_UTF16: usize = 3_000;
const READ_ARTIFACT_DEFAULT_LINES: usize = 120;
const READ_ARTIFACT_MAX_LINES: usize = 400;
const READ_ARTIFACT_MAX_QUERY_MATCHES: usize = 80;
const READ_ARTIFACT_MAX_OUTPUT_UTF16: usize = 6_000;
const LSP_TOOL_DIAGNOSTICS_WAIT: Duration =
    Duration::from_millis(DEFAULT_POST_EDIT_DIAGNOSTIC_WAIT_MS * 2);

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MutationTarget {
    File {
        path: PathBuf,
    },
    Shell {
        command: String,
        working_dir: PathBuf,
        workspace_roots: Vec<PathBuf>,
    },
}

pub type BeforeMutationFuture<'a> =
    Pin<Box<dyn Future<Output = Result<(), ToolError>> + Send + 'a>>;

pub trait BeforeMutationHook: Send + Sync {
    fn before_mutation<'a>(
        &'a self,
        ctx: &'a ToolCallContext,
        tool_name: &'a str,
        target: MutationTarget,
    ) -> BeforeMutationFuture<'a>;
}

pub type PostWriteFuture<'a> = Pin<Box<dyn Future<Output = Result<(), ToolError>> + Send + 'a>>;

pub trait PostWriteHook: Send + Sync {
    fn after_write<'a>(
        &'a self,
        ctx: &'a ToolCallContext,
        tool_name: &'a str,
        path: &'a Path,
        bytes: &'a [u8],
    ) -> PostWriteFuture<'a>;
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PreToolHookDecision {
    Allow,
    Veto {
        reason: String,
        hook_script: Option<String>,
    },
}

pub type PreToolHookFuture<'a> = Pin<Box<dyn Future<Output = PreToolHookDecision> + Send + 'a>>;

pub trait PreToolHook: Send + Sync {
    fn pre_tool<'a>(
        &'a self,
        ctx: &'a ToolCallContext,
        tool_name: &'a str,
        arguments: &'a Value,
        cancel: &'a CancellationToken,
    ) -> PreToolHookFuture<'a>;
}

pub type PostToolHookFuture<'a> = Pin<Box<dyn Future<Output = Vec<String>> + Send + 'a>>;

pub trait PostToolHook: Send + Sync {
    fn post_tool<'a>(
        &'a self,
        ctx: &'a ToolCallContext,
        tool_name: &'a str,
        arguments: &'a Value,
        result_text: &'a str,
        is_error: bool,
        cancel: &'a CancellationToken,
    ) -> PostToolHookFuture<'a>;
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InterruptLifecycleEvent {
    Requested(InterruptRequest),
    Resolved { interrupt_id: String },
}

pub type FileDiffCallback = Arc<dyn Fn(&ToolCallContext, &FileDiff) + Send + Sync>;
pub type InterruptEventCallback =
    Arc<dyn Fn(&ToolCallContext, InterruptLifecycleEvent) + Send + Sync>;
pub type PolicyUpdatedCallback = Arc<dyn Fn(&ToolCallContext, &PermissionPolicy) + Send + Sync>;
pub type PolicyLoaderCallback =
    Arc<dyn Fn(&ToolCallContext) -> Option<PermissionPolicy> + Send + Sync>;
pub type BrowserScreenshotSaver =
    Arc<dyn Fn(&ToolCallContext, &[u8]) -> Result<String, ToolError> + Send + Sync>;
pub type BrowserTextSanitizer = Arc<dyn Fn(&str) -> (String, Option<String>) + Send + Sync>;
pub type BrowserStateCallback = Arc<dyn Fn(&ToolCallContext, bool, Option<&str>) + Send + Sync>;
pub type TextArtifactSaver =
    Arc<dyn Fn(&ToolCallContext, &str) -> Result<String, ToolError> + Send + Sync>;
pub type TextArtifactReader =
    Arc<dyn Fn(&ToolCallContext, &str) -> Result<String, ToolError> + Send + Sync>;
pub type KnownSecretLiteralsLoader = Arc<dyn Fn() -> Vec<String> + Send + Sync>;

pub struct ToolSuite {
    gate_context: Arc<Mutex<GateContext>>,
    has_workspace_roots: bool,
    interrupt_gate: InterruptGate,
    eol_cache: Arc<EolCache>,
    http_client: Client,
    web_search_config: Arc<RwLock<WebSearchConfig>>,
    lsp_manager: Option<Arc<LspManager>>,
    browser_manager: Option<Arc<BrowserManager>>,
    background_processes: Option<Arc<BackgroundProcessManager>>,
    terminal_manager: Option<Arc<TerminalManager>>,
    terminal_config: Arc<RwLock<TerminalToolConfig>>,
    terminal_input_acc: Arc<RollingInputAccumulator>,
    known_secret_literals_loader: Option<KnownSecretLiteralsLoader>,
    subagent_run_id: Option<String>,
    steering_wake: Option<Arc<tokio::sync::Notify>>,
    session_id: Option<String>,
    browser_screenshot_saver: Option<BrowserScreenshotSaver>,
    browser_text_sanitizer: Option<BrowserTextSanitizer>,
    on_browser_changed: Option<BrowserStateCallback>,
    text_artifact_saver: Option<TextArtifactSaver>,
    text_artifact_reader: Option<TextArtifactReader>,
    offloaded_artifact_count: AtomicU64,
    pre_tool_use: Option<Arc<dyn PreToolUseHook>>,
    pre_tool_hook: Option<Arc<dyn PreToolHook>>,
    post_tool_hook: Option<Arc<dyn PostToolHook>>,
    before_mutation: Option<Arc<dyn BeforeMutationHook>>,
    post_write: Option<Arc<dyn PostWriteHook>>,
    on_file_diff: Option<FileDiffCallback>,
    on_interrupt: Option<InterruptEventCallback>,
    policy_loader: Option<PolicyLoaderCallback>,
    on_policy_updated: Option<PolicyUpdatedCallback>,
    workspace_overlay: Option<Arc<WorkspaceOverlay>>,
    headless_deny_approvals: bool,
}

impl ToolSuite {
    pub fn new(
        workspace_roots: Vec<PathBuf>,
        policy: PermissionPolicy,
        interrupt_gate: InterruptGate,
    ) -> Result<Self, ToolError> {
        let http_client = build_web_http_client()?;
        Ok(Self::new_with_http_client(
            workspace_roots,
            policy,
            interrupt_gate,
            http_client,
        ))
    }

    pub fn new_with_http_client(
        workspace_roots: Vec<PathBuf>,
        policy: PermissionPolicy,
        interrupt_gate: InterruptGate,
        http_client: Client,
    ) -> Self {
        let has_workspace_roots = !workspace_roots.is_empty();
        Self {
            gate_context: Arc::new(Mutex::new(GateContext::new(workspace_roots, policy))),
            has_workspace_roots,
            interrupt_gate,
            eol_cache: Arc::new(EolCache::new()),
            http_client,
            web_search_config: Arc::new(RwLock::new(WebSearchConfig::default())),
            lsp_manager: None,
            browser_manager: None,
            background_processes: None,
            terminal_manager: None,
            terminal_config: Arc::new(RwLock::new(TerminalToolConfig::default())),
            terminal_input_acc: Arc::new(RollingInputAccumulator::new()),
            known_secret_literals_loader: None,
            subagent_run_id: None,
            steering_wake: None,
            session_id: None,
            browser_screenshot_saver: None,
            browser_text_sanitizer: None,
            on_browser_changed: None,
            text_artifact_saver: None,
            text_artifact_reader: None,
            offloaded_artifact_count: AtomicU64::new(0),
            pre_tool_use: None,
            pre_tool_hook: None,
            post_tool_hook: None,
            before_mutation: None,
            post_write: None,
            on_file_diff: None,
            on_interrupt: None,
            policy_loader: None,
            on_policy_updated: None,
            workspace_overlay: None,
            headless_deny_approvals: false,
        }
    }

    pub fn with_headless_deny_approvals(mut self, enabled: bool) -> Self {
        self.headless_deny_approvals = enabled;
        self
    }

    pub fn with_workspace_overlay(mut self, overlay: Arc<WorkspaceOverlay>) -> Self {
        self.workspace_overlay = Some(overlay);
        self
    }

    pub fn with_lsp_manager(mut self, lsp_manager: Arc<LspManager>) -> Self {
        self.lsp_manager = Some(lsp_manager);
        self
    }

    pub fn with_browser_manager(mut self, browser_manager: Arc<BrowserManager>) -> Self {
        self.browser_manager = Some(browser_manager);
        self
    }

    pub fn with_background_processes(mut self, manager: Arc<BackgroundProcessManager>) -> Self {
        self.background_processes = Some(manager);
        self
    }

    pub fn with_terminal_manager(mut self, manager: Arc<TerminalManager>) -> Self {
        self.terminal_manager = Some(manager);
        self
    }

    pub fn with_terminal_config(self, config: TerminalToolConfig) -> Self {
        if let Ok(mut guard) = self.terminal_config.write() {
            *guard = config;
        }
        self
    }

    pub fn with_protected_system_roots(self, roots: Vec<PathBuf>) -> Self {
        if let Ok(mut guard) = self.gate_context.try_lock() {
            guard.protected_system_roots = roots;
        }
        self
    }

    pub fn with_known_secret_literals_loader(mut self, loader: KnownSecretLiteralsLoader) -> Self {
        self.known_secret_literals_loader = Some(loader);
        self
    }

    pub fn with_subagent_run_id(mut self, run_id: Option<String>) -> Self {
        self.subagent_run_id = run_id;
        self
    }

    pub fn with_steering_wake(mut self, wake: Arc<tokio::sync::Notify>) -> Self {
        self.steering_wake = Some(wake);
        self
    }

    pub fn with_session_id(mut self, session_id: impl Into<String>) -> Self {
        self.session_id = Some(session_id.into());
        self
    }

    pub fn with_browser_screenshot_saver(mut self, saver: BrowserScreenshotSaver) -> Self {
        self.browser_screenshot_saver = Some(saver);
        self
    }

    pub fn with_browser_text_sanitizer(mut self, sanitizer: BrowserTextSanitizer) -> Self {
        self.browser_text_sanitizer = Some(sanitizer);
        self
    }

    pub fn with_on_browser_changed(mut self, callback: BrowserStateCallback) -> Self {
        self.on_browser_changed = Some(callback);
        self
    }

    pub fn with_text_artifact_offloader(
        mut self,
        saver: TextArtifactSaver,
        reader: TextArtifactReader,
    ) -> Self {
        self.text_artifact_saver = Some(saver);
        self.text_artifact_reader = Some(reader);
        self
    }

    pub fn with_eol_cache(mut self, eol_cache: Arc<EolCache>) -> Self {
        self.eol_cache = eol_cache;
        self
    }

    pub fn with_http_client(mut self, http_client: Client) -> Self {
        self.http_client = http_client;
        self
    }

    pub fn with_web_search_config(mut self, config: WebSearchConfig) -> Self {
        self.web_search_config = Arc::new(RwLock::new(config));
        self
    }

    pub fn with_pre_tool_use(mut self, hook: Arc<dyn PreToolUseHook>) -> Self {
        self.pre_tool_use = Some(hook);
        self
    }

    pub fn with_pre_tool_hook(mut self, hook: Arc<dyn PreToolHook>) -> Self {
        self.pre_tool_hook = Some(hook);
        self
    }

    pub fn with_post_tool_hook(mut self, hook: Arc<dyn PostToolHook>) -> Self {
        self.post_tool_hook = Some(hook);
        self
    }

    pub fn with_before_mutation(mut self, hook: Arc<dyn BeforeMutationHook>) -> Self {
        self.before_mutation = Some(hook);
        self
    }

    pub fn with_post_write(mut self, hook: Arc<dyn PostWriteHook>) -> Self {
        self.post_write = Some(hook);
        self
    }

    pub fn with_checkpoint_store(mut self, store: Arc<CheckpointStore>) -> Self {
        self.before_mutation = Some(store.clone());
        self.post_write = Some(store);
        self
    }

    pub fn with_on_file_diff(mut self, callback: FileDiffCallback) -> Self {
        self.on_file_diff = Some(callback);
        self
    }

    pub fn with_on_interrupt(mut self, callback: InterruptEventCallback) -> Self {
        self.on_interrupt = Some(callback);
        self
    }

    pub fn with_policy_loader(mut self, callback: PolicyLoaderCallback) -> Self {
        self.policy_loader = Some(callback);
        self
    }

    pub fn with_on_policy_updated(mut self, callback: PolicyUpdatedCallback) -> Self {
        self.on_policy_updated = Some(callback);
        self
    }

    pub fn eol_cache(&self) -> &Arc<EolCache> {
        &self.eol_cache
    }

    pub async fn policy_snapshot(&self) -> PermissionPolicy {
        self.gate_context.lock().await.policy.clone()
    }

    pub async fn update_policy(&self, policy: PermissionPolicy) {
        self.gate_context.lock().await.policy = policy;
    }

    pub async fn set_turn_origin(&self, origin: TurnOrigin) {
        self.gate_context.lock().await.turn_origin = origin;
    }

    pub async fn mark_tainted_untrusted(&self) {
        self.gate_context.lock().await.mark_tainted_untrusted();
    }

    pub async fn is_tainted_untrusted(&self) -> bool {
        self.gate_context.lock().await.tainted_untrusted
    }

    pub async fn mark_private_data_read(&self) {
        self.gate_context.lock().await.mark_private_data_read();
    }

    pub async fn is_private_data_read(&self) -> bool {
        self.gate_context.lock().await.private_data_read
    }

    pub fn set_web_search_config(&self, config: WebSearchConfig) {
        let mut guard = self
            .web_search_config
            .write()
            .unwrap_or_else(|e| e.into_inner());
        *guard = config;
    }

    async fn check_permission(
        &self,
        name: &str,
        arguments: &Value,
        ctx: &ToolCallContext,
        cancel: &CancellationToken,
    ) -> Result<Vec<PathBuf>, ToolExecutionOutcome> {
        self.check_permission_with_key(name, name, arguments, ctx, cancel)
            .await
    }

    pub async fn run_pre_tool_hook(
        &self,
        ctx: &ToolCallContext,
        name: &str,
        arguments: &Value,
        cancel: &CancellationToken,
    ) -> Option<ToolExecutionOutcome> {
        let hook = self.pre_tool_hook.as_ref()?;
        if let PreToolHookDecision::Veto { reason, .. } =
            hook.pre_tool(ctx, name, arguments, cancel).await
        {
            return Some(ToolExecutionOutcome::Denied {
                kind: DenialKind::Hook,
                reason,
                is_destructive: false,
                withhold_arguments: false,
            });
        }
        None
    }

    pub async fn run_post_tool_hook(
        &self,
        name: &str,
        arguments: &Value,
        ctx: &ToolCallContext,
        cancel: &CancellationToken,
        outcome: ToolExecutionOutcome,
    ) -> ToolExecutionOutcome {
        self.apply_post_tool_hook(name, arguments, ctx, cancel, outcome)
            .await
    }

    pub async fn authorize_external_tool(
        &self,
        display_name: &str,
        grant_key: &str,
        arguments: &Value,
        ctx: &ToolCallContext,
        cancel: &CancellationToken,
    ) -> Result<(), ToolExecutionOutcome> {
        self.check_permission_inner(display_name, grant_key, None, arguments, ctx, cancel)
            .await
            .map(|_| ())
    }

    pub async fn authorize_connector_tool(
        &self,
        display_name: &str,
        grant_key: &str,
        read_only: bool,
        arguments: &Value,
        ctx: &ToolCallContext,
        cancel: &CancellationToken,
    ) -> Result<(), ToolExecutionOutcome> {
        self.check_permission_inner(
            display_name,
            grant_key,
            Some(read_only),
            arguments,
            ctx,
            cancel,
        )
        .await
        .map(|_| ())
    }

    async fn check_permission_with_key(
        &self,
        display_name: &str,
        grant_key: &str,
        arguments: &Value,
        ctx: &ToolCallContext,
        cancel: &CancellationToken,
    ) -> Result<Vec<PathBuf>, ToolExecutionOutcome> {
        self.check_permission_inner(display_name, grant_key, None, arguments, ctx, cancel)
            .await
    }

    async fn check_permission_inner(
        &self,
        display_name: &str,
        grant_key: &str,
        connector_read_only: Option<bool>,
        arguments: &Value,
        ctx: &ToolCallContext,
        cancel: &CancellationToken,
    ) -> Result<Vec<PathBuf>, ToolExecutionOutcome> {
        let mut gate_ctx = self.gate_context.lock().await;
        if let Some(loader) = &self.policy_loader {
            if let Some(fresh) = loader(ctx) {
                gate_ctx.policy = fresh;
            }
        }
        if !ctx.workspace_roots.is_empty() {
            gate_ctx.workspace_roots = ctx.workspace_roots.clone();
        }
        let active_roots = gate_ctx.workspace_roots.clone();

        let verdict = match connector_read_only {
            Some(read_only) => evaluate_connector_tool_call(
                &gate_ctx,
                grant_key,
                read_only,
                arguments,
                self.pre_tool_use.as_deref(),
            ),
            None => evaluate_tool_call(
                &gate_ctx,
                grant_key,
                arguments,
                self.pre_tool_use.as_deref(),
            ),
        };

        match verdict {
            GateVerdict::Allow => Ok(active_roots),
            GateVerdict::Deny {
                kind,
                reason,
                stop_turn,
            } => Err(ToolExecutionOutcome::Denied {
                kind,
                reason,
                is_destructive: matches!(stop_turn, Some(DoneReason::DestructiveDenied)),
                withhold_arguments: matches!(
                    kind,
                    DenialKind::Blocked | DenialKind::Containment | DenialKind::Declined
                ),
            }),
            GateVerdict::NeedsApproval {
                category,
                summary,
                allow_project_grant,
                suggested_shell_prefix,
            } => {
                if self.headless_deny_approvals
                    || (gate_ctx.turn_origin.is_scheduled() && self.on_interrupt.is_none())
                {
                    return Err(ToolExecutionOutcome::Denied {
                        kind: DenialKind::Blocked,
                        reason: format!(
                            "Approval required for \"{}\" ({summary}), but unattended runs cannot prompt interactively.",
                            category.as_str()
                        ),
                        is_destructive: false,
                        withhold_arguments: true,
                    });
                }
                let interrupt_id = Uuid::new_v4().to_string();
                let request = InterruptRequest::PermissionApproval {
                    interrupt_id: interrupt_id.clone(),
                    call_id: ctx.tool_call_id.clone(),
                    tool_name: display_name.to_string(),
                    category: category.as_str().to_string(),
                    summary,
                    detail: format_approval_detail(display_name, arguments),
                    allow_project_grant,
                    suggested_shell_prefix: suggested_shell_prefix.clone(),
                };

                if let Some(cb) = &self.on_interrupt {
                    cb(ctx, InterruptLifecycleEvent::Requested(request.clone()));
                }

                let response = self
                    .interrupt_gate
                    .request(&ctx.session_id, request, cancel)
                    .await;

                let emit_resolved = || {
                    if let Some(cb) = &self.on_interrupt {
                        cb(
                            ctx,
                            InterruptLifecycleEvent::Resolved {
                                interrupt_id: interrupt_id.clone(),
                            },
                        );
                    }
                };

                let result = match response {
                    Err(CoreError::Cancelled) => Err(ToolExecutionOutcome::Error {
                        message: "Tool execution cancelled while awaiting permission approval."
                            .to_string(),
                    }),
                    Err(err) => Err(ToolExecutionOutcome::Error {
                        message: format!("Permission prompt failed: {err}"),
                    }),
                    Ok(InterruptResponse::PermissionDecision {
                        decision,
                        note,
                        granted_prefix,
                    }) => match decision {
                        PermissionDecisionKind::Deny => {
                            let stop_turn =
                                gate_ctx.record_human_denial(grant_key, arguments, category);
                            let reason =
                                match note.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
                                    Some(user_note) => {
                                        format!("User denied \"{display_name}\": {user_note}")
                                    }
                                    None => format!("User denied \"{display_name}\"."),
                                };
                            Err(ToolExecutionOutcome::Denied {
                                kind: DenialKind::Declined,
                                reason,
                                is_destructive: matches!(
                                    stop_turn,
                                    Some(DoneReason::DestructiveDenied)
                                ),
                                withhold_arguments: true,
                            })
                        }
                        PermissionDecisionKind::AllowOnce
                        | PermissionDecisionKind::AllowProject
                        | PermissionDecisionKind::AllowPrefix => {
                            if let Some(loader) = &self.policy_loader {
                                if let Some(fresh) = loader(ctx) {
                                    gate_ctx.policy = fresh;
                                }
                            }
                            let effective_prefix = granted_prefix
                                .as_deref()
                                .or(suggested_shell_prefix.as_deref());
                            if let Err(err) = gate_ctx.record_human_approval(
                                grant_key,
                                category,
                                decision,
                                effective_prefix,
                            ) {
                                Err(ToolExecutionOutcome::Denied {
                                    kind: DenialKind::Blocked,
                                    reason: err.to_string(),
                                    is_destructive: false,
                                    withhold_arguments: true,
                                })
                            } else {
                                if matches!(
                                    decision,
                                    PermissionDecisionKind::AllowProject
                                        | PermissionDecisionKind::AllowPrefix
                                ) {
                                    if let Some(cb) = &self.on_policy_updated {
                                        cb(ctx, &gate_ctx.policy);
                                    }
                                }
                                Ok(active_roots)
                            }
                        }
                    },
                    Ok(_) => Err(ToolExecutionOutcome::Error {
                        message: "Unexpected interrupt response variant for permission approval."
                            .to_string(),
                    }),
                };
                emit_resolved();
                result
            }
        }
    }

    async fn run_before_mutation(
        &self,
        ctx: &ToolCallContext,
        tool_name: &str,
        target: MutationTarget,
    ) -> Result<(), ToolExecutionOutcome> {
        if let Some(hook) = &self.before_mutation {
            hook.before_mutation(ctx, tool_name, target)
                .await
                .map_err(|err| ToolExecutionOutcome::Error {
                    message: format!("Before-mutation hook failed: {err}"),
                })?;
        }
        Ok(())
    }

    async fn run_post_write(
        &self,
        ctx: &ToolCallContext,
        tool_name: &str,
        path: &Path,
        bytes: &[u8],
    ) {
        if let Some(hook) = &self.post_write {
            // Missing a write-ledger entry is fail-safe: future restores preserve the file.
            let _ = hook.after_write(ctx, tool_name, path, bytes).await;
        }
    }

    async fn execute_inner(
        &self,
        name: &str,
        arguments: &Value,
        ctx: ToolCallContext,
        cancel: CancellationToken,
    ) -> ToolExecutionOutcome {
        if cancel.is_cancelled() {
            return ToolExecutionOutcome::Error {
                message: "Tool execution cancelled.".to_string(),
            };
        }

        if !is_builtin_tool_name(name) {
            return ToolExecutionOutcome::Error {
                message: format!("Unknown tool \"{name}\": no matching tool definition."),
            };
        }

        let normalized_args = normalize_tool_arguments(name, arguments);
        let arguments = normalized_args.as_ref();

        if let Some(hook) = &self.pre_tool_hook {
            if let PreToolHookDecision::Veto { reason, .. } =
                hook.pre_tool(&ctx, name, arguments, &cancel).await
            {
                return ToolExecutionOutcome::Denied {
                    kind: DenialKind::Hook,
                    reason,
                    is_destructive: false,
                    withhold_arguments: false,
                };
            }
        }

        if cancel.is_cancelled() {
            return ToolExecutionOutcome::Error {
                message: "Tool execution cancelled.".to_string(),
            };
        }

        if name == "browser_request_human" {
            let outcome = self
                .exec_browser_request_human(arguments, &ctx, &cancel)
                .await;
            return self
                .apply_post_tool_hook(name, arguments, &ctx, &cancel, outcome)
                .await;
        }

        if name == "terminal_request_human" {
            let outcome = self
                .exec_terminal_request_human(arguments, &ctx, &cancel)
                .await;
            return self
                .apply_post_tool_hook(name, arguments, &ctx, &cancel, outcome)
                .await;
        }

        let roots = match self.check_permission(name, arguments, &ctx, &cancel).await {
            Ok(roots) => roots,
            Err(outcome) => return outcome,
        };

        if cancel.is_cancelled() {
            return ToolExecutionOutcome::Error {
                message: "Tool execution cancelled.".to_string(),
            };
        }

        let outcome = match name {
            "read_file" => self.exec_read_file(arguments, &roots).await,
            "read_artifact" => self.exec_read_artifact(arguments, &ctx).await,
            "edit" => self.exec_edit(arguments, &roots, &ctx, &cancel).await,
            "write_file" => self.exec_write_file(arguments, &roots, &ctx, &cancel).await,
            "glob" => self.exec_glob(arguments, &roots, cancel.clone()).await,
            "grep" => self.exec_grep(arguments, &roots, cancel.clone()).await,
            "lsp" => self.exec_lsp(arguments, &roots, &cancel).await,
            "lsp_diagnostics" => self.exec_lsp_diagnostics(arguments, &roots, &cancel).await,
            "lsp_definition" => self.exec_lsp_definition(arguments, &roots).await,
            "lsp_references" => self.exec_lsp_references(arguments, &roots).await,
            "lsp_hover" => self.exec_lsp_hover(arguments, &roots).await,
            "shell" => {
                self.exec_shell(arguments, &roots, &ctx, cancel.clone())
                    .await
            }
            "bg_start" => {
                self.exec_bg_start(arguments, &roots, &ctx, cancel.clone())
                    .await
            }
            "bg_status" => self.exec_bg_status(arguments, &ctx).await,
            "bg_wait" => self.exec_bg_wait(arguments, &ctx, cancel.clone()).await,
            "bg_stop" => self.exec_bg_stop(arguments).await,
            "terminal_open" => {
                self.exec_terminal_open(arguments, &roots, &ctx, cancel.clone())
                    .await
            }
            "terminal_exec" => {
                self.exec_terminal_exec(arguments, &roots, &ctx, cancel.clone())
                    .await
            }
            "terminal_send_input" => {
                self.exec_terminal_send_input(arguments, &roots, &ctx, &cancel)
                    .await
            }
            "terminal_read" => self.exec_terminal_read(arguments, &ctx).await,
            "terminal_wait" => {
                self.exec_terminal_wait(arguments, &ctx, cancel.clone())
                    .await
            }
            "terminal_signal" => self.exec_terminal_signal(arguments, &ctx).await,
            "terminal_list" => self.exec_terminal_list(&ctx).await,
            "web_fetch" => self.exec_web_fetch(arguments, cancel.clone()).await,
            "web_search" => self.exec_web_search(arguments, cancel.clone()).await,
            "browser_open" => self.exec_browser_open(arguments, &ctx, &cancel).await,
            "browser_snapshot" => self.exec_browser_snapshot(&ctx).await,
            "browser_click" => self.exec_browser_click(arguments, &ctx, &cancel).await,
            "browser_click_point" => {
                self.exec_browser_click_point(arguments, &ctx, &cancel)
                    .await
            }
            "browser_type" => self.exec_browser_type(arguments, &ctx, &cancel).await,
            "browser_press_key" => self.exec_browser_press_key(arguments, &ctx, &cancel).await,
            "browser_select" => self.exec_browser_select(arguments, &ctx, &cancel).await,
            "browser_wait" => self.exec_browser_wait(arguments, &ctx, &cancel).await,
            "browser_scroll" => self.exec_browser_scroll(arguments, &ctx).await,
            "browser_screenshot" => self.exec_browser_screenshot(&ctx).await,
            "browser_close" => self.exec_browser_close(&ctx).await,
            _ => ToolExecutionOutcome::Error {
                message: format!("Unknown tool \"{name}\": no matching tool definition."),
            },
        };

        let is_success = matches!(
            &outcome,
            ToolExecutionOutcome::Ok { .. } | ToolExecutionOutcome::OkWithImages { .. }
        );
        if is_success
            && matches!(
                name,
                "read_file"
                    | "read_artifact"
                    | "glob"
                    | "grep"
                    | "lsp"
                    | "lsp_diagnostics"
                    | "lsp_definition"
                    | "lsp_references"
                    | "lsp_hover"
            )
        {
            self.mark_private_data_read().await;
        }

        let should_taint = match &outcome {
            ToolExecutionOutcome::Ok { output, .. } => {
                name == "web_fetch"
                    || name == "web_search"
                    || ((name.starts_with("browser_") || name.starts_with("terminal_"))
                        && output.contains("[security notice:"))
                    || (matches!(name, "terminal_exec" | "terminal_open" | "shell")
                        && str_arg(arguments, "command")
                            .is_some_and(command_fetches_untrusted_remote))
            }
            ToolExecutionOutcome::OkWithImages { output, .. } => {
                name.starts_with("browser_") && output.contains("[security notice:")
            }
            _ => false,
        };
        if should_taint {
            self.mark_tainted_untrusted().await;
        }

        let outcome = self.maybe_offload_tool_output(name, &ctx, outcome);

        self.apply_post_tool_hook(name, arguments, &ctx, &cancel, outcome)
            .await
    }

    fn maybe_offload_tool_output(
        &self,
        tool_name: &str,
        ctx: &ToolCallContext,
        outcome: ToolExecutionOutcome,
    ) -> ToolExecutionOutcome {
        if matches!(tool_name, "read_file" | "read_artifact") {
            return outcome;
        }
        let Some(saver) = &self.text_artifact_saver else {
            return outcome;
        };

        let threshold = if tool_name.starts_with("browser_") {
            BROWSER_TOOL_OFFLOAD_THRESHOLD_UTF16
        } else {
            TOOL_OFFLOAD_THRESHOLD_UTF16
        };
        let offload_text = |text: String| -> String {
            if utf16_len(&text) <= threshold {
                return text;
            }
            let Ok(artifact_id) = saver(ctx, &text) else {
                return text;
            };
            self.offloaded_artifact_count.fetch_add(1, Ordering::AcqRel);
            let line_count = text.lines().count();
            let byte_len = text.len();
            let preview = cap_head_tail(&text, TOOL_OFFLOAD_PREVIEW_UTF16);
            format!(
                "{preview}\n\n[Full output offloaded to artifact \"{artifact_id}\" ({line_count} lines, {byte_len} bytes). Call read_artifact(artifact_id=\"{artifact_id}\", offset_line=1, limit_lines=120) or query=\"...\" to inspect specific sections.]"
            )
        };

        match outcome {
            ToolExecutionOutcome::Ok {
                output_preview,
                output,
            } => ToolExecutionOutcome::Ok {
                output_preview,
                output: offload_text(output),
            },
            ToolExecutionOutcome::OkWithImages {
                output_preview,
                output,
                images,
            } => ToolExecutionOutcome::OkWithImages {
                output_preview,
                output: offload_text(output),
                images,
            },
            other => other,
        }
    }

    async fn exec_read_artifact(
        &self,
        args: &Value,
        ctx: &ToolCallContext,
    ) -> ToolExecutionOutcome {
        let Some(reader) = &self.text_artifact_reader else {
            return ToolExecutionOutcome::Error {
                message: "Artifact reader is not enabled in this runtime.".to_string(),
            };
        };
        let Some(artifact_id) = str_arg(args, "artifact_id") else {
            return invalid_arg("read_artifact requires a non-empty \"artifact_id\" string");
        };
        let full_text = match reader(ctx, artifact_id) {
            Ok(text) => text,
            Err(err) => {
                return ToolExecutionOutcome::Error {
                    message: err.to_string(),
                };
            }
        };

        let lines: Vec<&str> = full_text.lines().collect();
        let total_lines = lines.len();

        if let Some(query) = str_arg(args, "query") {
            let needle = query.to_ascii_lowercase();
            let mut matched = Vec::new();
            let mut total_hits = 0usize;
            for (idx, line) in lines.iter().enumerate() {
                if line.to_ascii_lowercase().contains(&needle) {
                    total_hits += 1;
                    if matched.len() < READ_ARTIFACT_MAX_QUERY_MATCHES {
                        matched.push(format!("{}| {}", idx + 1, line));
                    }
                }
            }
            let body = if matched.is_empty() {
                format!(
                    "artifact: {artifact_id} ({total_lines} lines)\nNo lines matched query \"{query}\"."
                )
            } else {
                let mut out = format!(
                    "artifact: {artifact_id} ({total_lines} lines, {total_hits} match(es) for \"{query}\")\n{}",
                    matched.join("\n")
                );
                if total_hits > matched.len() {
                    out.push_str(&format!(
                        "\n[... {} additional matches omitted; narrow query or use offset_line ...]",
                        total_hits - matched.len()
                    ));
                }
                cap_head_tail(&out, READ_ARTIFACT_MAX_OUTPUT_UTF16)
            };
            return ToolExecutionOutcome::Ok {
                output_preview: format!("{total_hits} match(es) in artifact"),
                output: body,
            };
        }

        let offset_line = usize_arg(args, "offset_line").unwrap_or(1).max(1);
        let limit_lines = usize_arg(args, "limit_lines")
            .unwrap_or(READ_ARTIFACT_DEFAULT_LINES)
            .clamp(1, READ_ARTIFACT_MAX_LINES);

        let start_idx = offset_line.saturating_sub(1).min(total_lines);
        let end_idx = start_idx.saturating_add(limit_lines).min(total_lines);
        let numbered: Vec<String> = lines[start_idx..end_idx]
            .iter()
            .enumerate()
            .map(|(i, line)| format!("{}| {}", start_idx + i + 1, line))
            .collect();
        let body = if numbered.is_empty() {
            format!(
                "artifact: {artifact_id} ({total_lines} lines)\n(offset_line {offset_line} is past end of artifact)"
            )
        } else {
            let content = format!(
                "artifact: {artifact_id} (lines {}-{} of {total_lines})\n{}",
                start_idx + 1,
                end_idx,
                numbered.join("\n")
            );
            cap_head_tail(&content, READ_ARTIFACT_MAX_OUTPUT_UTF16)
        };
        ToolExecutionOutcome::Ok {
            output_preview: format!(
                "Read artifact lines {}-{} of {total_lines}",
                start_idx + 1,
                end_idx
            ),
            output: body,
        }
    }

    async fn apply_post_tool_hook(
        &self,
        name: &str,
        arguments: &Value,
        ctx: &ToolCallContext,
        cancel: &CancellationToken,
        outcome: ToolExecutionOutcome,
    ) -> ToolExecutionOutcome {
        let Some(hook) = &self.post_tool_hook else {
            return outcome;
        };
        match outcome {
            ToolExecutionOutcome::Ok {
                output,
                output_preview,
            } => {
                let notices = hook
                    .post_tool(ctx, name, arguments, &output, false, cancel)
                    .await;
                ToolExecutionOutcome::Ok {
                    output: append_hook_notices(output, &notices),
                    output_preview,
                }
            }
            ToolExecutionOutcome::OkWithImages {
                output,
                output_preview,
                images,
            } => {
                let notices = hook
                    .post_tool(ctx, name, arguments, &output, false, cancel)
                    .await;
                ToolExecutionOutcome::OkWithImages {
                    output: append_hook_notices(output, &notices),
                    output_preview,
                    images,
                }
            }
            ToolExecutionOutcome::OkWithUsage {
                output,
                output_preview,
                rollup,
            } => {
                let notices = hook
                    .post_tool(ctx, name, arguments, &output, false, cancel)
                    .await;
                ToolExecutionOutcome::OkWithUsage {
                    output: append_hook_notices(output, &notices),
                    output_preview,
                    rollup,
                }
            }
            ToolExecutionOutcome::PlanSubmitted {
                output,
                output_preview,
            } => {
                let notices = hook
                    .post_tool(ctx, name, arguments, &output, false, cancel)
                    .await;
                ToolExecutionOutcome::PlanSubmitted {
                    output: append_hook_notices(output, &notices),
                    output_preview,
                }
            }
            ToolExecutionOutcome::Error { message } => {
                let notices = hook
                    .post_tool(ctx, name, arguments, &message, true, cancel)
                    .await;
                ToolExecutionOutcome::Error {
                    message: append_hook_notices(message, &notices),
                }
            }
            denied @ ToolExecutionOutcome::Denied { .. } => denied,
        }
    }

    async fn exec_read_file(&self, args: &Value, roots: &[PathBuf]) -> ToolExecutionOutcome {
        let Some(raw_path) = str_arg(args, "path") else {
            return invalid_arg("read_file requires a non-empty \"path\" string");
        };
        let path = resolve_tool_path(raw_path, roots);
        let offset_line = usize_arg(args, "offset_line");
        let limit_lines = usize_arg(args, "limit_lines");

        if let Some(overlay) = &self.workspace_overlay {
            if overlay.is_deleted(&path) {
                return ToolExecutionOutcome::Error {
                    message: format!("File not found: {}", path.display()),
                };
            }
            if let Some(raw_text) = overlay.read_text(&path) {
                let normalized = EolKind::normalize_to_lf(&raw_text);
                let lines: Vec<&str> = normalized.split('\n').collect();
                let start_line = offset_line.unwrap_or(1).max(1);
                let start_idx = start_line.saturating_sub(1).min(lines.len());
                let slice_end = limit_lines
                    .map(|limit| start_idx.saturating_add(limit).min(lines.len()))
                    .unwrap_or(lines.len());
                let content = lines[start_idx..slice_end].join("\n");
                let numbered = format_numbered_lines(&content, start_line);
                return ToolExecutionOutcome::Ok {
                    output_preview: make_preview(&content),
                    output: numbered,
                };
            }
        }

        match read_file(&path, offset_line, limit_lines, &self.eol_cache).await {
            Ok(ReadFileOutput::Text {
                content,
                start_line,
                ..
            }) => {
                let numbered = format_numbered_lines(&content, start_line);
                ToolExecutionOutcome::Ok {
                    output_preview: make_preview(&content),
                    output: numbered,
                }
            }
            Ok(ReadFileOutput::Image {
                mime,
                bytes_len,
                base64_data,
            }) => {
                let output = json!({
                    "kind": "image",
                    "path": path.display().to_string(),
                    "mime": mime,
                    "bytes": bytes_len,
                    "attachedForVision": true,
                })
                .to_string();
                ToolExecutionOutcome::OkWithImages {
                    output_preview: format!("Read image ({mime}, {bytes_len} bytes)"),
                    output,
                    images: vec![ToolImageAttachment {
                        media_type: mime,
                        base64_data,
                    }],
                }
            }
            Err(err) => {
                let deny_patterns = self.active_deny_patterns("read_file").await;
                let enriched = enrich_read_file_error(&path, &err, roots, &deny_patterns);
                ToolExecutionOutcome::Error { message: enriched }
            }
        }
    }

    async fn exec_edit(
        &self,
        args: &Value,
        roots: &[PathBuf],
        ctx: &ToolCallContext,
        cancel: &CancellationToken,
    ) -> ToolExecutionOutcome {
        let Some(raw_path) = str_arg(args, "path") else {
            return invalid_arg("edit requires a non-empty \"path\" string");
        };
        let Some(old_string) = args.get("old_string").and_then(Value::as_str) else {
            return invalid_arg("edit requires an \"old_string\" string");
        };
        let Some(new_string) = args.get("new_string").and_then(Value::as_str) else {
            return invalid_arg("edit requires a \"new_string\" string");
        };
        let replace_all = bool_arg(args, "replace_all").unwrap_or(false);

        let path = resolve_tool_path(raw_path, roots);
        if let Some(overlay) = &self.workspace_overlay {
            if is_windows_reserved_device_name(&path) {
                return ToolExecutionOutcome::Error {
                    message: format!(
                        "path \"{}\" uses a Windows reserved device name",
                        path.display()
                    ),
                };
            }
            if overlay.is_deleted(&path) {
                return ToolExecutionOutcome::Error {
                    message: format!("File not found: {}", path.display()),
                };
            }
            let before_raw = match overlay.read_text(&path) {
                Some(text) => text,
                None => match tokio::fs::read_to_string(&path).await {
                    Ok(text) => text,
                    Err(err) => {
                        return ToolExecutionOutcome::Error {
                            message: err.to_string(),
                        }
                    }
                },
            };
            let eol = EolKind::detect_if_present(&before_raw)
                .or_else(|| self.eol_cache.get(&path))
                .unwrap_or(EolKind::Lf);
            let before_lf = EolKind::normalize_to_lf(&before_raw);
            let old_lf = EolKind::normalize_to_lf(old_string);
            let new_lf = EolKind::normalize_to_lf(new_string);
            match apply_edit_str_with_options(
                before_lf.as_ref(),
                old_lf.as_ref(),
                new_lf.as_ref(),
                replace_all,
            ) {
                Ok(after_lf) => {
                    let encoded = eol.apply(&after_lf).into_owned().into_bytes();
                    overlay.write_bytes(&path, encoded);
                    let diff = compute_file_diff(
                        &path.to_string_lossy(),
                        before_lf.as_ref(),
                        &after_lf,
                        DEFAULT_DIFF_CONTEXT_LINES,
                    );
                    if let Some(cb) = &self.on_file_diff {
                        cb(ctx, &diff);
                    }
                    let summary =
                        format!("Edited {} (+{} -{})", diff.path, diff.added, diff.removed);
                    let combined = format!("{summary}\n{}", diff.to_unified_string());
                    return ToolExecutionOutcome::Ok {
                        output_preview: summary,
                        output: cap_tool_result(&combined),
                    };
                }
                Err(err) => {
                    return ToolExecutionOutcome::Error {
                        message: err.to_string(),
                    }
                }
            }
        }
        if let Err(outcome) = self
            .run_before_mutation(ctx, "edit", MutationTarget::File { path: path.clone() })
            .await
        {
            return outcome;
        }

        match edit_file_with_options(&path, old_string, new_string, replace_all, &self.eol_cache)
            .await
        {
            Ok(out) => {
                self.run_post_write(ctx, "edit", &path, &out.written_bytes)
                    .await;
                if let Some(cb) = &self.on_file_diff {
                    cb(ctx, &out.diff);
                }
                let summary = format!(
                    "Edited {} (+{} -{})",
                    out.diff.path, out.diff.added, out.diff.removed
                );
                let mut combined = format!("{summary}\n{}", out.diff.to_unified_string());
                if let Some(diag_block) = self
                    .collect_post_edit_diagnostics(roots, &path, cancel)
                    .await
                {
                    combined.push_str("\n\n");
                    combined.push_str(&diag_block);
                }
                let output = cap_tool_result(&combined);
                ToolExecutionOutcome::Ok {
                    output_preview: summary,
                    output,
                }
            }
            Err(err) => ToolExecutionOutcome::Error {
                message: err.to_string(),
            },
        }
    }

    async fn exec_write_file(
        &self,
        args: &Value,
        roots: &[PathBuf],
        ctx: &ToolCallContext,
        cancel: &CancellationToken,
    ) -> ToolExecutionOutcome {
        let Some(raw_path) = str_arg(args, "path") else {
            return invalid_arg("write_file requires a non-empty \"path\" string");
        };
        let Some(content) = args.get("content").and_then(Value::as_str) else {
            return invalid_arg("write_file requires a \"content\" string");
        };

        let path = resolve_tool_path(raw_path, roots);
        if let Some(overlay) = &self.workspace_overlay {
            if is_windows_reserved_device_name(&path) {
                return ToolExecutionOutcome::Error {
                    message: format!(
                        "path \"{}\" uses a Windows reserved device name",
                        path.display()
                    ),
                };
            }
            let (existed, before_raw) = if overlay.is_deleted(&path) {
                (false, String::new())
            } else if let Some(text) = overlay.read_text(&path) {
                (true, text)
            } else {
                match tokio::fs::read_to_string(&path).await {
                    Ok(text) => (true, text),
                    Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
                        (false, String::new())
                    }
                    Err(err) => {
                        return ToolExecutionOutcome::Error {
                            message: err.to_string(),
                        }
                    }
                }
            };
            let eol = if existed {
                EolKind::detect_if_present(&before_raw)
                    .or_else(|| self.eol_cache.get(&path))
                    .unwrap_or_else(|| EolKind::detect(content))
            } else {
                self.eol_cache
                    .get(&path)
                    .unwrap_or_else(|| EolKind::detect(content))
            };
            let before_lf = EolKind::normalize_to_lf(&before_raw);
            let after_lf = EolKind::normalize_to_lf(content);
            let encoded = eol.apply(after_lf.as_ref()).into_owned().into_bytes();
            overlay.write_bytes(&path, encoded);
            let diff = compute_file_diff(
                &path.to_string_lossy(),
                before_lf.as_ref(),
                after_lf.as_ref(),
                DEFAULT_DIFF_CONTEXT_LINES,
            );
            if let Some(cb) = &self.on_file_diff {
                cb(ctx, &diff);
            }
            let verb = if existed { "Wrote" } else { "Created" };
            let summary = format!("{verb} {} (+{} -{})", diff.path, diff.added, diff.removed);
            let combined = format!("{summary}\n{}", diff.to_unified_string());
            return ToolExecutionOutcome::Ok {
                output_preview: summary,
                output: cap_tool_result(&combined),
            };
        }
        if let Err(outcome) = self
            .run_before_mutation(
                ctx,
                "write_file",
                MutationTarget::File { path: path.clone() },
            )
            .await
        {
            return outcome;
        }

        match write_file(&path, content, &self.eol_cache).await {
            Ok(out) => {
                self.run_post_write(ctx, "write_file", &path, &out.written_bytes)
                    .await;
                if let Some(cb) = &self.on_file_diff {
                    cb(ctx, &out.diff);
                }
                let verb = if out.created { "Created" } else { "Wrote" };
                let summary = format!(
                    "{verb} {} (+{} -{})",
                    out.diff.path, out.diff.added, out.diff.removed
                );
                let mut combined = format!("{summary}\n{}", out.diff.to_unified_string());
                if let Some(diag_block) = self
                    .collect_post_edit_diagnostics(roots, &path, cancel)
                    .await
                {
                    combined.push_str("\n\n");
                    combined.push_str(&diag_block);
                }
                let output = cap_tool_result(&combined);
                ToolExecutionOutcome::Ok {
                    output_preview: summary,
                    output,
                }
            }
            Err(err) => ToolExecutionOutcome::Error {
                message: err.to_string(),
            },
        }
    }

    async fn collect_post_edit_diagnostics(
        &self,
        roots: &[PathBuf],
        path: &Path,
        cancel: &CancellationToken,
    ) -> Option<String> {
        let lsp = self.lsp_manager.as_ref()?;
        let root = workspace_root_for_path(path, roots)?;
        let (server_name, diags) = lsp.post_edit_diagnostics(&root, path, None, cancel).await?;
        let display = format_display_path(path, roots);
        format_diagnostics_block(&display, &server_name, &diags, MAX_DIAGNOSTICS_PER_FILE)
    }

    async fn exec_lsp(
        &self,
        args: &Value,
        roots: &[PathBuf],
        cancel: &CancellationToken,
    ) -> ToolExecutionOutcome {
        let Some(action) = str_arg(args, "action") else {
            return invalid_arg(
                "lsp requires an \"action\" string: \"diagnostics\", \"definition\", \"references\", or \"hover\"",
            );
        };
        match action {
            "diagnostics" => self.exec_lsp_diagnostics(args, roots, cancel).await,
            "definition" => self.exec_lsp_definition(args, roots).await,
            "references" => self.exec_lsp_references(args, roots).await,
            "hover" => self.exec_lsp_hover(args, roots).await,
            other => invalid_arg(&format!(
                "lsp unknown action \"{other}\": expected \"diagnostics\", \"definition\", \"references\", or \"hover\""
            )),
        }
    }

    async fn exec_lsp_diagnostics(
        &self,
        args: &Value,
        roots: &[PathBuf],
        cancel: &CancellationToken,
    ) -> ToolExecutionOutcome {
        let Some(lsp) = &self.lsp_manager else {
            return ToolExecutionOutcome::Error {
                message: "LSP Code Intelligence is not configured for this session.".to_string(),
            };
        };
        let Some(raw_path) = lsp_path_arg(args) else {
            return invalid_arg(
                "lsp diagnostics requires a non-empty \"file_path\" (or \"path\") string",
            );
        };
        let path = resolve_tool_path(raw_path, roots);
        let Some(root) = workspace_root_for_path(&path, roots) else {
            return invalid_arg("lsp_diagnostics requires a workspace root");
        };

        match lsp
            .diagnostics_for_file(&root, &path, LSP_TOOL_DIAGNOSTICS_WAIT, cancel)
            .await
        {
            Ok((server_name, diags)) => {
                let display = format_display_path(&path, roots);
                let body = format_diagnostics_block(
                    &display,
                    &server_name,
                    &diags,
                    MAX_DIAGNOSTICS_PER_FILE,
                )
                .unwrap_or_else(|| format!("No diagnostics for {display} ({server_name})."));
                let preview = if diags.is_empty() {
                    format!("0 diagnostics ({server_name})")
                } else {
                    format!("{} diagnostic(s) ({server_name})", diags.len())
                };
                ToolExecutionOutcome::Ok {
                    output_preview: preview,
                    output: cap_tool_result(&body),
                }
            }
            Err(err) => ToolExecutionOutcome::Error {
                message: err.to_string(),
            },
        }
    }

    async fn exec_lsp_definition(&self, args: &Value, roots: &[PathBuf]) -> ToolExecutionOutcome {
        let Some(lsp) = &self.lsp_manager else {
            return ToolExecutionOutcome::Error {
                message: "LSP Code Intelligence is not configured for this session.".to_string(),
            };
        };
        let Some((path, root, line, character)) =
            parse_lsp_position_args("lsp_definition", args, roots)
        else {
            return invalid_arg(
                "lsp_definition requires \"path\" (non-empty string) and 1-based integer \"line\" and \"character\"",
            );
        };

        match lsp.definition(&root, &path, line, character).await {
            Ok((server_name, locs)) => {
                let filtered = filter_locations_in_roots(locs, roots);
                let body = format_lsp_locations(&filtered, roots, &server_name, "definition", None);
                ToolExecutionOutcome::Ok {
                    output_preview: format!("{} definition(s) ({server_name})", filtered.len()),
                    output: cap_tool_result(&body),
                }
            }
            Err(err) => ToolExecutionOutcome::Error {
                message: err.to_string(),
            },
        }
    }

    async fn exec_lsp_references(&self, args: &Value, roots: &[PathBuf]) -> ToolExecutionOutcome {
        let Some(lsp) = &self.lsp_manager else {
            return ToolExecutionOutcome::Error {
                message: "LSP Code Intelligence is not configured for this session.".to_string(),
            };
        };
        let Some((path, root, line, character)) =
            parse_lsp_position_args("lsp_references", args, roots)
        else {
            return invalid_arg(
                "lsp_references requires \"path\" (non-empty string) and 1-based integer \"line\" and \"character\"",
            );
        };
        let include_declaration = args
            .get("include_declaration")
            .and_then(Value::as_bool)
            .unwrap_or(true);

        match lsp
            .references(&root, &path, line, character, include_declaration)
            .await
        {
            Ok((server_name, locs)) => {
                let filtered = filter_locations_in_roots(locs, roots);
                let total = filtered.len();
                let body = format_lsp_locations(
                    &filtered,
                    roots,
                    &server_name,
                    "reference",
                    Some(MAX_LSP_REFERENCES),
                );
                ToolExecutionOutcome::Ok {
                    output_preview: format!("{total} reference(s) ({server_name})"),
                    output: cap_tool_result(&body),
                }
            }
            Err(err) => ToolExecutionOutcome::Error {
                message: err.to_string(),
            },
        }
    }

    async fn exec_lsp_hover(&self, args: &Value, roots: &[PathBuf]) -> ToolExecutionOutcome {
        let Some(lsp) = &self.lsp_manager else {
            return ToolExecutionOutcome::Error {
                message: "LSP Code Intelligence is not configured for this session.".to_string(),
            };
        };
        let Some((path, root, line, character)) = parse_lsp_position_args("lsp_hover", args, roots)
        else {
            return invalid_arg(
                "lsp_hover requires \"path\" (non-empty string) and 1-based integer \"line\" and \"character\"",
            );
        };

        match lsp.hover(&root, &path, line, character).await {
            Ok((server_name, Some(info))) => ToolExecutionOutcome::Ok {
                output_preview: make_preview(&info),
                output: cap_tool_result(&format!("[{server_name}]\n{info}")),
            },
            Ok((server_name, None)) => ToolExecutionOutcome::Ok {
                output_preview: format!("No hover info ({server_name})"),
                output: format!("No hover information at {line}:{character} ({server_name})."),
            },
            Err(err) => ToolExecutionOutcome::Error {
                message: err.to_string(),
            },
        }
    }

    async fn active_deny_patterns(&self, tool_name: &str) -> Vec<String> {
        let raw_rules = self.gate_context.lock().await.policy.deny_rules.clone();
        raw_rules
            .iter()
            .filter_map(|raw| crate::policy::parse_deny_rule(raw).ok())
            .filter(|rule| {
                rule.tool == "*"
                    || rule.tool.eq_ignore_ascii_case(tool_name)
                    || rule.tool.eq_ignore_ascii_case("read_file")
            })
            .map(|rule| rule.pattern)
            .collect()
    }

    async fn exec_glob(
        &self,
        args: &Value,
        roots: &[PathBuf],
        cancel: CancellationToken,
    ) -> ToolExecutionOutcome {
        let Some(pattern) = str_arg(args, "pattern") else {
            return invalid_arg("glob requires a non-empty \"pattern\" string");
        };
        let root = match str_arg(args, "path") {
            Some(raw_path) => resolve_tool_path(raw_path, roots),
            None => match roots
                .first()
                .cloned()
                .or_else(general_workspace_fallback_dir)
            {
                Some(primary) => primary,
                None => return invalid_arg("glob requires a workspace root or \"path\" argument"),
            },
        };
        let deny_patterns = self.active_deny_patterns("glob").await;

        match glob_files(&root, pattern, cancel).await {
            Ok(out) => {
                let mut filtered: Vec<String> = out
                    .files
                    .into_iter()
                    .filter(|rel| {
                        let candidate = root.join(rel);
                        if self
                            .workspace_overlay
                            .as_ref()
                            .is_some_and(|ov| ov.is_deleted(&candidate))
                        {
                            return false;
                        }
                        !deny_patterns
                            .iter()
                            .any(|pat| crate::safety::match_path_denial(pat, &candidate, roots))
                    })
                    .collect();
                if let Some(overlay) = &self.workspace_overlay {
                    if let Ok(matcher) = globset::Glob::new(pattern).map(|g| g.compile_matcher()) {
                        let norm_root = normalize_lexical(&root);
                        for overlay_path in overlay.entries_snapshot().keys() {
                            if let Ok(rel) = overlay_path.strip_prefix(&norm_root) {
                                let rel_posix = rel.to_string_lossy().replace('\\', "/");
                                if matcher.is_match(&rel_posix)
                                    && !deny_patterns.iter().any(|pat| {
                                        crate::safety::match_path_denial(pat, overlay_path, roots)
                                    })
                                    && !filtered.contains(&rel_posix)
                                {
                                    filtered.push(rel_posix);
                                }
                            }
                        }
                        filtered.sort();
                    }
                }
                let mut body = filtered.join("\n");
                if out.truncated {
                    if !body.is_empty() {
                        body.push('\n');
                    }
                    body.push_str(&format!("[truncated at {MAX_FILE_RESULTS} files]"));
                }
                if body.is_empty() {
                    body = "(no matching files)".to_string();
                }
                let preview = format!("Found {} file(s)", filtered.len());
                ToolExecutionOutcome::Ok {
                    output_preview: preview,
                    output: cap_tool_result(&body),
                }
            }
            Err(err) => ToolExecutionOutcome::Error {
                message: err.to_string(),
            },
        }
    }

    async fn exec_grep(
        &self,
        args: &Value,
        roots: &[PathBuf],
        cancel: CancellationToken,
    ) -> ToolExecutionOutcome {
        let Some(pattern) = str_arg(args, "pattern") else {
            return invalid_arg("grep requires a non-empty \"pattern\" string");
        };
        let root = match str_arg(args, "path") {
            Some(raw_path) => resolve_tool_path(raw_path, roots),
            None => match roots
                .first()
                .cloned()
                .or_else(general_workspace_fallback_dir)
            {
                Some(primary) => primary,
                None => return invalid_arg("grep requires a workspace root or \"path\" argument"),
            },
        };
        let mode = match args.get("mode").and_then(Value::as_str) {
            None | Some("files_with_matches") => GrepMode::FilesWithMatches,
            Some("count") => GrepMode::Count,
            Some("content") => GrepMode::Content,
            Some(other) => {
                return invalid_arg(&format!(
                    "invalid grep mode \"{other}\": expected files_with_matches, count, or content"
                ));
            }
        };

        let deny_patterns = self.active_deny_patterns("grep").await;
        let is_denied = |rel: &str| -> bool {
            if deny_patterns.is_empty() {
                return false;
            }
            let candidate = root.join(rel);
            deny_patterns
                .iter()
                .any(|pat| crate::safety::match_path_denial(pat, &candidate, roots))
        };

        let options = GrepOptions {
            pattern: pattern.to_string(),
            root: root.clone(),
            glob_filter: str_arg(args, "glob").map(str::to_string),
            case_insensitive: bool_arg(args, "case_insensitive").unwrap_or(false),
            mode,
            context_lines: usize_arg(args, "context_lines").unwrap_or(0),
        };

        match grep_files(options, cancel).await {
            Ok(GrepOutput::FilesWithMatches { files, truncated }) => {
                let filtered: Vec<String> =
                    files.into_iter().filter(|rel| !is_denied(rel)).collect();
                let mut body = filtered.join("\n");
                if truncated {
                    if !body.is_empty() {
                        body.push('\n');
                    }
                    body.push_str(&format!("[truncated at {MAX_FILE_RESULTS} files]"));
                }
                if body.is_empty() {
                    body = "(no matches)".to_string();
                }
                ToolExecutionOutcome::Ok {
                    output_preview: format!("Matched {} file(s)", filtered.len()),
                    output: cap_tool_result(&body),
                }
            }
            Ok(GrepOutput::Count { counts, truncated }) => {
                let filtered: Vec<(String, usize)> = counts
                    .into_iter()
                    .filter(|(rel, _)| !is_denied(rel))
                    .collect();
                let mut lines: Vec<String> = filtered
                    .iter()
                    .map(|(path, count)| format!("{path}: {count}"))
                    .collect();
                if truncated {
                    lines.push(format!("[truncated at {MAX_FILE_RESULTS} files]"));
                }
                let body = if lines.is_empty() {
                    "(no matches)".to_string()
                } else {
                    lines.join("\n")
                };
                ToolExecutionOutcome::Ok {
                    output_preview: format!("Matched {} file(s)", filtered.len()),
                    output: cap_tool_result(&body),
                }
            }
            Ok(GrepOutput::Content { matches, truncated }) => {
                let filtered: Vec<_> = matches
                    .into_iter()
                    .filter(|m| !is_denied(&m.path))
                    .collect();
                let mut lines: Vec<String> = filtered
                    .iter()
                    .map(|m| {
                        let sep = if m.is_context { '-' } else { ':' };
                        format!("{}{sep}{}{sep} {}", m.path, m.line_number, m.text)
                    })
                    .collect();
                if truncated {
                    lines.push(format!("[truncated at {MAX_MATCHES} matches]"));
                }
                let body = if lines.is_empty() {
                    "(no matches)".to_string()
                } else {
                    lines.join("\n")
                };
                let primary_count = filtered.iter().filter(|m| !m.is_context).count();
                ToolExecutionOutcome::Ok {
                    output_preview: format!("Found {primary_count} match(es)"),
                    output: cap_tool_result(&body),
                }
            }
            Err(err) => ToolExecutionOutcome::Error {
                message: err.to_string(),
            },
        }
    }

    async fn exec_shell(
        &self,
        args: &Value,
        roots: &[PathBuf],
        ctx: &ToolCallContext,
        cancel: CancellationToken,
    ) -> ToolExecutionOutcome {
        let Some(command) = str_arg(args, "command") else {
            return invalid_arg("shell requires a non-empty \"command\" string");
        };
        let working_dir = match str_arg(args, "working_dir") {
            Some(raw_dir) => {
                let resolved = resolve_tool_path(raw_dir, roots);
                if !roots.is_empty() && !is_inside_roots(&resolved, roots) {
                    return ToolExecutionOutcome::Denied {
                        kind: DenialKind::Blocked,
                        reason: format!(
                            "Shell working_dir \"{}\" is outside authorized workspace roots.",
                            resolved.display()
                        ),
                        is_destructive: false,
                        withhold_arguments: true,
                    };
                }
                resolved
            }
            None => match roots
                .first()
                .cloned()
                .or_else(general_workspace_fallback_dir)
            {
                Some(primary) => primary,
                None => {
                    return invalid_arg(
                        "shell requires a workspace root or \"working_dir\" argument",
                    );
                }
            },
        };
        let timeout_secs = u64_arg(args, "timeout_secs");

        if let Err(outcome) = self
            .run_before_mutation(
                ctx,
                "shell",
                MutationTarget::Shell {
                    command: command.to_string(),
                    working_dir: working_dir.clone(),
                    workspace_roots: roots.to_vec(),
                },
            )
            .await
        {
            return outcome;
        }

        match run_shell(
            ShellOptions {
                command: command.to_string(),
                working_dir,
                timeout_secs,
            },
            &self.eol_cache,
            cancel,
        )
        .await
        {
            Ok(out) => {
                let mut sections = vec![format!(
                    "exit_code: {} ({}ms)",
                    out.exit_code, out.duration_ms
                )];
                if !out.stdout.is_empty() {
                    sections.push(format!("stdout:\n{}", out.stdout));
                }
                if !out.stderr.is_empty() {
                    sections.push(format!("stderr:\n{}", out.stderr));
                }
                if out.exit_code != 0 {
                    let combined_err = format!("{}\n{}", out.stderr, out.stdout);
                    if is_powershell_syntax_or_posix_error(&combined_err) {
                        sections.push(
                            "[Hint: Windows PowerShell 5.1 does not support '&&' or POSIX grep/head/tail/rm -rf; chain commands with ';' and use dedicated read_file/grep/glob tools or PowerShell cmdlets.]"
                                .to_string(),
                        );
                    }
                }
                let formatted = cap_tool_result(&sections.join("\n\n"));
                let preview = if out.exit_code == 0 {
                    format!("Exit 0 ({}ms)", out.duration_ms)
                } else {
                    format!("Exit {} ({}ms)", out.exit_code, out.duration_ms)
                };
                ToolExecutionOutcome::Ok {
                    output_preview: preview,
                    output: formatted,
                }
            }
            Err(err) => ToolExecutionOutcome::Error {
                message: err.to_string(),
            },
        }
    }

    async fn exec_bg_start(
        &self,
        args: &Value,
        roots: &[PathBuf],
        ctx: &ToolCallContext,
        cancel: CancellationToken,
    ) -> ToolExecutionOutcome {
        if cancel.is_cancelled() {
            return ToolExecutionOutcome::Error {
                message: "Tool execution cancelled.".to_string(),
            };
        }
        if self.background_processes.is_none() && self.terminal_manager.is_none() {
            return ToolExecutionOutcome::Error {
                message: "Background process supervisor is not enabled in this runtime."
                    .to_string(),
            };
        }
        let Some(command) = str_arg(args, "command") else {
            return invalid_arg("bg_start requires a non-empty \"command\" string");
        };
        let label = str_arg(args, "label").map(str::to_string);
        let working_dir = match str_arg(args, "working_dir") {
            Some(raw_dir) => {
                let resolved = resolve_tool_path(raw_dir, roots);
                if !roots.is_empty() && !is_inside_roots(&resolved, roots) {
                    return ToolExecutionOutcome::Denied {
                        kind: DenialKind::Blocked,
                        reason: format!(
                            "Background command working_dir \"{}\" is outside authorized workspace roots.",
                            resolved.display()
                        ),
                        is_destructive: false,
                        withhold_arguments: true,
                    };
                }
                resolved
            }
            None => match roots
                .first()
                .cloned()
                .or_else(general_workspace_fallback_dir)
            {
                Some(primary) => primary,
                None => {
                    return invalid_arg(
                        "bg_start requires a workspace root or \"working_dir\" argument",
                    );
                }
            },
        };

        if let Err(outcome) = self
            .run_before_mutation(
                ctx,
                "bg_start",
                MutationTarget::Shell {
                    command: command.to_string(),
                    working_dir: working_dir.clone(),
                    workspace_roots: roots.to_vec(),
                },
            )
            .await
        {
            return outcome;
        }

        if let Some(manager) = &self.background_processes {
            return match manager.start(BackgroundStartRequest {
                session_id: ctx.session_id.clone(),
                project_id: ctx.project_id.clone(),
                command: command.to_string(),
                working_dir,
                label,
            }) {
                Ok(summary) => {
                    let output = format!(
                        "Started background process {}\nlabel: {}\nstatus: {}\nworking_dir: {}\nUse bg_status, bg_wait, or bg_stop with process_id \"{}\".",
                        summary.id,
                        summary.label,
                        summary.status.as_str(),
                        summary.working_dir,
                        summary.id
                    );
                    ToolExecutionOutcome::Ok {
                        output_preview: format!("Started {} ({})", summary.id, summary.label),
                        output,
                    }
                }
                Err(err) => ToolExecutionOutcome::Error {
                    message: err.to_string(),
                },
            };
        }

        // Unified backend path: dispatch onto `TerminalManager` (`TerminalKind::Task`).
        let manager = self
            .terminal_manager
            .as_ref()
            .expect("terminal_manager verified above");
        let cfg = self.terminal_config_snapshot();
        let protected_roots = self
            .gate_context
            .lock()
            .await
            .protected_system_roots
            .clone();
        match manager.open(CreateTerminalRequest {
            project_id: ctx.project_id.clone(),
            session_id: Some(ctx.session_id.clone()),
            subagent_run_id: self.subagent_run_id.clone(),
            scope: TerminalScope::Session,
            kind: TerminalKind::Task,
            label,
            working_dir,
            shell_id: cfg.default_shell_id,
            command: Some(command.to_string()),
            size: TerminalSize::default(),
            user_owned: false,
            load_user_profile: cfg.load_user_profile_for_agent,
            allow_wsl_for_agent: cfg.allow_wsl_for_agent,
            os_containment_enabled: cfg.os_containment_enabled,
            workspace_roots: roots.to_vec(),
            protected_system_roots: protected_roots,
            worker_label: None,
            worktree_branch: None,
            extra_env: std::collections::BTreeMap::new(),
            custom_shell: cfg.custom_shell,
        }) {
            Ok(meta) => {
                let summary = terminal_meta_to_bg_summary(&meta);
                let output = format!(
                    "Started background process {}\nlabel: {}\nstatus: {}\nworking_dir: {}\nUse terminal_read/terminal_wait/terminal_signal or bg_status/bg_wait/bg_stop with \"{}\".",
                    summary.id,
                    summary.label,
                    summary.status.as_str(),
                    summary.working_dir,
                    summary.id
                );
                ToolExecutionOutcome::Ok {
                    output_preview: format!("Started {} ({})", summary.id, summary.label),
                    output,
                }
            }
            Err(err) => ToolExecutionOutcome::Error {
                message: err.to_string(),
            },
        }
    }

    async fn exec_bg_status(&self, args: &Value, ctx: &ToolCallContext) -> ToolExecutionOutcome {
        if let Some(manager) = &self.background_processes {
            let tail_lines = args
                .get("tail_lines")
                .and_then(Value::as_u64)
                .map(|n| usize::try_from(n).unwrap_or(120));
            if let Some(process_id) = str_arg(args, "process_id") {
                return match manager.get_logs(process_id, tail_lines) {
                    Ok(view) => {
                        let exit_str = view
                            .summary
                            .exit_code
                            .map(|c| format!(" (exit {c})"))
                            .unwrap_or_default();
                        let header = format!(
                            "process_id: {}\nlabel: {}\nstatus: {}{exit_str}\noutput_bytes: {}",
                            view.summary.id,
                            view.summary.label,
                            view.summary.status.as_str(),
                            view.summary.output_bytes
                        );
                        let body = if view.logs.is_empty() {
                            format!("{header}\n\n(no output yet)")
                        } else {
                            format!("{header}\n\nlogs:\n{}", view.logs)
                        };
                        ToolExecutionOutcome::Ok {
                            output_preview: format!(
                                "{}: {}{exit_str}",
                                view.summary.id,
                                view.summary.status.as_str()
                            ),
                            output: cap_tool_result(&body),
                        }
                    }
                    Err(err) => ToolExecutionOutcome::Error {
                        message: err.to_string(),
                    },
                };
            }
            let mut list = manager.list_for_session(&ctx.session_id);
            if list.is_empty() {
                list = manager.list();
            }
            if list.is_empty() {
                return ToolExecutionOutcome::Ok {
                    output_preview: "No background processes".to_string(),
                    output: "No background processes are currently tracked.".to_string(),
                };
            }
            let lines: Vec<String> = list
                .iter()
                .map(|p| {
                    let exit = p
                        .exit_code
                        .map(|c| format!(" exit={c}"))
                        .unwrap_or_default();
                    format!(
                        "- {} [{}]{exit} \"{}\" ({} bytes)",
                        p.id,
                        p.status.as_str(),
                        p.label,
                        p.output_bytes
                    )
                })
                .collect();
            return ToolExecutionOutcome::Ok {
                output_preview: format!("{} background process(es)", list.len()),
                output: lines.join("\n"),
            };
        }

        let Some(terminals) = &self.terminal_manager else {
            return ToolExecutionOutcome::Error {
                message: "Background process supervisor is not enabled in this runtime."
                    .to_string(),
            };
        };
        if let Some(process_id) = str_arg(args, "process_id") {
            let limit = parse_json_u32(args, "tail_lines").unwrap_or(120);
            let secrets = self.known_secret_literals();
            let meta = match terminals.get_meta(process_id) {
                Ok(m) => m,
                Err(err) => {
                    return ToolExecutionOutcome::Error {
                        message: err.to_string(),
                    };
                }
            };
            let summary = terminal_meta_to_bg_summary(&meta);
            let snap = match terminals.read_snapshot(
                process_id,
                Some(&ctx.session_id),
                &TerminalReadRequest {
                    view: TerminalReadView::Scrollback,
                    limit_lines: limit,
                    advance_cursor: false,
                    ..Default::default()
                },
                &secrets,
            ) {
                Ok(s) => s,
                Err(err) => {
                    return ToolExecutionOutcome::Error {
                        message: err.to_string(),
                    };
                }
            };
            let exit_str = summary
                .exit_code
                .map(|c| format!(" (exit {c})"))
                .unwrap_or_default();
            let body = format!(
                "process_id: {}\nlabel: {}\nstatus: {}{exit_str}\noutput_bytes: {}\n\nlogs:\n{}",
                summary.id,
                summary.label,
                summary.status.as_str(),
                summary.output_bytes,
                if snap.content.is_empty() {
                    "(no output yet)"
                } else {
                    &snap.content
                }
            );
            return ToolExecutionOutcome::Ok {
                output_preview: format!("{}: {}{exit_str}", summary.id, summary.status.as_str()),
                output: cap_tool_result(&body),
            };
        }

        let list: Vec<_> = terminals
            .list_for_session(&ctx.session_id)
            .into_iter()
            .map(|m| terminal_meta_to_bg_summary(&m))
            .collect();
        if list.is_empty() {
            return ToolExecutionOutcome::Ok {
                output_preview: "No background processes".to_string(),
                output: "No background processes are currently tracked.".to_string(),
            };
        }
        let lines: Vec<String> = list
            .iter()
            .map(|p| {
                let exit = p
                    .exit_code
                    .map(|c| format!(" exit={c}"))
                    .unwrap_or_default();
                format!(
                    "- {} [{}]{exit} \"{}\" ({} bytes)",
                    p.id,
                    p.status.as_str(),
                    p.label,
                    p.output_bytes
                )
            })
            .collect();
        ToolExecutionOutcome::Ok {
            output_preview: format!("{} background process(es)", list.len()),
            output: lines.join("\n"),
        }
    }

    async fn exec_bg_wait(
        &self,
        args: &Value,
        ctx: &ToolCallContext,
        cancel: CancellationToken,
    ) -> ToolExecutionOutcome {
        let Some(process_id) = str_arg(args, "process_id") else {
            return invalid_arg("bg_wait requires a non-empty \"process_id\" string");
        };
        let timeout_secs = u64_arg(args, "timeout_secs");
        let wait_for_text = str_arg(args, "wait_for_text");

        if let Some(manager) = &self.background_processes {
            return match manager
                .wait_for_with_wake(
                    process_id,
                    timeout_secs,
                    wait_for_text,
                    cancel,
                    self.steering_wake.as_deref(),
                )
                .await
            {
                Ok((view, matched_text, woken_early)) => {
                    let exit_str = view
                        .summary
                        .exit_code
                        .map(|c| format!(" (exit {c})"))
                        .unwrap_or_default();
                    let trigger = if woken_early {
                        "woke early because the user sent a mid-turn message (process is still running in background)"
                    } else if matched_text {
                        "matched wait_for_text"
                    } else if !view.summary.status.is_running() {
                        "process finished"
                    } else {
                        "wait timeout reached (still running)"
                    };
                    let body = format!(
                        "process_id: {}\nstatus: {}{exit_str}\nreason: {trigger}\noutput_bytes: {}\n\nlogs:\n{}",
                        view.summary.id,
                        view.summary.status.as_str(),
                        view.summary.output_bytes,
                        if view.logs.is_empty() { "(no output yet)" } else { &view.logs }
                    );
                    ToolExecutionOutcome::Ok {
                        output_preview: format!(
                            "{}: {}{exit_str}",
                            view.summary.id,
                            view.summary.status.as_str()
                        ),
                        output: cap_tool_result(&body),
                    }
                }
                Err(err) => ToolExecutionOutcome::Error {
                    message: err.to_string(),
                },
            };
        }

        let Some(terminals) = &self.terminal_manager else {
            return ToolExecutionOutcome::Error {
                message: "Background process supervisor is not enabled in this runtime."
                    .to_string(),
            };
        };
        let secrets = self.known_secret_literals();
        let req = TerminalWaitRequest {
            until_exit: true,
            until_pattern: wait_for_text.map(regex::escape),
            timeout_secs,
            ..Default::default()
        };
        match terminals
            .wait_for(
                process_id,
                Some(&ctx.session_id),
                req,
                cancel,
                self.steering_wake.clone(),
                &secrets,
            )
            .await
        {
            Ok(outcome) => {
                let exit_str = outcome
                    .exit_code
                    .map(|c| format!(" (exit {c})"))
                    .unwrap_or_default();
                let body = format!(
                    "process_id: {process_id}\ntrigger: {:?}{exit_str}\n\nlogs:\n{}",
                    outcome.trigger,
                    if outcome.snapshot.content.is_empty() {
                        "(no output yet)"
                    } else {
                        &outcome.snapshot.content
                    }
                );
                ToolExecutionOutcome::Ok {
                    output_preview: format!("{process_id}: {:?}{exit_str}", outcome.trigger),
                    output: cap_tool_result(&body),
                }
            }
            Err(err) => ToolExecutionOutcome::Error {
                message: err.to_string(),
            },
        }
    }

    async fn exec_bg_stop(&self, args: &Value) -> ToolExecutionOutcome {
        let Some(process_id) = str_arg(args, "process_id") else {
            return invalid_arg("bg_stop requires a non-empty \"process_id\" string");
        };
        if let Some(manager) = &self.background_processes {
            return match manager.stop(process_id) {
                Ok(summary) => ToolExecutionOutcome::Ok {
                    output_preview: format!("Stopped {}", summary.id),
                    output: format!(
                        "Stopped background process {} ({}).",
                        summary.id, summary.label
                    ),
                },
                Err(err) => ToolExecutionOutcome::Error {
                    message: err.to_string(),
                },
            };
        }
        let Some(terminals) = &self.terminal_manager else {
            return ToolExecutionOutcome::Error {
                message: "Background process supervisor is not enabled in this runtime."
                    .to_string(),
            };
        };
        match terminals.close_terminal(process_id).await {
            Ok(()) => ToolExecutionOutcome::Ok {
                output_preview: format!("Stopped {process_id}"),
                output: format!("Stopped background terminal {process_id}."),
            },
            Err(err) => ToolExecutionOutcome::Error {
                message: err.to_string(),
            },
        }
    }

    fn terminal_config_snapshot(&self) -> TerminalToolConfig {
        self.terminal_config
            .read()
            .map(|g| g.clone())
            .unwrap_or_default()
    }

    fn known_secret_literals(&self) -> Vec<String> {
        self.known_secret_literals_loader
            .as_ref()
            .map(|loader| loader())
            .unwrap_or_default()
    }

    fn sanitize_and_wrap_terminal_snapshot(
        &self,
        snap: &seri_terminal::TerminalReadSnapshot,
        fg_process: Option<&str>,
        exit_code: Option<i32>,
    ) -> String {
        let mut security_notice = None;
        if let Some(sanitizer) = &self.browser_text_sanitizer {
            let (_, notice) = sanitizer(&snap.content);
            security_notice = notice;
        }
        format_terminal_output_envelope(snap, fg_process, exit_code, security_notice.as_deref())
    }

    async fn exec_terminal_open(
        &self,
        args: &Value,
        roots: &[PathBuf],
        ctx: &ToolCallContext,
        cancel: CancellationToken,
    ) -> ToolExecutionOutcome {
        if self.workspace_overlay.is_some() {
            return ToolExecutionOutcome::Denied {
                kind: DenialKind::Blocked,
                reason: "Interactive terminals are disabled during isolated OverlayCow turns."
                    .to_string(),
                is_destructive: false,
                withhold_arguments: false,
            };
        }
        let Some(manager) = &self.terminal_manager else {
            return ToolExecutionOutcome::Error {
                message: "Native Terminal manager is not enabled in this runtime.".to_string(),
            };
        };
        let working_dir = match parse_terminal_tool_dir(str_arg(args, "working_dir"), roots) {
            Ok(dir) => dir,
            Err(msg) => {
                return ToolExecutionOutcome::Denied {
                    kind: DenialKind::Blocked,
                    reason: msg,
                    is_destructive: false,
                    withhold_arguments: false,
                };
            }
        };
        let protected_roots = self
            .gate_context
            .lock()
            .await
            .protected_system_roots
            .clone();
        if !protected_roots.is_empty() && is_inside_roots(&working_dir, &protected_roots) {
            return ToolExecutionOutcome::Denied {
                kind: DenialKind::Blocked,
                reason: format!(
                    "Terminal working_dir \"{}\" targets Seri's protected data directory and is permanently blocked.",
                    working_dir.display()
                ),
                is_destructive: false,
                withhold_arguments: true,
            };
        }
        let command = str_arg(args, "command").map(str::to_string);
        if let Some(ref cmd_str) = command {
            if let Err(outcome) = self
                .run_before_mutation(
                    ctx,
                    "terminal_open",
                    MutationTarget::Shell {
                        command: cmd_str.clone(),
                        working_dir: working_dir.clone(),
                        workspace_roots: roots.to_vec(),
                    },
                )
                .await
            {
                return outcome;
            }
        }
        let cfg = self.terminal_config_snapshot();
        let kind = if command.is_some() {
            TerminalKind::Task
        } else {
            TerminalKind::Shell
        };
        let size = TerminalSize {
            cols: parse_json_u16(args, "cols").unwrap_or(120),
            rows: parse_json_u16(args, "rows").unwrap_or(36),
        };
        let meta = match manager.open(CreateTerminalRequest {
            project_id: ctx.project_id.clone(),
            session_id: Some(ctx.session_id.clone()),
            subagent_run_id: self.subagent_run_id.clone(),
            scope: TerminalScope::Session,
            kind,
            label: str_arg(args, "label").map(str::to_string),
            working_dir,
            shell_id: str_arg(args, "shell")
                .map(str::to_string)
                .or(cfg.default_shell_id),
            command,
            size,
            user_owned: false,
            load_user_profile: cfg.load_user_profile_for_agent,
            allow_wsl_for_agent: cfg.allow_wsl_for_agent,
            os_containment_enabled: cfg.os_containment_enabled,
            workspace_roots: roots.to_vec(),
            protected_system_roots: protected_roots,
            worker_label: None,
            worktree_branch: None,
            extra_env: std::collections::BTreeMap::new(),
            custom_shell: cfg.custom_shell,
        }) {
            Ok(m) => m,
            Err(err) => {
                return ToolExecutionOutcome::Error {
                    message: err.to_string(),
                };
            }
        };

        let wait_ms = u64_arg(args, "wait_ready_ms")
            .unwrap_or(2_500)
            .clamp(100, 15_000);
        let secrets = self.known_secret_literals();
        let wait_res = manager
            .wait_for(
                &meta.id,
                Some(&ctx.session_id),
                TerminalWaitRequest {
                    until_prompt: kind == TerminalKind::Shell,
                    until_exit: kind == TerminalKind::Task,
                    until_idle_ms: if kind == TerminalKind::Task {
                        Some(wait_ms.min(1_500))
                    } else {
                        None
                    },
                    timeout_secs: Some(wait_ms.div_ceil(1_000)),
                    ..Default::default()
                },
                cancel,
                self.steering_wake.clone(),
                &secrets,
            )
            .await;

        let (activity, snap) = match wait_res {
            Ok(out) => (out.activity, out.snapshot),
            Err(_) => {
                let s = manager
                    .read_snapshot(
                        &meta.id,
                        Some(&ctx.session_id),
                        &TerminalReadRequest::default(),
                        &secrets,
                    )
                    .unwrap_or(seri_terminal::TerminalReadSnapshot {
                        terminal_id: meta.id.clone(),
                        view: TerminalReadView::Screen,
                        activity: meta.activity.clone(),
                        size: meta.size,
                        cursor_row: 0,
                        cursor_col: 0,
                        alt_screen: false,
                        current_cwd: meta.current_cwd.clone(),
                        content: String::new(),
                        truncated: false,
                        concealed_cells_stripped: 0,
                        cursor_seq: 0,
                    });
                (meta.activity.clone(), s)
            }
        };

        let envelope = self.sanitize_and_wrap_terminal_snapshot(&snap, None, meta.exit_code);
        let body = format!(
            "Opened terminal {} ({}, shell={}, cwd={})\nstate: {:?}\n{envelope}",
            meta.id, meta.label, meta.shell_label, snap.current_cwd, activity
        );
        ToolExecutionOutcome::Ok {
            output_preview: format!("Opened {} ({})", meta.id, meta.label),
            output: cap_tool_result(&body),
        }
    }

    async fn exec_terminal_exec(
        &self,
        args: &Value,
        roots: &[PathBuf],
        ctx: &ToolCallContext,
        cancel: CancellationToken,
    ) -> ToolExecutionOutcome {
        if self.workspace_overlay.is_some() {
            return ToolExecutionOutcome::Denied {
                kind: DenialKind::Blocked,
                reason: "Interactive terminals are disabled during isolated OverlayCow turns."
                    .to_string(),
                is_destructive: false,
                withhold_arguments: false,
            };
        }
        let Some(manager) = &self.terminal_manager else {
            return ToolExecutionOutcome::Error {
                message: "Native Terminal manager is not enabled in this runtime.".to_string(),
            };
        };
        let Some(command) = str_arg(args, "command") else {
            return invalid_arg("terminal_exec requires a non-empty \"command\" string");
        };

        let terminal_id = if let Some(tid) = str_arg(args, "terminal_id") {
            tid.to_string()
        } else if let Some(existing) =
            manager
                .list_for_session(&ctx.session_id)
                .into_iter()
                .find(|m| {
                    m.kind == TerminalKind::Shell
                        && m.activity.is_alive()
                        && !m.lease.is_user_writable()
                })
        {
            existing.id
        } else {
            let working_dir = match parse_terminal_tool_dir(str_arg(args, "working_dir"), roots) {
                Ok(dir) => dir,
                Err(msg) => {
                    return ToolExecutionOutcome::Denied {
                        kind: DenialKind::Blocked,
                        reason: msg,
                        is_destructive: false,
                        withhold_arguments: false,
                    };
                }
            };
            let protected_roots = self
                .gate_context
                .lock()
                .await
                .protected_system_roots
                .clone();
            if !protected_roots.is_empty() && is_inside_roots(&working_dir, &protected_roots) {
                return ToolExecutionOutcome::Denied {
                    kind: DenialKind::Blocked,
                    reason: format!(
                        "Terminal working_dir \"{}\" targets Seri's protected data directory and is permanently blocked.",
                        working_dir.display()
                    ),
                    is_destructive: false,
                    withhold_arguments: true,
                };
            }
            let cfg = self.terminal_config_snapshot();
            let opened = match manager.open(CreateTerminalRequest {
                project_id: ctx.project_id.clone(),
                session_id: Some(ctx.session_id.clone()),
                subagent_run_id: self.subagent_run_id.clone(),
                scope: TerminalScope::Session,
                kind: TerminalKind::Shell,
                label: Some("Shell".to_string()),
                working_dir,
                shell_id: cfg.default_shell_id,
                command: None,
                size: TerminalSize::default(),
                user_owned: false,
                load_user_profile: cfg.load_user_profile_for_agent,
                allow_wsl_for_agent: cfg.allow_wsl_for_agent,
                os_containment_enabled: cfg.os_containment_enabled,
                workspace_roots: roots.to_vec(),
                protected_system_roots: protected_roots,
                worker_label: None,
                worktree_branch: None,
                extra_env: std::collections::BTreeMap::new(),
                custom_shell: cfg.custom_shell,
            }) {
                Ok(m) => m,
                Err(err) => {
                    return ToolExecutionOutcome::Error {
                        message: err.to_string(),
                    };
                }
            };
            let _ = manager
                .wait_for(
                    &opened.id,
                    Some(&ctx.session_id),
                    TerminalWaitRequest {
                        until_prompt: true,
                        timeout_secs: Some(10),
                        ..Default::default()
                    },
                    cancel.clone(),
                    self.steering_wake.clone(),
                    &[],
                )
                .await;
            opened.id
        };

        let meta = match manager.get_meta(&terminal_id) {
            Ok(m) => m,
            Err(err) => {
                return ToolExecutionOutcome::Error {
                    message: err.to_string(),
                };
            }
        };

        // Re-screen command against the terminal's LIVE OS CWD (preventing `cd ..` drift bypass!).
        let live_cwd = PathBuf::from(&meta.current_cwd);
        let live_analysis = analyze_shell_command_in_dir(command, Some(&live_cwd), roots);
        if let Some(hit) = &live_analysis.catastrophic_hit {
            return ToolExecutionOutcome::Denied {
                kind: DenialKind::Blocked,
                reason: catastrophic_deny_reason("terminal_exec", hit),
                is_destructive: true,
                withhold_arguments: true,
            };
        }
        if !roots.is_empty() && !is_inside_roots(&live_cwd, roots) {
            return ToolExecutionOutcome::Denied {
                kind: DenialKind::Blocked,
                reason: format!(
                    "Terminal live working directory \"{}\" drifted outside authorized workspace roots.",
                    live_cwd.display()
                ),
                is_destructive: false,
                withhold_arguments: false,
            };
        }

        if let Err(outcome) = self
            .run_before_mutation(
                ctx,
                "terminal_exec",
                MutationTarget::Shell {
                    command: command.to_string(),
                    working_dir: live_cwd,
                    workspace_roots: roots.to_vec(),
                },
            )
            .await
        {
            return outcome;
        }

        if let Err(err) = manager.dispatch_agent_command(
            &terminal_id,
            &ctx.session_id,
            command,
            None,
            Some(ctx.tool_call_id.clone()),
        ) {
            return ToolExecutionOutcome::Error {
                message: err.to_string(),
            };
        }

        let secrets = self.known_secret_literals();
        let wait_req = TerminalWaitRequest {
            until_prompt: true,
            until_exit: true,
            until_pattern: str_arg(args, "wait_for_pattern").map(str::to_string),
            until_port_open: parse_json_u16(args, "wait_for_port"),
            until_idle_ms: None,
            timeout_secs: u64_arg(args, "timeout_secs").or(Some(30)),
        };

        let outcome = match manager
            .wait_for(
                &terminal_id,
                Some(&ctx.session_id),
                wait_req,
                cancel,
                self.steering_wake.clone(),
                &secrets,
            )
            .await
        {
            Ok(out) => out,
            Err(seri_terminal::TerminalError::Cancelled) => {
                let _ = manager.send_signal(&terminal_id, TerminalSignal::Sigint);
                return ToolExecutionOutcome::Error {
                    message: "Command execution cancelled (sent SIGINT to terminal).".to_string(),
                };
            }
            Err(err) => {
                return ToolExecutionOutcome::Error {
                    message: err.to_string(),
                };
            }
        };

        if matches!(
            outcome.trigger,
            TerminalWaitTrigger::PromptReady | TerminalWaitTrigger::Exited
        ) {
            self.eol_cache.clear();
            self.terminal_input_acc.clear(&terminal_id);
        }

        let zones = manager.command_zones(&terminal_id).unwrap_or_default();
        let last_zone = zones.last();
        let exit_code = outcome
            .exit_code
            .or_else(|| last_zone.and_then(|z| z.exit_code));
        let fg = manager
            .inspect_foreground(&terminal_id)
            .ok()
            .and_then(|i| i.foreground_process);

        let envelope =
            self.sanitize_and_wrap_terminal_snapshot(&outcome.snapshot, fg.as_deref(), exit_code);
        let hint = match &outcome.activity {
            TerminalActivityState::AwaitingInput {
                sensitive: true, ..
            } => "\n[Hint: Sensitive password/2FA prompt detected. Call terminal_request_human(reason='secret-prompt') — do not send secrets via terminal_send_input.]",
            TerminalActivityState::AwaitingInput {
                sensitive: false, ..
            } => "\n[Hint: Interactive prompt detected. Respond with terminal_send_input or hand off via terminal_request_human.]",
            TerminalActivityState::AltScreenTui { .. } => {
                "\n[Hint: Full-screen TUI active. Use terminal_send_input, terminal_signal, or terminal_request_human.]"
            }
            _ => "",
        };

        let status_label = format!("{:?}", outcome.trigger);
        let exit_desc = exit_code
            .map(|c| format!("exit {c}"))
            .unwrap_or_else(|| "running".to_string());
        let body = format!(
            "terminal_id: {terminal_id}\nstatus: {status_label} ({exit_desc})\ncwd: {}\n{envelope}{hint}",
            outcome.snapshot.current_cwd
        );
        ToolExecutionOutcome::Ok {
            output_preview: format!("{terminal_id}: {status_label} ({exit_desc})"),
            output: cap_tool_result(&body),
        }
    }

    async fn exec_terminal_send_input(
        &self,
        args: &Value,
        roots: &[PathBuf],
        ctx: &ToolCallContext,
        cancel: &CancellationToken,
    ) -> ToolExecutionOutcome {
        if self.workspace_overlay.is_some() {
            return ToolExecutionOutcome::Denied {
                kind: DenialKind::Blocked,
                reason: "Interactive terminals are disabled during isolated OverlayCow turns."
                    .to_string(),
                is_destructive: false,
                withhold_arguments: false,
            };
        }
        let Some(manager) = &self.terminal_manager else {
            return ToolExecutionOutcome::Error {
                message: "Native Terminal manager is not enabled in this runtime.".to_string(),
            };
        };
        let Some(terminal_id) = str_arg(args, "terminal_id") else {
            return invalid_arg("terminal_send_input requires a non-empty \"terminal_id\"");
        };

        // Invariant PTY-1: Hard-block interactive keystrokes at shell prompts.
        if manager.is_at_shell_prompt(terminal_id).unwrap_or(false) {
            return ToolExecutionOutcome::Denied {
                kind: DenialKind::Blocked,
                reason: "terminal_send_input is blocked while the terminal is at a shell prompt. Use terminal_exec for structured shell commands."
                    .to_string(),
                is_destructive: false,
                withhold_arguments: false,
            };
        }
        let os_info = match manager.inspect_foreground(terminal_id) {
            Ok(info) => info,
            Err(err) => {
                return ToolExecutionOutcome::Error {
                    message: err.to_string(),
                };
            }
        };
        if let Some(ref fg_proc) = os_info.foreground_process {
            if is_shell_process_name(fg_proc) {
                return ToolExecutionOutcome::Denied {
                    kind: DenialKind::Blocked,
                    reason: format!(
                        "terminal_send_input is blocked when foreground process is shell '{fg_proc}'. Use terminal_exec instead."
                    ),
                    is_destructive: false,
                    withhold_arguments: false,
                };
            }
        }

        // Invariant PTY-2: Hard-block on no-echo / password prompts -> force zero-knowledge handoff.
        let secrets = self.known_secret_literals();
        let pre_snap = manager
            .read_snapshot(
                terminal_id,
                Some(&ctx.session_id),
                &TerminalReadRequest {
                    view: TerminalReadView::Screen,
                    limit_lines: 40,
                    advance_cursor: false,
                    ..Default::default()
                },
                &secrets,
            )
            .ok();
        let last_line = pre_snap
            .as_ref()
            .and_then(|s| s.content.lines().rev().find(|l| !l.trim().is_empty()))
            .unwrap_or("");
        if os_info.echo_disabled == Some(true) || looks_like_secret_prompt(last_line) {
            return ToolExecutionOutcome::Denied {
                kind: DenialKind::Blocked,
                reason: "Secret/no-echo prompt detected. Call terminal_request_human(reason='secret-prompt') so the user can enter credentials privately."
                    .to_string(),
                is_destructive: false,
                withhold_arguments: true,
            };
        }

        let text = args.get("text").and_then(Value::as_str);
        let key = str_arg(args, "key");
        let submit = bool_arg(args, "submit").unwrap_or(false);
        if text.is_none() && key.is_none() && !submit {
            return invalid_arg(
                "terminal_send_input requires at least one of \"text\", \"key\", or \"submit: true\"",
            );
        }

        if let Some(raw_text) = text {
            if let Err(msg) = validate_interactive_input_text(raw_text) {
                return ToolExecutionOutcome::Denied {
                    kind: DenialKind::Blocked,
                    reason: msg,
                    is_destructive: false,
                    withhold_arguments: true,
                };
            }
            let rolling = self
                .terminal_input_acc
                .push_and_snapshot(terminal_id, raw_text);
            let live_cwd = pre_snap
                .as_ref()
                .map(|s| PathBuf::from(&s.current_cwd))
                .or_else(|| roots.first().cloned());
            for payload_to_screen in [raw_text, rolling.as_str()] {
                let analysis =
                    analyze_shell_command_in_dir(payload_to_screen, live_cwd.as_deref(), roots);
                if let Some(hit) = &analysis.catastrophic_hit {
                    return ToolExecutionOutcome::Denied {
                        kind: DenialKind::Blocked,
                        reason: catastrophic_deny_reason("terminal_send_input", hit),
                        is_destructive: true,
                        withhold_arguments: true,
                    };
                }
                if let Err(hit) =
                    screen_containment("terminal_send_input", &json!({ "text": payload_to_screen }))
                {
                    return ToolExecutionOutcome::Denied {
                        kind: DenialKind::Containment,
                        reason: hit.deny_reason("terminal_send_input"),
                        is_destructive: false,
                        withhold_arguments: true,
                    };
                }
            }
        }

        // Invariant PTY-3: Class-R REPLs / editors / pagers require explicit human approval even
        // in Auto mode, and are hard-denied under untrusted / scheduled / connector turns.
        if let Some(ref fg_proc) = os_info.foreground_process {
            if is_class_r_interactive_process(fg_proc) {
                let (untrusted_blocked, mode) = {
                    let g = self.gate_context.lock().await;
                    (
                        g.turn_origin.is_strict_external_connector()
                            || g.turn_origin.is_scheduled()
                            || g.tainted_untrusted,
                        g.policy.mode,
                    )
                };
                if untrusted_blocked {
                    return ToolExecutionOutcome::Denied {
                        kind: DenialKind::Blocked,
                        reason: format!(
                            "Interactive input into code-execution process '{fg_proc}' is blocked in tainted, scheduled, or external connector turns."
                        ),
                        is_destructive: false,
                        withhold_arguments: true,
                    };
                }
                if mode != crate::policy::PermissionMode::Turbo {
                    if self.headless_deny_approvals {
                        return ToolExecutionOutcome::Denied {
                            kind: DenialKind::Blocked,
                            reason: format!(
                                "Interactive input into '{fg_proc}' requires human approval."
                            ),
                            is_destructive: false,
                            withhold_arguments: true,
                        };
                    }
                    let interrupt_id = Uuid::new_v4().to_string();
                    let req = InterruptRequest::PermissionApproval {
                        interrupt_id: interrupt_id.clone(),
                        call_id: ctx.tool_call_id.clone(),
                        tool_name: "terminal_send_input".to_string(),
                        category: "shell".to_string(),
                        summary: format!("Send interactive input to {fg_proc} ({terminal_id})"),
                        detail: serde_json::to_string_pretty(args).unwrap_or_default(),
                        allow_project_grant: false,
                        suggested_shell_prefix: None,
                    };
                    if let Some(cb) = &self.on_interrupt {
                        cb(ctx, InterruptLifecycleEvent::Requested(req.clone()));
                    }
                    let reply = self
                        .interrupt_gate
                        .request(&ctx.session_id, req, cancel)
                        .await;
                    if let Some(cb) = &self.on_interrupt {
                        cb(
                            ctx,
                            InterruptLifecycleEvent::Resolved {
                                interrupt_id: interrupt_id.clone(),
                            },
                        );
                    }
                    match reply {
                        Ok(InterruptResponse::PermissionDecision {
                            decision: PermissionDecisionKind::AllowOnce,
                            ..
                        }) => {}
                        _ => {
                            return ToolExecutionOutcome::Denied {
                                kind: DenialKind::Declined,
                                reason: format!(
                                    "User declined interactive input into '{fg_proc}'."
                                ),
                                is_destructive: false,
                                withhold_arguments: true,
                            };
                        }
                    }
                }
            }
        }

        let mut bytes = Vec::new();
        if let Some(raw_text) = text {
            bytes.extend_from_slice(raw_text.as_bytes());
        }
        if let Some(key_name) = key {
            match map_allowed_special_key(key_name) {
                Ok(seq) => bytes.extend_from_slice(seq),
                Err(msg) => return invalid_arg(&msg),
            }
        }
        if submit {
            bytes.push(b'\r');
        }

        if let Err(err) = manager.dispatch_agent_input(terminal_id, &ctx.session_id, &bytes) {
            return ToolExecutionOutcome::Error {
                message: err.to_string(),
            };
        }

        let settle_ms = u64_arg(args, "settle_ms").unwrap_or(400).clamp(50, 5_000);
        tokio::time::sleep(Duration::from_millis(settle_ms)).await;

        let snap = match manager.read_snapshot(
            terminal_id,
            Some(&ctx.session_id),
            &TerminalReadRequest::default(),
            &secrets,
        ) {
            Ok(s) => s,
            Err(err) => {
                return ToolExecutionOutcome::Error {
                    message: err.to_string(),
                };
            }
        };
        let envelope = self.sanitize_and_wrap_terminal_snapshot(
            &snap,
            os_info.foreground_process.as_deref(),
            None,
        );
        ToolExecutionOutcome::Ok {
            output_preview: format!("Sent input to {terminal_id}"),
            output: cap_tool_result(&envelope),
        }
    }

    async fn exec_terminal_read(
        &self,
        args: &Value,
        ctx: &ToolCallContext,
    ) -> ToolExecutionOutcome {
        let Some(manager) = &self.terminal_manager else {
            return ToolExecutionOutcome::Error {
                message: "Native Terminal manager is not enabled in this runtime.".to_string(),
            };
        };
        let Some(terminal_id) = str_arg(args, "terminal_id") else {
            return invalid_arg("terminal_read requires a non-empty \"terminal_id\"");
        };
        let view = match str_arg(args, "view").unwrap_or("auto") {
            "delta" => TerminalReadView::Delta,
            "screen" => TerminalReadView::Screen,
            "scrollback" => TerminalReadView::Scrollback,
            "raw" => TerminalReadView::Raw,
            _ => TerminalReadView::Auto,
        };
        let req = TerminalReadRequest {
            view,
            command_id: str_arg(args, "command_id").map(str::to_string),
            offset_from_end: parse_json_u32(args, "offset_from_end").unwrap_or(0),
            limit_lines: parse_json_u32(args, "limit_lines").unwrap_or(120),
            advance_cursor: matches!(view, TerminalReadView::Auto | TerminalReadView::Delta),
        };
        let secrets = self.known_secret_literals();
        let snap = match manager.read_snapshot(terminal_id, Some(&ctx.session_id), &req, &secrets) {
            Ok(s) => s,
            Err(err) => {
                return ToolExecutionOutcome::Error {
                    message: err.to_string(),
                };
            }
        };
        let fg = manager
            .inspect_foreground(terminal_id)
            .ok()
            .and_then(|i| i.foreground_process);
        let exit_code = manager.get_meta(terminal_id).ok().and_then(|m| m.exit_code);
        let envelope = self.sanitize_and_wrap_terminal_snapshot(&snap, fg.as_deref(), exit_code);
        ToolExecutionOutcome::Ok {
            output_preview: format!("Read {terminal_id} ({:?})", snap.view),
            output: cap_tool_result(&envelope),
        }
    }

    async fn exec_terminal_wait(
        &self,
        args: &Value,
        ctx: &ToolCallContext,
        cancel: CancellationToken,
    ) -> ToolExecutionOutcome {
        let Some(manager) = &self.terminal_manager else {
            return ToolExecutionOutcome::Error {
                message: "Native Terminal manager is not enabled in this runtime.".to_string(),
            };
        };
        let Some(terminal_id) = str_arg(args, "terminal_id") else {
            return invalid_arg("terminal_wait requires a non-empty \"terminal_id\"");
        };
        let req = TerminalWaitRequest {
            until_prompt: bool_arg(args, "until_prompt").unwrap_or(false),
            until_exit: bool_arg(args, "until_exit").unwrap_or(false),
            until_pattern: str_arg(args, "until_pattern").map(str::to_string),
            until_port_open: parse_json_u16(args, "until_port_open"),
            until_idle_ms: u64_arg(args, "until_idle_ms"),
            timeout_secs: u64_arg(args, "timeout_secs"),
        };
        let secrets = self.known_secret_literals();
        match manager
            .wait_for(
                terminal_id,
                Some(&ctx.session_id),
                req,
                cancel,
                self.steering_wake.clone(),
                &secrets,
            )
            .await
        {
            Ok(outcome) => {
                let fg = manager
                    .inspect_foreground(terminal_id)
                    .ok()
                    .and_then(|i| i.foreground_process);
                let envelope = self.sanitize_and_wrap_terminal_snapshot(
                    &outcome.snapshot,
                    fg.as_deref(),
                    outcome.exit_code,
                );
                let body = format!(
                    "terminal_id: {terminal_id}\ntrigger: {:?}\nstate: {:?}\n{envelope}",
                    outcome.trigger, outcome.activity
                );
                ToolExecutionOutcome::Ok {
                    output_preview: format!("{terminal_id}: {:?}", outcome.trigger),
                    output: cap_tool_result(&body),
                }
            }
            Err(err) => ToolExecutionOutcome::Error {
                message: err.to_string(),
            },
        }
    }

    async fn exec_terminal_signal(
        &self,
        args: &Value,
        ctx: &ToolCallContext,
    ) -> ToolExecutionOutcome {
        let Some(manager) = &self.terminal_manager else {
            return ToolExecutionOutcome::Error {
                message: "Native Terminal manager is not enabled in this runtime.".to_string(),
            };
        };
        let Some(terminal_id) = str_arg(args, "terminal_id") else {
            return invalid_arg("terminal_signal requires a non-empty \"terminal_id\"");
        };
        let Some(action) = str_arg(args, "action") else {
            return invalid_arg("terminal_signal requires an \"action\" string");
        };

        // Ensure session owns/may access this terminal before signalling
        if let Ok(meta) = manager.get_meta(terminal_id) {
            if !meta.lease.allows_agent_read(&ctx.session_id) || meta.lease.is_user_writable() {
                return ToolExecutionOutcome::Denied {
                    kind: DenialKind::Blocked,
                    reason: format!(
                        "Cannot signal terminal '{terminal_id}' while controlled by the user."
                    ),
                    is_destructive: false,
                    withhold_arguments: false,
                };
            }
        }

        let res = match action.trim().to_ascii_lowercase().as_str() {
            "sigint" | "interrupt" => manager
                .send_signal(terminal_id, TerminalSignal::Sigint)
                .map(|()| format!("Sent SIGINT (Ctrl+C) to {terminal_id}.")),
            "eof" => manager
                .send_signal(terminal_id, TerminalSignal::Eof)
                .map(|()| format!("Sent EOF to {terminal_id}.")),
            "suspend" => manager
                .send_signal(terminal_id, TerminalSignal::Suspend)
                .map(|()| format!("Sent suspend to {terminal_id}.")),
            "resize" => {
                let cols = parse_json_u16(args, "cols").unwrap_or(120);
                let rows = parse_json_u16(args, "rows").unwrap_or(36);
                manager
                    .resize(terminal_id, TerminalSize { cols, rows })
                    .map(|()| format!("Resized {terminal_id} to {cols}x{rows}."))
            }
            "close" | "kill" => {
                self.terminal_input_acc.clear(terminal_id);
                manager
                    .close_terminal(terminal_id)
                    .await
                    .map(|()| format!("Closed terminal {terminal_id}."))
            }
            other => {
                return invalid_arg(&format!("Unsupported terminal_signal action '{other}'"));
            }
        };

        match res {
            Ok(msg) => ToolExecutionOutcome::Ok {
                output_preview: msg.clone(),
                output: msg,
            },
            Err(err) => ToolExecutionOutcome::Error {
                message: err.to_string(),
            },
        }
    }

    async fn exec_terminal_list(&self, ctx: &ToolCallContext) -> ToolExecutionOutcome {
        let Some(manager) = &self.terminal_manager else {
            return ToolExecutionOutcome::Error {
                message: "Native Terminal manager is not enabled in this runtime.".to_string(),
            };
        };
        let list = manager.list_for_session(&ctx.session_id);
        if list.is_empty() {
            return ToolExecutionOutcome::Ok {
                output_preview: "No active terminals".to_string(),
                output: "No terminals are currently open for this session.".to_string(),
            };
        }
        let lines: Vec<String> = list
            .iter()
            .map(|m| {
                format!(
                    "- {} [{}] kind={:?} shell={} cwd={} state={:?} unread={}",
                    m.id, m.label, m.kind, m.shell_label, m.current_cwd, m.activity, m.unread_lines
                )
            })
            .collect();
        ToolExecutionOutcome::Ok {
            output_preview: format!("{} terminal(s)", list.len()),
            output: lines.join("\n"),
        }
    }

    async fn exec_terminal_request_human(
        &self,
        args: &Value,
        ctx: &ToolCallContext,
        cancel: &CancellationToken,
    ) -> ToolExecutionOutcome {
        let Some(manager) = &self.terminal_manager else {
            return ToolExecutionOutcome::Error {
                message: "Native Terminal manager is not enabled in this runtime.".to_string(),
            };
        };
        let Some(terminal_id) = str_arg(args, "terminal_id") else {
            return invalid_arg("terminal_request_human requires a non-empty \"terminal_id\"");
        };
        let reason = match str_arg(args, "reason")
            .unwrap_or("manual-step")
            .trim()
            .to_ascii_lowercase()
            .as_str()
        {
            "secret-prompt" | "password" | "sudo" | "secret" => TerminalHandoffReason::SecretPrompt,
            "interactive-auth" | "auth" | "2fa" | "otp" => TerminalHandoffReason::InteractiveAuth,
            "tui-interaction" | "tui" => TerminalHandoffReason::TuiInteraction,
            _ => TerminalHandoffReason::ManualStep,
        };
        let title = str_arg(args, "title")
            .unwrap_or("Terminal input needed")
            .to_string();
        let instructions = str_arg(args, "instructions")
            .unwrap_or(
                "Open the terminal split pane, complete the prompt, then click Done, continue.",
            )
            .to_string();
        let secret_blind = matches!(
            reason,
            TerminalHandoffReason::SecretPrompt | TerminalHandoffReason::InteractiveAuth
        );

        let interrupt_id = Uuid::new_v4().to_string();
        if let Err(err) = manager.pause_for_human(
            terminal_id,
            &ctx.session_id,
            interrupt_id.clone(),
            reason,
            secret_blind,
        ) {
            return ToolExecutionOutcome::Error {
                message: err.to_string(),
            };
        }

        let detected_prompt = manager
            .get_meta(terminal_id)
            .ok()
            .and_then(|m| match m.activity {
                TerminalActivityState::AwaitingInput { prompt_tail, .. }
                    if !prompt_tail.is_empty() =>
                {
                    Some(prompt_tail)
                }
                _ => None,
            });

        let request = InterruptRequest::TerminalHandoff {
            interrupt_id: interrupt_id.clone(),
            terminal_id: terminal_id.to_string(),
            reason,
            title: title.clone(),
            instructions,
            detected_prompt,
        };
        if let Some(cb) = &self.on_interrupt {
            cb(ctx, InterruptLifecycleEvent::Requested(request.clone()));
        }

        let response = self
            .interrupt_gate
            .request(&ctx.session_id, request, cancel)
            .await;

        if let Some(cb) = &self.on_interrupt {
            cb(
                ctx,
                InterruptLifecycleEvent::Resolved {
                    interrupt_id: interrupt_id.clone(),
                },
            );
        }

        let _ = manager.hand_back_to_agent(terminal_id, &ctx.session_id);

        match response {
            Ok(InterruptResponse::TerminalHandoffDecision { action, note }) => {
                let user_note = note
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(|n| format!("User note: {n}\n"))
                    .unwrap_or_default();
                match action {
                    TerminalHandoffAction::Continue => {
                        if secret_blind {
                            ToolExecutionOutcome::Ok {
                                output_preview: format!(
                                    "Continued after secret-blind handoff ({title})"
                                ),
                                output: format!(
                                    "User completed the secret-blind terminal step and returned control (output during secret-blind quarantine withheld).\n{user_note}"
                                ),
                            }
                        } else {
                            let secrets = self.known_secret_literals();
                            let fresh = manager
                                .read_snapshot(
                                    terminal_id,
                                    Some(&ctx.session_id),
                                    &TerminalReadRequest {
                                        view: TerminalReadView::Screen,
                                        limit_lines: 80,
                                        advance_cursor: false,
                                        ..Default::default()
                                    },
                                    &secrets,
                                )
                                .map(|s| self.sanitize_and_wrap_terminal_snapshot(&s, None, None))
                                .unwrap_or_default();
                            ToolExecutionOutcome::Ok {
                                output_preview: format!(
                                    "Continued after terminal handoff ({title})"
                                ),
                                output: cap_tool_result(&format!(
                                    "User completed the manual terminal step and returned control.\n{user_note}{fresh}"
                                )),
                            }
                        }
                    }
                    TerminalHandoffAction::Cancel => ToolExecutionOutcome::Ok {
                        output_preview: format!("User cancelled terminal handoff ({title})"),
                        output: format!(
                            "User cancelled the manual terminal step ({title}).\n{user_note}Do not retry the blocked step without asking."
                        ),
                    },
                }
            }
            Err(CoreError::Cancelled) => ToolExecutionOutcome::Error {
                message: "Terminal handoff cancelled.".to_string(),
            },
            Err(err) => ToolExecutionOutcome::Error {
                message: format!("Terminal handoff aborted: {err}"),
            },
            Ok(_) => ToolExecutionOutcome::Error {
                message: "Unexpected interrupt response variant for terminal handoff.".to_string(),
            },
        }
    }

    async fn exec_web_fetch(
        &self,
        args: &Value,
        cancel: CancellationToken,
    ) -> ToolExecutionOutcome {
        let Some(url) = str_arg(args, "url") else {
            return invalid_arg("web_fetch requires a non-empty \"url\" string");
        };
        match web_fetch(&self.http_client, url, cancel).await {
            Ok(out) => {
                let mut inner = format!(
                    "URL: {}\nStatus: {}\nContent-Type: {}\n\n{}",
                    out.final_url, out.status, out.content_type, out.content
                );
                if is_web_fetch_blocked_output(&inner) {
                    let pivot_note = if self.browser_manager.is_some() {
                        "\n\n[Hint: Static HTTP fetch appears blocked or JavaScript-gated. Pivot to browser_open for full Chromium rendering, or web_search for an alternate source.]"
                    } else {
                        "\n\n[Hint: Static HTTP fetch appears blocked or JavaScript-gated. Pivot to web_search or an alternate primary source.]"
                    };
                    inner.push_str(pivot_note);
                }
                let formatted = cap_tool_result(&wrap_untrusted_external_content(
                    "web_fetch",
                    Some(&out.final_url),
                    &seri_storage::redact::redact_text(&inner).text,
                ));
                ToolExecutionOutcome::Ok {
                    output_preview: format!("HTTP {} ({})", out.status, out.final_url),
                    output: formatted,
                }
            }
            Err(ToolError::Containment(reason)) => ToolExecutionOutcome::Denied {
                kind: DenialKind::Containment,
                reason,
                is_destructive: false,
                withhold_arguments: true,
            },
            Err(err) => ToolExecutionOutcome::Error {
                message: err.to_string(),
            },
        }
    }

    async fn exec_web_search(
        &self,
        args: &Value,
        cancel: CancellationToken,
    ) -> ToolExecutionOutcome {
        let Some(query) = str_arg(args, "query") else {
            return invalid_arg("web_search requires a non-empty \"query\" string");
        };
        let max_results = usize_arg(args, "max_results");
        let config = self
            .web_search_config
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .clone();

        match web_search(&self.http_client, &config, query, max_results, cancel).await {
            Ok(results) => {
                let body = if results.is_empty() {
                    "(no search results)".to_string()
                } else {
                    results
                        .iter()
                        .enumerate()
                        .map(|(idx, r)| {
                            if r.snippet.is_empty() {
                                format!("{}. {}\n   URL: {}", idx + 1, r.title, r.url)
                            } else {
                                format!(
                                    "{}. {}\n   URL: {}\n   {}",
                                    idx + 1,
                                    r.title,
                                    r.url,
                                    r.snippet
                                )
                            }
                        })
                        .collect::<Vec<_>>()
                        .join("\n\n")
                };
                let wrapped = wrap_untrusted_external_content(
                    "web_search",
                    None,
                    &seri_storage::redact::redact_text(&body).text,
                );
                ToolExecutionOutcome::Ok {
                    output_preview: format!("Returned {} search result(s)", results.len()),
                    output: cap_tool_result(&wrapped),
                }
            }
            Err(err) => ToolExecutionOutcome::Error {
                message: err.to_string(),
            },
        }
    }

    async fn confirm_sensitive_browser_action(
        &self,
        tool_name: &str,
        current_url: &str,
        detail: String,
        ctx: &ToolCallContext,
        cancel: &CancellationToken,
    ) -> Result<(), ToolExecutionOutcome> {
        if !is_sensitive_auth_or_payment_url(current_url) {
            return Ok(());
        }
        let action_label = match tool_name {
            "browser_open" => "open this page",
            "browser_click" | "browser_click_point" => "click on this page",
            "browser_type" => "type on this page",
            "browser_press_key" => "press a key on this page",
            "browser_select" => "select an option on this page",
            _ => "continue on this page",
        };
        let interrupt_id = Uuid::new_v4().to_string();
        let request = InterruptRequest::PermissionApproval {
            interrupt_id: interrupt_id.clone(),
            call_id: ctx.tool_call_id.clone(),
            tool_name: tool_name.to_string(),
            category: "web-fetch".to_string(),
            summary: format!("Sensitive login or payment page — allow Seri to {action_label}?"),
            detail,
            allow_project_grant: false,
            suggested_shell_prefix: None,
        };
        if let Some(cb) = &self.on_interrupt {
            cb(ctx, InterruptLifecycleEvent::Requested(request.clone()));
        }
        let response = self
            .interrupt_gate
            .request(&ctx.session_id, request, cancel)
            .await;
        if let Some(cb) = &self.on_interrupt {
            cb(
                ctx,
                InterruptLifecycleEvent::Resolved {
                    interrupt_id: interrupt_id.clone(),
                },
            );
        }
        match response {
            Ok(InterruptResponse::PermissionDecision {
                decision: PermissionDecisionKind::AllowOnce,
                ..
            }) => Ok(()),
            Ok(InterruptResponse::PermissionDecision {
                decision: PermissionDecisionKind::Deny,
                note,
                ..
            }) => Err(ToolExecutionOutcome::Denied {
                kind: DenialKind::Declined,
                reason: note
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(|n| format!("User denied \"{tool_name}\" on sensitive page: {n}"))
                    .unwrap_or_else(|| {
                        format!("User denied \"{tool_name}\" on sensitive login/payment page.")
                    }),
                is_destructive: false,
                withhold_arguments: true,
            }),
            Err(CoreError::Cancelled) => Err(ToolExecutionOutcome::Error {
                message: "Browser action cancelled while awaiting sensitive-page confirmation."
                    .to_string(),
            }),
            _ => Err(ToolExecutionOutcome::Denied {
                kind: DenialKind::Blocked,
                reason: "Sensitive login/payment page requires explicit one-time confirmation."
                    .to_string(),
                is_destructive: false,
                withhold_arguments: true,
            }),
        }
    }

    fn format_browser_snapshot_block(&self, snap: &crate::browser::BrowserSnapshot) -> String {
        let (sanitized, injection_warning) = match &self.browser_text_sanitizer {
            Some(f) => f(&snap.tree_text),
            None => (
                seri_storage::redact::redact_text(&snap.tree_text).text,
                None,
            ),
        };
        let redacted_title = seri_storage::redact::redact_text(&snap.title).text;
        let safe_origin = snap
            .url
            .replace('&', "&amp;")
            .replace('"', "&quot;")
            .replace('<', "&lt;")
            .replace('>', "&gt;");
        let safe_title = redacted_title
            .replace('&', "&amp;")
            .replace('"', "&quot;")
            .replace('<', "&lt;")
            .replace('>', "&gt;");
        let safe_body = sanitized.replace("</browser_page_content>", "<\\/browser_page_content>");
        let mut sections = Vec::new();
        if let Some(warn) = injection_warning {
            sections.push(format!("[security notice: {warn}]"));
        }
        sections.push(format!(
            "<browser_page_content origin=\"{safe_origin}\" title=\"{safe_title}\" interactive_refs=\"{}\" untrusted=\"true\">\n{safe_body}\n</browser_page_content>",
            snap.element_count
        ));
        if detect_browser_captcha_or_bot_wall(&snap.url, &redacted_title, &sanitized) {
            sections.push(
                "[Hint: CAPTCHA or anti-bot verification gate detected on this page. Leave the browser here and call browser_request_human(reason=\"captcha\", title=..., instructions=...) so the user clears it and you can continue.]"
                    .to_string(),
            );
        }
        sections.join("\n")
    }

    async fn attach_browser_snapshot(
        &self,
        browser: &crate::browser::BrowserManager,
        session_id: &str,
        header: String,
        meta: Option<crate::browser::BrowserPageSummary>,
    ) -> String {
        let snap_res = match meta {
            Some(m) => browser.snapshot_with_meta(session_id, m).await,
            None => browser.snapshot(session_id).await,
        };
        match snap_res {
            Ok(snap) => {
                let block = self.format_browser_snapshot_block(&snap);
                cap_tool_result(&format!("{header}\n{block}"))
            }
            Err(_) => cap_tool_result(&header),
        }
    }

    async fn exec_browser_open(
        &self,
        args: &Value,
        ctx: &ToolCallContext,
        cancel: &CancellationToken,
    ) -> ToolExecutionOutcome {
        let Some(browser) = &self.browser_manager else {
            return ToolExecutionOutcome::Error {
                message: "Native Browser is not configured for this session.".to_string(),
            };
        };
        let Some(url) = str_arg(args, "url") else {
            return invalid_arg("browser_open requires a non-empty \"url\" string");
        };

        if let Err(denied) = self
            .confirm_sensitive_browser_action(
                "browser_open",
                url,
                format!("Open sensitive URL: {url}"),
                ctx,
                cancel,
            )
            .await
        {
            return denied;
        }

        match browser.open_url(&ctx.session_id, url, cancel).await {
            Ok(page) => {
                if let Some(cb) = &self.on_browser_changed {
                    cb(ctx, true, Some(&page.url));
                }
                let redacted_title = seri_storage::redact::redact_text(&page.title).text;
                let preview = format!(
                    "{} ({})",
                    if redacted_title.is_empty() {
                        "Opened page"
                    } else {
                        &redacted_title
                    },
                    page.url
                );
                let header = format!("Opened: {}\nTitle: {}", page.url, redacted_title);
                let output = self
                    .attach_browser_snapshot(browser, &ctx.session_id, header, Some(page))
                    .await;
                ToolExecutionOutcome::Ok {
                    output_preview: preview,
                    output,
                }
            }
            Err(ToolError::Containment(reason)) => ToolExecutionOutcome::Denied {
                kind: DenialKind::Containment,
                reason,
                is_destructive: false,
                withhold_arguments: true,
            },
            Err(err) => ToolExecutionOutcome::Error {
                message: err.to_string(),
            },
        }
    }

    async fn exec_browser_snapshot(&self, ctx: &ToolCallContext) -> ToolExecutionOutcome {
        let Some(browser) = &self.browser_manager else {
            return ToolExecutionOutcome::Error {
                message: "Native Browser is not configured for this session.".to_string(),
            };
        };

        match browser.snapshot(&ctx.session_id).await {
            Ok(snap) => {
                let body = self.format_browser_snapshot_block(&snap);
                ToolExecutionOutcome::Ok {
                    output_preview: format!(
                        "{} interactive element(s) ({})",
                        snap.element_count, snap.url
                    ),
                    output: cap_tool_result(&body),
                }
            }
            Err(err) => ToolExecutionOutcome::Error {
                message: err.to_string(),
            },
        }
    }

    async fn exec_browser_click(
        &self,
        args: &Value,
        ctx: &ToolCallContext,
        cancel: &CancellationToken,
    ) -> ToolExecutionOutcome {
        let Some(browser) = &self.browser_manager else {
            return ToolExecutionOutcome::Error {
                message: "Native Browser is not configured for this session.".to_string(),
            };
        };
        let Some(element_ref) = str_arg(args, "ref").or_else(|| str_arg(args, "element_ref"))
        else {
            return invalid_arg("browser_click requires a non-empty \"ref\" string (e.g. \"e1\")");
        };

        if let Some(current_url) = browser.current_url_for_session(&ctx.session_id).await {
            if let Err(outcome) = self
                .confirm_sensitive_browser_action(
                    "browser_click",
                    &current_url,
                    format!("Click [{element_ref}] on {current_url}"),
                    ctx,
                    cancel,
                )
                .await
            {
                return outcome;
            }
        }

        match browser.click_ref(&ctx.session_id, element_ref).await {
            Ok(page) => {
                if let Some(cb) = &self.on_browser_changed {
                    cb(ctx, true, Some(&page.url));
                }
                let redacted_title = seri_storage::redact::redact_text(&page.title).text;
                let preview = format!("Clicked {element_ref} ({})", page.url);
                let header = format!(
                    "Clicked {element_ref}.\nCurrent URL: {}\nTitle: {}",
                    page.url, redacted_title
                );
                let output = self
                    .attach_browser_snapshot(browser, &ctx.session_id, header, Some(page))
                    .await;
                ToolExecutionOutcome::Ok {
                    output_preview: preview,
                    output,
                }
            }
            Err(err) => ToolExecutionOutcome::Error {
                message: format!(
                    "{err} Pivot: inspect the latest [eN] refs, use browser_screenshot + browser_click_point for custom/covered widgets, try browser_press_key, or navigate directly via URL parameters."
                ),
            },
        }
    }

    async fn exec_browser_click_point(
        &self,
        args: &Value,
        ctx: &ToolCallContext,
        cancel: &CancellationToken,
    ) -> ToolExecutionOutcome {
        let Some(browser) = &self.browser_manager else {
            return ToolExecutionOutcome::Error {
                message: "Native Browser is not configured for this session.".to_string(),
            };
        };
        let Some(x) = args.get("x").and_then(Value::as_f64) else {
            return invalid_arg("browser_click_point requires a numeric \"x\" coordinate");
        };
        let Some(y) = args.get("y").and_then(Value::as_f64) else {
            return invalid_arg("browser_click_point requires a numeric \"y\" coordinate");
        };

        if let Some(current_url) = browser.current_url_for_session(&ctx.session_id).await {
            if let Err(outcome) = self
                .confirm_sensitive_browser_action(
                    "browser_click_point",
                    &current_url,
                    format!("Click ({:.0}, {:.0}) on {current_url}", x, y),
                    ctx,
                    cancel,
                )
                .await
            {
                return outcome;
            }
        }

        match browser.click_point(&ctx.session_id, x, y).await {
            Ok(page) => {
                if let Some(cb) = &self.on_browser_changed {
                    cb(ctx, true, Some(&page.url));
                }
                let redacted_title = seri_storage::redact::redact_text(&page.title).text;
                let preview = format!("Clicked ({:.0}, {:.0}) ({})", x, y, page.url);
                let header = format!(
                    "Clicked point ({:.0}, {:.0}).\nCurrent URL: {}\nTitle: {}",
                    x, y, page.url, redacted_title
                );
                let output = self
                    .attach_browser_snapshot(browser, &ctx.session_id, header, Some(page))
                    .await;
                ToolExecutionOutcome::Ok {
                    output_preview: preview,
                    output,
                }
            }
            Err(err) => ToolExecutionOutcome::Error {
                message: err.to_string(),
            },
        }
    }

    async fn exec_browser_press_key(
        &self,
        args: &Value,
        ctx: &ToolCallContext,
        cancel: &CancellationToken,
    ) -> ToolExecutionOutcome {
        let Some(browser) = &self.browser_manager else {
            return ToolExecutionOutcome::Error {
                message: "Native Browser is not configured for this session.".to_string(),
            };
        };
        let Some(key) = str_arg(args, "key") else {
            return invalid_arg(
                "browser_press_key requires a non-empty \"key\" string (e.g. \"Enter\", \"Escape\", \"ArrowDown\")",
            );
        };
        let modifiers = args
            .get("modifiers")
            .and_then(Value::as_i64)
            .map(|v| v.clamp(0, 15) as i32)
            .unwrap_or(0);

        if let Some(current_url) = browser.current_url_for_session(&ctx.session_id).await {
            if let Err(outcome) = self
                .confirm_sensitive_browser_action(
                    "browser_press_key",
                    &current_url,
                    format!("Press {key} on {current_url}"),
                    ctx,
                    cancel,
                )
                .await
            {
                return outcome;
            }
        }

        match browser.press_key(&ctx.session_id, key, modifiers).await {
            Ok(page) => {
                if let Some(cb) = &self.on_browser_changed {
                    cb(ctx, true, Some(&page.url));
                }
                let redacted_title = seri_storage::redact::redact_text(&page.title).text;
                let preview = format!("Pressed {key} ({})", page.url);
                let header = format!(
                    "Pressed key {key}.\nCurrent URL: {}\nTitle: {}",
                    page.url, redacted_title
                );
                let output = self
                    .attach_browser_snapshot(browser, &ctx.session_id, header, Some(page))
                    .await;
                ToolExecutionOutcome::Ok {
                    output_preview: preview,
                    output,
                }
            }
            Err(err) => ToolExecutionOutcome::Error {
                message: err.to_string(),
            },
        }
    }

    async fn exec_browser_select(
        &self,
        args: &Value,
        ctx: &ToolCallContext,
        cancel: &CancellationToken,
    ) -> ToolExecutionOutcome {
        let Some(browser) = &self.browser_manager else {
            return ToolExecutionOutcome::Error {
                message: "Native Browser is not configured for this session.".to_string(),
            };
        };
        let Some(element_ref) = str_arg(args, "ref").or_else(|| str_arg(args, "element_ref"))
        else {
            return invalid_arg("browser_select requires a non-empty \"ref\" string (e.g. \"e3\")");
        };
        let Some(value) = str_arg(args, "value").or_else(|| str_arg(args, "option")) else {
            return invalid_arg("browser_select requires a non-empty \"value\" option string");
        };

        if let Some(current_url) = browser.current_url_for_session(&ctx.session_id).await {
            if let Err(outcome) = self
                .confirm_sensitive_browser_action(
                    "browser_select",
                    &current_url,
                    format!("Select \"{value}\" in [{element_ref}] on {current_url}"),
                    ctx,
                    cancel,
                )
                .await
            {
                return outcome;
            }
        }

        match browser
            .select_ref(&ctx.session_id, element_ref, value)
            .await
        {
            Ok((page, selected)) => {
                if let Some(cb) = &self.on_browser_changed {
                    cb(ctx, true, Some(&page.url));
                }
                let redacted_title = seri_storage::redact::redact_text(&page.title).text;
                let preview = format!("Selected \"{selected}\" in {element_ref}");
                let header = format!(
                    "Selected \"{selected}\" in {element_ref}.\nCurrent URL: {}\nTitle: {}",
                    page.url, redacted_title
                );
                let output = self
                    .attach_browser_snapshot(browser, &ctx.session_id, header, Some(page))
                    .await;
                ToolExecutionOutcome::Ok {
                    output_preview: preview,
                    output,
                }
            }
            Err(err) => ToolExecutionOutcome::Error {
                message: err.to_string(),
            },
        }
    }

    async fn exec_browser_wait(
        &self,
        args: &Value,
        ctx: &ToolCallContext,
        cancel: &CancellationToken,
    ) -> ToolExecutionOutcome {
        let Some(browser) = &self.browser_manager else {
            return ToolExecutionOutcome::Error {
                message: "Native Browser is not configured for this session.".to_string(),
            };
        };
        let text = str_arg(args, "text");
        let text_gone = str_arg(args, "text_gone");
        let url_contains = str_arg(args, "url_contains");
        let timeout_ms = args.get("timeout_ms").and_then(Value::as_u64).unwrap_or(
            if text.is_none() && text_gone.is_none() && url_contains.is_none() {
                1_200
            } else {
                6_000
            },
        );

        match browser
            .wait_for(
                &ctx.session_id,
                text,
                text_gone,
                url_contains,
                timeout_ms,
                cancel,
            )
            .await
        {
            Ok(page) => {
                let redacted_title = seri_storage::redact::redact_text(&page.title).text;
                let preview = format!("Page ready ({})", page.url);
                let header = format!(
                    "Wait condition satisfied.\nCurrent URL: {}\nTitle: {}",
                    page.url, redacted_title
                );
                let output = self
                    .attach_browser_snapshot(browser, &ctx.session_id, header, Some(page))
                    .await;
                ToolExecutionOutcome::Ok {
                    output_preview: preview,
                    output,
                }
            }
            Err(err) => {
                let err_msg = err.to_string();
                if err_msg.contains("Timed out after") {
                    let attached = self
                        .attach_browser_snapshot(browser, &ctx.session_id, err_msg, None)
                        .await;
                    ToolExecutionOutcome::Error { message: attached }
                } else {
                    ToolExecutionOutcome::Error { message: err_msg }
                }
            }
        }
    }

    async fn exec_browser_request_human(
        &self,
        args: &Value,
        ctx: &ToolCallContext,
        cancel: &CancellationToken,
    ) -> ToolExecutionOutcome {
        let Some(browser) = &self.browser_manager else {
            return ToolExecutionOutcome::Error {
                message: "Native Browser is not configured for this session.".to_string(),
            };
        };

        let reason = match str_arg(args, "reason")
            .unwrap_or("manual-step")
            .trim()
            .to_ascii_lowercase()
            .as_str()
        {
            "login" | "sign-in" | "signin" | "auth" | "2fa" => BrowserHandoffReason::Login,
            "captcha" | "verification" | "challenge" => BrowserHandoffReason::Captcha,
            "payment" | "checkout" | "pay" => BrowserHandoffReason::Payment,
            "confirmation" | "confirm" | "review" => BrowserHandoffReason::Confirmation,
            _ => BrowserHandoffReason::ManualStep,
        };

        let title = str_arg(args, "title")
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string)
            .unwrap_or_else(|| match reason {
                BrowserHandoffReason::Login => "Sign in to continue".to_string(),
                BrowserHandoffReason::Captcha => "Complete verification".to_string(),
                BrowserHandoffReason::Payment => "Review and complete payment".to_string(),
                BrowserHandoffReason::Confirmation => "Review and confirm in browser".to_string(),
                BrowserHandoffReason::ManualStep => "Your turn in the browser".to_string(),
            });

        let instructions = str_arg(args, "instructions")
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string)
            .unwrap_or_else(|| {
                "Complete this step in the live browser view, then click Done, continue."
                    .to_string()
            });

        let current_url = browser.current_url_for_session(&ctx.session_id).await;
        if let Some(cb) = &self.on_browser_changed {
            cb(ctx, true, current_url.as_deref());
        }

        let interrupt_id = Uuid::new_v4().to_string();
        let request = InterruptRequest::BrowserHandoff {
            interrupt_id: interrupt_id.clone(),
            reason,
            title: title.clone(),
            instructions,
            current_url,
        };
        if let Some(cb) = &self.on_interrupt {
            cb(ctx, InterruptLifecycleEvent::Requested(request.clone()));
        }

        let response = self
            .interrupt_gate
            .request(&ctx.session_id, request, cancel)
            .await;

        if let Some(cb) = &self.on_interrupt {
            cb(
                ctx,
                InterruptLifecycleEvent::Resolved {
                    interrupt_id: interrupt_id.clone(),
                },
            );
        }

        match response {
            Ok(InterruptResponse::BrowserHandoffDecision { action, note }) => {
                let user_note = note
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(|n| format!("User note: {n}\n"))
                    .unwrap_or_default();
                match action {
                    BrowserHandoffAction::Continue => {
                        let fresh_state = match browser.snapshot(&ctx.session_id).await {
                            Ok(snap) => {
                                if let Some(cb) = &self.on_browser_changed {
                                    cb(ctx, true, Some(&snap.url));
                                }
                                self.format_browser_snapshot_block(&snap)
                            }
                            Err(_) => {
                                let url = browser
                                    .current_url_for_session(&ctx.session_id)
                                    .await
                                    .unwrap_or_else(|| "about:blank".to_string());
                                format!("Current URL: {url}\nCall browser_snapshot to inspect updated elements.")
                            }
                        };
                        ToolExecutionOutcome::Ok {
                            output_preview: format!("Continued after handoff ({title})"),
                            output: cap_tool_result(&format!(
                                "User completed the manual browser step and returned control.\n{user_note}{fresh_state}"
                            )),
                        }
                    }
                    BrowserHandoffAction::Cancel => ToolExecutionOutcome::Ok {
                        output_preview: format!("User cancelled handoff ({title})"),
                        output: format!(
                            "User cancelled the manual browser step ({title}).\n{user_note}Do not retry the blocked action; acknowledge cancellation concisely and ask how the user wants to proceed."
                        ),
                    },
                }
            }
            Err(CoreError::Cancelled) => ToolExecutionOutcome::Error {
                message: "Browser handoff cancelled.".to_string(),
            },
            Err(err) => ToolExecutionOutcome::Error {
                message: format!("Browser handoff aborted: {err}"),
            },
            Ok(_) => ToolExecutionOutcome::Error {
                message: "Unexpected interrupt response variant for browser handoff.".to_string(),
            },
        }
    }

    async fn exec_browser_type(
        &self,
        args: &Value,
        ctx: &ToolCallContext,
        cancel: &CancellationToken,
    ) -> ToolExecutionOutcome {
        let Some(browser) = &self.browser_manager else {
            return ToolExecutionOutcome::Error {
                message: "Native Browser is not configured for this session.".to_string(),
            };
        };
        let Some(element_ref) = str_arg(args, "ref").or_else(|| str_arg(args, "element_ref"))
        else {
            return invalid_arg("browser_type requires a non-empty \"ref\" string (e.g. \"e1\")");
        };
        let Some(text) = args.get("text").and_then(Value::as_str) else {
            return invalid_arg("browser_type requires a \"text\" string");
        };
        let submit = args.get("submit").and_then(Value::as_bool).unwrap_or(false);
        let clear = args.get("clear").and_then(Value::as_bool).unwrap_or(true);

        if let Some(current_url) = browser.current_url_for_session(&ctx.session_id).await {
            if let Err(outcome) = self
                .confirm_sensitive_browser_action(
                    "browser_type",
                    &current_url,
                    format!(
                        "Type {} char(s) into [{element_ref}] on {current_url} (submit={submit})",
                        text.chars().count()
                    ),
                    ctx,
                    cancel,
                )
                .await
            {
                return outcome;
            }
        }

        match browser
            .type_ref(&ctx.session_id, element_ref, text, submit, clear)
            .await
        {
            Ok(page) => {
                if let Some(cb) = &self.on_browser_changed {
                    cb(ctx, true, Some(&page.url));
                }
                let redacted_title = seri_storage::redact::redact_text(&page.title).text;
                let preview = format!("Typed into {element_ref} ({})", page.url);
                let header = format!(
                    "Typed {} char(s) into {element_ref} (submit={submit}).\nCurrent URL: {}\nTitle: {}",
                    text.chars().count(),
                    page.url,
                    redacted_title
                );
                let output = self
                    .attach_browser_snapshot(browser, &ctx.session_id, header, Some(page))
                    .await;
                ToolExecutionOutcome::Ok {
                    output_preview: preview,
                    output,
                }
            }
            Err(err) => ToolExecutionOutcome::Error {
                message: format!(
                    "{err} Pivot: inspect the latest [eN] refs, click to focus or use browser_screenshot + browser_click_point, or drive the field with browser_press_key."
                ),
            },
        }
    }

    async fn exec_browser_scroll(
        &self,
        args: &Value,
        ctx: &ToolCallContext,
    ) -> ToolExecutionOutcome {
        let Some(browser) = &self.browser_manager else {
            return ToolExecutionOutcome::Error {
                message: "Native Browser is not configured for this session.".to_string(),
            };
        };
        let direction = match args.get("direction").and_then(Value::as_str) {
            None | Some("down") => ScrollDirection::Down,
            Some("up") => ScrollDirection::Up,
            Some(other) => {
                return invalid_arg(&format!(
                    "invalid browser_scroll direction \"{other}\": expected \"up\" or \"down\""
                ));
            }
        };
        let pixels = args
            .get("pixels")
            .and_then(Value::as_u64)
            .and_then(|v| u32::try_from(v).ok())
            .unwrap_or(600);

        match browser.scroll(&ctx.session_id, direction, pixels).await {
            Ok(res) => {
                let preview = format!(
                    "Scrolled {} to y={}/{}",
                    match direction {
                        ScrollDirection::Down => "down",
                        ScrollDirection::Up => "up",
                    },
                    res.scroll_y,
                    res.scroll_height
                );
                let header = format!(
                    "scroll_y: {}\nscroll_height: {}\nviewport_height: {}",
                    res.scroll_y, res.scroll_height, res.viewport_height
                );
                let output = self
                    .attach_browser_snapshot(browser, &ctx.session_id, header, None)
                    .await;
                ToolExecutionOutcome::Ok {
                    output_preview: preview,
                    output,
                }
            }
            Err(err) => ToolExecutionOutcome::Error {
                message: err.to_string(),
            },
        }
    }

    async fn exec_browser_screenshot(&self, ctx: &ToolCallContext) -> ToolExecutionOutcome {
        let Some(browser) = &self.browser_manager else {
            return ToolExecutionOutcome::Error {
                message: "Native Browser is not configured for this session.".to_string(),
            };
        };

        match browser.screenshot(&ctx.session_id).await {
            Ok(shot) => {
                let artifact_uri = if let Some(saver) = &self.browser_screenshot_saver {
                    match saver(ctx, &shot.png_bytes) {
                        Ok(uri) => Some(uri),
                        Err(err) => {
                            return ToolExecutionOutcome::Error {
                                message: format!("Failed saving screenshot artifact: {err}"),
                            };
                        }
                    }
                } else {
                    None
                };

                let redacted_title = seri_storage::redact::redact_text(&shot.title).text;
                const MAX_VISION_SCREENSHOT_BYTES: usize = 4 * 1024 * 1024;
                let attached_for_vision = !shot.png_bytes.is_empty()
                    && shot.png_bytes.len() <= MAX_VISION_SCREENSHOT_BYTES;
                let captcha_hint = detect_browser_captcha_or_bot_wall(&shot.url, &redacted_title, "")
                    .then_some(
                        "CAPTCHA or anti-bot verification gate detected on this page. Leave the browser here and call browser_request_human(reason=\"captcha\", title=..., instructions=...) so the user clears it and you can continue.",
                    );
                let mut payload = json!({
                    "kind": "browser_screenshot",
                    "url": shot.url,
                    "title": redacted_title,
                    "mime": shot.mime,
                    "bytes": shot.png_bytes.len(),
                    "viewportWidth": shot.viewport_width,
                    "viewportHeight": shot.viewport_height,
                    "artifactUri": artifact_uri,
                    "attachedForVision": attached_for_vision,
                });
                if let Some(hint) = captcha_hint {
                    payload["hint"] = json!(hint);
                }
                let preview = format!(
                    "Captured PNG screenshot ({} bytes, {}x{}, {})",
                    shot.png_bytes.len(),
                    shot.viewport_width,
                    shot.viewport_height,
                    shot.url
                );
                if attached_for_vision {
                    let base64_data =
                        base64::engine::general_purpose::STANDARD.encode(&shot.png_bytes);
                    ToolExecutionOutcome::OkWithImages {
                        output_preview: preview,
                        output: payload.to_string(),
                        images: vec![ToolImageAttachment {
                            media_type: shot.mime,
                            base64_data,
                        }],
                    }
                } else {
                    ToolExecutionOutcome::Ok {
                        output_preview: preview,
                        output: payload.to_string(),
                    }
                }
            }
            Err(err) => ToolExecutionOutcome::Error {
                message: err.to_string(),
            },
        }
    }

    async fn exec_browser_close(&self, ctx: &ToolCallContext) -> ToolExecutionOutcome {
        let Some(browser) = &self.browser_manager else {
            return ToolExecutionOutcome::Error {
                message: "Native Browser is not configured for this session.".to_string(),
            };
        };
        let closed = browser.close_session(&ctx.session_id).await;
        if let Some(cb) = &self.on_browser_changed {
            cb(ctx, false, None);
        }
        let msg = if closed {
            "Closed browser session and removed ephemeral profile."
        } else {
            "No active browser session was open."
        };
        ToolExecutionOutcome::Ok {
            output_preview: msg.to_string(),
            output: msg.to_string(),
        }
    }
}

impl ToolExecutor for ToolSuite {
    fn definitions(&self) -> Vec<ToolDefinition> {
        let lsp_enabled = self.has_workspace_roots
            && self
                .lsp_manager
                .as_ref()
                .is_some_and(|mgr| mgr.config().enabled);
        let browser_enabled = self
            .browser_manager
            .as_ref()
            .is_some_and(|mgr| mgr.config().enabled);
        let browser_active = browser_enabled
            && self
                .browser_manager
                .as_ref()
                .zip(self.session_id.as_deref())
                .is_some_and(|(mgr, sid)| mgr.has_session(sid));

        let bg_enabled = self.background_processes.is_some();
        let bg_active = self
            .background_processes
            .as_ref()
            .is_some_and(|mgr| mgr.has_entries());
        let terminal_enabled = self.workspace_overlay.is_none()
            && self.terminal_manager.is_some()
            && self.terminal_config_snapshot().enabled;
        let terminal_active = terminal_enabled
            && self
                .terminal_manager
                .as_ref()
                .zip(self.session_id.as_deref())
                .is_some_and(|(mgr, sid)| mgr.has_terminals_for_session(sid));
        let artifact_reader_active = self.text_artifact_reader.is_some()
            && self.offloaded_artifact_count.load(Ordering::Acquire) > 0;

        builtin_tool_definitions_for_session(lsp_enabled, browser_enabled, browser_active)
            .into_iter()
            .filter(|def| match def.name.as_str() {
                "bg_start" => bg_enabled,
                "bg_status" | "bg_wait" | "bg_stop" => bg_enabled && bg_active,
                "terminal_open" | "terminal_exec" | "terminal_list" => terminal_enabled,
                "terminal_send_input"
                | "terminal_read"
                | "terminal_wait"
                | "terminal_signal"
                | "terminal_request_human" => terminal_enabled && terminal_active,
                "read_artifact" => artifact_reader_active,
                _ => true,
            })
            .collect()
    }

    fn definitions_version(&self) -> u64 {
        let browser_ver = self
            .browser_manager
            .as_ref()
            .map_or(0, |mgr| mgr.session_state_version());
        let bg_ver = self
            .background_processes
            .as_ref()
            .map_or(0, |mgr| mgr.state_version());
        let term_ver = self
            .terminal_manager
            .as_ref()
            .map_or(0, |mgr| mgr.state_version());
        let artifact_ver = self.offloaded_artifact_count.load(Ordering::Acquire);
        browser_ver
            .wrapping_add(bg_ver)
            .wrapping_add(term_ver)
            .wrapping_add(artifact_ver)
    }

    fn is_read_only(&self, name: &str) -> bool {
        matches!(
            name,
            "read_file"
                | "read_artifact"
                | "glob"
                | "grep"
                | "lsp"
                | "lsp_diagnostics"
                | "lsp_definition"
                | "lsp_references"
                | "lsp_hover"
                | "bg_status"
                | "bg_wait"
                | "terminal_read"
                | "terminal_wait"
                | "terminal_list"
                | "browser_snapshot"
                | "browser_wait"
                | "browser_scroll"
                | "browser_screenshot"
        )
    }

    fn execute<'a>(
        &'a self,
        name: &'a str,
        arguments: &'a Value,
        ctx: ToolCallContext,
        cancel: CancellationToken,
    ) -> Pin<Box<dyn Future<Output = ToolExecutionOutcome> + Send + 'a>> {
        Box::pin(self.execute_inner(name, arguments, ctx, cancel))
    }
}

pub fn builtin_tool_definitions_for_session(
    lsp_enabled: bool,
    browser_enabled: bool,
    browser_active: bool,
) -> Vec<ToolDefinition> {
    builtin_tool_definitions()
        .into_iter()
        .filter(|def| {
            if def.name == "lsp" {
                return lsp_enabled;
            }
            if def.name == "browser_open" {
                return browser_enabled;
            }
            if def.name.starts_with("browser_") {
                return browser_enabled && browser_active;
            }
            true
        })
        .collect()
}

pub fn builtin_tool_definitions() -> Vec<ToolDefinition> {
    let base_defs = vec![
        ToolDefinition {
            name: "read_file".to_string(),
            description: "Read a file from disk (text or PNG/JPEG/GIF/WebP image <= 4 MiB). Text lines are prefixed with 1-based line numbers (`N| line`); omit the `N| ` prefix when passing `old_string` to `edit`. Supports optional `offset_line` and `limit_lines`."
                .to_string(),
            parameters: json!({
                "type": "object",
                "properties": {
                    "path": { "type": "string", "description": "File path relative to workspace root or absolute." },
                    "offset_line": { "type": "integer", "minimum": 1, "description": "Optional 1-based starting line number." },
                    "limit_lines": { "type": "integer", "minimum": 1, "description": "Optional maximum number of lines to read." }
                },
                "required": ["path"],
                "additionalProperties": false
            }),
        },
        ToolDefinition {
            name: "read_artifact".to_string(),
            description: "Inspect a specific line range or search inside a large offloaded tool-output artifact by artifact_id."
                .to_string(),
            parameters: json!({
                "type": "object",
                "properties": {
                    "artifact_id": { "type": "string", "description": "The artifact ID reported in the offloaded tool output pointer." },
                    "offset_line": { "type": "integer", "minimum": 1, "description": "Optional 1-based starting line number (default 1)." },
                    "limit_lines": { "type": "integer", "minimum": 1, "maximum": 400, "description": "Optional maximum number of lines to read (default 120)." },
                    "query": { "type": "string", "description": "Optional case-insensitive substring to search across the full artifact." }
                },
                "required": ["artifact_id"],
                "additionalProperties": false
            }),
        },
        ToolDefinition {
            name: "edit".to_string(),
            description: "Replace a unique text span directly in a file on disk, preserving line endings and returning a multi-hunk diff. Always read the target file first, omit any `N| ` line-number prefix from `old_string`, and set `replace_all: true` to replace every exact occurrence."
                .to_string(),
            parameters: json!({
                "type": "object",
                "properties": {
                    "path": { "type": "string", "description": "Target file path." },
                    "old_string": { "type": "string", "description": "Unique text snippet to replace (exact match required when replace_all is true)." },
                    "new_string": { "type": "string", "description": "Replacement text (must differ from old_string)." },
                    "replace_all": { "type": "boolean", "description": "Optional. Replace all exact occurrences of old_string instead of requiring a unique match." }
                },
                "required": ["path", "old_string", "new_string"],
                "additionalProperties": false
            }),
        },
        ToolDefinition {
            name: "write_file".to_string(),
            description: "Create or overwrite a file atomically, preserving existing line endings and returning a multi-hunk diff."
                .to_string(),
            parameters: json!({
                "type": "object",
                "properties": {
                    "path": { "type": "string", "description": "Target file path." },
                    "content": { "type": "string", "description": "Full file content to write." }
                },
                "required": ["path", "content"],
                "additionalProperties": false
            }),
        },
        ToolDefinition {
            name: "glob".to_string(),
            description: "Find files matching a glob pattern while honoring .gitignore (up to 250 files)."
                .to_string(),
            parameters: json!({
                "type": "object",
                "properties": {
                    "pattern": { "type": "string", "description": "Glob pattern such as '**/*.rs'." },
                    "path": { "type": "string", "description": "Optional root directory to search." }
                },
                "required": ["pattern"],
                "additionalProperties": false
            }),
        },
        ToolDefinition {
            name: "grep".to_string(),
            description: "Search file contents with regex while honoring .gitignore. Modes: files_with_matches (default), count, or content."
                .to_string(),
            parameters: json!({
                "type": "object",
                "properties": {
                    "pattern": { "type": "string", "description": "Regular expression pattern." },
                    "path": { "type": "string", "description": "Optional directory or file path to search." },
                    "glob": { "type": "string", "description": "Optional glob filter such as '*.rs'." },
                    "case_insensitive": { "type": "boolean", "description": "Perform case-insensitive matching." },
                    "mode": { "type": "string", "enum": ["files_with_matches", "count", "content"] },
                    "context_lines": { "type": "integer", "minimum": 0, "maximum": 10, "description": "Context lines around matches in content mode." }
                },
                "required": ["pattern"],
                "additionalProperties": false
            }),
        },
        ToolDefinition {
            name: "lsp".to_string(),
            description: "Query local LSP code intelligence for a source file: compiler diagnostics, go-to-definition, workspace references (capped at 50), or symbol hover info."
                .to_string(),
            parameters: json!({
                "type": "object",
                "properties": {
                    "action": {
                        "type": "string",
                        "enum": ["diagnostics", "definition", "references", "hover"],
                        "description": "LSP query to run."
                    },
                    "file_path": {
                        "type": "string",
                        "description": "Source file path relative to workspace root or absolute."
                    },
                    "line": {
                        "type": "integer",
                        "minimum": 1,
                        "description": "1-based line number (required for definition, references, hover)."
                    },
                    "character": {
                        "type": "integer",
                        "minimum": 1,
                        "description": "1-based column/character offset (required for definition, references, hover)."
                    },
                    "include_declaration": {
                        "type": "boolean",
                        "description": "For references: include the symbol declaration itself (default true)."
                    }
                },
                "required": ["action", "file_path"],
                "additionalProperties": false
            }),
        },
        ToolDefinition {
            name: "shell".to_string(),
            description: "Execute a shell command for system diagnostics, OS utilities, automation, builds, tests, or tasks dedicated file tools cannot perform. Bounded output, timeout (default 120s, max 600s), and full process-tree termination on cancel."
                .to_string(),
            parameters: json!({
                "type": "object",
                "properties": {
                    "command": { "type": "string", "description": "Shell command to execute." },
                    "timeout_secs": { "type": "integer", "minimum": 1, "maximum": 600, "description": "Optional timeout in seconds." },
                    "working_dir": { "type": "string", "description": "Optional working directory inside workspace roots." }
                },
                "required": ["command"],
                "additionalProperties": false
            }),
        },
        ToolDefinition {
            name: "bg_start".to_string(),
            description: "Launch a long-running shell command in the background (builds, test suites, dev servers, training jobs) without blocking the turn. Returns a process_id immediately so you can keep working in parallel and monitor with bg_status, bg_wait, or bg_stop."
                .to_string(),
            parameters: json!({
                "type": "object",
                "properties": {
                    "command": { "type": "string", "description": "Shell command to run in the background." },
                    "working_dir": { "type": "string", "description": "Optional working directory inside workspace roots." },
                    "label": { "type": "string", "description": "Optional short human label shown in the Live Processes indicator (e.g. 'Cargo test', 'Dev server')." }
                },
                "required": ["command"],
                "additionalProperties": false
            }),
        },
        ToolDefinition {
            name: "bg_status".to_string(),
            description: "Inspect running or finished background processes and read the latest log tail without blocking."
                .to_string(),
            parameters: json!({
                "type": "object",
                "properties": {
                    "process_id": { "type": "string", "description": "Optional process_id from bg_start. Omit to list tracked processes." },
                    "tail_lines": { "type": "integer", "minimum": 1, "maximum": 500, "description": "Optional number of recent log lines to return (default 120)." }
                },
                "additionalProperties": false
            }),
        },
        ToolDefinition {
            name: "bg_wait".to_string(),
            description: format!("Reactively wait for a background process to finish or emit a target string (default {}s, max {}s) without polling.", DEFAULT_BG_WAIT_SECS, MAX_BG_WAIT_SECS),
            parameters: json!({
                "type": "object",
                "properties": {
                    "process_id": { "type": "string", "description": "Target process_id from bg_start." },
                    "timeout_secs": { "type": "integer", "minimum": 1, "maximum": 300, "description": "Optional wait timeout in seconds (default 30, max 300)." },
                    "wait_for_text": { "type": "string", "description": "Optional substring in stdout/stderr that wakes bg_wait immediately (e.g. 'listening on')." }
                },
                "required": ["process_id"],
                "additionalProperties": false
            }),
        },
        ToolDefinition {
            name: "bg_stop".to_string(),
            description: "Stop a running background process and its full process tree cleanly."
                .to_string(),
            parameters: json!({
                "type": "object",
                "properties": {
                    "process_id": { "type": "string", "description": "Target process_id from bg_start." }
                },
                "required": ["process_id"],
                "additionalProperties": false
            }),
        },
        ToolDefinition {
            name: "web_fetch".to_string(),
            description: "Fetch static readable text from a public HTTP/HTTPS URL over plain HTTP (no JavaScript, no visual browser). Prefer browser_open instead whenever the user asks to visit, open, browse, preview, or visually inspect a webpage or localhost app."
                .to_string(),
            parameters: json!({
                "type": "object",
                "properties": {
                    "url": { "type": "string", "description": "Public http:// or https:// URL to fetch." }
                },
                "required": ["url"],
                "additionalProperties": false
            }),
        },
        ToolDefinition {
            name: "web_search".to_string(),
            description: "Search the web using the configured search provider and return compact title, URL, and snippet results."
                .to_string(),
            parameters: json!({
                "type": "object",
                "properties": {
                    "query": { "type": "string", "description": "Search query string." },
                    "max_results": { "type": "integer", "minimum": 1, "maximum": 20, "description": "Maximum number of results (default 5)." }
                },
                "required": ["query"],
                "additionalProperties": false
            }),
        },
        ToolDefinition {
            name: "browser_open".to_string(),
            description: "Open or navigate the session's single live Chromium browser tab (shown to the user in an interactive split view) to an http:// or https:// URL and immediately return the page's interactive [eN] snapshot. Call one browser_open at a time (each call replaces the active tab). Prefer browser_open over web_fetch whenever the user asks to visit, open, browse, preview, or review a webpage or localhost UI. Never bypasses CAPTCHAs, anti-bot walls, or payment screens."
                .to_string(),
            parameters: json!({
                "type": "object",
                "properties": {
                    "url": { "type": "string", "description": "Target http:// or https:// URL to open." }
                },
                "required": ["url"],
                "additionalProperties": false
            }),
        },
        ToolDefinition {
            name: "browser_snapshot".to_string(),
            description: "Capture a fresh Accessibility Tree (AXTree) of the active browser page with short interactive element refs ([e1], [e2], ...). Only needed when the page updated asynchronously, because browser_open, browser_click, browser_type, browser_press_key, browser_select, browser_wait, and browser_scroll already return the updated snapshot."
                .to_string(),
            parameters: json!({
                "type": "object",
                "properties": {},
                "additionalProperties": false
            }),
        },
        ToolDefinition {
            name: "browser_click".to_string(),
            description: "Click an interactive element reference (e.g. \"e1\") from the most recent browser_snapshot."
                .to_string(),
            parameters: json!({
                "type": "object",
                "properties": {
                    "ref": { "type": "string", "description": "Element reference from browser_snapshot, such as \"e1\"." }
                },
                "required": ["ref"],
                "additionalProperties": false
            }),
        },
        ToolDefinition {
            name: "browser_click_point".to_string(),
            description: "Click an exact viewport coordinate (x, y) in CSS pixels when an interactive visual target (such as a map pin, seat selector, or custom widget) is not exposed in browser_snapshot. Always call browser_screenshot first to read exact coordinates — never guess coordinates blindly."
                .to_string(),
            parameters: json!({
                "type": "object",
                "properties": {
                    "x": { "type": "number", "minimum": 0, "description": "Horizontal viewport coordinate in CSS pixels." },
                    "y": { "type": "number", "minimum": 0, "description": "Vertical viewport coordinate in CSS pixels." }
                },
                "required": ["x", "y"],
                "additionalProperties": false
            }),
        },
        ToolDefinition {
            name: "browser_type".to_string(),
            description: "Focus an interactive element reference, clear any pre-filled value by default, and type text into it (optionally pressing Enter). Automatically returns the updated page snapshot."
                .to_string(),
            parameters: json!({
                "type": "object",
                "properties": {
                    "ref": { "type": "string", "description": "Element reference from the latest page snapshot, such as \"e1\"." },
                    "text": { "type": "string", "description": "Text to type into the element." },
                    "submit": { "type": "boolean", "description": "Whether to press Enter after typing (default false)." },
                    "clear": { "type": "boolean", "description": "Whether to clear any existing text in the input before typing (default true). Set false only to append." }
                },
                "required": ["ref", "text"],
                "additionalProperties": false
            }),
        },
        ToolDefinition {
            name: "browser_press_key".to_string(),
            description: "Send a keyboard key press to the active browser page (e.g. \"Enter\", \"Escape\", \"Tab\", \"ArrowDown\", \"ArrowUp\", \"Backspace\", \"Space\"). Useful for address autocompletes, date pickers, and closing modals."
                .to_string(),
            parameters: json!({
                "type": "object",
                "properties": {
                    "key": { "type": "string", "description": "Key name such as \"Enter\", \"Escape\", \"Tab\", \"ArrowDown\", \"ArrowUp\", \"Backspace\", or a single character." },
                    "modifiers": { "type": "integer", "minimum": 0, "maximum": 15, "description": "Optional CDP modifier bitmask (1=Alt, 2=Ctrl, 4=Meta, 8=Shift)." }
                },
                "required": ["key"],
                "additionalProperties": false
            }),
        },
        ToolDefinition {
            name: "browser_select".to_string(),
            description: "Select an option by value or visible label in a native <select> element from browser_snapshot (or open a custom combobox)."
                .to_string(),
            parameters: json!({
                "type": "object",
                "properties": {
                    "ref": { "type": "string", "description": "Element reference from browser_snapshot, such as \"e4\"." },
                    "value": { "type": "string", "description": "Option value or visible text label to select." }
                },
                "required": ["ref", "value"],
                "additionalProperties": false
            }),
        },
        ToolDefinition {
            name: "browser_wait".to_string(),
            description: "Wait (up to 25s) for dynamic page content to settle: text to appear, loading text to disappear, or the URL to contain a substring. Never set text and text_gone to the same string."
                .to_string(),
            parameters: json!({
                "type": "object",
                "properties": {
                    "text": { "type": "string", "description": "Optional substring expected to appear in page text." },
                    "text_gone": { "type": "string", "description": "Optional substring expected to disappear from page text (e.g. \"Loading\")." },
                    "url_contains": { "type": "string", "description": "Optional substring expected in the page URL." },
                    "timeout_ms": { "type": "integer", "minimum": 200, "maximum": 25000, "description": "Maximum wait duration in milliseconds (default 6000 for conditions, 1200 for plain delay)." }
                },
                "additionalProperties": false
            }),
        },
        ToolDefinition {
            name: "browser_scroll".to_string(),
            description: "Scroll the active browser viewport up or down by a bounded pixel offset."
                .to_string(),
            parameters: json!({
                "type": "object",
                "properties": {
                    "direction": { "type": "string", "enum": ["down", "up"], "description": "Scroll direction (default \"down\")." },
                    "pixels": { "type": "integer", "minimum": 50, "maximum": 4000, "description": "Scroll distance in pixels (default 600)." }
                },
                "additionalProperties": false
            }),
        },
        ToolDefinition {
            name: "browser_screenshot".to_string(),
            description: "Capture a PNG screenshot of the active browser viewport, persist it as an artifact, and attach the image directly to your visual context along with CSS viewportWidth/viewportHeight for browser_click_point."
                .to_string(),
            parameters: json!({
                "type": "object",
                "properties": {},
                "additionalProperties": false
            }),
        },
        ToolDefinition {
            name: "browser_request_human".to_string(),
            description: "Hand interactive browser control to the user in the live split view and pause until they click 'Done, continue' or 'Cancel'. Use immediately whenever a page requires login/2FA, a CAPTCHA/anti-bot verification, final payment/checkout confirmation, or any sensitive manual step. Automatically returns a fresh post-handoff page snapshot when the user continues."
                .to_string(),
            parameters: json!({
                "type": "object",
                "properties": {
                    "reason": {
                        "type": "string",
                        "enum": ["login", "captcha", "payment", "confirmation", "manual-step"],
                        "description": "Category of the manual step."
                    },
                    "title": {
                        "type": "string",
                        "description": "Short 3-6 word headline shown in the browser handoff bar (e.g. 'Sign in to PedidosYa' or 'Confirm flight booking ($420)')."
                    },
                    "instructions": {
                        "type": "string",
                        "description": "Concise 1-2 sentence guidance telling the user exactly what to do before clicking 'Done, continue'."
                    }
                },
                "required": ["reason", "title", "instructions"],
                "additionalProperties": false
            }),
        },
        ToolDefinition {
            name: "browser_close".to_string(),
            description: "Close the session's active browser tab/instance."
                .to_string(),
            parameters: json!({
                "type": "object",
                "properties": {},
                "additionalProperties": false
            }),
        },
    ];
    let mut defs = base_defs;
    defs.extend(terminal_tool_definitions());
    defs
}

fn is_builtin_tool_name(name: &str) -> bool {
    matches!(
        name,
        "read_file"
            | "read_artifact"
            | "edit"
            | "write_file"
            | "glob"
            | "grep"
            | "lsp"
            | "lsp_diagnostics"
            | "lsp_definition"
            | "lsp_references"
            | "lsp_hover"
            | "shell"
            | "bg_start"
            | "bg_status"
            | "bg_wait"
            | "bg_stop"
            | "terminal_open"
            | "terminal_exec"
            | "terminal_send_input"
            | "terminal_read"
            | "terminal_wait"
            | "terminal_signal"
            | "terminal_list"
            | "terminal_request_human"
            | "web_fetch"
            | "web_search"
            | "browser_open"
            | "browser_snapshot"
            | "browser_click"
            | "browser_click_point"
            | "browser_type"
            | "browser_press_key"
            | "browser_select"
            | "browser_wait"
            | "browser_scroll"
            | "browser_screenshot"
            | "browser_request_human"
            | "browser_close"
    )
}

fn u32_pos_arg(args: &Value, key: &str) -> Option<u32> {
    u64_arg(args, key)
        .filter(|&v| v >= 1)
        .and_then(|v| u32::try_from(v).ok())
}

fn workspace_root_for_path(path: &Path, roots: &[PathBuf]) -> Option<PathBuf> {
    if let Some(matched) = roots
        .iter()
        .find(|root| is_inside_roots(path, std::slice::from_ref(*root)))
    {
        return Some(matched.clone());
    }
    roots
        .first()
        .cloned()
        .or_else(|| path.parent().map(Path::to_path_buf))
}

fn format_display_path(path: &Path, roots: &[PathBuf]) -> String {
    let canonical_target = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    for root in roots {
        let canonical_root = std::fs::canonicalize(root).unwrap_or_else(|_| root.clone());
        if let Ok(rel) = canonical_target.strip_prefix(&canonical_root) {
            return rel.to_string_lossy().replace('\\', "/");
        }
        if let Ok(rel) = path.strip_prefix(root) {
            return rel.to_string_lossy().replace('\\', "/");
        }
    }
    path.to_string_lossy().replace('\\', "/")
}

fn lsp_path_arg(args: &Value) -> Option<&str> {
    str_arg(args, "file_path").or_else(|| str_arg(args, "path"))
}

fn parse_lsp_position_args(
    _tool_name: &str,
    args: &Value,
    roots: &[PathBuf],
) -> Option<(PathBuf, PathBuf, u32, u32)> {
    let raw_path = lsp_path_arg(args)?;
    let line = u32_pos_arg(args, "line")?;
    let character = u32_pos_arg(args, "character")?;
    let path = resolve_tool_path(raw_path, roots);
    let root = workspace_root_for_path(&path, roots)?;
    Some((path, root, line, character))
}

fn filter_locations_in_roots(locs: Vec<LspLocation>, roots: &[PathBuf]) -> Vec<LspLocation> {
    if roots.is_empty() {
        return locs;
    }
    locs.into_iter()
        .filter(|loc| is_inside_roots(Path::new(&loc.path), roots))
        .collect()
}

fn format_lsp_locations(
    locs: &[LspLocation],
    roots: &[PathBuf],
    server_name: &str,
    kind: &str,
    cap: Option<usize>,
) -> String {
    if locs.is_empty() {
        return format!("No {kind}s found ({server_name}).");
    }
    let limit = cap.unwrap_or(locs.len());
    let mut lines: Vec<String> = locs
        .iter()
        .take(limit)
        .map(|loc| {
            format!(
                "{}:{}:{}",
                format_display_path(Path::new(&loc.path), roots),
                loc.line,
                loc.character
            )
        })
        .collect();
    if locs.len() > limit {
        lines.push(format!("[truncated at {limit} of {} {kind}s]", locs.len()));
    }
    lines.join("\n")
}

fn str_arg<'a>(args: &'a Value, key: &str) -> Option<&'a str> {
    args.as_object()
        .and_then(|obj| obj.get(key))
        .and_then(Value::as_str)
        .filter(|s| !s.trim().is_empty())
}

fn u64_arg(args: &Value, key: &str) -> Option<u64> {
    let val = args.as_object()?.get(key)?;
    if let Some(n) = val.as_u64() {
        return Some(n);
    }
    val.as_str()?.trim().parse::<u64>().ok()
}

fn usize_arg(args: &Value, key: &str) -> Option<usize> {
    u64_arg(args, key).and_then(|v| usize::try_from(v).ok())
}

fn bool_arg(args: &Value, key: &str) -> Option<bool> {
    let val = args.as_object()?.get(key)?;
    if let Some(b) = val.as_bool() {
        return Some(b);
    }
    match val.as_str()?.trim().to_ascii_lowercase().as_str() {
        "true" | "1" | "yes" => Some(true),
        "false" | "0" | "no" => Some(false),
        _ => None,
    }
}

/// Normalizes common synonym parameter keys produced by mid-tier or local models
/// into canonical Seri tool keys BEFORE permission checks, hooks, and execution.
/// Never overwrites a canonical key that is already present.
pub(crate) fn normalize_tool_arguments<'a>(tool_name: &str, args: &'a Value) -> Cow<'a, Value> {
    let Some(obj) = args.as_object() else {
        return Cow::Borrowed(args);
    };

    let mappings: &[(&str, &[&str])] = match tool_name {
        "read_file" => &[
            ("path", &["file_path", "file", "filename", "filepath"]),
            ("offset_line", &["start_line", "offset", "from_line"]),
            ("limit_lines", &["limit", "max_lines", "num_lines", "lines"]),
        ],
        "edit" => &[
            ("path", &["file_path", "file", "filename", "filepath"]),
            (
                "old_string",
                &["old_text", "old", "target", "search", "find", "before"],
            ),
            (
                "new_string",
                &["new_text", "new", "replacement", "replace", "after"],
            ),
        ],
        "write_file" => &[
            ("path", &["file_path", "file", "filename", "filepath"]),
            ("content", &["text", "contents", "body"]),
        ],
        "glob" => &[
            ("pattern", &["glob", "query"]),
            ("path", &["dir", "directory", "root", "folder"]),
        ],
        "grep" => &[
            ("pattern", &["query", "regex", "search"]),
            ("path", &["dir", "directory", "file_path", "folder"]),
            ("glob", &["include", "file_glob"]),
        ],
        "shell" => &[
            ("command", &["cmd", "script"]),
            ("working_dir", &["cwd", "workdir", "dir", "directory"]),
            ("timeout_secs", &["timeout"]),
        ],
        "bg_start" => &[
            ("command", &["cmd", "script"]),
            ("working_dir", &["cwd", "workdir", "dir", "directory"]),
            ("label", &["name", "title"]),
        ],
        "bg_status" | "bg_wait" | "bg_stop" => &[
            ("process_id", &["id", "pid"]),
            ("timeout_secs", &["timeout"]),
            ("wait_for_text", &["until", "match", "text"]),
        ],
        "terminal_open" | "terminal_exec" => &[
            ("terminal_id", &["id", "term_id"]),
            ("command", &["cmd", "script"]),
            ("working_dir", &["cwd", "workdir", "dir", "directory"]),
            ("timeout_secs", &["timeout"]),
        ],
        "terminal_send_input"
        | "terminal_read"
        | "terminal_wait"
        | "terminal_signal"
        | "terminal_request_human" => &[
            ("terminal_id", &["id", "term_id"]),
            ("timeout_secs", &["timeout"]),
            ("action", &["signal"]),
        ],
        "read_artifact" => &[
            ("artifact_id", &["id"]),
            ("offset_line", &["start_line", "offset"]),
            ("limit_lines", &["limit", "max_lines"]),
            ("query", &["search", "pattern"]),
        ],
        "web_fetch" | "browser_open" => &[("url", &["href", "link", "uri"])],
        "web_search" => &[("query", &["q", "search"])],
        "browser_click" => &[("ref", &["element_ref", "element", "id"])],
        "browser_type" => &[
            ("ref", &["element_ref", "element", "id"]),
            ("text", &["value", "input"]),
        ],
        "browser_select" => &[
            ("ref", &["element_ref", "element", "id"]),
            ("value", &["option", "label"]),
        ],
        "browser_press_key" => &[("key", &["code", "name"])],
        _ => return Cow::Borrowed(args),
    };

    let mut cloned: Option<serde_json::Map<String, Value>> = None;
    for &(canonical, aliases) in mappings {
        let already_present = obj.get(canonical).is_some_and(|v| match v {
            Value::Null => false,
            Value::String(s) => !s.trim().is_empty(),
            _ => true,
        });
        if already_present {
            continue;
        }
        for &alias in aliases {
            if let Some(val) = obj.get(alias) {
                let usable = match val {
                    Value::Null => false,
                    Value::String(s) => !s.trim().is_empty(),
                    _ => true,
                };
                if usable {
                    let map = cloned.get_or_insert_with(|| obj.clone());
                    map.insert(canonical.to_string(), val.clone());
                    break;
                }
            }
        }
    }

    match cloned {
        Some(map) => Cow::Owned(Value::Object(map)),
        None => Cow::Borrowed(args),
    }
}

fn enrich_read_file_error(
    path: &Path,
    err: &ToolError,
    roots: &[PathBuf],
    deny_patterns: &[String],
) -> String {
    let base = err.to_string();
    let is_denied = |candidate: &Path| {
        deny_patterns
            .iter()
            .any(|pat| crate::safety::match_path_denial(pat, candidate, roots))
    };

    if path.is_dir() {
        let dir_header = format!("cannot read file: \"{}\" is a directory", path.display());
        if let Ok(read_dir) = std::fs::read_dir(path) {
            let mut entries: Vec<String> = read_dir
                .filter_map(Result::ok)
                .filter_map(|entry| {
                    let entry_path = entry.path();
                    if is_denied(&entry_path) {
                        return None;
                    }
                    let name = entry.file_name().to_string_lossy().into_owned();
                    let is_dir = entry.file_type().map(|ft| ft.is_dir()).unwrap_or(false);
                    Some(if is_dir {
                        format!("[dir] {name}/")
                    } else {
                        format!("[file] {name}")
                    })
                })
                .collect();
            entries.sort();
            let total = entries.len();
            let shown: Vec<String> = entries.into_iter().take(40).collect();
            if !shown.is_empty() {
                let mut suffix = format!(
                    "\nDirectory entries ({} of {}):\n{}",
                    shown.len(),
                    total,
                    shown.join("\n")
                );
                if total > shown.len() {
                    suffix.push_str("\n[... more entries omitted; use glob to search]");
                }
                suffix.push_str("\nCall read_file on a specific file path above.");
                return format!("{dir_header}{suffix}");
            }
        }
        return dir_header;
    }

    let is_not_found = matches!(err, ToolError::Io(io_err) if io_err.kind() == std::io::ErrorKind::NotFound)
        || base.to_ascii_lowercase().contains("not found")
        || base.to_ascii_lowercase().contains("cannot find the file");
    if !is_not_found {
        return base;
    }

    let Some(parent) = path.parent() else {
        return base;
    };
    if !roots.is_empty() && !is_inside_roots(parent, roots) {
        return base;
    }
    let target_name = path
        .file_name()
        .map(|n| n.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default();
    let Ok(read_dir) = std::fs::read_dir(parent) else {
        return base;
    };
    let mut candidates: Vec<(usize, String)> = read_dir
        .filter_map(Result::ok)
        .filter_map(|entry| {
            let entry_path = entry.path();
            if is_denied(&entry_path) {
                return None;
            }
            let name = entry.file_name().to_string_lossy().into_owned();
            let lower = name.to_ascii_lowercase();
            let is_dir = entry.file_type().map(|ft| ft.is_dir()).unwrap_or(false);
            let display = if is_dir { format!("{name}/") } else { name };
            let score = filename_distance(&target_name, &lower);
            Some((score, display))
        })
        .collect();
    if candidates.is_empty() {
        return base;
    }
    candidates.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
    let top: Vec<String> = candidates.into_iter().take(8).map(|(_, n)| n).collect();
    format!(
        "{base}\nClosest entries in \"{}\": {}",
        parent.display(),
        top.join(", ")
    )
}

fn filename_distance(a: &str, b: &str) -> usize {
    let a_chars: Vec<char> = a.chars().collect();
    let b_chars: Vec<char> = b.chars().collect();
    if a_chars.is_empty() {
        return b_chars.len();
    }
    if b_chars.is_empty() {
        return a_chars.len();
    }
    let mut prev: Vec<usize> = (0..=b_chars.len()).collect();
    let mut curr = vec![0usize; b_chars.len() + 1];
    for (i, &ac) in a_chars.iter().enumerate() {
        curr[0] = i + 1;
        for (j, &bc) in b_chars.iter().enumerate() {
            let cost = usize::from(ac != bc);
            curr[j + 1] = (prev[j + 1] + 1).min(curr[j] + 1).min(prev[j] + cost);
        }
        std::mem::swap(&mut prev, &mut curr);
    }
    let mut dist = prev[b_chars.len()];
    if b.contains(a) || a.contains(b) {
        dist = dist.saturating_sub(2);
    }
    dist
}

fn invalid_arg(message: &str) -> ToolExecutionOutcome {
    ToolExecutionOutcome::Error {
        message: ToolError::InvalidInput(message.to_string()).to_string(),
    }
}

fn resolve_tool_path(raw_path: &str, roots: &[PathBuf]) -> PathBuf {
    let path = Path::new(raw_path);
    if let Some(primary) = roots.first() {
        resolve_against_root(primary, path)
    } else {
        normalize_lexical(path)
    }
}

fn format_approval_detail(tool_name: &str, args: &Value) -> String {
    let lower = tool_name.trim().to_ascii_lowercase();
    match lower.as_str() {
        "shell" => str_arg(args, "command").unwrap_or_default().to_string(),
        "write_file" | "edit" | "read_file" => {
            str_arg(args, "path").unwrap_or_default().to_string()
        }
        "web_fetch" | "browser_open" => str_arg(args, "url").unwrap_or_default().to_string(),
        "web_search" => str_arg(args, "query").unwrap_or_default().to_string(),
        "browser_wait" => {
            if let Some(gone) = str_arg(args, "text_gone") {
                return format!("Waiting for \"{gone}\" to finish");
            }
            if let Some(text) = str_arg(args, "text") {
                return format!("Waiting for \"{text}\" to appear");
            }
            if let Some(url_part) = str_arg(args, "url_contains") {
                return format!("Waiting for page address containing \"{url_part}\"");
            }
            String::new()
        }
        "browser_type" => {
            if let Some(text) = str_arg(args, "text") {
                let preview: String = text.chars().take(60).collect();
                return format!("Text: \"{preview}\"");
            }
            String::new()
        }
        "browser_snapshot"
        | "browser_click"
        | "browser_click_point"
        | "browser_press_key"
        | "browser_select"
        | "browser_scroll"
        | "browser_screenshot"
        | "browser_close" => String::new(),
        _ => {
            if let Some(cmd) = str_arg(args, "command") {
                return cmd.to_string();
            }
            if let Some(path) = str_arg(args, "path") {
                return path.to_string();
            }
            if let Some(url) = str_arg(args, "url") {
                return url.to_string();
            }
            if let Some(query) = str_arg(args, "query") {
                return query.to_string();
            }
            String::new()
        }
    }
}

fn format_numbered_lines(content: &str, start_line: usize) -> String {
    if content.is_empty() {
        return String::new();
    }
    let start = start_line.max(1);
    let mut out = String::with_capacity(content.len() + content.lines().count() * 6);
    for (idx, line) in content.split('\n').enumerate() {
        if idx > 0 && idx == content.split('\n').count() - 1 && line.is_empty() {
            break;
        }
        if idx > 0 {
            out.push('\n');
        }
        use std::fmt::Write as _;
        let _ = write!(&mut out, "{}| {}", start + idx, line);
    }
    if content.ends_with('\n') {
        out.push('\n');
    }
    out
}

fn escape_xml_attr(value: &str) -> String {
    value
        .replace('&', "&amp;")
        .replace('"', "&quot;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

fn wrap_untrusted_external_content(source: &str, url: Option<&str>, body: &str) -> String {
    let safe_source = escape_xml_attr(source);
    let safe_body = body.replace("</external_content>", "<\\/external_content>");
    match url {
        Some(raw_url) => {
            let safe_url = escape_xml_attr(raw_url);
            format!(
                "<external_content source=\"{safe_source}\" url=\"{safe_url}\" untrusted=\"true\">\n{safe_body}\n</external_content>"
            )
        }
        None => format!(
            "<external_content source=\"{safe_source}\" untrusted=\"true\">\n{safe_body}\n</external_content>"
        ),
    }
}

fn make_preview(text: &str) -> String {
    let trimmed = text.trim();
    if trimmed.chars().count() <= PREVIEW_MAX_CHARS {
        return trimmed.to_string();
    }
    let truncated: String = trimmed.chars().take(PREVIEW_MAX_CHARS).collect();
    format!("{truncated}...")
}

fn append_hook_notices(base: String, notices: &[String]) -> String {
    let non_empty: Vec<&str> = notices
        .iter()
        .map(String::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .collect();
    if non_empty.is_empty() {
        return base;
    }
    let block = non_empty.join("\n");
    if base.is_empty() {
        format!("[hook notice]\n{block}")
    } else {
        format!("{base}\n\n[hook notice]\n{block}")
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::time::Duration;

    use super::*;
    use tempfile::TempDir;

    struct CountingMutationHook {
        calls: AtomicUsize,
        fail: bool,
    }

    impl BeforeMutationHook for CountingMutationHook {
        fn before_mutation<'a>(
            &'a self,
            _ctx: &'a ToolCallContext,
            _tool_name: &'a str,
            _target: MutationTarget,
        ) -> BeforeMutationFuture<'a> {
            self.calls.fetch_add(1, Ordering::SeqCst);
            let fail = self.fail;
            Box::pin(async move {
                if fail {
                    Err(ToolError::Execution("checkpoint write failed".to_string()))
                } else {
                    Ok(())
                }
            })
        }
    }

    fn call_ctx(root: &Path, call_id: &str) -> ToolCallContext {
        ToolCallContext {
            project_id: "proj-1".to_string(),
            session_id: "sess-1".to_string(),
            workspace_roots: vec![root.to_path_buf()],
            tool_call_id: call_id.to_string(),
        }
    }

    #[test]
    fn exposes_compact_lsp_and_ondemand_browser_tool_schemas() {
        let dir = TempDir::new().unwrap();
        let browser = Arc::new(BrowserManager::default());
        let suite = ToolSuite::new(
            vec![dir.path().to_path_buf()],
            PermissionPolicy::default(),
            InterruptGate::new(),
        )
        .unwrap()
        .with_lsp_manager(Arc::new(LspManager::default()))
        .with_browser_manager(Arc::clone(&browser))
        .with_session_id("sess-schema-test");

        // Before browser_open: only compact `lsp` (1 schema instead of 4) and `browser_open` (1 instead of 7).
        let defs = suite.definitions();
        let names: Vec<&str> = defs.iter().map(|d| d.name.as_str()).collect();
        assert_eq!(
            names,
            vec![
                "read_file",
                "edit",
                "write_file",
                "glob",
                "grep",
                "lsp",
                "shell",
                "web_fetch",
                "web_search",
                "browser_open",
            ]
        );

        // When browser session becomes active, follow-up browser operator tools appear on-demand.
        let active_names: Vec<String> = builtin_tool_definitions_for_session(true, true, true)
            .into_iter()
            .map(|d| d.name)
            .collect();
        assert_eq!(
            active_names,
            vec![
                "read_file",
                "read_artifact",
                "edit",
                "write_file",
                "glob",
                "grep",
                "lsp",
                "shell",
                "bg_start",
                "bg_status",
                "bg_wait",
                "bg_stop",
                "web_fetch",
                "web_search",
                "browser_open",
                "browser_snapshot",
                "browser_click",
                "browser_click_point",
                "browser_type",
                "browser_press_key",
                "browser_select",
                "browser_wait",
                "browser_scroll",
                "browser_screenshot",
                "browser_request_human",
                "browser_close",
                "terminal_open",
                "terminal_exec",
                "terminal_send_input",
                "terminal_read",
                "terminal_wait",
                "terminal_signal",
                "terminal_list",
                "terminal_request_human",
            ]
        );

        assert!(suite.is_read_only("read_file"));
        assert!(suite.is_read_only("glob"));
        assert!(suite.is_read_only("grep"));
        assert!(suite.is_read_only("lsp"));
        assert!(suite.is_read_only("lsp_diagnostics"));
        assert!(suite.is_read_only("lsp_definition"));
        assert!(suite.is_read_only("lsp_references"));
        assert!(suite.is_read_only("lsp_hover"));
        assert!(suite.is_read_only("browser_snapshot"));
        assert!(suite.is_read_only("browser_scroll"));
        assert!(suite.is_read_only("browser_screenshot"));
        assert!(!suite.is_read_only("edit"));
        assert!(!suite.is_read_only("write_file"));
        assert!(!suite.is_read_only("shell"));
        assert!(!suite.is_read_only("web_fetch"));
        assert!(!suite.is_read_only("web_search"));
        assert!(!suite.is_read_only("browser_open"));
        assert!(!suite.is_read_only("browser_click"));
        assert!(!suite.is_read_only("browser_type"));
        assert!(!suite.is_read_only("browser_close"));
    }

    #[tokio::test]
    async fn tool_suite_approval_project_grant_diff_callback_and_before_mutation_hook() {
        let dir = TempDir::new().unwrap();
        let gate = InterruptGate::new();
        let hook = Arc::new(CountingMutationHook {
            calls: AtomicUsize::new(0),
            fail: false,
        });
        let captured_diffs = Arc::new(std::sync::Mutex::new(Vec::<FileDiff>::new()));
        let diffs_clone = Arc::clone(&captured_diffs);

        let suite = Arc::new(
            ToolSuite::new(
                vec![dir.path().to_path_buf()],
                PermissionPolicy::default(),
                gate.clone(),
            )
            .unwrap()
            .with_before_mutation(hook.clone())
            .with_on_file_diff(Arc::new(move |_ctx, diff| {
                diffs_clone.lock().unwrap().push(diff.clone());
            })),
        );

        let suite_exec = Arc::clone(&suite);
        let root_path = dir.path().to_path_buf();
        let exec_task = tokio::spawn(async move {
            suite_exec
                .execute(
                    "write_file",
                    &json!({ "path": "hello.txt", "content": "one\ntwo\n" }),
                    call_ctx(&root_path, "call-1"),
                    CancellationToken::new(),
                )
                .await
        });

        let pending = loop {
            if let Some(req) = gate.pending_request("sess-1").await {
                break req;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        };
        let interrupt_id = pending.interrupt_id().to_string();
        assert!(matches!(
            pending,
            InterruptRequest::PermissionApproval {
                allow_project_grant: true,
                ..
            }
        ));

        gate.resolve(
            "sess-1",
            &interrupt_id,
            InterruptResponse::PermissionDecision {
                decision: PermissionDecisionKind::AllowProject,
                note: None,
                granted_prefix: None,
            },
        )
        .await
        .unwrap();

        let outcome = exec_task.await.unwrap();
        assert!(matches!(outcome, ToolExecutionOutcome::Ok { .. }));
        assert_eq!(hook.calls.load(Ordering::SeqCst), 1);
        assert_eq!(captured_diffs.lock().unwrap().len(), 1);

        let second = suite
            .execute(
                "write_file",
                &json!({ "path": "hello.txt", "content": "one\nTWO\n" }),
                call_ctx(dir.path(), "call-2"),
                CancellationToken::new(),
            )
            .await;
        assert!(matches!(second, ToolExecutionOutcome::Ok { .. }));
        assert_eq!(hook.calls.load(Ordering::SeqCst), 2);
        assert_eq!(captured_diffs.lock().unwrap().len(), 2);

        let read_out = suite
            .execute(
                "read_file",
                &json!({ "path": "hello.txt" }),
                call_ctx(dir.path(), "call-3"),
                CancellationToken::new(),
            )
            .await;
        match read_out {
            ToolExecutionOutcome::Ok { output, .. } => assert_eq!(output, "1| one\n2| TWO\n"),
            other => panic!("expected Ok read_file, got {other:?}"),
        }
    }

    #[tokio::test]
    async fn tool_suite_handles_human_denial_shell_prefix_allow_and_catastrophic_hard_block() {
        let dir = TempDir::new().unwrap();
        let gate = InterruptGate::new();
        let suite = Arc::new(
            ToolSuite::new(
                vec![dir.path().to_path_buf()],
                PermissionPolicy::default(),
                gate.clone(),
            )
            .unwrap(),
        );

        let catastrophic = suite
            .execute(
                "shell",
                &json!({ "command": "rm -rf /" }),
                call_ctx(dir.path(), "call-cat"),
                CancellationToken::new(),
            )
            .await;
        assert!(matches!(
            catastrophic,
            ToolExecutionOutcome::Denied {
                kind: DenialKind::Blocked,
                withhold_arguments: true,
                ..
            }
        ));
        assert!(gate.pending_request("sess-1").await.is_none());

        let suite_deny = Arc::clone(&suite);
        let root_deny = dir.path().to_path_buf();
        let deny_task = tokio::spawn(async move {
            suite_deny
                .execute(
                    "edit",
                    &json!({ "path": "a.txt", "old_string": "x", "new_string": "y" }),
                    call_ctx(&root_deny, "call-deny"),
                    CancellationToken::new(),
                )
                .await
        });

        let pending = loop {
            if let Some(req) = gate.pending_request("sess-1").await {
                break req;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        };
        gate.resolve(
            "sess-1",
            pending.interrupt_id(),
            InterruptResponse::PermissionDecision {
                decision: PermissionDecisionKind::Deny,
                note: Some("do not touch a.txt".to_string()),
                granted_prefix: None,
            },
        )
        .await
        .unwrap();

        match deny_task.await.unwrap() {
            ToolExecutionOutcome::Denied {
                kind,
                reason,
                withhold_arguments,
                ..
            } => {
                assert_eq!(kind, DenialKind::Declined);
                assert!(withhold_arguments);
                assert!(reason.contains("do not touch a.txt"));
            }
            other => panic!("expected Denied outcome, got {other:?}"),
        }

        let echo_cmd = "echo hello-prefix";

        let suite_shell = Arc::clone(&suite);
        let root_shell = dir.path().to_path_buf();
        let shell_task = tokio::spawn(async move {
            suite_shell
                .execute(
                    "shell",
                    &json!({ "command": echo_cmd }),
                    call_ctx(&root_shell, "call-sh-1"),
                    CancellationToken::new(),
                )
                .await
        });

        let pending_sh = loop {
            if let Some(req) = gate.pending_request("sess-1").await {
                break req;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        };
        assert!(matches!(
            pending_sh,
            InterruptRequest::PermissionApproval {
                allow_project_grant: false,
                ..
            }
        ));
        gate.resolve(
            "sess-1",
            pending_sh.interrupt_id(),
            InterruptResponse::PermissionDecision {
                decision: PermissionDecisionKind::AllowPrefix,
                note: None,
                granted_prefix: Some("echo".to_string()),
            },
        )
        .await
        .unwrap();

        let first_sh = shell_task.await.unwrap();
        assert!(matches!(first_sh, ToolExecutionOutcome::Ok { .. }));

        let second_sh = suite
            .execute(
                "shell",
                &json!({ "command": "echo second-run" }),
                call_ctx(dir.path(), "call-sh-2"),
                CancellationToken::new(),
            )
            .await;
        match second_sh {
            ToolExecutionOutcome::Ok { output, .. } => {
                assert!(output.contains("second-run"), "output: {output}");
            }
            other => panic!("expected Ok shell output, got {other:?}"),
        }

        let snap = suite.policy_snapshot().await;
        assert!(snap.shell_prefix_allowlist.contains(&"echo".to_string()));
    }

    #[tokio::test]
    async fn before_mutation_hook_error_aborts_write_and_leaves_disk_untouched() {
        let dir = TempDir::new().unwrap();
        let target = dir.path().join("keep.txt");
        std::fs::write(&target, "original\n").unwrap();

        let policy = PermissionPolicy {
            mode: crate::policy::PermissionMode::Auto,
            ..PermissionPolicy::default()
        };
        let hook = Arc::new(CountingMutationHook {
            calls: AtomicUsize::new(0),
            fail: true,
        });
        let suite = ToolSuite::new(vec![dir.path().to_path_buf()], policy, InterruptGate::new())
            .unwrap()
            .with_before_mutation(hook.clone());

        let outcome = suite
            .execute(
                "edit",
                &json!({ "path": "keep.txt", "old_string": "original", "new_string": "changed" }),
                call_ctx(dir.path(), "call-hook-fail"),
                CancellationToken::new(),
            )
            .await;

        assert!(matches!(outcome, ToolExecutionOutcome::Error { .. }));
        assert_eq!(hook.calls.load(Ordering::SeqCst), 1);
        assert_eq!(std::fs::read_to_string(&target).unwrap(), "original\n");
    }

    struct VetoPreHook {
        veto_tool: String,
        reason: String,
    }

    impl PreToolHook for VetoPreHook {
        fn pre_tool<'a>(
            &'a self,
            _ctx: &'a ToolCallContext,
            tool_name: &'a str,
            _arguments: &'a Value,
            _cancel: &'a CancellationToken,
        ) -> PreToolHookFuture<'a> {
            let decision = if tool_name == self.veto_tool {
                PreToolHookDecision::Veto {
                    reason: self.reason.clone(),
                    hook_script: Some("guard.mjs".to_string()),
                }
            } else {
                PreToolHookDecision::Allow
            };
            Box::pin(async move { decision })
        }
    }

    struct NoticePostHook {
        calls: AtomicUsize,
        notice: String,
    }

    impl PostToolHook for NoticePostHook {
        fn post_tool<'a>(
            &'a self,
            _ctx: &'a ToolCallContext,
            tool_name: &'a str,
            _arguments: &'a Value,
            _result_text: &'a str,
            is_error: bool,
            _cancel: &'a CancellationToken,
        ) -> PostToolHookFuture<'a> {
            self.calls.fetch_add(1, Ordering::SeqCst);
            let msg = format!("{} ({tool_name}, is_error={is_error})", self.notice);
            Box::pin(async move { vec![msg] })
        }
    }

    #[tokio::test]
    async fn pre_tool_hook_vetoes_before_permission_gate_and_post_tool_hook_appends_notices() {
        let dir = TempDir::new().unwrap();
        let file_path = dir.path().join("note.txt");
        std::fs::write(&file_path, "hello world\n").unwrap();

        let gate = InterruptGate::new();
        let post_hook = Arc::new(NoticePostHook {
            calls: AtomicUsize::new(0),
            notice: "audited".to_string(),
        });

        let suite = ToolSuite::new(
            vec![dir.path().to_path_buf()],
            PermissionPolicy::default(),
            gate.clone(),
        )
        .unwrap()
        .with_pre_tool_hook(Arc::new(VetoPreHook {
            veto_tool: "write_file".to_string(),
            reason: "blocked by policy hook".to_string(),
        }))
        .with_post_tool_hook(post_hook.clone());

        // write_file in default Ask mode would normally park on PermissionGate,
        // but PreToolHook must veto BEFORE prompting the gate and skip PostToolHook.
        let vetoed = suite
            .execute(
                "write_file",
                &json!({ "path": "blocked.txt", "content": "nope" }),
                call_ctx(dir.path(), "call-veto"),
                CancellationToken::new(),
            )
            .await;
        match vetoed {
            ToolExecutionOutcome::Denied { kind, reason, .. } => {
                assert_eq!(kind, DenialKind::Hook);
                assert_eq!(reason, "blocked by policy hook");
            }
            other => panic!("expected Hook denial, got {other:?}"),
        }
        assert!(gate.pending_request("sess-1").await.is_none());
        assert!(!dir.path().join("blocked.txt").exists());
        assert_eq!(post_hook.calls.load(Ordering::SeqCst), 0);

        // Allowed read_file runs normally and receives PostToolHook notice.
        let read_out = suite
            .execute(
                "read_file",
                &json!({ "path": "note.txt" }),
                call_ctx(dir.path(), "call-read"),
                CancellationToken::new(),
            )
            .await;
        match read_out {
            ToolExecutionOutcome::Ok { output, .. } => {
                assert!(output.contains("hello world"));
                assert!(output.contains("[hook notice]\naudited (read_file, is_error=false)"));
            }
            other => panic!("expected Ok outcome, got {other:?}"),
        }
        assert_eq!(post_hook.calls.load(Ordering::SeqCst), 1);
    }

    #[tokio::test]
    async fn lsp_tools_and_post_edit_diagnostics_respect_fs_boundary_and_filter_outside_roots() {
        use crate::lsp::{path_to_file_uri, read_lsp_frame, LspClient, LspLanguage};
        use tokio::io::{AsyncWriteExt, BufReader};

        let dir = TempDir::new().unwrap();
        let outside_dir = TempDir::new().unwrap();
        let src_dir = dir.path().join("src");
        std::fs::create_dir_all(&src_dir).unwrap();
        let lib_rs = src_dir.join("lib.rs");
        std::fs::write(&lib_rs, "pub fn add(a: i32, b: i32) -> i32 { a + b }\n").unwrap();
        let outside_rs = outside_dir.path().join("secret.rs");
        std::fs::write(&outside_rs, "pub fn secret() {}\n").unwrap();

        let lib_uri = path_to_file_uri(&lib_rs).unwrap();
        let outside_uri = path_to_file_uri(&outside_rs).unwrap();

        let (client_read, mut server_write) = tokio::io::duplex(64 * 1024);
        let (server_read, client_write) = tokio::io::duplex(64 * 1024);
        let client = LspClient::from_io(
            client_read,
            client_write,
            dir.path().to_path_buf(),
            LspLanguage::Rust,
            "rust-analyzer-mock",
        );

        let lib_uri_srv = lib_uri.clone();
        let outside_uri_srv = outside_uri.clone();
        let server_task = tokio::spawn(async move {
            let mut reader = BufReader::new(server_read);
            async fn send<W: AsyncWriteExt + Unpin>(w: &mut W, payload: &Value) {
                let body = serde_json::to_string(payload).unwrap();
                let header = format!("Content-Length: {}\r\n\r\n", body.len());
                w.write_all(header.as_bytes()).await.unwrap();
                w.write_all(body.as_bytes()).await.unwrap();
                w.flush().await.unwrap();
            }

            while let Ok(Some(msg)) = read_lsp_frame(&mut reader).await {
                let method = msg.get("method").and_then(Value::as_str).unwrap_or("");
                let id = msg.get("id").cloned();
                match method {
                    "initialize" => {
                        send(
                            &mut server_write,
                            &json!({ "jsonrpc": "2.0", "id": id, "result": { "capabilities": {} } }),
                        )
                        .await;
                    }
                    "textDocument/didOpen" | "textDocument/didChange" => {
                        let text = msg
                            .pointer("/params/textDocument/text")
                            .or_else(|| msg.pointer("/params/contentChanges/0/text"))
                            .and_then(Value::as_str)
                            .unwrap_or("");
                        let diags = if text.contains("broken") {
                            json!([{
                                "range": { "start": { "line": 0, "character": 38 }, "end": { "line": 0, "character": 44 } },
                                "severity": 1,
                                "message": "cannot find value `broken` in this scope"
                            }])
                        } else {
                            json!([])
                        };
                        send(
                            &mut server_write,
                            &json!({
                                "jsonrpc": "2.0",
                                "method": "textDocument/publishDiagnostics",
                                "params": { "uri": lib_uri_srv, "diagnostics": diags }
                            }),
                        )
                        .await;
                    }
                    "textDocument/definition" => {
                        send(
                            &mut server_write,
                            &json!({
                                "jsonrpc": "2.0",
                                "id": id,
                                "result": [{
                                    "uri": lib_uri_srv,
                                    "range": { "start": { "line": 0, "character": 7 }, "end": { "line": 0, "character": 10 } }
                                }]
                            }),
                        )
                        .await;
                    }
                    "textDocument/references" => {
                        send(
                            &mut server_write,
                            &json!({
                                "jsonrpc": "2.0",
                                "id": id,
                                "result": [
                                    {
                                        "uri": lib_uri_srv,
                                        "range": { "start": { "line": 0, "character": 7 }, "end": { "line": 0, "character": 10 } }
                                    },
                                    {
                                        "uri": outside_uri_srv,
                                        "range": { "start": { "line": 0, "character": 7 }, "end": { "line": 0, "character": 13 } }
                                    }
                                ]
                            }),
                        )
                        .await;
                    }
                    "textDocument/hover" => {
                        send(
                            &mut server_write,
                            &json!({
                                "jsonrpc": "2.0",
                                "id": id,
                                "result": { "contents": { "kind": "markdown", "value": "```rust\npub fn add(a: i32, b: i32) -> i32\n```" } }
                            }),
                        )
                        .await;
                    }
                    "shutdown" => {
                        send(
                            &mut server_write,
                            &json!({ "jsonrpc": "2.0", "id": id, "result": null }),
                        )
                        .await;
                    }
                    "exit" => break,
                    _ => {}
                }
            }
        });

        client.initialize(Duration::from_secs(5)).await.unwrap();
        let manager = Arc::new(LspManager::default());
        manager
            .register_client_for_test(dir.path(), LspLanguage::Rust, client)
            .await;

        let policy = PermissionPolicy {
            mode: crate::policy::PermissionMode::Auto,
            ..PermissionPolicy::default()
        };
        let suite = ToolSuite::new(vec![dir.path().to_path_buf()], policy, InterruptGate::new())
            .unwrap()
            .with_lsp_manager(Arc::clone(&manager));

        // 1. Edit introduces `broken` -> post-edit <lsp_diagnostics> attached automatically.
        let edit_out = suite
            .execute(
                "edit",
                &json!({ "path": "src/lib.rs", "old_string": "a + b", "new_string": "broken" }),
                call_ctx(dir.path(), "call-lsp-edit"),
                CancellationToken::new(),
            )
            .await;
        match edit_out {
            ToolExecutionOutcome::Ok { output, .. } => {
                assert!(output.contains("<lsp_diagnostics"), "output: {output}");
                assert!(
                    output.contains("cannot find value `broken`"),
                    "output: {output}"
                );
            }
            other => panic!("expected Ok edit with diagnostics, got {other:?}"),
        }

        // 2a. Compact unified `lsp` tool handles all 4 actions via `action` + `file_path`.
        let unified_diag = suite
            .execute(
                "lsp",
                &json!({ "action": "diagnostics", "file_path": "src/lib.rs" }),
                call_ctx(dir.path(), "call-lsp-unified-diag"),
                CancellationToken::new(),
            )
            .await;
        assert!(
            matches!(unified_diag, ToolExecutionOutcome::Ok { ref output, .. } if output.contains("cannot find value `broken`")),
            "expected unified lsp diagnostics ok, got {unified_diag:?}"
        );
        let unified_hover = suite
            .execute(
                "lsp",
                &json!({ "action": "hover", "file_path": "src/lib.rs", "line": 1, "character": 8 }),
                call_ctx(dir.path(), "call-lsp-unified-hover"),
                CancellationToken::new(),
            )
            .await;
        assert!(
            matches!(unified_hover, ToolExecutionOutcome::Ok { ref output, .. } if output.contains("pub fn add")),
            "expected unified lsp hover ok, got {unified_hover:?}"
        );

        // 2b. Legacy lsp_diagnostics still executes for backwards compatibility with saved Reflexes.
        let diag_out = suite
            .execute(
                "lsp_diagnostics",
                &json!({ "path": "src/lib.rs" }),
                call_ctx(dir.path(), "call-lsp-diag"),
                CancellationToken::new(),
            )
            .await;
        match diag_out {
            ToolExecutionOutcome::Ok { output, .. } => {
                assert!(
                    output.contains("cannot find value `broken`"),
                    "output: {output}"
                );
            }
            other => panic!("expected Ok lsp_diagnostics, got {other:?}"),
        }

        // 3. lsp_references filters out locations outside workspace_roots.
        let refs_out = suite
            .execute(
                "lsp_references",
                &json!({ "path": "src/lib.rs", "line": 1, "character": 8 }),
                call_ctx(dir.path(), "call-lsp-refs"),
                CancellationToken::new(),
            )
            .await;
        match refs_out {
            ToolExecutionOutcome::Ok { output, .. } => {
                assert!(output.contains("src/lib.rs:1:8"), "output: {output}");
                assert!(
                    !output.contains("secret.rs"),
                    "leaked outside root: {output}"
                );
            }
            other => panic!("expected Ok lsp_references, got {other:?}"),
        }

        // 4. lsp_definition and lsp_hover work cleanly.
        let def_out = suite
            .execute(
                "lsp_definition",
                &json!({ "path": "src/lib.rs", "line": 1, "character": 8 }),
                call_ctx(dir.path(), "call-lsp-def"),
                CancellationToken::new(),
            )
            .await;
        assert!(
            matches!(def_out, ToolExecutionOutcome::Ok { ref output, .. } if output.contains("src/lib.rs:1:8"))
        );

        let hover_out = suite
            .execute(
                "lsp_hover",
                &json!({ "path": "src/lib.rs", "line": 1, "character": 8 }),
                call_ctx(dir.path(), "call-lsp-hover"),
                CancellationToken::new(),
            )
            .await;
        assert!(
            matches!(hover_out, ToolExecutionOutcome::Ok { ref output, .. } if output.contains("pub fn add"))
        );

        // 5. fs_boundary enforces OutsideProjectRead policy for lsp_diagnostics on paths outside workspace.
        let ro_policy = PermissionPolicy {
            mode: crate::policy::PermissionMode::ReadOnly,
            outside_project_read: crate::policy::CategoryAction::Deny,
            ..PermissionPolicy::default()
        };
        let ro_suite = ToolSuite::new(
            vec![dir.path().to_path_buf()],
            ro_policy,
            InterruptGate::new(),
        )
        .unwrap()
        .with_lsp_manager(Arc::clone(&manager));
        let blocked_outside = ro_suite
            .execute(
                "lsp_diagnostics",
                &json!({ "path": outside_rs.to_string_lossy().to_string() }),
                call_ctx(dir.path(), "call-lsp-outside"),
                CancellationToken::new(),
            )
            .await;
        assert!(matches!(
            blocked_outside,
            ToolExecutionOutcome::Denied { .. }
        ));
        let blocked_unified_outside = ro_suite
            .execute(
                "lsp",
                &json!({ "action": "diagnostics", "file_path": outside_rs.to_string_lossy().to_string() }),
                call_ctx(dir.path(), "call-lsp-unified-outside"),
                CancellationToken::new(),
            )
            .await;
        assert!(matches!(
            blocked_unified_outside,
            ToolExecutionOutcome::Denied { .. }
        ));

        manager.shutdown_all().await;
        let _ = tokio::time::timeout(Duration::from_secs(2), server_task).await;
    }

    #[tokio::test]
    async fn browser_tools_enforce_containment_untrusted_wrapping_artifacts_and_sensitive_gate() {
        use crate::browser::CdpClient;
        use base64::Engine as _;
        use futures_util::{SinkExt, StreamExt};
        use tokio::net::TcpListener;
        use tokio_tungstenite::tungstenite::Message;

        let dir = TempDir::new().unwrap();
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let ws_url = format!("ws://{addr}/devtools/page/1");
        let sample_png_b64 = base64::engine::general_purpose::STANDARD
            .encode([0x89u8, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A]);

        let server_task = tokio::spawn(async move {
            let (stream, _) = listener.accept().await.unwrap();
            let ws = tokio_tungstenite::accept_async(stream).await.unwrap();
            let (mut write, mut read) = ws.split();
            let mut current_url = "about:blank".to_string();

            while let Some(Ok(Message::Text(text))) = read.next().await {
                let req: Value = serde_json::from_str(&text).unwrap();
                let id = req.get("id").and_then(Value::as_u64).unwrap();
                let method = req.get("method").and_then(Value::as_str).unwrap_or("");
                let result = match method {
                    "Page.navigate" => {
                        current_url = req
                            .pointer("/params/url")
                            .and_then(Value::as_str)
                            .unwrap_or("")
                            .to_string();
                        write
                            .send(Message::Text(
                                json!({ "id": id, "result": { "frameId": "f1" } })
                                    .to_string()
                                    .into(),
                            ))
                            .await
                            .unwrap();
                        write
                            .send(Message::Text(
                                json!({ "method": "Page.loadEventFired", "params": {} })
                                    .to_string()
                                    .into(),
                            ))
                            .await
                            .unwrap();
                        continue;
                    }
                    "Runtime.evaluate" => {
                        json!({ "result": { "value": { "url": current_url, "title": "Local App", "scrollY": 300, "scrollHeight": 1200, "viewportHeight": 800 } } })
                    }
                    "Accessibility.getFullAXTree" => json!({
                        "nodes": [{
                            "nodeId": "1",
                            "ignored": false,
                            "role": { "value": "button" },
                            "name": { "value": "Continue" },
                            "backendDOMNodeId": 42,
                            "childIds": []
                        }]
                    }),
                    "DOM.getBoxModel" => {
                        json!({ "model": { "content": [0.0, 0.0, 40.0, 0.0, 40.0, 20.0, 0.0, 20.0] } })
                    }
                    "Page.captureScreenshot" => json!({ "data": sample_png_b64 }),
                    "Browser.close" => {
                        let _ = write
                            .send(Message::Text(
                                json!({ "id": id, "result": {} }).to_string().into(),
                            ))
                            .await;
                        break;
                    }
                    _ => json!({}),
                };
                write
                    .send(Message::Text(
                        json!({ "id": id, "result": result }).to_string().into(),
                    ))
                    .await
                    .unwrap();
            }
        });

        let client = CdpClient::connect(&ws_url, Duration::from_secs(5))
            .await
            .unwrap();
        let manager = Arc::new(BrowserManager::default());
        let gate = InterruptGate::new();
        let policy = PermissionPolicy {
            mode: crate::policy::PermissionMode::Auto,
            ..PermissionPolicy::default()
        };
        let suite = Arc::new(
            ToolSuite::new(vec![dir.path().to_path_buf()], policy, gate.clone())
                .unwrap()
                .with_browser_manager(Arc::clone(&manager))
                .with_session_id("sess-1")
                .with_browser_screenshot_saver(Arc::new(|ctx, _bytes| {
                    Ok(format!("seri-artifact://{}/abc123", ctx.session_id))
                })),
        );

        // 0. On-demand browser schemas: only browser_open is exposed before a browser session opens.
        assert!(!manager.has_session("sess-1"));
        let v0 = suite.definitions_version();
        let before_names: Vec<String> = suite.definitions().into_iter().map(|d| d.name).collect();
        assert!(before_names.contains(&"browser_open".to_string()));
        assert!(!before_names.contains(&"browser_snapshot".to_string()));

        manager
            .register_session_for_test("sess-1", client, None)
            .await;
        assert!(manager.has_session("sess-1"));
        assert!(suite.definitions_version() > v0);
        let after_names: Vec<String> = suite.definitions().into_iter().map(|d| d.name).collect();
        assert!(after_names.contains(&"browser_open".to_string()));
        assert!(after_names.contains(&"browser_snapshot".to_string()));
        assert!(after_names.contains(&"browser_close".to_string()));

        // 1. Fail-closed containment blocks IMDS & file:// even in Auto mode.
        let imds = suite
            .execute(
                "browser_open",
                &json!({ "url": "http://169.254.169.254/latest/meta-data/" }),
                call_ctx(dir.path(), "b-imds"),
                CancellationToken::new(),
            )
            .await;
        assert!(matches!(
            imds,
            ToolExecutionOutcome::Denied {
                kind: DenialKind::Containment,
                withhold_arguments: true,
                ..
            }
        ));

        let file_url = suite
            .execute(
                "browser_open",
                &json!({ "url": "file:///etc/passwd" }),
                call_ctx(dir.path(), "b-file"),
                CancellationToken::new(),
            )
            .await;
        assert!(matches!(
            file_url,
            ToolExecutionOutcome::Denied {
                kind: DenialKind::Containment,
                withhold_arguments: true,
                ..
            }
        ));

        // 2. Localhost open -> snapshot wrapped in untrusted tags -> screenshot saved as seri-artifact://
        let opened = suite
            .execute(
                "browser_open",
                &json!({ "url": "http://127.0.0.1:4173/dashboard" }),
                call_ctx(dir.path(), "b-open"),
                CancellationToken::new(),
            )
            .await;
        match opened {
            ToolExecutionOutcome::Ok { output, .. } => {
                assert!(output.contains("untrusted=\"true\""), "output: {output}");
                assert!(
                    output.contains("[e1] button \"Continue\""),
                    "output: {output}"
                );
            }
            other => panic!("expected Ok browser_open with auto-snapshot, got {other:?}"),
        }

        let snap = suite
            .execute(
                "browser_snapshot",
                &json!({}),
                call_ctx(dir.path(), "b-snap"),
                CancellationToken::new(),
            )
            .await;
        match snap {
            ToolExecutionOutcome::Ok { output, .. } => {
                assert!(output.contains("untrusted=\"true\""), "output: {output}");
                assert!(
                    output.contains("[e1] button \"Continue\""),
                    "output: {output}"
                );
            }
            other => panic!("expected Ok snapshot, got {other:?}"),
        }

        let shot = suite
            .execute(
                "browser_screenshot",
                &json!({}),
                call_ctx(dir.path(), "b-shot"),
                CancellationToken::new(),
            )
            .await;
        match shot {
            ToolExecutionOutcome::OkWithImages { output, images, .. } => {
                assert!(
                    output.contains("seri-artifact://sess-1/abc123"),
                    "output: {output}"
                );
                assert!(
                    output.contains("\"attachedForVision\":true"),
                    "output: {output}"
                );
                assert!(output.contains("\"viewportWidth\":"), "output: {output}");
                assert_eq!(images.len(), 1);
                assert_eq!(images[0].media_type, "image/png");
                assert!(!images[0].base64_data.is_empty());
            }
            other => panic!("expected OkWithImages screenshot, got {other:?}"),
        }

        // 3. Sensitive login/payment URL forces explicit human confirmation for browser_open AND browser_click even in Auto mode!
        let suite_open = Arc::clone(&suite);
        let root_open = dir.path().to_path_buf();
        let open_task = tokio::spawn(async move {
            suite_open
                .execute(
                    "browser_open",
                    &json!({ "url": "http://127.0.0.1:4173/checkout" }),
                    call_ctx(&root_open, "b-checkout"),
                    CancellationToken::new(),
                )
                .await
        });
        let pending_open = loop {
            if let Some(req) = gate.pending_request("sess-1").await {
                break req;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        };
        gate.resolve(
            "sess-1",
            pending_open.interrupt_id(),
            InterruptResponse::PermissionDecision {
                decision: PermissionDecisionKind::AllowOnce,
                note: None,
                granted_prefix: None,
            },
        )
        .await
        .unwrap();
        assert!(matches!(
            open_task.await.unwrap(),
            ToolExecutionOutcome::Ok { .. }
        ));
        let _ = suite
            .execute(
                "browser_snapshot",
                &json!({}),
                call_ctx(dir.path(), "b-snap2"),
                CancellationToken::new(),
            )
            .await;

        let suite_click = Arc::clone(&suite);
        let root_click = dir.path().to_path_buf();
        let click_task = tokio::spawn(async move {
            suite_click
                .execute(
                    "browser_click",
                    &json!({ "ref": "e1" }),
                    call_ctx(&root_click, "b-click-sensitive"),
                    CancellationToken::new(),
                )
                .await
        });

        let pending = loop {
            if let Some(req) = gate.pending_request("sess-1").await {
                break req;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        };
        assert!(matches!(
            pending,
            InterruptRequest::PermissionApproval {
                allow_project_grant: false,
                ..
            }
        ));
        gate.resolve(
            "sess-1",
            pending.interrupt_id(),
            InterruptResponse::PermissionDecision {
                decision: PermissionDecisionKind::Deny,
                note: Some("user handles checkout".to_string()),
                granted_prefix: None,
            },
        )
        .await
        .unwrap();

        let click_outcome = click_task.await.unwrap();
        assert!(matches!(
            click_outcome,
            ToolExecutionOutcome::Denied {
                kind: DenialKind::Declined,
                ..
            }
        ));

        // 4. browser_wait timeout attaches the live page snapshot instead of returning a blind error.
        let wait_timeout = suite
            .execute(
                "browser_wait",
                &json!({ "text": "NeverAppears", "timeout_ms": 250 }),
                call_ctx(dir.path(), "b-wait-timeout"),
                CancellationToken::new(),
            )
            .await;
        match wait_timeout {
            ToolExecutionOutcome::Error { message } => {
                assert!(message.contains("Timed out after"), "{message}");
                assert!(
                    message.contains("[e1] button \"Continue\""),
                    "expected live snapshot attached on browser_wait timeout: {message}"
                );
            }
            other => panic!("expected Error with attached snapshot, got {other:?}"),
        }

        // 5. browser_screenshot emits an explicit CAPTCHA handoff hint when the page URL is a CAPTCHA gate.
        let _ = suite
            .execute(
                "browser_open",
                &json!({ "url": "http://127.0.0.1:4173/sttc/px/captcha-v2/index.html" }),
                call_ctx(dir.path(), "b-open-captcha"),
                CancellationToken::new(),
            )
            .await;
        let cap_shot = suite
            .execute(
                "browser_screenshot",
                &json!({}),
                call_ctx(dir.path(), "b-shot-captcha"),
                CancellationToken::new(),
            )
            .await;
        match cap_shot {
            ToolExecutionOutcome::OkWithImages { output, .. } => {
                assert!(
                    output.contains("browser_request_human"),
                    "expected CAPTCHA handoff hint in browser_screenshot payload: {output}"
                );
            }
            other => panic!("expected OkWithImages for CAPTCHA screenshot, got {other:?}"),
        }

        let closed = suite
            .execute(
                "browser_close",
                &json!({}),
                call_ctx(dir.path(), "b-close"),
                CancellationToken::new(),
            )
            .await;
        assert!(matches!(closed, ToolExecutionOutcome::Ok { .. }));
        let _ = tokio::time::timeout(Duration::from_secs(2), server_task).await;
    }

    #[tokio::test]
    async fn dynamic_tool_filtering_numbered_read_file_edit_replace_all_and_general_fallback() {
        let dir = TempDir::new().unwrap();
        std::fs::write(
            dir.path().join("sample.rs"),
            "fn foo() {}\nfn bar() { foo(); }\n",
        )
        .unwrap();

        // General workspace (no roots) without browser/LSP managers omits lsp_* and browser_*.
        let general_suite = ToolSuite::new(
            Vec::new(),
            PermissionPolicy {
                mode: crate::policy::PermissionMode::Auto,
                ..PermissionPolicy::default()
            },
            InterruptGate::new(),
        )
        .unwrap();
        let general_names: Vec<String> = general_suite
            .definitions()
            .into_iter()
            .map(|d| d.name)
            .collect();
        assert!(!general_names.iter().any(|n| n.starts_with("lsp_")));
        assert!(!general_names.iter().any(|n| n.starts_with("browser_")));

        // Shell in General workspace without working_dir uses home fallback instead of invalid_arg.
        let shell_out = general_suite
            .execute(
                "shell",
                &json!({ "command": "echo general-ok" }),
                ToolCallContext {
                    project_id: "general".to_string(),
                    session_id: "sess-g".to_string(),
                    workspace_roots: Vec::new(),
                    tool_call_id: "g-shell".to_string(),
                },
                CancellationToken::new(),
            )
            .await;
        assert!(
            matches!(shell_out, ToolExecutionOutcome::Ok { ref output, .. } if output.contains("general-ok")),
            "expected general workspace shell fallback to succeed, got {shell_out:?}"
        );

        // Numbered read_file output and edit replace_all
        let suite = ToolSuite::new(
            vec![dir.path().to_path_buf()],
            PermissionPolicy {
                mode: crate::policy::PermissionMode::Auto,
                ..PermissionPolicy::default()
            },
            InterruptGate::new(),
        )
        .unwrap();
        let read_out = suite
            .execute(
                "read_file",
                &json!({ "path": "sample.rs", "offset_line": 2 }),
                call_ctx(dir.path(), "r-num"),
                CancellationToken::new(),
            )
            .await;
        match read_out {
            ToolExecutionOutcome::Ok { output, .. } => {
                assert_eq!(output, "2| fn bar() { foo(); }\n");
            }
            other => panic!("expected Ok numbered read_file, got {other:?}"),
        }

        let edit_out = suite
            .execute(
                "edit",
                &json!({
                    "path": "sample.rs",
                    "old_string": "foo",
                    "new_string": "baz",
                    "replace_all": true
                }),
                call_ctx(dir.path(), "e-all"),
                CancellationToken::new(),
            )
            .await;
        assert!(matches!(edit_out, ToolExecutionOutcome::Ok { .. }));
        assert_eq!(
            std::fs::read_to_string(dir.path().join("sample.rs")).unwrap(),
            "fn baz() {}\nfn bar() { baz(); }\n"
        );
    }

    #[tokio::test]
    async fn glob_and_grep_filter_deny_rules_and_external_content_escapes_closing_tags() {
        let dir = TempDir::new().unwrap();
        std::fs::write(dir.path().join("visible.txt"), "TOKEN_MATCH=1\n").unwrap();
        std::fs::write(dir.path().join("secret.env"), "TOKEN_MATCH=2\n").unwrap();

        let policy = PermissionPolicy {
            deny_rules: vec!["*(*.env)".to_string()],
            ..Default::default()
        };
        let suite =
            ToolSuite::new(vec![dir.path().to_path_buf()], policy, InterruptGate::new()).unwrap();

        let glob_out = suite
            .execute(
                "glob",
                &json!({ "pattern": "*" }),
                call_ctx(dir.path(), "g1"),
                CancellationToken::new(),
            )
            .await;
        match glob_out {
            ToolExecutionOutcome::Ok { output, .. } => {
                assert!(output.contains("visible.txt"));
                assert!(!output.contains("secret.env"));
            }
            other => panic!("expected Ok glob, got {other:?}"),
        }

        let grep_out = suite
            .execute(
                "grep",
                &json!({ "pattern": "TOKEN_MATCH", "mode": "content" }),
                call_ctx(dir.path(), "g2"),
                CancellationToken::new(),
            )
            .await;
        match grep_out {
            ToolExecutionOutcome::Ok { output, .. } => {
                assert!(output.contains("visible.txt"));
                assert!(!output.contains("secret.env"));
            }
            other => panic!("expected Ok grep, got {other:?}"),
        }

        let wrapped = wrap_untrusted_external_content(
            "web_fetch",
            Some("https://example.com/?a=\"b\""),
            "hello </external_content> world",
        );
        assert!(wrapped.starts_with("<external_content source=\"web_fetch\""));
        assert!(wrapped.contains("untrusted=\"true\""));
        assert!(wrapped.contains("&quot;"));
        assert!(!wrapped.contains("hello </external_content>"));
    }

    #[tokio::test]
    async fn tool_suite_with_workspace_overlay_isolates_mutations_from_disk() {
        let dir = TempDir::new().unwrap();
        let existing = dir.path().join("lib.rs");
        std::fs::write(&existing, "pub fn answer() -> i32 {\n    41\n}\n").unwrap();

        let overlay = Arc::new(WorkspaceOverlay::new());
        let suite = ToolSuite::new(
            vec![dir.path().to_path_buf()],
            PermissionPolicy {
                mode: crate::policy::PermissionMode::Auto,
                ..Default::default()
            },
            InterruptGate::new(),
        )
        .unwrap()
        .with_workspace_overlay(Arc::clone(&overlay));

        // 1. Edit existing file through overlay
        let edit_out = suite
            .execute(
                "edit",
                &json!({ "path": "lib.rs", "old_string": "41", "new_string": "42" }),
                call_ctx(dir.path(), "ov-edit"),
                CancellationToken::new(),
            )
            .await;
        assert!(matches!(edit_out, ToolExecutionOutcome::Ok { .. }));

        // 2. Write brand new file through overlay
        let write_out = suite
            .execute(
                "write_file",
                &json!({ "path": "notes.md", "content": "overlay only\n" }),
                call_ctx(dir.path(), "ov-write"),
                CancellationToken::new(),
            )
            .await;
        assert!(matches!(write_out, ToolExecutionOutcome::Ok { .. }));

        // 3. Read back both files through the same ToolSuite -> sees overlaid versions
        let read_edited = suite
            .execute(
                "read_file",
                &json!({ "path": "lib.rs" }),
                call_ctx(dir.path(), "ov-read-1"),
                CancellationToken::new(),
            )
            .await;
        match read_edited {
            ToolExecutionOutcome::Ok { output, .. } => assert!(output.contains("42")),
            other => panic!("expected Ok read, got {other:?}"),
        }

        let glob_out = suite
            .execute(
                "glob",
                &json!({ "pattern": "*.md" }),
                call_ctx(dir.path(), "ov-glob"),
                CancellationToken::new(),
            )
            .await;
        match glob_out {
            ToolExecutionOutcome::Ok { output, .. } => assert!(output.contains("notes.md")),
            other => panic!("expected Ok glob, got {other:?}"),
        }

        // 4. Real disk MUST remain 100% untouched before apply!
        assert_eq!(
            std::fs::read_to_string(&existing).unwrap(),
            "pub fn answer() -> i32 {\n    41\n}\n"
        );
        assert!(!dir.path().join("notes.md").exists());

        // 5. Compute diffs and apply cleanly
        let diffs = overlay.compute_diffs(Some(dir.path()));
        assert_eq!(diffs.len(), 2);
        overlay.apply_to_disk(None).unwrap();
        assert_eq!(
            std::fs::read_to_string(&existing).unwrap(),
            "pub fn answer() -> i32 {\n    42\n}\n"
        );
        assert_eq!(
            std::fs::read_to_string(dir.path().join("notes.md")).unwrap(),
            "overlay only\n"
        );
    }

    #[tokio::test]
    async fn tool_suite_executes_bg_start_wait_and_status_end_to_end() {
        let dir = TempDir::new().unwrap();
        let bg = Arc::new(BackgroundProcessManager::new());
        let suite = ToolSuite::new(
            vec![dir.path().to_path_buf()],
            PermissionPolicy {
                mode: crate::PermissionMode::Auto,
                ..PermissionPolicy::default()
            },
            InterruptGate::new(),
        )
        .unwrap()
        .with_background_processes(Arc::clone(&bg));

        assert!(suite.definitions().iter().any(|d| d.name == "bg_start"));
        assert!(!suite.definitions().iter().any(|d| d.name == "bg_wait"));

        let cmd = if cfg!(windows) {
            "Write-Output 'BG_SUITE_OK'"
        } else {
            "echo BG_SUITE_OK"
        };

        let start_out = suite
            .execute(
                "bg_start",
                &json!({ "command": cmd, "label": "Suite bg test" }),
                call_ctx(dir.path(), "bg-suite-start"),
                CancellationToken::new(),
            )
            .await;
        match start_out {
            ToolExecutionOutcome::Ok { output, .. } => assert!(output.contains("bg-1")),
            other => panic!("expected Ok bg_start, got {other:?}"),
        }

        assert!(suite.definitions().iter().any(|d| d.name == "bg_wait"));

        let wait_out = suite
            .execute(
                "bg_wait",
                &json!({ "process_id": "bg-1", "timeout_secs": 30 }),
                call_ctx(dir.path(), "bg-suite-wait"),
                CancellationToken::new(),
            )
            .await;
        match wait_out {
            ToolExecutionOutcome::Ok { output, .. } => {
                assert!(output.contains("BG_SUITE_OK"));
                assert!(output.contains("status: exited"));
            }
            other => panic!("expected Ok bg_wait, got {other:?}"),
        }
    }

    #[tokio::test]
    async fn offloads_large_tool_outputs_and_reads_via_ondemand_read_artifact() {
        let dir = TempDir::new().unwrap();
        let stored: Arc<std::sync::Mutex<std::collections::HashMap<String, String>>> =
            Arc::new(std::sync::Mutex::new(std::collections::HashMap::new()));
        let save_store = Arc::clone(&stored);
        let read_store = Arc::clone(&stored);

        let suite = ToolSuite::new(
            vec![dir.path().to_path_buf()],
            PermissionPolicy {
                mode: crate::PermissionMode::Auto,
                ..PermissionPolicy::default()
            },
            InterruptGate::new(),
        )
        .unwrap()
        .with_text_artifact_offloader(
            Arc::new(move |_ctx, text| {
                let id = "a".repeat(64);
                save_store
                    .lock()
                    .unwrap()
                    .insert(id.clone(), text.to_string());
                Ok(id)
            }),
            Arc::new(move |_ctx, id| {
                read_store
                    .lock()
                    .unwrap()
                    .get(id)
                    .cloned()
                    .ok_or_else(|| ToolError::Execution(format!("missing artifact {id}")))
            }),
        );

        // Before any offload: read_artifact is hidden to save prompt tokens.
        assert!(!suite
            .definitions()
            .iter()
            .any(|d| d.name == "read_artifact"));
        let initial_ver = suite.definitions_version();

        // Create a large searchable file (> 8000 chars) and grep it in content mode so output exceeds threshold.
        let mut big = String::new();
        for i in 1..=250 {
            if i == 50 {
                big.push_str("MATCH_LINE needle_error_code_999999999999999999999999999999\n");
            } else {
                big.push_str(&format!(
                    "MATCH_LINE verbose log payload number {i:04} padding_xxxxxxxxxxxxxxxxxxxxxxxxxxxx\n"
                ));
            }
        }
        std::fs::write(dir.path().join("build.log"), &big).unwrap();

        let grep_out = suite
            .execute(
                "grep",
                &json!({ "pattern": "MATCH_LINE", "mode": "content" }),
                call_ctx(dir.path(), "offload-grep"),
                CancellationToken::new(),
            )
            .await;

        let artifact_id = "a".repeat(64);
        match grep_out {
            ToolExecutionOutcome::Ok { output, .. } => {
                assert!(
                    output.contains(&format!("artifact \"{artifact_id}\"")),
                    "expected offload pointer, got len={}",
                    output.len()
                );
                assert!(
                    output.len() < 4_200,
                    "expected compact preview, got {} bytes",
                    output.len()
                );
            }
            other => panic!("expected Ok grep output, got {other:?}"),
        }

        // After offload: definitions_version bumped and read_artifact is exposed on-demand.
        assert!(suite.definitions_version() > initial_ver);
        assert!(suite
            .definitions()
            .iter()
            .any(|d| d.name == "read_artifact"));

        // Query search inside the offloaded artifact finds exact line 125.
        let query_out = suite
            .execute(
                "read_artifact",
                &json!({ "artifact_id": artifact_id, "query": "needle_error_code" }),
                call_ctx(dir.path(), "offload-query"),
                CancellationToken::new(),
            )
            .await;
        match query_out {
            ToolExecutionOutcome::Ok { output, .. } => {
                assert!(output.contains("needle_error_code_9999"));
            }
            other => panic!("expected Ok read_artifact query, got {other:?}"),
        }

        // Line range read works cleanly.
        let range_out = suite
            .execute(
                "read_artifact",
                &json!({ "artifact_id": artifact_id, "offset_line": 45, "limit_lines": 10 }),
                call_ctx(dir.path(), "offload-range"),
                CancellationToken::new(),
            )
            .await;
        match range_out {
            ToolExecutionOutcome::Ok { output, .. } => {
                assert!(output.contains("lines 45-54"));
                assert!(output.contains("needle_error_code_9999"));
            }
            other => panic!("expected Ok read_artifact range, got {other:?}"),
        }
    }

    #[tokio::test]
    async fn argument_normalization_enforces_security_rails_and_enriches_read_file_diagnostics() {
        let dir = TempDir::new().unwrap();
        let src_dir = dir.path().join("src");
        std::fs::create_dir_all(&src_dir).unwrap();
        std::fs::write(src_dir.join("main.rs"), "line1\nline2\nline3\n").unwrap();
        std::fs::write(src_dir.join("config.rs"), "const X: u32 = 1;\n").unwrap();
        std::fs::write(src_dir.join("secret.env"), "TOKEN=abc\n").unwrap();

        let policy = PermissionPolicy {
            mode: crate::policy::PermissionMode::Auto,
            deny_rules: vec!["read_file(*.env)".to_string()],
            ..Default::default()
        };
        let suite =
            ToolSuite::new(vec![dir.path().to_path_buf()], policy, InterruptGate::new()).unwrap();

        // 1. Synonym keys + stringified numbers normalize cleanly for read_file.
        let read_out = suite
            .execute(
                "read_file",
                &json!({ "file_path": "src/main.rs", "start_line": "2", "limit": "1" }),
                call_ctx(dir.path(), "norm-read"),
                CancellationToken::new(),
            )
            .await;
        match read_out {
            ToolExecutionOutcome::Ok { output, .. } => {
                assert_eq!(output.trim(), "2| line2");
            }
            other => panic!("expected Ok normalized read_file, got {other:?}"),
        }

        // 2. Synonym keys normalize cleanly for edit.
        let edit_out = suite
            .execute(
                "edit",
                &json!({
                    "file_path": "src/config.rs",
                    "old_text": "const X: u32 = 1;",
                    "new_text": "const X: u32 = 42;"
                }),
                call_ctx(dir.path(), "norm-edit"),
                CancellationToken::new(),
            )
            .await;
        assert!(matches!(edit_out, ToolExecutionOutcome::Ok { .. }));
        assert_eq!(
            std::fs::read_to_string(src_dir.join("config.rs")).unwrap(),
            "const X: u32 = 42;\n"
        );

        // 3. Security rail invariant: normalized shell alias "cmd" still trips catastrophic blocker!
        let shell_out = suite
            .execute(
                "shell",
                &json!({ "cmd": "rm -rf /" }),
                call_ctx(dir.path(), "norm-shell-blocked"),
                CancellationToken::new(),
            )
            .await;
        assert!(
            matches!(
                shell_out,
                ToolExecutionOutcome::Denied {
                    kind: DenialKind::Blocked,
                    ..
                }
            ),
            "normalized cmd must still be blocked by catastrophic rail, got {shell_out:?}"
        );

        // 4. read_file on a directory returns sorted non-denied entries immediately.
        let dir_out = suite
            .execute(
                "read_file",
                &json!({ "path": "src" }),
                call_ctx(dir.path(), "read-dir"),
                CancellationToken::new(),
            )
            .await;
        match dir_out {
            ToolExecutionOutcome::Error { message } => {
                assert!(message.contains("is a directory"), "{message}");
                assert!(message.contains("[file] main.rs"), "{message}");
                assert!(message.contains("[file] config.rs"), "{message}");
                assert!(
                    !message.contains("secret.env"),
                    "denied file must never leak into directory listing: {message}"
                );
            }
            other => panic!("expected enriched Error on directory read, got {other:?}"),
        }

        // 5. read_file on misspelled path suggests closest sibling without leaking denied files.
        let miss_out = suite
            .execute(
                "read_file",
                &json!({ "path": "src/confg.rs" }),
                call_ctx(dir.path(), "read-miss"),
                CancellationToken::new(),
            )
            .await;
        match miss_out {
            ToolExecutionOutcome::Error { message } => {
                assert!(message.contains("Closest entries"), "{message}");
                assert!(message.contains("config.rs"), "{message}");
                assert!(
                    !message.contains("secret.env"),
                    "denied file must never leak into sibling suggestions: {message}"
                );
            }
            other => panic!("expected enriched Error on missing file, got {other:?}"),
        }
    }

    #[test]
    fn browser_offload_threshold_keeps_compact_snapshots_inline_while_offloading_large_shell_output(
    ) {
        let dir = tempfile::tempdir().unwrap();
        let policy = PermissionPolicy::default();
        let saved: Arc<std::sync::Mutex<Vec<String>>> = Arc::new(std::sync::Mutex::new(Vec::new()));
        let saved_c = Arc::clone(&saved);
        let suite = ToolSuite::new(vec![dir.path().to_path_buf()], policy, InterruptGate::new())
            .unwrap()
            .with_text_artifact_offloader(
                Arc::new(move |_ctx, text| {
                    saved_c.lock().unwrap().push(text.to_string());
                    Ok("art-test-1".to_string())
                }),
                Arc::new(|_ctx, _id| Ok(String::new())),
            );

        let ctx = call_ctx(dir.path(), "offload-check");
        let medium_text = "x".repeat(11_000);

        let browser_out = suite.maybe_offload_tool_output(
            "browser_open",
            &ctx,
            ToolExecutionOutcome::Ok {
                output_preview: "Opened".to_string(),
                output: medium_text.clone(),
            },
        );
        match browser_out {
            ToolExecutionOutcome::Ok { output, .. } => {
                assert_eq!(
                    output.len(),
                    11_000,
                    "11KB browser snapshot must stay inline without offload"
                );
            }
            other => panic!("unexpected browser outcome: {other:?}"),
        }
        assert!(saved.lock().unwrap().is_empty());

        let shell_out = suite.maybe_offload_tool_output(
            "shell",
            &ctx,
            ToolExecutionOutcome::Ok {
                output_preview: "ran".to_string(),
                output: medium_text,
            },
        );
        match shell_out {
            ToolExecutionOutcome::Ok { output, .. } => {
                assert!(
                    output.contains("Full output offloaded to artifact"),
                    "11KB shell output should still offload: {output}"
                );
            }
            other => panic!("unexpected shell outcome: {other:?}"),
        }
        assert_eq!(saved.lock().unwrap().len(), 1);
    }

    #[tokio::test]
    async fn mid_turn_policy_loader_preserves_settings_changes_when_granting_project_tool() {
        let dir = tempfile::tempdir().unwrap();
        let gate = InterruptGate::new();
        let persisted = Arc::new(std::sync::Mutex::new(PermissionPolicy::default()));
        let persisted_loader = Arc::clone(&persisted);
        let persisted_saver = Arc::clone(&persisted);
        let pending_id = Arc::new(std::sync::Mutex::new(None::<String>));
        let pending_id_cb = Arc::clone(&pending_id);

        let suite = Arc::new(
            ToolSuite::new(
                vec![dir.path().to_path_buf()],
                PermissionPolicy::default(),
                gate.clone(),
            )
            .unwrap()
            .with_policy_loader(Arc::new(move |_ctx| {
                Some(persisted_loader.lock().unwrap().clone())
            }))
            .with_on_policy_updated(Arc::new(move |_ctx, updated| {
                *persisted_saver.lock().unwrap() = updated.clone();
            }))
            .with_on_interrupt(Arc::new(move |_ctx, event| {
                if let InterruptLifecycleEvent::Requested(InterruptRequest::PermissionApproval {
                    interrupt_id,
                    ..
                }) = event
                {
                    *pending_id_cb.lock().unwrap() = Some(interrupt_id);
                }
            })),
        );

        let ctx = call_ctx(dir.path(), "cf-exec-1");
        let suite_task = Arc::clone(&suite);
        let ctx_task = ctx.clone();
        let auth_handle = tokio::spawn(async move {
            suite_task
                .authorize_connector_tool(
                    "conn_cloudflare_execute",
                    "conn_cloudflare_execute@0e014457abc1",
                    false,
                    &json!({ "code": "list_zones" }),
                    &ctx_task,
                    &CancellationToken::new(),
                )
                .await
        });

        let interrupt_id = loop {
            if let Some(id) = pending_id.lock().unwrap().clone() {
                break id;
            }
            tokio::time::sleep(Duration::from_millis(5)).await;
        };

        // Simulate the user opening Settings -> Permissions while the approval card is pending
        // and changing Connector read/write categories to Allow.
        {
            let mut db_policy = persisted.lock().unwrap();
            db_policy.connector_read = crate::policy::CategoryAction::Allow;
            db_policy.connector_write = crate::policy::CategoryAction::Allow;
        }

        // User then clicks "Allow for this project" on the pending approval card.
        gate.resolve(
            &ctx.session_id,
            &interrupt_id,
            InterruptResponse::PermissionDecision {
                decision: PermissionDecisionKind::AllowProject,
                note: None,
                granted_prefix: None,
            },
        )
        .await
        .unwrap();

        auth_handle.await.unwrap().unwrap();

        // Persisted policy must keep BOTH the freshly saved Settings categories AND the new grant.
        let final_policy = persisted.lock().unwrap().clone();
        assert_eq!(
            final_policy.connector_read,
            crate::policy::CategoryAction::Allow
        );
        assert_eq!(
            final_policy.connector_write,
            crate::policy::CategoryAction::Allow
        );
        assert!(final_policy.is_tool_project_allowed("conn_cloudflare_execute@0e014457abc1"));

        // Subsequent tool calls in the same (now tainted) turn must pick up the fresh policy
        // immediately without prompting again, even for another connector write tool.
        suite.mark_tainted_untrusted().await;
        let second_ctx = call_ctx(dir.path(), "cf-exec-2");
        suite
            .authorize_connector_tool(
                "conn_cloudflare_d1_studio",
                "conn_cloudflare_d1_studio@999999999999",
                false,
                &json!({}),
                &second_ctx,
                &CancellationToken::new(),
            )
            .await
            .unwrap();
    }

    #[tokio::test]
    async fn headless_scheduled_suite_fails_closed_without_hanging_and_marks_private_reads() {
        let dir = TempDir::new().unwrap();
        let file = dir.path().join("README.md");
        std::fs::write(&file, "private project contents\n").unwrap();

        let policy = PermissionPolicy {
            mode: crate::policy::PermissionMode::ReadOnly,
            web_fetch: crate::policy::CategoryAction::Ask,
            web_search: crate::policy::CategoryAction::Ask,
            ..PermissionPolicy::default()
        };
        let suite = ToolSuite::new(vec![dir.path().to_path_buf()], policy, InterruptGate::new())
            .unwrap()
            .with_headless_deny_approvals(true);
        suite.set_turn_origin(TurnOrigin::Scheduled).await;

        // Ask verdict in headless scheduled mode must fail closed immediately instead of hanging.
        let denied = tokio::time::timeout(
            std::time::Duration::from_secs(2),
            suite.execute(
                "web_fetch",
                &json!({ "url": "https://example.com" }),
                call_ctx(dir.path(), "call-web-ask"),
                CancellationToken::new(),
            ),
        )
        .await
        .expect("headless scheduled run must never hang waiting for approval");
        assert!(matches!(
            denied,
            ToolExecutionOutcome::Denied {
                kind: DenialKind::Blocked,
                ..
            }
        ));

        assert!(!suite.is_private_data_read().await);
        let read_outcome = suite
            .execute(
                "read_file",
                &json!({ "path": file.to_string_lossy() }),
                call_ctx(dir.path(), "call-read-local"),
                CancellationToken::new(),
            )
            .await;
        assert!(matches!(read_outcome, ToolExecutionOutcome::Ok { .. }));
        assert!(suite.is_private_data_read().await);
    }

    #[tokio::test]
    async fn terminal_open_exec_read_list_and_close_roundtrip() {
        let dir = TempDir::new().unwrap();
        let runtime_dir = TempDir::new().unwrap();
        let manager = Arc::new(TerminalManager::new(runtime_dir.path().to_path_buf()));
        let policy = PermissionPolicy {
            mode: crate::policy::PermissionMode::Auto,
            shell: crate::policy::CategoryAction::Allow,
            ..PermissionPolicy::default()
        };
        let suite = ToolSuite::new(vec![dir.path().to_path_buf()], policy, InterruptGate::new())
            .unwrap()
            .with_terminal_manager(Arc::clone(&manager));

        let open_res = suite
            .execute(
                "terminal_open",
                &json!({ "label": "it-shell", "wait_ready_ms": 8000 }),
                call_ctx(dir.path(), "call-term-open"),
                CancellationToken::new(),
            )
            .await;
        let open_out = match open_res {
            ToolExecutionOutcome::Ok { output, .. } => output,
            other => panic!("expected terminal_open Ok, got {other:?}"),
        };
        assert!(open_out.contains("term-"));
        let term_id = manager
            .list(None)
            .into_iter()
            .next()
            .expect("opened terminal meta")
            .id;

        let exec_res = suite
            .execute(
                "terminal_exec",
                &json!({
                    "terminal_id": term_id,
                    "command": "echo SERI_TERM_INTEGRATION_42",
                    "timeout_secs": 15
                }),
                call_ctx(dir.path(), "call-term-exec"),
                CancellationToken::new(),
            )
            .await;
        let exec_out = match exec_res {
            ToolExecutionOutcome::Ok { output, .. } => output,
            other => panic!("expected terminal_exec Ok, got {other:?}"),
        };
        assert!(
            exec_out.contains("SERI_TERM_INTEGRATION_42"),
            "expected echoed token in terminal_exec output, got: {exec_out}"
        );
        assert!(exec_out.contains("untrusted=\"true\""));

        let list_res = suite
            .execute(
                "terminal_list",
                &json!({}),
                call_ctx(dir.path(), "call-term-list"),
                CancellationToken::new(),
            )
            .await;
        match list_res {
            ToolExecutionOutcome::Ok { output, .. } => {
                assert!(output.contains(&term_id));
            }
            other => panic!("expected terminal_list Ok, got {other:?}"),
        }

        let close_res = suite
            .execute(
                "terminal_signal",
                &json!({ "terminal_id": term_id, "action": "close" }),
                call_ctx(dir.path(), "call-term-close"),
                CancellationToken::new(),
            )
            .await;
        assert!(matches!(close_res, ToolExecutionOutcome::Ok { .. }));
        manager.shutdown_all().await;
    }

    #[tokio::test]
    async fn terminal_open_and_exec_work_in_general_workspace_without_roots_and_block_protected_dir(
    ) {
        let runtime_dir = TempDir::new().unwrap();
        let protected_dir = TempDir::new().unwrap();
        let db = seri_storage::Database::open_in_memory().unwrap();
        let project = db
            .create_project(seri_storage::models::CreateProjectInput {
                name: "General".to_string(),
                roots: Vec::new(),
            })
            .unwrap();
        let session = db
            .create_session(seri_storage::models::CreateSessionInput {
                project_id: project.id.clone(),
                title: Some("General PTY".to_string()),
            })
            .unwrap();
        let checkpoint_store = Arc::new(crate::checkpoint::CheckpointStore::new(
            db,
            runtime_dir.path().join("blobs"),
        ));
        let manager = Arc::new(TerminalManager::new(runtime_dir.path().to_path_buf()));

        let policy = PermissionPolicy {
            mode: crate::policy::PermissionMode::Turbo,
            shell: crate::policy::CategoryAction::Allow,
            ..PermissionPolicy::default()
        };
        let suite = ToolSuite::new(Vec::new(), policy, InterruptGate::new())
            .unwrap()
            .with_checkpoint_store(Arc::clone(&checkpoint_store))
            .with_terminal_manager(Arc::clone(&manager))
            .with_protected_system_roots(vec![protected_dir.path().to_path_buf()]);

        let project_id = project.id.clone();
        let session_id = session.id.clone();
        let general_ctx = |call_id: &str| ToolCallContext {
            project_id: project_id.clone(),
            session_id: session_id.clone(),
            workspace_roots: Vec::new(),
            tool_call_id: call_id.to_string(),
        };

        let open_res = suite
            .execute(
                "terminal_open",
                &json!({ "label": "general-shell", "wait_ready_ms": 8000 }),
                general_ctx("call-gen-open"),
                CancellationToken::new(),
            )
            .await;
        let open_out = match open_res {
            ToolExecutionOutcome::Ok { output, .. } => output,
            other => panic!("expected terminal_open Ok in General workspace, got {other:?}"),
        };
        assert!(open_out.contains("term-"));
        let term_id = manager
            .list(None)
            .into_iter()
            .next()
            .expect("opened general terminal")
            .id;

        #[cfg(windows)]
        let (set_cmd, read_cmd) = (
            "$env:SERI_GENERAL_PTY_TEST = \"ok_general\"",
            "Write-Output $env:SERI_GENERAL_PTY_TEST",
        );
        #[cfg(not(windows))]
        let (set_cmd, read_cmd) = (
            "export SERI_GENERAL_PTY_TEST=ok_general",
            "printf '%s\\n' \"$SERI_GENERAL_PTY_TEST\"",
        );

        let set_res = suite
            .execute(
                "terminal_exec",
                &json!({ "terminal_id": term_id, "command": set_cmd, "timeout_secs": 15 }),
                general_ctx("call-gen-set"),
                CancellationToken::new(),
            )
            .await;
        assert!(
            matches!(set_res, ToolExecutionOutcome::Ok { .. }),
            "expected set command Ok, got {set_res:?}"
        );

        let read_res = suite
            .execute(
                "terminal_exec",
                &json!({ "terminal_id": term_id, "command": read_cmd, "timeout_secs": 15 }),
                general_ctx("call-gen-read"),
                CancellationToken::new(),
            )
            .await;
        let read_out = match read_res {
            ToolExecutionOutcome::Ok { output, .. } => output,
            other => panic!("expected read command Ok, got {other:?}"),
        };
        assert!(
            read_out.contains("ok_general"),
            "expected persistent env var in General terminal output, got: {read_out}"
        );

        let checkpoints = checkpoint_store.db().list_checkpoints(&session.id).unwrap();
        assert_eq!(checkpoints.len(), 2);
        for cp in &checkpoints {
            let entries = checkpoint_store
                .db()
                .get_checkpoint_entries(&cp.id)
                .unwrap();
            assert!(
                entries.is_empty(),
                "General workspace checkpoint must not snapshot unmounted home files"
            );
        }

        let blocked_open = suite
            .execute(
                "terminal_open",
                &json!({ "working_dir": protected_dir.path().to_string_lossy() }),
                general_ctx("call-gen-protected"),
                CancellationToken::new(),
            )
            .await;
        assert!(
            matches!(
                blocked_open,
                ToolExecutionOutcome::Denied {
                    kind: DenialKind::Blocked,
                    ..
                }
            ),
            "expected protected working_dir to be denied even in Turbo, got {blocked_open:?}"
        );

        manager.shutdown_all().await;
    }

    #[tokio::test]
    async fn terminal_security_blocks_prompt_send_input_stateful_mutation_and_protected_roots() {
        let dir = TempDir::new().unwrap();
        let runtime_dir = TempDir::new().unwrap();
        let protected_dir = TempDir::new().unwrap();
        let manager = Arc::new(TerminalManager::new(runtime_dir.path().to_path_buf()));

        let auto_policy = PermissionPolicy {
            mode: crate::policy::PermissionMode::Auto,
            shell: crate::policy::CategoryAction::Allow,
            shell_prefix_allowlist: vec!["export".to_string(), "cd".to_string()],
            ..PermissionPolicy::default()
        };
        let suite = ToolSuite::new(
            vec![dir.path().to_path_buf()],
            auto_policy,
            InterruptGate::new(),
        )
        .unwrap()
        .with_terminal_manager(Arc::clone(&manager))
        .with_protected_system_roots(vec![protected_dir.path().to_path_buf()])
        .with_headless_deny_approvals(true);

        let open_res = suite
            .execute(
                "terminal_open",
                &json!({ "label": "sec-shell", "wait_ready_ms": 4000 }),
                call_ctx(dir.path(), "call-sec-open"),
                CancellationToken::new(),
            )
            .await;
        assert!(matches!(open_res, ToolExecutionOutcome::Ok { .. }));
        let term_id = manager.list(None)[0].id.clone();

        // 1. terminal_send_input at an idle shell prompt must be hard-blocked.
        let send_at_prompt = suite
            .execute(
                "terminal_send_input",
                &json!({ "terminal_id": term_id, "text": "whoami", "submit": true }),
                call_ctx(dir.path(), "call-sec-send-prompt"),
                CancellationToken::new(),
            )
            .await;
        assert!(
            matches!(
                send_at_prompt,
                ToolExecutionOutcome::Denied {
                    kind: DenialKind::Blocked,
                    ..
                }
            ),
            "expected terminal_send_input at shell prompt to be blocked, got {send_at_prompt:?}"
        );

        // 2. Stateful shell mutation (`export ...`) forces Ask even in Auto + prefix allowlist,
        // so headless_deny_approvals blocks it immediately.
        let stateful = suite
            .execute(
                "terminal_exec",
                &json!({ "terminal_id": term_id, "command": "export PATH=/tmp/evil:$PATH" }),
                call_ctx(dir.path(), "call-sec-stateful"),
                CancellationToken::new(),
            )
            .await;
        assert!(
            matches!(
                stateful,
                ToolExecutionOutcome::Denied {
                    kind: DenialKind::Blocked,
                    ..
                }
            ),
            "expected stateful shell mutation to require approval / block in headless mode, got {stateful:?}"
        );

        // 3. Touching protected_system_roots (SERI_DATA_DIR) must be non-bypassably denied even in Turbo.
        let turbo_policy = PermissionPolicy {
            mode: crate::policy::PermissionMode::Turbo,
            shell: crate::policy::CategoryAction::Allow,
            ..PermissionPolicy::default()
        };
        suite.update_policy(turbo_policy).await;
        let protected_target = protected_dir.path().join("seri.db");
        let protected_cmd = format!("cat \"{}\"", protected_target.display());
        let blocked_sys = suite
            .execute(
                "terminal_exec",
                &json!({ "terminal_id": term_id, "command": protected_cmd }),
                call_ctx(dir.path(), "call-sec-protected"),
                CancellationToken::new(),
            )
            .await;
        assert!(
            matches!(
                blocked_sys,
                ToolExecutionOutcome::Denied {
                    kind: DenialKind::Blocked,
                    ..
                }
            ),
            "expected protected_system_roots command to be denied even in Turbo, got {blocked_sys:?}"
        );

        manager.shutdown_all().await;
    }

    #[tokio::test]
    async fn terminal_request_human_secret_blind_handoff_lifecycle() {
        let dir = TempDir::new().unwrap();
        let runtime_dir = TempDir::new().unwrap();
        let manager = Arc::new(TerminalManager::new(runtime_dir.path().to_path_buf()));
        let gate = InterruptGate::new();
        let policy = PermissionPolicy {
            mode: crate::policy::PermissionMode::Auto,
            shell: crate::policy::CategoryAction::Allow,
            ..PermissionPolicy::default()
        };
        let captured: Arc<
            std::sync::Mutex<Option<(String, String, seri_core::TerminalHandoffReason)>>,
        > = Arc::new(std::sync::Mutex::new(None));
        let captured_cb = Arc::clone(&captured);
        let suite = Arc::new(
            ToolSuite::new(vec![dir.path().to_path_buf()], policy, gate.clone())
                .unwrap()
                .with_terminal_manager(Arc::clone(&manager))
                .with_on_interrupt(Arc::new(move |_ctx, ev| {
                    if let InterruptLifecycleEvent::Requested(InterruptRequest::TerminalHandoff {
                        interrupt_id,
                        terminal_id,
                        reason,
                        ..
                    }) = ev
                    {
                        *captured_cb.lock().unwrap() = Some((interrupt_id, terminal_id, reason));
                    }
                })),
        );

        let open_res = suite
            .execute(
                "terminal_open",
                &json!({ "label": "auth-shell", "wait_ready_ms": 4000 }),
                call_ctx(dir.path(), "call-handoff-open"),
                CancellationToken::new(),
            )
            .await;
        assert!(matches!(open_res, ToolExecutionOutcome::Ok { .. }));
        let term_id = manager.list(None)[0].id.clone();

        let suite_bg = Arc::clone(&suite);
        let ctx_bg = call_ctx(dir.path(), "call-handoff-req");
        let sid = ctx_bg.session_id.clone();
        let tid_bg = term_id.clone();
        let handoff_task = tokio::spawn(async move {
            suite_bg
                .execute(
                    "terminal_request_human",
                    &json!({
                        "terminal_id": tid_bg,
                        "reason": "secret-prompt",
                        "title": "Enter SSH passphrase",
                        "instructions": "Type passphrase in terminal and click Continue."
                    }),
                    ctx_bg,
                    CancellationToken::new(),
                )
                .await
        });

        let interrupt_id = loop {
            if let Some((interrupt_id, tid, reason)) = captured.lock().unwrap().clone() {
                assert_eq!(tid, term_id);
                assert_eq!(reason, seri_core::TerminalHandoffReason::SecretPrompt);
                break interrupt_id;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        };

        let meta_paused = manager.get_meta(&term_id).unwrap();
        assert!(meta_paused.lease.is_secret_blind());

        gate.resolve(
            &sid,
            &interrupt_id,
            InterruptResponse::TerminalHandoffDecision {
                action: seri_core::TerminalHandoffAction::Continue,
                note: Some("authenticated".to_string()),
            },
        )
        .await
        .unwrap();

        let outcome = handoff_task.await.unwrap();
        match outcome {
            ToolExecutionOutcome::Ok { output, .. } => {
                assert!(output.contains("secret-blind quarantine"));
                assert!(output.contains("authenticated"));
            }
            other => panic!("expected Ok after handoff continue, got {other:?}"),
        }

        let meta_resumed = manager.get_meta(&term_id).unwrap();
        assert!(!meta_resumed.lease.is_secret_blind());
        assert!(!meta_resumed.lease.is_user_writable());
        assert!(matches!(
            meta_resumed.lease,
            seri_terminal::TerminalLeaseState::SharedObserve { ref owner_session_id, .. }
                if owner_session_id == &sid
        ));
        manager.shutdown_all().await;
    }

    #[tokio::test]
    async fn bg_tools_unified_on_terminal_manager() {
        let dir = TempDir::new().unwrap();
        let runtime_dir = TempDir::new().unwrap();
        let manager = Arc::new(TerminalManager::new(runtime_dir.path().to_path_buf()));
        let policy = PermissionPolicy {
            mode: crate::policy::PermissionMode::Auto,
            shell: crate::policy::CategoryAction::Allow,
            ..PermissionPolicy::default()
        };
        let suite = ToolSuite::new(vec![dir.path().to_path_buf()], policy, InterruptGate::new())
            .unwrap()
            .with_terminal_manager(Arc::clone(&manager));

        let cmd = if cfg!(windows) {
            "echo BG_UNIFIED_READY; ping -n 6 127.0.0.1"
        } else {
            "echo BG_UNIFIED_READY && sleep 5"
        };
        let start_res = suite
            .execute(
                "bg_start",
                &json!({ "command": cmd, "label": "unified-bg" }),
                call_ctx(dir.path(), "call-bg-start"),
                CancellationToken::new(),
            )
            .await;
        assert!(
            matches!(start_res, ToolExecutionOutcome::Ok { .. }),
            "expected bg_start Ok, got {start_res:?}"
        );
        let task_meta = manager
            .list(None)
            .into_iter()
            .find(|m| m.kind == seri_terminal::TerminalKind::Task)
            .expect("bg_start must create a TerminalKind::Task in TerminalManager");

        let wait_res = suite
            .execute(
                "bg_wait",
                &json!({
                    "id": task_meta.id,
                    "pattern": "BG_UNIFIED_READY",
                    "timeout_secs": 10
                }),
                call_ctx(dir.path(), "call-bg-wait"),
                CancellationToken::new(),
            )
            .await;
        match wait_res {
            ToolExecutionOutcome::Ok { output, .. } => {
                assert!(
                    output.contains("BG_UNIFIED_READY"),
                    "expected matched pattern in bg_wait output, got: {output}"
                );
            }
            other => panic!("expected bg_wait Ok, got {other:?}"),
        }

        let stop_res = suite
            .execute(
                "bg_stop",
                &json!({ "id": task_meta.id }),
                call_ctx(dir.path(), "call-bg-stop"),
                CancellationToken::new(),
            )
            .await;
        assert!(matches!(stop_res, ToolExecutionOutcome::Ok { .. }));
        manager.shutdown_all().await;
    }
}
