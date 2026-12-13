use std::future::Future;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::sync::{Arc, RwLock};
use std::time::Duration;

use reqwest::Client;
use serde_json::{json, Value};
use seri_core::{
    CoreError, DenialKind, DoneReason, InterruptGate, InterruptRequest, InterruptResponse,
    PermissionDecisionKind, ToolCallContext, ToolExecutionOutcome, ToolExecutor,
};
use seri_providers::ToolDefinition;
use tokio::sync::Mutex;
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

use crate::checkpoint::CheckpointStore;
use crate::diff::FileDiff;
use crate::eol::EolCache;
use crate::error::ToolError;
use crate::gate::{evaluate_tool_call, GateContext, GateVerdict, PreToolUseHook};
use crate::lsp::{
    format_diagnostics_block, LspLocation, LspManager, DEFAULT_POST_EDIT_DIAGNOSTIC_WAIT_MS,
    MAX_DIAGNOSTICS_PER_FILE,
};
use crate::policy::PermissionPolicy;
use crate::safety::{is_inside_roots, normalize_lexical, resolve_against_root};
use crate::tools::{
    build_web_http_client, edit_file, glob_files, grep_files, read_file, run_shell, web_fetch,
    web_search, write_file, GrepMode, GrepOptions, GrepOutput, ReadFileOutput, ShellOptions,
    WebSearchConfig, MAX_FILE_RESULTS, MAX_MATCHES,
};
use crate::truncate::cap_tool_result;

const PREVIEW_MAX_CHARS: usize = 240;
const MAX_LSP_REFERENCES: usize = 50;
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

pub struct ToolSuite {
    gate_context: Arc<Mutex<GateContext>>,
    interrupt_gate: InterruptGate,
    eol_cache: Arc<EolCache>,
    http_client: Client,
    web_search_config: Arc<RwLock<WebSearchConfig>>,
    lsp_manager: Option<Arc<LspManager>>,
    pre_tool_use: Option<Arc<dyn PreToolUseHook>>,
    pre_tool_hook: Option<Arc<dyn PreToolHook>>,
    post_tool_hook: Option<Arc<dyn PostToolHook>>,
    before_mutation: Option<Arc<dyn BeforeMutationHook>>,
    post_write: Option<Arc<dyn PostWriteHook>>,
    on_file_diff: Option<FileDiffCallback>,
    on_interrupt: Option<InterruptEventCallback>,
    on_policy_updated: Option<PolicyUpdatedCallback>,
}

impl ToolSuite {
    pub fn new(
        workspace_roots: Vec<PathBuf>,
        policy: PermissionPolicy,
        interrupt_gate: InterruptGate,
    ) -> Result<Self, ToolError> {
        let http_client = build_web_http_client()?;
        Ok(Self {
            gate_context: Arc::new(Mutex::new(GateContext::new(workspace_roots, policy))),
            interrupt_gate,
            eol_cache: Arc::new(EolCache::new()),
            http_client,
            web_search_config: Arc::new(RwLock::new(WebSearchConfig::default())),
            lsp_manager: None,
            pre_tool_use: None,
            pre_tool_hook: None,
            post_tool_hook: None,
            before_mutation: None,
            post_write: None,
            on_file_diff: None,
            on_interrupt: None,
            on_policy_updated: None,
        })
    }

    pub fn with_lsp_manager(mut self, lsp_manager: Arc<LspManager>) -> Self {
        self.lsp_manager = Some(lsp_manager);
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
        let mut gate_ctx = self.gate_context.lock().await;
        if !ctx.workspace_roots.is_empty() {
            gate_ctx.workspace_roots = ctx.workspace_roots.clone();
        }
        let active_roots = gate_ctx.workspace_roots.clone();

        match evaluate_tool_call(&gate_ctx, name, arguments, self.pre_tool_use.as_deref()) {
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
                let interrupt_id = Uuid::new_v4().to_string();
                let request = InterruptRequest::PermissionApproval {
                    interrupt_id: interrupt_id.clone(),
                    call_id: ctx.tool_call_id.clone(),
                    tool_name: name.to_string(),
                    category: category.as_str().to_string(),
                    summary,
                    detail: format_approval_detail(name, arguments),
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

                if let Some(cb) = &self.on_interrupt {
                    cb(
                        ctx,
                        InterruptLifecycleEvent::Resolved {
                            interrupt_id: interrupt_id.clone(),
                        },
                    );
                }

                match response {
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
                            let stop_turn = gate_ctx.record_human_denial(name, arguments, category);
                            let reason =
                                match note.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
                                    Some(user_note) => {
                                        format!("User denied \"{name}\": {user_note}")
                                    }
                                    None => format!("User denied \"{name}\"."),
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
                            let effective_prefix = granted_prefix
                                .as_deref()
                                .or(suggested_shell_prefix.as_deref());
                            if let Err(err) = gate_ctx.record_human_approval(
                                name,
                                category,
                                decision,
                                effective_prefix,
                            ) {
                                return Err(ToolExecutionOutcome::Denied {
                                    kind: DenialKind::Blocked,
                                    reason: err.to_string(),
                                    is_destructive: false,
                                    withhold_arguments: true,
                                });
                            }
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
                    },
                    Ok(_) => Err(ToolExecutionOutcome::Error {
                        message: "Unexpected interrupt response variant for permission approval."
                            .to_string(),
                    }),
                }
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
            "edit" => self.exec_edit(arguments, &roots, &ctx, &cancel).await,
            "write_file" => self.exec_write_file(arguments, &roots, &ctx, &cancel).await,
            "glob" => self.exec_glob(arguments, &roots, cancel.clone()).await,
            "grep" => self.exec_grep(arguments, &roots, cancel.clone()).await,
            "lsp_diagnostics" => self.exec_lsp_diagnostics(arguments, &roots, &cancel).await,
            "lsp_definition" => self.exec_lsp_definition(arguments, &roots).await,
            "lsp_references" => self.exec_lsp_references(arguments, &roots).await,
            "lsp_hover" => self.exec_lsp_hover(arguments, &roots).await,
            "shell" => {
                self.exec_shell(arguments, &roots, &ctx, cancel.clone())
                    .await
            }
            "web_fetch" => self.exec_web_fetch(arguments, cancel.clone()).await,
            "web_search" => self.exec_web_search(arguments, cancel.clone()).await,
            _ => ToolExecutionOutcome::Error {
                message: format!("Unknown tool \"{name}\": no matching tool definition."),
            },
        };

        self.apply_post_tool_hook(name, arguments, &ctx, &cancel, outcome)
            .await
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

        match read_file(&path, offset_line, limit_lines, &self.eol_cache).await {
            Ok(ReadFileOutput::Text { content, .. }) => ToolExecutionOutcome::Ok {
                output_preview: make_preview(&content),
                output: content,
            },
            Ok(ReadFileOutput::Image {
                mime,
                bytes_len,
                base64_data,
            }) => {
                let output = json!({
                    "kind": "image",
                    "mime": mime,
                    "bytes": bytes_len,
                    "base64": base64_data,
                })
                .to_string();
                ToolExecutionOutcome::Ok {
                    output_preview: format!("Read image ({mime}, {bytes_len} bytes)"),
                    output,
                }
            }
            Err(err) => ToolExecutionOutcome::Error {
                message: err.to_string(),
            },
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

        let path = resolve_tool_path(raw_path, roots);
        if let Err(outcome) = self
            .run_before_mutation(ctx, "edit", MutationTarget::File { path: path.clone() })
            .await
        {
            return outcome;
        }

        match edit_file(&path, old_string, new_string, &self.eol_cache).await {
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
        let Some(raw_path) = str_arg(args, "path") else {
            return invalid_arg("lsp_diagnostics requires a non-empty \"path\" string");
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
            None => match roots.first() {
                Some(primary) => primary.clone(),
                None => return invalid_arg("glob requires a workspace root or \"path\" argument"),
            },
        };

        match glob_files(&root, pattern, cancel).await {
            Ok(out) => {
                let mut body = out.files.join("\n");
                if out.truncated {
                    if !body.is_empty() {
                        body.push('\n');
                    }
                    body.push_str(&format!("[truncated at {MAX_FILE_RESULTS} files]"));
                }
                if body.is_empty() {
                    body = "(no matching files)".to_string();
                }
                let preview = format!("Found {} file(s)", out.files.len());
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
            None => match roots.first() {
                Some(primary) => primary.clone(),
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

        let options = GrepOptions {
            pattern: pattern.to_string(),
            root,
            glob_filter: str_arg(args, "glob").map(str::to_string),
            case_insensitive: args
                .get("case_insensitive")
                .and_then(Value::as_bool)
                .unwrap_or(false),
            mode,
            context_lines: usize_arg(args, "context_lines").unwrap_or(0),
        };

        match grep_files(options, cancel).await {
            Ok(GrepOutput::FilesWithMatches { files, truncated }) => {
                let mut body = files.join("\n");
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
                    output_preview: format!("Matched {} file(s)", files.len()),
                    output: cap_tool_result(&body),
                }
            }
            Ok(GrepOutput::Count { counts, truncated }) => {
                let mut lines: Vec<String> = counts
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
                    output_preview: format!("Matched {} file(s)", counts.len()),
                    output: cap_tool_result(&body),
                }
            }
            Ok(GrepOutput::Content { matches, truncated }) => {
                let mut lines: Vec<String> = matches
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
                let primary_count = matches.iter().filter(|m| !m.is_context).count();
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
            None => match roots.first() {
                Some(primary) => primary.clone(),
                None => {
                    return invalid_arg(
                        "shell requires a workspace root or \"working_dir\" argument",
                    );
                }
            },
        };
        let timeout_secs = args.get("timeout_secs").and_then(Value::as_u64);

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
                let formatted = cap_tool_result(&format!(
                    "URL: {}\nStatus: {}\nContent-Type: {}\n\n{}",
                    out.final_url, out.status, out.content_type, out.content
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
                ToolExecutionOutcome::Ok {
                    output_preview: format!("Returned {} search result(s)", results.len()),
                    output: cap_tool_result(&body),
                }
            }
            Err(err) => ToolExecutionOutcome::Error {
                message: err.to_string(),
            },
        }
    }
}

impl ToolExecutor for ToolSuite {
    fn definitions(&self) -> Vec<ToolDefinition> {
        builtin_tool_definitions()
    }

    fn is_read_only(&self, name: &str) -> bool {
        matches!(
            name,
            "read_file"
                | "glob"
                | "grep"
                | "lsp_diagnostics"
                | "lsp_definition"
                | "lsp_references"
                | "lsp_hover"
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

pub fn builtin_tool_definitions() -> Vec<ToolDefinition> {
    vec![
        ToolDefinition {
            name: "read_file".to_string(),
            description: "Read a file from disk (text or PNG/JPEG/GIF/WebP image <= 4 MiB). Supports optional 1-based line offset and line limit."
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
            name: "edit".to_string(),
            description: "Replace a unique text span directly in a file on disk, preserving line endings and returning a multi-hunk diff. Always read the target file first and include enough surrounding context so `old_string` matches uniquely."
                .to_string(),
            parameters: json!({
                "type": "object",
                "properties": {
                    "path": { "type": "string", "description": "Target file path." },
                    "old_string": { "type": "string", "description": "Unique text snippet to replace." },
                    "new_string": { "type": "string", "description": "Replacement text." }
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
            name: "lsp_diagnostics".to_string(),
            description: "Query compiler/type diagnostics (errors and warnings) for a source file using the local LSP server."
                .to_string(),
            parameters: json!({
                "type": "object",
                "properties": {
                    "path": { "type": "string", "description": "Source file path relative to workspace root or absolute." }
                },
                "required": ["path"],
                "additionalProperties": false
            }),
        },
        ToolDefinition {
            name: "lsp_definition".to_string(),
            description: "Resolve the definition location(s) of the symbol at a 1-based line and character position using the local LSP server."
                .to_string(),
            parameters: json!({
                "type": "object",
                "properties": {
                    "path": { "type": "string", "description": "Source file path." },
                    "line": { "type": "integer", "minimum": 1, "description": "1-based line number." },
                    "character": { "type": "integer", "minimum": 1, "description": "1-based column/character offset." }
                },
                "required": ["path", "line", "character"],
                "additionalProperties": false
            }),
        },
        ToolDefinition {
            name: "lsp_references".to_string(),
            description: "Find workspace references to the symbol at a 1-based line and character position using the local LSP server (capped at 50 results)."
                .to_string(),
            parameters: json!({
                "type": "object",
                "properties": {
                    "path": { "type": "string", "description": "Source file path." },
                    "line": { "type": "integer", "minimum": 1, "description": "1-based line number." },
                    "character": { "type": "integer", "minimum": 1, "description": "1-based column/character offset." },
                    "include_declaration": { "type": "boolean", "description": "Include the symbol declaration itself (default true)." }
                },
                "required": ["path", "line", "character"],
                "additionalProperties": false
            }),
        },
        ToolDefinition {
            name: "lsp_hover".to_string(),
            description: "Retrieve type signature and documentation for the symbol at a 1-based line and character position using the local LSP server."
                .to_string(),
            parameters: json!({
                "type": "object",
                "properties": {
                    "path": { "type": "string", "description": "Source file path." },
                    "line": { "type": "integer", "minimum": 1, "description": "1-based line number." },
                    "character": { "type": "integer", "minimum": 1, "description": "1-based column/character offset." }
                },
                "required": ["path", "line", "character"],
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
            name: "web_fetch".to_string(),
            description: "Fetch a public HTTP/HTTPS URL with SSRF protection and extract readable text."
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
    ]
}

fn is_builtin_tool_name(name: &str) -> bool {
    matches!(
        name,
        "read_file"
            | "edit"
            | "write_file"
            | "glob"
            | "grep"
            | "lsp_diagnostics"
            | "lsp_definition"
            | "lsp_references"
            | "lsp_hover"
            | "shell"
            | "web_fetch"
            | "web_search"
    )
}

fn u32_pos_arg(args: &Value, key: &str) -> Option<u32> {
    args.as_object()
        .and_then(|obj| obj.get(key))
        .and_then(Value::as_u64)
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

fn parse_lsp_position_args(
    _tool_name: &str,
    args: &Value,
    roots: &[PathBuf],
) -> Option<(PathBuf, PathBuf, u32, u32)> {
    let raw_path = str_arg(args, "path")?;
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

fn usize_arg(args: &Value, key: &str) -> Option<usize> {
    args.as_object()
        .and_then(|obj| obj.get(key))
        .and_then(Value::as_u64)
        .and_then(|v| usize::try_from(v).ok())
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
    format!("{tool_name}: {}", args)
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
    fn exposes_all_builtin_tool_schemas_and_marks_read_only_subset() {
        let dir = TempDir::new().unwrap();
        let suite = ToolSuite::new(
            vec![dir.path().to_path_buf()],
            PermissionPolicy::default(),
            InterruptGate::new(),
        )
        .unwrap();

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
                "lsp_diagnostics",
                "lsp_definition",
                "lsp_references",
                "lsp_hover",
                "shell",
                "web_fetch",
                "web_search",
            ]
        );

        assert!(suite.is_read_only("read_file"));
        assert!(suite.is_read_only("glob"));
        assert!(suite.is_read_only("grep"));
        assert!(suite.is_read_only("lsp_diagnostics"));
        assert!(suite.is_read_only("lsp_definition"));
        assert!(suite.is_read_only("lsp_references"));
        assert!(suite.is_read_only("lsp_hover"));
        assert!(!suite.is_read_only("edit"));
        assert!(!suite.is_read_only("write_file"));
        assert!(!suite.is_read_only("shell"));
        assert!(!suite.is_read_only("web_fetch"));
        assert!(!suite.is_read_only("web_search"));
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
            ToolExecutionOutcome::Ok { output, .. } => assert_eq!(output, "one\nTWO\n"),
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

        // 2. lsp_diagnostics returns the error directly.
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

        manager.shutdown_all().await;
        let _ = tokio::time::timeout(Duration::from_secs(2), server_task).await;
    }
}
