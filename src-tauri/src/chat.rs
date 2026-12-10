use std::collections::{BTreeMap, HashMap, HashSet};
use std::future::Future;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::sync::{Arc, Mutex as StdMutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use base64::engine::general_purpose::STANDARD as BASE64_STANDARD;
use base64::Engine;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use seri_core::{
    ask_plan_questions_tool_definition, ask_user_tool_definition, build_stable_tier,
    build_system_prompt, build_volatile_tier, compact_conversation, current_local_date,
    detect_git_branch, dispatch_subagents_tool_definition, estimate_window_tokens,
    execute_ask_plan_questions, execute_ask_user, execute_dispatch_subagents, execute_submit_plan,
    execute_todo_tool, format_todo_tool_output, is_plan_mode_tool, load_agents_md,
    run_turn_with_guard, strip_mutating_tool_definitions, submit_plan_tool_definition,
    todo_list_from_messages, todo_tool_definition, AgentRegistry, CompactionHold,
    CompactionOutcome, ConversationArchive, CoreError, DenialKind, DoneReason, InterruptGate,
    InterruptResponse, MaxDuration, ModelStreamer, NoopToolExecutor, PromptMode, PromptTiers,
    ProviderModelStreamer, ProviderSummaryGenerator, ResolvedChildRoute, RoleRouteOverride,
    RoleRouteTable, RuntimePromptContext, StreamFuture, SubagentDispatchContext,
    SubagentRouteResolver, SummaryGenerator, SummaryRequest, TodoItem, ToolCallContext,
    ToolExecutionOutcome, ToolExecutor, TrajectoryRecorder, TrajectoryTurnMeta, TurnConfig,
    TurnContext, TurnEvent, ASK_PLAN_QUESTIONS_TOOL_NAME, ASK_USER_OVERLAY, ASK_USER_TOOL_NAME,
    DEFAULT_CONTEXT_WINDOW, DEFAULT_PRESERVE_RECENT_TOKENS, DISPATCH_SUBAGENTS_TOOL_NAME,
    PLAN_MODE_OVERLAY, SUBMIT_PLAN_TOOL_NAME, TODO_TOOL_NAME,
};
use seri_extensions::{
    is_stdio_approved, mcp_tools_to_definitions, model_invocable_skills,
    normalize_posix_relative_path, redact_mcp_text, render_always_rules_tier,
    render_skill_invocation, render_skills_tier, run_archivist_pass, should_trigger_archivist,
    skill_tool_definition, sync_server_trust, ArchivistConfig, ArchivistModelContext,
    ArchivistRunReport, ArchivistTrigger, ExtensionError, HookRunner, McpClient, McpServerSpec,
    McpToolDescriptor, MemoryStore, ReviewInbox, RuleInjector, SkillEntry, RULE_MARKER_OPEN,
    SKILL_TOOL_NAME,
};
use seri_providers::{
    apply_local_model_override, capabilities_for_local_model, classify_model_tier,
    codex_request_headers, default_local_capabilities, enrich_catalog_models, grok_request_headers,
    inference_base_url, resolve_execution_options, CatalogModel, CatalogService, ChatMessage,
    ContentPart, CredentialKind, MessageRole, ModelPricing, OAuthSessionManager, OpenRouterOptions,
    ProtocolAdapterKind, ProviderCapabilities, ProviderClient, ProviderError, ProviderRegistry,
    ReasoningEffort, ReasoningSupport, SpeedMode, StallConfig, StreamRequest, ToolDefinition,
    TurnExecutionOptions, CODEX_PROVIDER_ID, DEFAULT_LOCAL_CONTEXT_WINDOW,
    DEFAULT_LOCAL_MAX_OUTPUT_TOKENS, GROK_PROVIDER_ID,
};
use seri_storage::artifacts::{validate_and_sniff_image, ArtifactStore, MAX_IMAGE_BYTES};
use seri_storage::models::{
    CheckpointKind, CheckpointRecord, LocalPreset, PlanRecord, RestoreOutcome, RestorePlan,
    SessionSummary, StoredMessage,
};
use seri_storage::redact::redact_text;
use seri_storage::secrets::{SecretKey, SecretStore};
use seri_storage::Database;
use seri_tools::{
    cap_tool_result, parse_unified_file_diff, FileDiff, InterruptLifecycleEvent, PostToolHook,
    PreToolHook, ToolSuite,
};
use specta_typescript::Number;
use tokio_util::sync::CancellationToken;

use crate::commands::{
    load_catalog_with_cached_overlays, load_codex_oauth_config_from_db,
    load_grok_oauth_config_from_db,
};
use crate::credentials::{
    has_active_api_key_with, has_active_subscription_with, resolve_api_key_credential_with,
    resolve_subscription_account_with,
};
use crate::extensions::get_archivist_config_impl;
use crate::permissions::{resolve_effective_policy, save_project_policy_override};
use crate::settings::{load_subagent_role_route_table, resolve_web_search_config};
use crate::state::{artifact_url, AppState, ArchivistSessionState};

pub const FILE_DIFF_PREVIEW_MARKER: &str = "\n\n__SERI_FILE_DIFF__";

const DEFAULT_SESSION_TITLE: &str = "New session";
const AUTO_TITLE_MAX_CHARS: usize = 60;
const TITLE_GEN_MAX_OUTPUT_TOKENS: u32 = 48;
const TITLE_GEN_TIMEOUT: Duration = Duration::from_secs(12);
const TITLE_GEN_SYSTEM_PROMPT: &str = "Generate a concise 3 to 6 word title summarizing the user's request in the same language as the user's message. Output ONLY the plain title text: no quotes, no markdown, no prefixes like 'Title:', and no trailing period.";
const OAUTH_REFRESH_SKEW_MS: i64 = 60_000;
const MAX_IMAGE_BASE64_LEN: usize = (MAX_IMAGE_BYTES.div_ceil(3) * 4) + 1_024;
const MCP_DISCOVERY_TIMEOUT: Duration = Duration::from_secs(2);
const MCP_PREVIEW_MAX_CHARS: usize = 240;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct SessionTranscriptView {
    pub session: SessionSummary,
    pub messages: Vec<ChatMessageView>,
    pub plans: Vec<PlanRecord>,
    pub todos: Vec<TodoItem>,
    pub compact_window_start: u32,
    pub estimated_window_tokens: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct ChatMessageView {
    pub seq: u32,
    pub role: String,
    pub parts: Vec<MessagePartView>,
    #[specta(type = Number)]
    pub created_at_ms: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(
    tag = "type",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum MessagePartView {
    Text {
        text: String,
    },
    ArtifactImage {
        sha256: String,
        mime: String,
        url: String,
        bytes: u32,
    },
    ToolCall {
        id: String,
        name: String,
        arguments_json: String,
    },
    ToolResult {
        tool_call_id: String,
        content: String,
        is_error: bool,
        diff: Option<FileDiff>,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct AttachedImageView {
    pub artifact_id: String,
    pub sha256: String,
    pub mime: String,
    pub bytes: u32,
    pub url: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct GenerateSessionTitleInput {
    pub session_id: String,
    pub provider_id: String,
    pub model_id: String,
    pub credential_kind: CredentialKind,
    #[serde(default)]
    pub credential_id: Option<String>,
    #[serde(default)]
    pub expected_current_title: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct SendChatInput {
    pub session_id: String,
    pub text: String,
    pub attachment_shas: Vec<String>,
    pub provider_id: String,
    pub model_id: String,
    pub credential_kind: CredentialKind,
    #[serde(default)]
    pub credential_id: Option<String>,
    pub reasoning_effort: Option<ReasoningEffort>,
    pub max_duration_secs: Option<u32>,
    #[serde(default)]
    pub plan_mode: bool,
    #[serde(default)]
    pub context_window: Option<u32>,
    #[serde(default)]
    pub speed_mode: Option<SpeedMode>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct CompactionOutcomeView {
    pub compacted: bool,
    pub window_start: u32,
    pub tokens_before: u32,
    pub tokens_after: u32,
}

pub(crate) struct ResolvedTurnTarget {
    pub(crate) provider_id: String,
    pub(crate) model_id: String,
    pub(crate) credential_kind: CredentialKind,
    #[allow(dead_code)]
    pub(crate) credential_id: Option<String>,
    #[allow(dead_code)]
    pub(crate) account_label: Option<String>,
    pub(crate) adapter: ProtocolAdapterKind,
    pub(crate) base_url: String,
    pub(crate) api_key: Option<String>,
    pub(crate) extra_headers: BTreeMap<String, String>,
    pub(crate) capabilities: ProviderCapabilities,
    pub(crate) reasoning_support: ReasoningSupport,
    pub(crate) openrouter: Option<OpenRouterOptions>,
    pub(crate) context_window: u32,
    pub(crate) max_output_tokens: Option<u32>,
    pub(crate) pricing: Option<ModelPricing>,
    pub(crate) model_display_name: String,
    pub(crate) service_tier: Option<String>,
    pub(crate) ollama_num_ctx: Option<u32>,
    pub(crate) openrouter_sort: Option<String>,
}

struct HydratingModelStreamer {
    inner: ProviderModelStreamer,
    db: Database,
    artifacts: ArtifactStore,
    session_id: String,
}

impl HydratingModelStreamer {
    fn new(
        inner: ProviderModelStreamer,
        db: Database,
        artifacts: ArtifactStore,
        session_id: String,
    ) -> Self {
        Self {
            inner,
            db,
            artifacts,
            session_id,
        }
    }

    fn hydrate_messages(&self, messages: &mut [ChatMessage]) -> Result<(), ProviderError> {
        for msg in messages {
            for part in &mut msg.parts {
                let sha256 = match part {
                    ContentPart::Artifact { sha256, .. } => sha256.clone(),
                    _ => continue,
                };
                let (mime, bytes) = self
                    .artifacts
                    .read_artifact(&self.db, &self.session_id, &sha256)
                    .map_err(|err| {
                        ProviderError::Protocol(format!(
                            "failed to load image artifact '{sha256}': {err}"
                        ))
                    })?;
                let base64_data = BASE64_STANDARD.encode(&bytes);
                *part = ContentPart::Image {
                    media_type: mime,
                    base64_data,
                };
            }
        }
        Ok(())
    }
}

impl ModelStreamer for HydratingModelStreamer {
    fn stream<'a>(
        &'a self,
        mut request: StreamRequest,
        cancel: CancellationToken,
    ) -> StreamFuture<'a> {
        Box::pin(async move {
            if request.capabilities.supports_vision {
                self.hydrate_messages(&mut request.messages)?;
            }
            self.inner.stream(request, cancel).await
        })
    }
}

#[derive(Clone)]
struct RegisteredMcpTool {
    spec: McpServerSpec,
    original_name: String,
}

#[derive(Default)]
struct McpToolRegistry {
    definitions: Vec<ToolDefinition>,
    by_qualified_name: HashMap<String, RegisteredMcpTool>,
}

async fn discover_turn_mcp_tools(
    mcp: &McpClient,
    db: &Database,
    specs: &[McpServerSpec],
    cancel: &CancellationToken,
) -> McpToolRegistry {
    if specs.is_empty() || cancel.is_cancelled() {
        return McpToolRegistry::default();
    }

    let mut join_set = tokio::task::JoinSet::new();
    for (idx, spec) in specs.iter().cloned().enumerate() {
        if spec.transport.is_stdio() {
            match is_stdio_approved(db, &spec) {
                Ok(true) => {}
                Ok(false) => continue,
                Err(err) => {
                    eprintln!(
                        "[seri-mcp] skipping stdio server '{}' (trust check failed): {err}",
                        spec.name
                    );
                    continue;
                }
            }
        }

        match sync_server_trust(db, &spec) {
            Ok(Some(cached_tools)) => {
                join_set.spawn(async move { (idx, spec, cached_tools) });
                continue;
            }
            Ok(None) => {}
            Err(err) => {
                eprintln!(
                    "[seri-mcp] skipping server '{}' (trust sync failed): {err}",
                    spec.name
                );
                continue;
            }
        }

        let mcp_client = mcp.clone();
        let db_clone = db.clone();
        let task_cancel = cancel.clone();
        join_set.spawn(async move {
            let tools = tokio::select! {
                biased;
                () = task_cancel.cancelled() => Vec::new(),
                res = tokio::time::timeout(
                    MCP_DISCOVERY_TIMEOUT,
                    mcp_client.list_tools(&db_clone, &spec),
                ) => match res {
                    Ok(Ok(discovered)) => discovered,
                    Ok(Err(err)) => {
                        eprintln!(
                            "[seri-mcp] tool discovery failed for '{}': {}",
                            spec.name,
                            redact_text(&redact_mcp_text(&err.to_string())).text
                        );
                        Vec::new()
                    }
                    Err(_) => {
                        eprintln!(
                            "[seri-mcp] tool discovery timed out after {}ms for '{}'",
                            MCP_DISCOVERY_TIMEOUT.as_millis(),
                            spec.name
                        );
                        Vec::new()
                    }
                }
            };
            (idx, spec, tools)
        });
    }

    let mut discovered_by_server: Vec<(usize, McpServerSpec, Vec<McpToolDescriptor>)> = Vec::new();
    while let Some(joined) = join_set.join_next().await {
        if let Ok(entry) = joined {
            discovered_by_server.push(entry);
        }
    }
    discovered_by_server.sort_by_key(|(idx, _, _)| *idx);

    let mut registry = McpToolRegistry::default();
    for (_, spec, tools) in discovered_by_server {
        let defs = mcp_tools_to_definitions(&tools);
        for (tool, def) in tools.into_iter().zip(defs) {
            let qualified = def.name.clone();
            if registry.by_qualified_name.contains_key(&qualified) {
                continue;
            }
            registry.by_qualified_name.insert(
                qualified,
                RegisteredMcpTool {
                    spec: spec.clone(),
                    original_name: tool.name,
                },
            );
            registry.definitions.push(def);
        }
    }
    registry
}

fn make_tool_preview(text: &str) -> String {
    let single_line = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if single_line.chars().count() <= MCP_PREVIEW_MAX_CHARS {
        single_line
    } else {
        let prefix: String = single_line
            .chars()
            .take(MCP_PREVIEW_MAX_CHARS.saturating_sub(3))
            .collect();
        format!("{prefix}...")
    }
}

fn inject_rules_for_file_tool(
    injector: &StdMutex<RuleInjector>,
    tool_name: &str,
    arguments: &Value,
    workspace_roots: &[PathBuf],
) -> Option<String> {
    if !matches!(tool_name, "read_file" | "edit" | "write_file") {
        return None;
    }
    let raw_path = arguments
        .get("path")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())?;
    let path = Path::new(raw_path);
    let mut guard = injector.lock().ok()?;
    if path.is_absolute() {
        for root in workspace_roots {
            if let Some(rel) = normalize_posix_relative_path(root, path) {
                return guard.inject_for_relative_paths(&[rel.as_str()]);
            }
        }
        if let Ok(canon_path) = std::fs::canonicalize(path) {
            for root in workspace_roots {
                if let Ok(canon_root) = std::fs::canonicalize(root) {
                    if let Some(rel) = normalize_posix_relative_path(&canon_root, &canon_path) {
                        return guard.inject_for_relative_paths(&[rel.as_str()]);
                    }
                }
            }
        }
        None
    } else if let Some(primary) = workspace_roots.first() {
        guard.inject_for_paths(primary, &[path])
    } else {
        guard.inject_for_relative_paths(&[raw_path])
    }
}

struct AppSubagentRouteResolver {
    db: Database,
    artifacts: ArtifactStore,
    secrets: Arc<dyn SecretStore>,
    oauth: OAuthSessionManager,
    provider_client: ProviderClient,
    session_id: String,
    cancel: CancellationToken,
}

impl AppSubagentRouteResolver {
    fn new(state: &AppState, session_id: String, cancel: CancellationToken) -> Self {
        Self {
            db: state.db.clone(),
            artifacts: state.artifacts.clone(),
            secrets: Arc::clone(&state.secrets),
            oauth: state.oauth.clone(),
            provider_client: state.provider_client.clone(),
            session_id,
            cancel,
        }
    }

    fn choose_credential_kind(
        &self,
        provider_id: &str,
        model_id: &str,
        parent_request: &StreamRequest,
    ) -> CredentialKind {
        if self
            .db
            .get_local_endpoint(provider_id)
            .ok()
            .flatten()
            .is_some()
        {
            return CredentialKind::Local;
        }

        let registry = ProviderRegistry::with_builtins();
        let supports_sub = registry
            .get(provider_id)
            .is_some_and(|desc| desc.supports_subscription);
        let has_subscription_grant =
            supports_sub && has_active_subscription_with(&self.db, &self.oauth, provider_id);
        let has_api_key = has_active_api_key_with(&self.db, self.secrets.as_ref(), provider_id);

        let catalog_has_sub_model =
            CatalogService::load_from_db(&self.db)
                .ok()
                .is_some_and(|catalog| {
                    catalog.models_iter().any(|m| {
                        m.provider_id == provider_id
                            && m.model_id == model_id
                            && m.credential_kind == CredentialKind::Subscription
                    })
                });

        if has_subscription_grant && (catalog_has_sub_model || !has_api_key) {
            return CredentialKind::Subscription;
        }
        if has_api_key {
            return CredentialKind::ApiKey;
        }
        if provider_id == parent_request.provider_id {
            return parent_request.credential_kind;
        }
        CredentialKind::ApiKey
    }

    fn resolve_subscription_sync(
        &self,
        provider_id: &str,
        model_id: &str,
    ) -> Result<ResolvedTurnTarget, String> {
        let account = resolve_subscription_account_with(&self.db, &self.oauth, provider_id, None)?;
        let needs_refresh = self
            .oauth
            .load_grant_for_slot(&account.secret_id)
            .map_err(|err| err.to_string())?
            .and_then(|g| g.expires_at_ms)
            .is_some_and(|exp| exp <= now_ms() + OAUTH_REFRESH_SKEW_MS);

        if !needs_refresh {
            return resolve_fresh_subscription_target_with(
                &self.db,
                &self.oauth,
                &self.session_id,
                provider_id,
                model_id,
                Some(&account.id),
                &TurnExecutionOptions::default(),
            );
        }

        let db = self.db.clone();
        let oauth = self.oauth.clone();
        let session_id = self.session_id.clone();
        let provider_owned = provider_id.to_string();
        let model_owned = model_id.to_string();
        let account_id_owned = account.id;
        let cancel = self.cancel.clone();

        if let Ok(handle) = tokio::runtime::Handle::try_current() {
            if handle.runtime_flavor() == tokio::runtime::RuntimeFlavor::MultiThread {
                return tokio::task::block_in_place(|| {
                    handle.block_on(resolve_subscription_target_with(
                        &db,
                        &oauth,
                        &session_id,
                        &provider_owned,
                        &model_owned,
                        Some(&account_id_owned),
                        &TurnExecutionOptions::default(),
                        &cancel,
                    ))
                });
            }
        }

        std::thread::spawn(move || {
            let rt = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .map_err(|err| format!("failed to build refresh runtime: {err}"))?;
            rt.block_on(resolve_subscription_target_with(
                &db,
                &oauth,
                &session_id,
                &provider_owned,
                &model_owned,
                Some(&account_id_owned),
                &TurnExecutionOptions::default(),
                &cancel,
            ))
        })
        .join()
        .map_err(|_| "subscription refresh thread panicked".to_string())?
    }
}

impl SubagentRouteResolver for AppSubagentRouteResolver {
    fn resolve(
        &self,
        _role: &str,
        requested: &RoleRouteOverride,
        parent_request: &StreamRequest,
    ) -> Result<ResolvedChildRoute, CoreError> {
        let provider_id = requested
            .provider_id
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or(&parent_request.provider_id);
        let model_id = requested
            .model_id
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or(&parent_request.model_id);

        let credential_kind = self.choose_credential_kind(provider_id, model_id, parent_request);
        let default_exec = TurnExecutionOptions::default();
        let target = match credential_kind {
            CredentialKind::ApiKey => resolve_api_key_target_with(
                &self.db,
                self.secrets.as_ref(),
                &self.session_id,
                provider_id,
                model_id,
                None,
                &default_exec,
            ),
            CredentialKind::Local => resolve_local_target_with(
                &self.db,
                self.secrets.as_ref(),
                provider_id,
                model_id,
                &default_exec,
            ),
            CredentialKind::Subscription => self.resolve_subscription_sync(provider_id, model_id),
        }
        .map_err(CoreError::InvalidState)?;

        let base_request = StreamRequest {
            provider_id: target.provider_id,
            model_id: target.model_id,
            credential_kind: target.credential_kind,
            base_url: target.base_url,
            api_key: target.api_key,
            extra_headers: target.extra_headers,
            system_prompt: parent_request.system_prompt.clone(),
            messages: Vec::new(),
            tools: Vec::new(),
            max_output_tokens: target.max_output_tokens,
            temperature: parent_request.temperature,
            seed: parent_request.seed,
            reasoning_effort: requested.effort.or(parent_request.reasoning_effort),
            capabilities: target.capabilities,
            reasoning_support: target.reasoning_support,
            openrouter: target.openrouter,
            service_tier: target.service_tier,
            ollama_num_ctx: target.ollama_num_ctx,
            openrouter_sort: target.openrouter_sort,
            stall: parent_request.stall,
        };

        let streamer = Arc::new(HydratingModelStreamer::new(
            ProviderModelStreamer::new(self.provider_client.clone(), target.adapter),
            self.db.clone(),
            self.artifacts.clone(),
            self.session_id.clone(),
        )) as Arc<dyn ModelStreamer>;

        Ok(ResolvedChildRoute {
            base_request,
            streamer,
            pricing: target.pricing,
            context_window: target.context_window,
            max_output_tokens: target.max_output_tokens,
            inherited: false,
        })
    }
}

struct AgentToolRouter {
    base: Arc<ToolSuite>,
    db: Database,
    interrupts: Arc<InterruptGate>,
    emit_event: Arc<dyn Fn(TurnEvent) + Send + Sync>,
    plan_mode: bool,
    skills: Vec<SkillEntry>,
    rule_injector: StdMutex<RuleInjector>,
    mcp: McpClient,
    mcp_tools: McpToolRegistry,
    subagent_registry: Arc<AgentRegistry>,
    subagent_role_routes: RoleRouteTable,
    subagent_route_resolver: Arc<dyn SubagentRouteResolver>,
    subagent_parent_request: StreamRequest,
    subagent_parent_config: TurnConfig,
    subagent_streamer: Arc<dyn ModelStreamer>,
    subagent_summarizer: Arc<dyn SummaryGenerator>,
}

impl AgentToolRouter {
    fn append_matching_rules(
        &self,
        tool_name: &str,
        arguments: &Value,
        workspace_roots: &[PathBuf],
        outcome: ToolExecutionOutcome,
    ) -> ToolExecutionOutcome {
        match outcome {
            ToolExecutionOutcome::Ok {
                mut output,
                output_preview,
            } => {
                if let Some(rules_block) = inject_rules_for_file_tool(
                    &self.rule_injector,
                    tool_name,
                    arguments,
                    workspace_roots,
                ) {
                    if !output.is_empty() {
                        output.push_str("\n\n");
                    }
                    output.push_str(&rules_block);
                }
                ToolExecutionOutcome::Ok {
                    output,
                    output_preview,
                }
            }
            ToolExecutionOutcome::OkWithUsage {
                mut output,
                output_preview,
                rollup,
            } => {
                if let Some(rules_block) = inject_rules_for_file_tool(
                    &self.rule_injector,
                    tool_name,
                    arguments,
                    workspace_roots,
                ) {
                    if !output.is_empty() {
                        output.push_str("\n\n");
                    }
                    output.push_str(&rules_block);
                }
                ToolExecutionOutcome::OkWithUsage {
                    output,
                    output_preview,
                    rollup,
                }
            }
            other => other,
        }
    }

    async fn execute_mcp_tool(
        &self,
        qualified_name: &str,
        arguments: &Value,
        cancel: CancellationToken,
    ) -> ToolExecutionOutcome {
        if self.plan_mode {
            return ToolExecutionOutcome::Denied {
                kind: DenialKind::Blocked,
                reason: format!(
                    "MCP tool \"{qualified_name}\" is disabled while Plan Mode is active."
                ),
                is_destructive: false,
                withhold_arguments: false,
            };
        }
        let Some(entry) = self.mcp_tools.by_qualified_name.get(qualified_name) else {
            return ToolExecutionOutcome::Error {
                message: format!("Unknown MCP tool \"{qualified_name}\"."),
            };
        };
        if cancel.is_cancelled() {
            return ToolExecutionOutcome::Error {
                message: format!("MCP tool \"{qualified_name}\" was cancelled."),
            };
        }

        let result = tokio::select! {
            biased;
            () = cancel.cancelled() => {
                return ToolExecutionOutcome::Error {
                    message: format!("MCP tool \"{qualified_name}\" was cancelled."),
                };
            }
            res = self.mcp.call_tool(
                &self.db,
                &entry.spec,
                &entry.original_name,
                arguments.clone(),
            ) => res,
        };

        match result {
            Ok(call_result) => {
                let raw_text = if call_result.text.is_empty() {
                    call_result.content.to_string()
                } else {
                    call_result.text
                };
                let redacted = redact_text(&redact_mcp_text(&raw_text)).text;
                let capped = cap_tool_result(&redacted);
                if call_result.is_error {
                    ToolExecutionOutcome::Error { message: capped }
                } else {
                    let preview = make_tool_preview(&capped);
                    ToolExecutionOutcome::Ok {
                        output: capped,
                        output_preview: preview,
                    }
                }
            }
            Err(err) => {
                let redacted = redact_text(&redact_mcp_text(&err.to_string())).text;
                ToolExecutionOutcome::Error { message: redacted }
            }
        }
    }

    fn execute_skill(&self, arguments: &Value) -> ToolExecutionOutcome {
        let Some(obj) = arguments.as_object() else {
            return ToolExecutionOutcome::Error {
                message: "skill tool arguments must be a JSON object.".to_string(),
            };
        };
        let skill_name = obj
            .get("name")
            .and_then(Value::as_str)
            .map(str::trim)
            .unwrap_or("");
        if skill_name.is_empty() {
            return ToolExecutionOutcome::Error {
                message: "skill tool requires a non-empty `name`.".to_string(),
            };
        }
        let arg_str = obj
            .get("arguments")
            .and_then(Value::as_str)
            .unwrap_or_default();

        let Some(skill) = model_invocable_skills(&self.skills)
            .into_iter()
            .find(|entry| entry.name == skill_name)
        else {
            return ToolExecutionOutcome::Error {
                message: format!("Unknown or non-invocable skill \"{skill_name}\"."),
            };
        };

        match render_skill_invocation(skill, arg_str) {
            Ok(rendered) => ToolExecutionOutcome::Ok {
                output_preview: format!("Loaded skill \"{}\"", skill.name),
                output: rendered,
            },
            Err(err) => ToolExecutionOutcome::Error {
                message: err.to_string(),
            },
        }
    }
}

impl ToolExecutor for AgentToolRouter {
    fn definitions(&self) -> Vec<ToolDefinition> {
        let mut defs = self.base.definitions();
        defs.push(ask_user_tool_definition());
        defs.push(todo_tool_definition());
        if let Some(skill_def) = skill_tool_definition(&self.skills) {
            defs.push(skill_def);
        }
        if self.plan_mode {
            defs.push(ask_plan_questions_tool_definition());
            defs.push(submit_plan_tool_definition());
            strip_mutating_tool_definitions(defs, |name| self.is_read_only(name))
        } else {
            defs.push(dispatch_subagents_tool_definition(&self.subagent_registry));
            defs.extend(self.mcp_tools.definitions.iter().cloned());
            defs
        }
    }

    fn is_read_only(&self, name: &str) -> bool {
        self.base.is_read_only(name)
            || is_plan_mode_tool(name)
            || matches!(name, TODO_TOOL_NAME | SKILL_TOOL_NAME)
    }

    fn execute<'a>(
        &'a self,
        name: &'a str,
        arguments: &'a Value,
        ctx: ToolCallContext,
        cancel: CancellationToken,
    ) -> Pin<Box<dyn Future<Output = ToolExecutionOutcome> + Send + 'a>> {
        match name {
            ASK_USER_TOOL_NAME => Box::pin(async move {
                let emit = Arc::clone(&self.emit_event);
                let mut on_ev = move |event: TurnEvent| emit(event);
                execute_ask_user(
                    &self.interrupts,
                    &ctx.session_id,
                    arguments,
                    &mut on_ev,
                    cancel,
                )
                .await
            }),
            ASK_PLAN_QUESTIONS_TOOL_NAME => Box::pin(async move {
                if !self.plan_mode {
                    return ToolExecutionOutcome::Error {
                        message: "ask_plan_questions is only available in Plan Mode.".to_string(),
                    };
                }
                let emit = Arc::clone(&self.emit_event);
                let mut on_ev = move |event: TurnEvent| emit(event);
                execute_ask_plan_questions(
                    &self.interrupts,
                    &ctx.session_id,
                    arguments,
                    &mut on_ev,
                    cancel,
                )
                .await
            }),
            SUBMIT_PLAN_TOOL_NAME => Box::pin(async move {
                if !self.plan_mode {
                    return ToolExecutionOutcome::Error {
                        message: "submit_plan is only available in Plan Mode.".to_string(),
                    };
                }
                let emit = Arc::clone(&self.emit_event);
                let mut on_ev = move |event: TurnEvent| emit(event);
                execute_submit_plan(
                    &self.db,
                    &ctx.session_id,
                    &ctx.project_id,
                    arguments,
                    &mut on_ev,
                )
            }),
            TODO_TOOL_NAME => Box::pin(async move {
                match execute_todo_tool(arguments) {
                    Ok(items) => {
                        let output = format_todo_tool_output(&items);
                        let preview = format!("Updated checklist ({} items)", items.len());
                        (self.emit_event)(TurnEvent::TodoUpdated { items });
                        ToolExecutionOutcome::Ok {
                            output,
                            output_preview: preview,
                        }
                    }
                    Err(err) => ToolExecutionOutcome::Error {
                        message: err.to_string(),
                    },
                }
            }),
            SKILL_TOOL_NAME => Box::pin(async move { self.execute_skill(arguments) }),
            DISPATCH_SUBAGENTS_TOOL_NAME => Box::pin(async move {
                if self.plan_mode {
                    return ToolExecutionOutcome::Denied {
                        kind: DenialKind::Blocked,
                        reason: "Subagent dispatch is disabled in Plan Mode.".to_string(),
                        is_destructive: false,
                        withhold_arguments: false,
                    };
                }
                let dispatch_ctx = SubagentDispatchContext {
                    project_id: ctx.project_id,
                    session_id: ctx.session_id,
                    workspace_roots: ctx.workspace_roots,
                    tool_call_id: ctx.tool_call_id,
                    parent_request: self.subagent_parent_request.clone(),
                    parent_config: self.subagent_parent_config.clone(),
                    parent_streamer: Arc::clone(&self.subagent_streamer),
                    summarizer: Arc::clone(&self.subagent_summarizer),
                    parent_tools: Arc::clone(&self.base) as Arc<dyn ToolExecutor>,
                    registry: Arc::clone(&self.subagent_registry),
                    role_routes: self.subagent_role_routes.clone(),
                    route_resolver: Some(Arc::clone(&self.subagent_route_resolver)),
                    max_child_iterations: None,
                    on_event: Some(Arc::clone(&self.emit_event)),
                };
                match execute_dispatch_subagents(&dispatch_ctx, arguments, cancel).await {
                    Ok(result) => result.into_tool_outcome(),
                    Err(err) => ToolExecutionOutcome::Error {
                        message: err.to_string(),
                    },
                }
            }),
            other => {
                if self.mcp_tools.by_qualified_name.contains_key(other) {
                    return Box::pin(self.execute_mcp_tool(other, arguments, cancel));
                }
                if self.plan_mode && !self.base.is_read_only(other) {
                    return Box::pin(async move {
                        ToolExecutionOutcome::Denied {
                            kind: DenialKind::Blocked,
                            reason: format!(
                                "Tool \"{other}\" is disabled while Plan Mode is active."
                            ),
                            is_destructive: false,
                            withhold_arguments: false,
                        }
                    });
                }
                let workspace_roots = ctx.workspace_roots.clone();
                let fut = self.base.execute(other, arguments, ctx, cancel);
                Box::pin(async move {
                    let outcome = fut.await;
                    self.append_matching_rules(other, arguments, &workspace_roots, outcome)
                })
            }
        }
    }
}

pub(crate) fn load_session_transcript_impl(
    state: &AppState,
    session_id: &str,
) -> Result<SessionTranscriptView, String> {
    let session = state
        .db
        .get_session(session_id)
        .map_err(|err| err.to_string())?
        .ok_or_else(|| format!("Session '{session_id}' not found."))?;
    let stored = state
        .db
        .load_session_messages(session_id)
        .map_err(|err| err.to_string())?;
    let archive =
        ConversationArchive::load_from_db(&state.db, session_id).map_err(|err| err.to_string())?;
    let estimated_window_tokens = estimate_window_tokens(&archive.active_window());
    let compact_window_start = u32::try_from(archive.compact.window_start).unwrap_or(u32::MAX);
    let plans = state
        .db
        .list_session_plans(session_id)
        .map_err(|err| err.to_string())?;
    let todos = todo_list_from_messages(&archive.messages);

    let messages = stored
        .into_iter()
        .map(|row| stored_message_to_view(session_id, row))
        .collect::<Result<Vec<_>, _>>()?;

    Ok(SessionTranscriptView {
        session,
        messages,
        plans,
        todos,
        compact_window_start,
        estimated_window_tokens,
    })
}

pub(crate) async fn send_chat_message_impl<F>(
    state: &AppState,
    input: SendChatInput,
    on_event: F,
) -> Result<SessionTranscriptView, String>
where
    F: FnMut(TurnEvent) + Send + 'static,
{
    let session_id = input.session_id.trim().to_string();
    if session_id.is_empty() {
        return Err("Session ID cannot be empty.".to_string());
    }

    let trimmed_text = input.text.trim().to_string();
    if trimmed_text.is_empty() && input.attachment_shas.is_empty() {
        return Err("Message text or at least one image attachment is required.".to_string());
    }

    let max_duration = match input.max_duration_secs {
        Some(secs) => Some(MaxDuration::new(u64::from(secs)).map_err(|err| err.to_string())?),
        None => None,
    };

    let Some(turn_guard) = state
        .turns
        .acquire(&session_id, CancellationToken::new())
        .await
    else {
        return Err("Turn was cancelled before starting.".to_string());
    };
    let cancel = turn_guard.cancel_token();

    let session = state
        .db
        .get_session(&session_id)
        .map_err(|err| err.to_string())?
        .ok_or_else(|| format!("Session '{session_id}' not found."))?;
    let project = state
        .db
        .get_project(&session.project_id)
        .map_err(|err| err.to_string())?
        .ok_or_else(|| format!("Project '{}' not found.", session.project_id))?;

    let execution = TurnExecutionOptions {
        context_window: input.context_window,
        speed_mode: input.speed_mode.unwrap_or_default(),
    };
    let target = resolve_turn_target(
        state,
        &session_id,
        &input.provider_id,
        &input.model_id,
        input.credential_kind,
        input.credential_id.as_deref(),
        &execution,
        &cancel,
    )
    .await?;

    let user_parts =
        build_user_message_parts(state, &session_id, &trimmed_text, &input.attachment_shas)?;
    let mut archive =
        ConversationArchive::load_from_db(&state.db, &session_id).map_err(|err| err.to_string())?;
    let should_auto_title = session.title == DEFAULT_SESSION_TITLE && archive.messages.is_empty();

    archive.push(ChatMessage {
        role: MessageRole::User,
        parts: user_parts,
    });

    state
        .db
        .update_session_route(
            &session_id,
            &target.provider_id,
            input.model_id.trim(),
            credential_kind_to_str(target.credential_kind),
            input.reasoning_effort.map(ReasoningEffort::as_str),
        )
        .map_err(|err| err.to_string())?;

    if should_auto_title {
        if let Some(auto_title) = derive_session_title(&trimmed_text) {
            let _ = state.db.update_session_title(&session_id, &auto_title);
        }
    }

    let workspace_roots: Vec<PathBuf> = project.roots.iter().map(PathBuf::from).collect();
    let mut effective_extensions = state
        .plugins
        .resolve_effective_extensions(&state.db, &session.project_id, &workspace_roots)
        .unwrap_or_default();
    crate::extensions::merge_user_mcp_servers(state, &mut effective_extensions.mcp_servers);

    let agents_md = load_agents_md(&workspace_roots);
    let always_rules_tier = render_always_rules_tier(&effective_extensions.rules);
    let skills_tier = render_skills_tier(&effective_extensions.skills);
    let session_context = [
        agents_md.as_deref().unwrap_or_default().trim(),
        always_rules_tier.trim(),
        skills_tier.trim(),
    ]
    .into_iter()
    .filter(|section| !section.is_empty())
    .collect::<Vec<_>>()
    .join("\n\n");

    let effective_policy = resolve_effective_policy(&state.db, &session.project_id)?;

    let memory_tier = state
        .memories
        .render_memory_tier(Some(&session.project_id))
        .ok()
        .filter(|text| !text.trim().is_empty());
    let overlay = if input.plan_mode {
        PLAN_MODE_OVERLAY
    } else {
        ASK_USER_OVERLAY
    };
    let prompt_mode = if input.plan_mode {
        PromptMode::ReadOnly
    } else {
        PromptMode::Interactive
    };
    let local_date = current_local_date();
    let git_branch = detect_git_branch(&workspace_roots);

    let turn_model_tier = classify_model_tier(
        &target.provider_id,
        &target.model_id,
        target.credential_kind,
    );
    let policy_tier = state.policies.read_active_for_prompt(turn_model_tier);
    let system_prompt = build_system_prompt(&PromptTiers {
        stable: build_stable_tier(prompt_mode),
        session_context,
        volatile: build_volatile_tier(&RuntimePromptContext {
            model_display_name: &target.model_display_name,
            platform: std::env::consts::OS,
            local_date: Some(&local_date),
            project_name: Some(&project.name),
            project_kind: Some(project.kind.as_str()),
            workspace_roots: &workspace_roots,
            git_branch: git_branch.as_deref(),
            permission_mode: Some(effective_policy.mode.as_str()),
            memory: memory_tier.as_deref(),
            policy: policy_tier.as_deref(),
            overlay: Some(overlay),
        }),
    });

    let base_request = StreamRequest {
        provider_id: target.provider_id.clone(),
        model_id: target.model_id.clone(),
        credential_kind: target.credential_kind,
        base_url: target.base_url.clone(),
        api_key: target.api_key.clone(),
        extra_headers: target.extra_headers.clone(),
        system_prompt: Some(system_prompt),
        messages: Vec::new(),
        tools: Vec::new(),
        max_output_tokens: target.max_output_tokens,
        temperature: None,
        seed: None,
        reasoning_effort: input.reasoning_effort,
        capabilities: target.capabilities.clone(),
        reasoning_support: target.reasoning_support.clone(),
        openrouter: target.openrouter.clone(),
        service_tier: target.service_tier.clone(),
        ollama_num_ctx: target.ollama_num_ctx,
        openrouter_sort: target.openrouter_sort.clone(),
        stall: StallConfig::default(),
    };

    let turn_config = TurnConfig {
        context_window: target.context_window,
        max_output_tokens: target.max_output_tokens,
        max_duration,
        pricing: target.pricing.clone(),
        ..TurnConfig::default()
    };

    let ctx = TurnContext {
        project_id: session.project_id.clone(),
        session_id: session_id.clone(),
        workspace_roots: workspace_roots.clone(),
        base_request: base_request.clone(),
        config: turn_config.clone(),
        compaction_hold: state.get_compaction_hold(&session_id),
    };

    let trajectory_meta = TrajectoryTurnMeta {
        session_id: session_id.clone(),
        project_id: session.project_id.clone(),
        provider_id: target.provider_id.clone(),
        model_id: target.model_id.clone(),
        model_tier: classify_model_tier(
            &target.provider_id,
            &target.model_id,
            target.credential_kind,
        ),
        credential_kind: target.credential_kind,
    };
    let speed_mode_str = match input.speed_mode.unwrap_or_default() {
        SpeedMode::Standard => "standard",
        SpeedMode::Fast => "fast",
    };
    let effort_str = input.reasoning_effort.map(ReasoningEffort::as_str);
    state.trajectories.record_turn_start(
        &trajectory_meta,
        input.plan_mode,
        effort_str,
        speed_mode_str,
    );

    let trajectory_recorder = state.trajectories.clone();
    let trajectory_event_meta = trajectory_meta.clone();
    let mut inner_on_event = on_event;
    let shared_on_event = Arc::new(StdMutex::new(move |event: TurnEvent| {
        trajectory_recorder.record_turn_event(&trajectory_event_meta, &event);
        inner_on_event(event);
    }));
    let pending_diffs: Arc<StdMutex<HashMap<String, FileDiff>>> =
        Arc::new(StdMutex::new(HashMap::new()));

    let diff_writer = Arc::clone(&pending_diffs);
    let interrupt_emitter = Arc::clone(&shared_on_event);
    let policy_db = state.db.clone();
    let hook_runner = Arc::new(HookRunner::new(
        state.db.clone(),
        session.project_id.clone(),
        workspace_roots.clone(),
        effective_extensions.hook_dirs.clone(),
    ));
    let tool_suite = Arc::new(
        ToolSuite::new(
            workspace_roots.clone(),
            effective_policy,
            (*state.interrupts).clone(),
        )
        .map_err(|err| err.to_string())?
        .with_eol_cache(Arc::clone(&state.eol_cache))
        .with_web_search_config(resolve_web_search_config(state))
        .with_checkpoint_store(Arc::clone(&state.checkpoints))
        .with_pre_tool_hook(Arc::clone(&hook_runner) as Arc<dyn PreToolHook>)
        .with_post_tool_hook(hook_runner as Arc<dyn PostToolHook>)
        .with_on_file_diff(Arc::new(move |call_ctx, diff| {
            if let Ok(mut map) = diff_writer.lock() {
                map.insert(call_ctx.tool_call_id.clone(), diff.clone());
            }
        }))
        .with_on_interrupt(Arc::new(move |_call_ctx, event| {
            let turn_event = match event {
                InterruptLifecycleEvent::Requested(request) => {
                    TurnEvent::InterruptRequested { request }
                }
                InterruptLifecycleEvent::Resolved { interrupt_id } => {
                    TurnEvent::InterruptResolved { interrupt_id }
                }
            };
            if let Ok(mut cb) = interrupt_emitter.lock() {
                cb(turn_event);
            }
        }))
        .with_on_policy_updated(Arc::new(move |call_ctx, updated_policy| {
            let _ = save_project_policy_override(&policy_db, &call_ctx.project_id, updated_policy);
        })),
    );

    let streamer = Arc::new(HydratingModelStreamer::new(
        ProviderModelStreamer::new(state.provider_client.clone(), target.adapter),
        state.db.clone(),
        state.artifacts.clone(),
        session_id.clone(),
    ));
    let summarizer = Arc::new(ProviderSummaryGenerator::new(
        state.provider_client.clone(),
        target.adapter,
        base_request.clone(),
    ));

    let mut subagent_registry = AgentRegistry::with_builtins();
    for agent in effective_extensions.agents {
        let _ = subagent_registry.register(agent);
    }

    let router_emitter_lock = Arc::clone(&shared_on_event);
    let router_emit: Arc<dyn Fn(TurnEvent) + Send + Sync> = Arc::new(move |event| {
        if let Ok(mut cb) = router_emitter_lock.lock() {
            cb(event);
        }
    });

    let mcp_tools = if input.plan_mode {
        McpToolRegistry::default()
    } else {
        discover_turn_mcp_tools(
            &state.mcp,
            &state.db,
            &effective_extensions.mcp_servers,
            &cancel,
        )
        .await
    };

    let rule_injector = RuleInjector::new(effective_extensions.rules).unwrap_or_else(|err| {
        eprintln!("[seri-rules] failed compiling glob rules: {err}");
        RuleInjector::new(Vec::new()).expect("empty rule injector")
    });

    let subagent_role_routes = load_subagent_role_route_table(state);
    let subagent_route_resolver = Arc::new(AppSubagentRouteResolver::new(
        state,
        session_id.clone(),
        cancel.clone(),
    )) as Arc<dyn SubagentRouteResolver>;

    let agent_router = AgentToolRouter {
        base: tool_suite,
        db: state.db.clone(),
        interrupts: Arc::clone(&state.interrupts),
        emit_event: router_emit,
        plan_mode: input.plan_mode,
        skills: effective_extensions.skills,
        rule_injector: StdMutex::new(rule_injector),
        mcp: state.mcp.clone(),
        mcp_tools,
        subagent_registry: Arc::new(subagent_registry),
        subagent_role_routes,
        subagent_route_resolver,
        subagent_parent_request: base_request,
        subagent_parent_config: turn_config,
        subagent_streamer: Arc::clone(&streamer) as Arc<dyn ModelStreamer>,
        subagent_summarizer: Arc::clone(&summarizer) as Arc<dyn SummaryGenerator>,
    };

    let diff_reader = Arc::clone(&pending_diffs);
    let turn_emitter = Arc::clone(&shared_on_event);
    let last_input_tokens: Arc<StdMutex<Option<u32>>> = Arc::new(StdMutex::new(None));
    let usage_tracker = Arc::clone(&last_input_tokens);
    let forward_event = move |mut event: TurnEvent| {
        if let TurnEvent::Usage { ref usage, .. } = event {
            if usage.input_tokens > 0 {
                if let Ok(mut slot) = usage_tracker.lock() {
                    *slot = Some(u32::try_from(usage.input_tokens).unwrap_or(u32::MAX));
                }
            }
        }
        if let TurnEvent::ToolResult {
            call_id,
            output_preview,
            ..
        } = &mut event
        {
            if let Ok(mut map) = diff_reader.lock() {
                if let Some(diff) = map.remove(call_id) {
                    if let Ok(diff_json) = serde_json::to_string(&diff) {
                        output_preview.push_str(FILE_DIFF_PREVIEW_MARKER);
                        output_preview.push_str(&diff_json);
                    }
                }
            }
        }
        if let Ok(mut cb) = turn_emitter.lock() {
            cb(event);
        }
    };

    let tool_executor: &dyn ToolExecutor = if target.capabilities.supports_tool_calling {
        &agent_router
    } else {
        &NoopToolExecutor
    };

    let outcome = run_turn_with_guard(
        turn_guard,
        ctx,
        &mut archive,
        &state.db,
        streamer.as_ref(),
        summarizer.as_ref(),
        tool_executor,
        forward_event,
    )
    .await
    .map_err(|err| err.to_string())?;

    state.set_compaction_hold(&session_id, outcome.compaction_hold);

    if !input.plan_mode && !cancel.is_cancelled() && outcome.reason == DoneReason::NoToolCall {
        let observed_input_tokens = last_input_tokens
            .lock()
            .ok()
            .and_then(|slot| *slot)
            .or_else(|| Some(estimate_window_tokens(&archive.active_window())));
        let archivist_config = agent_router.subagent_parent_config;
        maybe_spawn_archivist_for_turn(
            state,
            Arc::clone(&streamer) as Arc<dyn ModelStreamer>,
            agent_router.subagent_parent_request,
            archivist_config.pricing.clone(),
            &session_id,
            &session.project_id,
            &workspace_roots,
            &archive.messages,
            observed_input_tokens,
            archivist_config.usable_input_tokens(),
            archivist_config.compaction_threshold,
        );
    }

    load_session_transcript_impl(state, &session_id)
}

struct ArchivistSessionGuard {
    sessions: Arc<StdMutex<HashMap<String, ArchivistSessionState>>>,
    session_id: String,
    cursor: usize,
    finished: bool,
}

impl ArchivistSessionGuard {
    fn begin(
        sessions: Arc<StdMutex<HashMap<String, ArchivistSessionState>>>,
        session_id: String,
    ) -> Option<Self> {
        let cursor = {
            let mut map = sessions.lock().ok()?;
            let entry = map.entry(session_id.clone()).or_default();
            if entry.in_flight {
                return None;
            }
            entry.in_flight = true;
            entry.cursor
        };
        Some(Self {
            sessions,
            session_id,
            cursor,
            finished: false,
        })
    }

    fn cursor(&self) -> usize {
        self.cursor
    }

    fn finish(mut self, next_cursor: usize) {
        if let Ok(mut map) = self.sessions.lock() {
            let entry = map.entry(self.session_id.clone()).or_default();
            entry.cursor = entry.cursor.max(next_cursor);
            entry.in_flight = false;
        }
        self.finished = true;
    }
}

impl Drop for ArchivistSessionGuard {
    fn drop(&mut self) {
        if !self.finished {
            if let Ok(mut map) = self.sessions.lock() {
                if let Some(entry) = map.get_mut(&self.session_id) {
                    entry.in_flight = false;
                }
            }
        }
    }
}

fn count_tool_calls_since(messages: &[ChatMessage], cursor: usize) -> u32 {
    messages
        .get(cursor..)
        .unwrap_or(&[])
        .iter()
        .flat_map(|msg| msg.parts.iter())
        .filter(|part| matches!(part, ContentPart::ToolResult { .. }))
        .count()
        .try_into()
        .unwrap_or(u32::MAX)
}

fn resolve_archivist_skills_dir(state: &AppState, workspace_roots: &[PathBuf]) -> PathBuf {
    workspace_roots
        .first()
        .map(|root| root.join(".seri").join("skills"))
        .unwrap_or_else(|| state.data_dir.join("skills"))
}

struct ArchivistJob {
    streamer: Arc<dyn ModelStreamer>,
    model_ctx: ArchivistModelContext,
    messages: Vec<ChatMessage>,
    inbox: ReviewInbox,
    memories: MemoryStore,
    skills_dir: PathBuf,
    sessions: Arc<StdMutex<HashMap<String, ArchivistSessionState>>>,
    trajectories: TrajectoryRecorder,
    cancel: CancellationToken,
}

impl ArchivistJob {
    async fn run(self) -> Result<Option<ArchivistRunReport>, ExtensionError> {
        if !self.model_ctx.config.enabled || self.messages.is_empty() || self.cancel.is_cancelled()
        {
            return Ok(None);
        }
        let Some(guard) = ArchivistSessionGuard::begin(
            Arc::clone(&self.sessions),
            self.model_ctx.session_id.clone(),
        ) else {
            return Ok(None);
        };
        let cursor = guard.cursor();
        let report = run_archivist_pass(
            self.streamer.as_ref(),
            &self.model_ctx,
            &self.messages,
            cursor,
            &self.inbox,
            &self.memories,
            &self.skills_dir,
            self.cancel,
        )
        .await?;
        let project_id = self.model_ctx.project_id.as_deref().unwrap_or("general");
        let tier = classify_model_tier(
            &self.model_ctx.base_request.provider_id,
            &self.model_ctx.base_request.model_id,
            self.model_ctx.base_request.credential_kind,
        );
        self.trajectories.record_archivist(
            &self.model_ctx.session_id,
            project_id,
            &self.model_ctx.base_request.provider_id,
            &self.model_ctx.base_request.model_id,
            tier,
            self.model_ctx.base_request.credential_kind,
            &report.usage,
            &report.cost,
            report.staged.len() + report.applied_direct.len(),
        );
        guard.finish(report.next_cursor);
        Ok(Some(report))
    }
}

#[allow(clippy::too_many_arguments)]
fn build_archivist_job(
    state: &AppState,
    streamer: Arc<dyn ModelStreamer>,
    base_request: StreamRequest,
    pricing: Option<ModelPricing>,
    session_id: &str,
    project_id: &str,
    workspace_roots: &[PathBuf],
    messages: Vec<ChatMessage>,
    trigger: ArchivistTrigger,
    config: ArchivistConfig,
    cancel: CancellationToken,
) -> ArchivistJob {
    let mut model_ctx = ArchivistModelContext::new(
        base_request,
        session_id,
        Some(project_id.to_string()),
        config,
        trigger,
    );
    model_ctx.pricing = pricing;
    if let Ok(extensions) =
        state
            .plugins
            .resolve_effective_extensions(&state.db, project_id, workspace_roots)
    {
        model_ctx.existing_skills = extensions
            .skills
            .into_iter()
            .map(|skill| format!("{}: {}", skill.name, skill.description.trim()))
            .collect();
    }
    ArchivistJob {
        streamer,
        model_ctx,
        messages,
        inbox: state.review_inbox(),
        memories: state.memories.clone(),
        skills_dir: resolve_archivist_skills_dir(state, workspace_roots),
        sessions: Arc::clone(&state.archivist_sessions),
        trajectories: state.trajectories.clone(),
        cancel,
    }
}

fn spawn_archivist_job(job: ArchivistJob) {
    let session_id_for_log = job.model_ctx.session_id.clone();
    tokio::spawn(async move {
        if let Err(err) = job.run().await {
            eprintln!(
                "[seri-archivist] background pass failed for session '{session_id_for_log}': {err}"
            );
        }
    });
}

#[allow(clippy::too_many_arguments)]
fn maybe_spawn_archivist_for_turn(
    state: &AppState,
    streamer: Arc<dyn ModelStreamer>,
    base_request: StreamRequest,
    pricing: Option<ModelPricing>,
    session_id: &str,
    project_id: &str,
    workspace_roots: &[PathBuf],
    messages: &[ChatMessage],
    last_input_tokens: Option<u32>,
    usable_input_tokens: u32,
    compaction_threshold: f32,
) {
    let Ok(config) = get_archivist_config_impl(state) else {
        return;
    };
    let cursor = state.archivist_cursor(session_id);
    let tool_calls_since_run = count_tool_calls_since(messages, cursor);
    let Some(trigger) = should_trigger_archivist(
        &config,
        tool_calls_since_run,
        last_input_tokens,
        usable_input_tokens,
        compaction_threshold,
    ) else {
        return;
    };
    let job = build_archivist_job(
        state,
        streamer,
        base_request,
        pricing,
        session_id,
        project_id,
        workspace_roots,
        messages.to_vec(),
        trigger,
        config,
        state.scheduler_cancel.child_token(),
    );
    spawn_archivist_job(job);
}

#[allow(clippy::too_many_arguments)]
fn maybe_spawn_archivist_for_compaction(
    state: &AppState,
    streamer: Arc<dyn ModelStreamer>,
    base_request: StreamRequest,
    pricing: Option<ModelPricing>,
    session_id: &str,
    project_id: &str,
    workspace_roots: &[PathBuf],
    messages: Vec<ChatMessage>,
) {
    let Ok(config) = get_archivist_config_impl(state) else {
        return;
    };
    if !config.enabled || messages.is_empty() {
        return;
    }
    let job = build_archivist_job(
        state,
        streamer,
        base_request,
        pricing,
        session_id,
        project_id,
        workspace_roots,
        messages,
        ArchivistTrigger::NearCompaction,
        config,
        state.scheduler_cancel.child_token(),
    );
    spawn_archivist_job(job);
}

#[cfg(test)]
#[allow(clippy::too_many_arguments)]
pub(crate) async fn maybe_run_archivist_for_turn(
    state: &AppState,
    streamer: Arc<dyn ModelStreamer>,
    base_request: StreamRequest,
    pricing: Option<ModelPricing>,
    session_id: &str,
    project_id: &str,
    workspace_roots: &[PathBuf],
    messages: &[ChatMessage],
    last_input_tokens: Option<u32>,
    usable_input_tokens: u32,
    compaction_threshold: f32,
    cancel: CancellationToken,
) -> Result<Option<ArchivistRunReport>, String> {
    let config = get_archivist_config_impl(state)?;
    let cursor = state.archivist_cursor(session_id);
    let tool_calls_since_run = count_tool_calls_since(messages, cursor);
    let Some(trigger) = should_trigger_archivist(
        &config,
        tool_calls_since_run,
        last_input_tokens,
        usable_input_tokens,
        compaction_threshold,
    ) else {
        return Ok(None);
    };
    let job = build_archivist_job(
        state,
        streamer,
        base_request,
        pricing,
        session_id,
        project_id,
        workspace_roots,
        messages.to_vec(),
        trigger,
        config,
        cancel,
    );
    job.run().await.map_err(|err| err.to_string())
}

pub(crate) async fn cancel_turn_impl(state: &AppState, session_id: &str) -> bool {
    let trimmed = session_id.trim();
    let cancelled_turn = state.turns.cancel_session(trimmed);
    let cancelled_interrupt = state.interrupts.cancel_session(trimmed).await;
    cancelled_turn || cancelled_interrupt
}

pub(crate) async fn resolve_interrupt_impl(
    state: &AppState,
    session_id: &str,
    interrupt_id: &str,
    response: InterruptResponse,
) -> Result<(), String> {
    let session_id = session_id.trim();
    let interrupt_id = interrupt_id.trim();
    if session_id.is_empty() {
        return Err("Session ID cannot be empty.".to_string());
    }
    if interrupt_id.is_empty() {
        return Err("Interrupt ID cannot be empty.".to_string());
    }
    state
        .interrupts
        .resolve(session_id, interrupt_id, response)
        .await
        .map_err(|err| err.to_string())
}

pub(crate) fn list_checkpoints_impl(
    state: &AppState,
    session_id: &str,
) -> Result<Vec<CheckpointRecord>, String> {
    let session_id = session_id.trim();
    if session_id.is_empty() {
        return Err("Session ID cannot be empty.".to_string());
    }
    state
        .db
        .list_checkpoints(session_id)
        .map_err(|err| err.to_string())
}

pub(crate) fn preview_restore_checkpoint_with_store(
    checkpoints: &seri_tools::CheckpointStore,
    session_id: &str,
    checkpoint_id: &str,
) -> Result<RestorePlan, String> {
    let session_id = session_id.trim();
    let checkpoint_id = checkpoint_id.trim();
    if session_id.is_empty() || checkpoint_id.is_empty() {
        return Err("Session ID and checkpoint ID are required.".to_string());
    }
    checkpoints
        .preview_restore(session_id, checkpoint_id)
        .map_err(|err| err.to_string())
}

pub(crate) fn restore_checkpoint_with_store(
    db: &Database,
    checkpoints: &seri_tools::CheckpointStore,
    eol_cache: &seri_tools::EolCache,
    trajectories: &TrajectoryRecorder,
    session_id: &str,
    checkpoint_id: &str,
) -> Result<RestoreOutcome, String> {
    let session_id = session_id.trim();
    let checkpoint_id = checkpoint_id.trim();
    if session_id.is_empty() || checkpoint_id.is_empty() {
        return Err("Session ID and checkpoint ID are required.".to_string());
    }
    let session = db
        .get_session(session_id)
        .map_err(|err| err.to_string())?
        .ok_or_else(|| format!("Session '{session_id}' not found."))?;
    let outcome = checkpoints
        .restore_checkpoint(session_id, &session.project_id, checkpoint_id, eol_cache)
        .map_err(|err| err.to_string())?;
    let files_affected = outcome.restored.len() + outcome.deleted.len();
    trajectories.record_checkpoint(
        session_id,
        &session.project_id,
        "restore",
        Some(checkpoint_id),
        files_affected,
    );
    Ok(outcome)
}

#[derive(Debug, Clone, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct UndoToMessageOutcome {
    pub transcript: SessionTranscriptView,
    pub restored_prompt: String,
    pub file_restore: Option<RestoreOutcome>,
}

pub(crate) fn undo_to_message_with_store(
    db: &Database,
    checkpoints: &seri_tools::CheckpointStore,
    eol_cache: &seri_tools::EolCache,
    trajectories: &TrajectoryRecorder,
    session_id: &str,
    message_seq: u32,
) -> Result<(String, Option<RestoreOutcome>), String> {
    let session_id = session_id.trim();
    if session_id.is_empty() {
        return Err("Session ID cannot be empty.".to_string());
    }
    let session = db
        .get_session(session_id)
        .map_err(|err| err.to_string())?
        .ok_or_else(|| format!("Session '{session_id}' not found."))?;

    let stored = db
        .load_session_messages(session_id)
        .map_err(|err| err.to_string())?;
    let target_seq = i64::from(message_seq);
    let target = stored
        .iter()
        .find(|row| row.seq == target_seq)
        .ok_or_else(|| format!("Message #{message_seq} not found in session."))?;
    if target.role != "user" {
        return Err("Undo to this point is only supported on user messages.".to_string());
    }

    let target_created_at_ms = target.created_at_ms;
    let target_view = stored_message_to_view(session_id, target.clone())?;
    let restored_prompt = target_view
        .parts
        .into_iter()
        .filter_map(|part| match part {
            MessagePartView::Text { text } if !text.trim().is_empty() => Some(text),
            _ => None,
        })
        .collect::<Vec<_>>()
        .join("\n\n");

    let session_checkpoints = db
        .list_checkpoints(session_id)
        .map_err(|err| err.to_string())?;
    let earliest_mutation = session_checkpoints
        .iter()
        .filter(|cp| {
            cp.kind == CheckpointKind::Mutation && cp.created_at_ms >= target_created_at_ms
        })
        .min_by_key(|cp| (cp.created_at_ms, cp.seq));

    let file_restore = if let Some(cp) = earliest_mutation {
        Some(
            checkpoints
                .restore_checkpoint(session_id, &session.project_id, &cp.id, eol_cache)
                .map_err(|err| err.to_string())?,
        )
    } else {
        None
    };

    let archive =
        ConversationArchive::load_from_db(db, session_id).map_err(|err| err.to_string())?;
    let kept: Vec<StoredMessage> = stored
        .into_iter()
        .filter(|row| row.seq < target_seq)
        .collect();
    let (next_window_start, next_recap) = if kept.len() < archive.compact.window_start {
        (0usize, None)
    } else {
        (
            archive.compact.window_start,
            archive.compact.recap_json.clone(),
        )
    };

    db.save_session_turn_state(
        session_id,
        &kept,
        next_window_start,
        next_recap.as_ref(),
        &HashSet::new(),
    )
    .map_err(|err| err.to_string())?;

    let files_affected = file_restore
        .as_ref()
        .map(|res| res.restored.len() + res.deleted.len())
        .unwrap_or(0);
    trajectories.record_checkpoint(
        session_id,
        &session.project_id,
        "undo-to-message",
        earliest_mutation.map(|cp| cp.id.as_str()),
        files_affected,
    );

    Ok((restored_prompt, file_restore))
}

pub(crate) fn undo_last_checkpoint_with_store(
    db: &Database,
    checkpoints: &seri_tools::CheckpointStore,
    eol_cache: &seri_tools::EolCache,
    trajectories: &TrajectoryRecorder,
    session_id: &str,
) -> Result<RestoreOutcome, String> {
    let session_id = session_id.trim();
    if session_id.is_empty() {
        return Err("Session ID cannot be empty.".to_string());
    }
    let session = db
        .get_session(session_id)
        .map_err(|err| err.to_string())?
        .ok_or_else(|| format!("Session '{session_id}' not found."))?;
    let outcome = checkpoints
        .undo_last(session_id, &session.project_id, eol_cache)
        .map_err(|err| err.to_string())?;
    let files_affected = outcome.restored.len() + outcome.deleted.len();
    trajectories.record_checkpoint(
        session_id,
        &session.project_id,
        "undo",
        None,
        files_affected,
    );
    Ok(outcome)
}

#[cfg(test)]
pub(crate) fn preview_restore_checkpoint_impl(
    state: &AppState,
    session_id: &str,
    checkpoint_id: &str,
) -> Result<RestorePlan, String> {
    preview_restore_checkpoint_with_store(&state.checkpoints, session_id, checkpoint_id)
}

#[cfg(test)]
pub(crate) fn undo_last_checkpoint_impl(
    state: &AppState,
    session_id: &str,
) -> Result<RestoreOutcome, String> {
    undo_last_checkpoint_with_store(
        &state.db,
        &state.checkpoints,
        &state.eol_cache,
        &state.trajectories,
        session_id,
    )
}

pub(crate) async fn compact_session_impl(
    state: &AppState,
    session_id: &str,
    instructions: Option<String>,
) -> Result<CompactionOutcomeView, String> {
    let session_id = session_id.trim();
    if session_id.is_empty() {
        return Err("Session ID cannot be empty.".to_string());
    }

    let Some(turn_guard) = state
        .turns
        .acquire(session_id, CancellationToken::new())
        .await
    else {
        return Err("Compaction was cancelled before starting.".to_string());
    };
    let cancel = turn_guard.cancel_token();

    let session = state
        .db
        .get_session(session_id)
        .map_err(|err| err.to_string())?
        .ok_or_else(|| format!("Session '{session_id}' not found."))?;

    let provider_id = session
        .model_provider
        .as_deref()
        .filter(|s| !s.trim().is_empty())
        .ok_or_else(|| "Session has no active model configured for compaction.".to_string())?;
    let model_id = session
        .model_id
        .as_deref()
        .filter(|s| !s.trim().is_empty())
        .ok_or_else(|| "Session has no active model configured for compaction.".to_string())?;
    let credential_kind = session
        .credential_kind
        .as_deref()
        .and_then(parse_credential_kind)
        .ok_or_else(|| "Session has no active credential route for compaction.".to_string())?;
    let reasoning_effort = session
        .reasoning_effort
        .as_deref()
        .and_then(parse_reasoning_effort);

    let target = resolve_turn_target(
        state,
        session_id,
        provider_id,
        model_id,
        credential_kind,
        None,
        &TurnExecutionOptions::default(),
        &cancel,
    )
    .await?;

    let mut archive =
        ConversationArchive::load_from_db(&state.db, session_id).map_err(|err| err.to_string())?;
    let pre_compact_messages = archive.messages.clone();
    let tokens_before = estimate_window_tokens(&archive.active_window());

    let turn_config = TurnConfig {
        context_window: target.context_window,
        max_output_tokens: target.max_output_tokens,
        ..TurnConfig::default()
    };
    let usable_input = turn_config.usable_input_tokens();

    let base_request = StreamRequest {
        provider_id: target.provider_id,
        model_id: target.model_id,
        credential_kind: target.credential_kind,
        base_url: target.base_url,
        api_key: target.api_key,
        extra_headers: target.extra_headers,
        system_prompt: None,
        messages: Vec::new(),
        tools: Vec::new(),
        max_output_tokens: target.max_output_tokens,
        temperature: None,
        seed: None,
        reasoning_effort,
        capabilities: target.capabilities,
        reasoning_support: target.reasoning_support,
        openrouter: target.openrouter,
        service_tier: target.service_tier,
        ollama_num_ctx: target.ollama_num_ctx,
        openrouter_sort: target.openrouter_sort,
        stall: StallConfig::default(),
    };
    let archivist_base_request = base_request.clone();
    let archivist_pricing = target.pricing;
    let summarizer =
        ProviderSummaryGenerator::new(state.provider_client.clone(), target.adapter, base_request);

    let outcome = compact_conversation(
        &mut archive,
        &summarizer,
        usable_input,
        DEFAULT_PRESERVE_RECENT_TOKENS,
        instructions.as_deref(),
        cancel,
    )
    .await
    .map_err(|err| err.to_string())?;

    archive
        .persist_to_db(&state.db, session_id, &HashSet::new())
        .map_err(|err| err.to_string())?;

    let view = match outcome {
        CompactionOutcome::Compacted {
            window_start,
            tokens_before,
            tokens_after,
            ..
        } => {
            let hold = CompactionHold::arm_if_low_yield(
                tokens_after,
                usable_input,
                turn_config.compaction_threshold,
            );
            state.set_compaction_hold(session_id, hold);
            let workspace_roots: Vec<PathBuf> = state
                .db
                .get_project(&session.project_id)
                .ok()
                .flatten()
                .map(|p| p.roots.into_iter().map(PathBuf::from).collect())
                .unwrap_or_default();
            let archivist_streamer = Arc::new(ProviderModelStreamer::new(
                state.provider_client.clone(),
                target.adapter,
            )) as Arc<dyn ModelStreamer>;
            maybe_spawn_archivist_for_compaction(
                state,
                archivist_streamer,
                archivist_base_request,
                archivist_pricing,
                session_id,
                &session.project_id,
                &workspace_roots,
                pre_compact_messages,
            );
            CompactionOutcomeView {
                compacted: true,
                window_start: u32::try_from(window_start).unwrap_or(u32::MAX),
                tokens_before,
                tokens_after,
            }
        }
        CompactionOutcome::Skipped { .. } => {
            let tokens_after = estimate_window_tokens(&archive.active_window());
            CompactionOutcomeView {
                compacted: false,
                window_start: u32::try_from(archive.compact.window_start).unwrap_or(u32::MAX),
                tokens_before,
                tokens_after,
            }
        }
    };

    Ok(view)
}

pub(crate) fn fork_session_impl(
    state: &AppState,
    session_id: &str,
    up_to_seq: u32,
    new_title: Option<String>,
) -> Result<SessionSummary, String> {
    let child = state
        .db
        .fork_session(session_id, i64::from(up_to_seq), new_title)
        .map_err(|err| err.to_string())?;

    if let Err(err) = state
        .artifacts
        .copy_session_artifacts(&state.db, session_id, &child.id)
    {
        let _ = state.db.delete_session(&child.id);
        let _ = state.artifacts.delete_session_artifacts(&child.id);
        return Err(err.to_string());
    }

    state.trajectories.record_user_action(
        session_id,
        &child.project_id,
        "fork",
        serde_json::json!({
            "childSessionId": child.id,
            "upToSeq": up_to_seq,
        }),
    );

    Ok(child)
}

pub(crate) fn update_session_title_impl(
    state: &AppState,
    session_id: &str,
    title: String,
) -> Result<SessionSummary, String> {
    state
        .db
        .update_session_title(session_id, &title)
        .map_err(|err| err.to_string())
}

pub(crate) async fn generate_session_title_impl(
    state: &AppState,
    input: GenerateSessionTitleInput,
) -> Result<SessionSummary, String> {
    let session_id = input.session_id.trim();
    if session_id.is_empty() {
        return Err("Session ID cannot be empty.".to_string());
    }

    let session = state
        .db
        .get_session(session_id)
        .map_err(|err| err.to_string())?
        .ok_or_else(|| format!("Session '{session_id}' not found."))?;

    if let Some(expected) = input.expected_current_title.as_deref() {
        if session.title != expected {
            return Ok(session);
        }
    }

    let archive =
        ConversationArchive::load_from_db(&state.db, session_id).map_err(|err| err.to_string())?;
    let first_user = extract_first_role_text(&archive.messages, MessageRole::User, 600);
    let first_assistant = extract_first_role_text(&archive.messages, MessageRole::Assistant, 400);
    if first_user.is_empty() && first_assistant.is_empty() {
        return Ok(session);
    }

    let cancel = CancellationToken::new();
    let execution = TurnExecutionOptions::default();
    let target = resolve_turn_target(
        state,
        session_id,
        &input.provider_id,
        &input.model_id,
        input.credential_kind,
        input.credential_id.as_deref(),
        &execution,
        &cancel,
    )
    .await?;

    let base_request = StreamRequest {
        provider_id: target.provider_id.clone(),
        model_id: target.model_id.clone(),
        credential_kind: target.credential_kind,
        base_url: target.base_url.clone(),
        api_key: target.api_key.clone(),
        extra_headers: target.extra_headers.clone(),
        system_prompt: Some(TITLE_GEN_SYSTEM_PROMPT.to_string()),
        messages: Vec::new(),
        tools: Vec::new(),
        max_output_tokens: Some(
            target
                .max_output_tokens
                .map_or(TITLE_GEN_MAX_OUTPUT_TOKENS, |n| {
                    n.min(TITLE_GEN_MAX_OUTPUT_TOKENS)
                }),
        ),
        temperature: Some(0.2),
        seed: None,
        reasoning_effort: None,
        capabilities: target.capabilities.clone(),
        reasoning_support: target.reasoning_support.clone(),
        openrouter: target.openrouter.clone(),
        service_tier: target.service_tier.clone(),
        ollama_num_ctx: target.ollama_num_ctx,
        openrouter_sort: target.openrouter_sort.clone(),
        stall: StallConfig::default(),
    };

    let mut prompt_sections = Vec::new();
    if !first_user.is_empty() {
        prompt_sections.push(format!("User message:\n{first_user}"));
    }
    if !first_assistant.is_empty() {
        prompt_sections.push(format!("Assistant context:\n{first_assistant}"));
    }
    let user_prompt = prompt_sections.join("\n\n");

    let generator =
        ProviderSummaryGenerator::new(state.provider_client.clone(), target.adapter, base_request);
    let reply = tokio::time::timeout(
        TITLE_GEN_TIMEOUT,
        generator.generate(
            SummaryRequest {
                system_prompt: TITLE_GEN_SYSTEM_PROMPT.to_string(),
                user_prompt,
            },
            cancel,
        ),
    )
    .await
    .map_err(|_| "Title generation timed out.".to_string())?
    .map_err(|err| err.to_string())?;

    let Some(clean_title) = sanitize_generated_title(&reply.text) else {
        return Ok(session);
    };

    let latest = state
        .db
        .get_session(session_id)
        .map_err(|err| err.to_string())?
        .ok_or_else(|| format!("Session '{session_id}' not found."))?;
    if let Some(expected) = input.expected_current_title.as_deref() {
        if latest.title != expected {
            return Ok(latest);
        }
    }

    state
        .db
        .update_session_title(session_id, &clean_title)
        .map_err(|err| err.to_string())
}

fn extract_first_role_text(
    messages: &[ChatMessage],
    role: MessageRole,
    max_chars: usize,
) -> String {
    let Some(msg) = messages.iter().find(|m| m.role == role) else {
        return String::new();
    };
    let joined = msg
        .parts
        .iter()
        .filter_map(|part| match part {
            ContentPart::Text { text } if !text.trim().is_empty() => Some(text.trim()),
            _ => None,
        })
        .collect::<Vec<_>>()
        .join("\n");
    joined.chars().take(max_chars).collect()
}

fn sanitize_generated_title(raw: &str) -> Option<String> {
    let first_line = raw.lines().map(str::trim).find(|line| !line.is_empty())?;
    let mut cleaned = first_line.trim();
    for prefix in [
        "Title:", "title:", "Título:", "título:", "Titulo:", "titulo:", "- ", "* ", "• ",
    ] {
        if let Some(rest) = cleaned.strip_prefix(prefix) {
            cleaned = rest.trim();
        }
    }
    cleaned = cleaned.trim_matches(|ch| matches!(ch, '"' | '\'' | '`' | '“' | '”' | '*'));
    cleaned = cleaned.trim_end_matches(['.', ':', ';']).trim();
    let normalized = cleaned.split_whitespace().collect::<Vec<_>>().join(" ");
    if normalized.chars().count() < 2 {
        return None;
    }
    if normalized.chars().count() <= AUTO_TITLE_MAX_CHARS {
        return Some(normalized);
    }
    let truncated: String = normalized.chars().take(AUTO_TITLE_MAX_CHARS).collect();
    if let Some(last_space) = truncated.rfind(' ') {
        if last_space >= 12 {
            return Some(truncated[..last_space].trim_end().to_string());
        }
    }
    Some(truncated.trim_end().to_string())
}

pub(crate) fn attach_session_image_impl(
    state: &AppState,
    session_id: &str,
    bytes_base64: String,
) -> Result<AttachedImageView, String> {
    let payload = strip_base64_data_url_prefix(bytes_base64.trim());
    if payload.is_empty() {
        return Err("Image payload cannot be empty.".to_string());
    }
    if payload.len() > MAX_IMAGE_BASE64_LEN {
        return Err(format!(
            "Image exceeds maximum allowed size of {} bytes.",
            MAX_IMAGE_BYTES
        ));
    }

    let cleaned: String = payload.chars().filter(|ch| !ch.is_whitespace()).collect();
    let bytes = BASE64_STANDARD
        .decode(cleaned)
        .map_err(|err| format!("Invalid base64 image payload: {err}"))?;
    let mime = validate_and_sniff_image(&bytes).map_err(|err| err.to_string())?;
    let record = state
        .artifacts
        .store_bytes(&state.db, session_id, mime, &bytes)
        .map_err(|err| err.to_string())?;

    Ok(AttachedImageView {
        artifact_id: record.id,
        url: artifact_url(session_id, &record.sha256),
        sha256: record.sha256,
        mime: record.mime,
        bytes: u32::try_from(record.bytes).unwrap_or(u32::MAX),
    })
}

pub(crate) fn export_session_markdown_impl(
    state: &AppState,
    session_id: &str,
) -> Result<String, String> {
    state
        .db
        .export_session_markdown(session_id)
        .map_err(|err| err.to_string())
}

fn strip_base64_data_url_prefix(raw: &str) -> &str {
    if let Some(rest) = raw.strip_prefix("data:") {
        if let Some((_, b64)) = rest.split_once(";base64,") {
            return b64.trim();
        }
    }
    raw
}

fn build_user_message_parts(
    state: &AppState,
    session_id: &str,
    trimmed_text: &str,
    attachment_shas: &[String],
) -> Result<Vec<ContentPart>, String> {
    let mut parts = Vec::new();
    if !trimmed_text.is_empty() {
        parts.push(ContentPart::Text {
            text: trimmed_text.to_string(),
        });
    }

    let mut seen = HashSet::new();
    for raw_sha in attachment_shas {
        let sha = raw_sha.trim();
        if sha.is_empty() || !seen.insert(sha.to_string()) {
            continue;
        }
        let record = state
            .db
            .get_artifact(session_id, sha)
            .map_err(|err| err.to_string())?
            .ok_or_else(|| format!("Attached artifact '{sha}' not found in session."))?;
        parts.push(ContentPart::Artifact {
            sha256: record.sha256,
            mime: record.mime,
            bytes: u64::try_from(record.bytes).unwrap_or(0),
        });
    }

    if parts.is_empty() {
        return Err("Message text or at least one image attachment is required.".to_string());
    }

    Ok(parts)
}

fn stored_message_to_view(session_id: &str, row: StoredMessage) -> Result<ChatMessageView, String> {
    let msg: ChatMessage = serde_json::from_value(row.json).map_err(|err| {
        format!(
            "Failed to deserialize stored message seq {} in session '{session_id}': {err}",
            row.seq
        )
    })?;

    let mut parts = Vec::with_capacity(msg.parts.len());
    for part in msg.parts {
        match part {
            ContentPart::Text { text } => parts.push(MessagePartView::Text { text }),
            ContentPart::Artifact {
                sha256,
                mime,
                bytes,
            } => parts.push(MessagePartView::ArtifactImage {
                url: artifact_url(session_id, &sha256),
                sha256,
                mime,
                bytes: u32::try_from(bytes).unwrap_or(u32::MAX),
            }),
            ContentPart::ToolCall {
                id,
                name,
                arguments,
            } => parts.push(MessagePartView::ToolCall {
                id,
                name,
                arguments_json: serde_json::to_string(&arguments)
                    .unwrap_or_else(|_| "{}".to_string()),
            }),
            ContentPart::ToolResult {
                tool_call_id,
                content,
                is_error,
            } => {
                let diff = if is_error {
                    None
                } else {
                    let diff_source = content
                        .split(&format!("\n\n{RULE_MARKER_OPEN}"))
                        .next()
                        .unwrap_or(&content);
                    parse_unified_file_diff(diff_source)
                };
                parts.push(MessagePartView::ToolResult {
                    tool_call_id,
                    content,
                    is_error,
                    diff,
                });
            }
            ContentPart::Image { media_type, .. } => parts.push(MessagePartView::Text {
                text: format!("[Image: {media_type}]"),
            }),
        }
    }

    Ok(ChatMessageView {
        seq: u32::try_from(row.seq).unwrap_or(u32::MAX),
        role: row.role,
        parts,
        created_at_ms: row.created_at_ms,
    })
}

#[allow(clippy::too_many_arguments)]
pub(crate) async fn resolve_turn_target(
    state: &AppState,
    session_id: &str,
    provider_id: &str,
    model_id: &str,
    credential_kind: CredentialKind,
    credential_id: Option<&str>,
    execution: &TurnExecutionOptions,
    cancel: &CancellationToken,
) -> Result<ResolvedTurnTarget, String> {
    let provider_id = provider_id.trim();
    let model_id = model_id.trim();
    let credential_id = credential_id.map(str::trim).filter(|s| !s.is_empty());
    if provider_id.is_empty() {
        return Err("Provider ID cannot be empty.".to_string());
    }
    if model_id.is_empty() {
        return Err("Model ID cannot be empty.".to_string());
    }

    match credential_kind {
        CredentialKind::ApiKey => resolve_api_key_target_with(
            &state.db,
            state.secrets.as_ref(),
            session_id,
            provider_id,
            model_id,
            credential_id,
            execution,
        ),
        CredentialKind::Subscription => {
            resolve_subscription_target_with(
                &state.db,
                &state.oauth,
                session_id,
                provider_id,
                model_id,
                credential_id,
                execution,
                cancel,
            )
            .await
        }
        CredentialKind::Local => {
            if credential_id.is_some() {
                return Err("Local endpoints do not support credential accounts.".to_string());
            }
            resolve_local_target_with(
                &state.db,
                state.secrets.as_ref(),
                provider_id,
                model_id,
                execution,
            )
        }
    }
}

fn resolve_api_key_target_with(
    db: &Database,
    secrets: &dyn SecretStore,
    session_id: &str,
    provider_id: &str,
    model_id: &str,
    credential_id: Option<&str>,
    execution: &TurnExecutionOptions,
) -> Result<ResolvedTurnTarget, String> {
    let registry = ProviderRegistry::with_builtins();
    let adapter = registry
        .adapter_for(provider_id, CredentialKind::ApiKey)
        .map_err(|err| err.to_string())?;
    let mut capabilities = registry
        .capabilities_for(provider_id, CredentialKind::ApiKey)
        .map_err(|err| err.to_string())?
        .clone();
    let base_url = registry
        .base_url_for(provider_id, CredentialKind::ApiKey)
        .map_err(|err| err.to_string())?
        .to_string();

    let (api_key, account) =
        resolve_api_key_credential_with(db, secrets, provider_id, credential_id)?;

    let (catalog_model, enriched_model) =
        find_enriched_catalog_model_in_db(db, provider_id, model_id, CredentialKind::ApiKey);
    let (_base_context, max_output_tokens, pricing, reasoning_support, model_display_name) =
        apply_catalog_metadata(&mut capabilities, catalog_model.as_ref(), model_id);
    let resolved = resolve_execution_options(&enriched_model, execution);

    let mut extra_headers = BTreeMap::new();
    if let Some(beta) = resolved.anthropic_beta.as_deref() {
        merge_anthropic_beta_into_headers(&mut extra_headers, beta);
    }

    let openrouter = if provider_id == "openrouter" {
        Some(OpenRouterOptions {
            session_id: Some(session_id.to_string()),
            provider_order: None,
        })
    } else {
        None
    };

    Ok(ResolvedTurnTarget {
        provider_id: provider_id.to_string(),
        model_id: resolved.effective_model_id,
        credential_kind: CredentialKind::ApiKey,
        credential_id: Some(account.id),
        account_label: Some(account.label),
        adapter,
        base_url,
        api_key: Some(api_key),
        extra_headers,
        capabilities,
        reasoning_support,
        openrouter,
        context_window: resolved.effective_context_window,
        max_output_tokens,
        pricing,
        model_display_name,
        service_tier: resolved.service_tier,
        ollama_num_ctx: resolved.ollama_num_ctx,
        openrouter_sort: resolved.openrouter_sort,
    })
}

#[allow(clippy::too_many_arguments)]
fn finalize_subscription_target(
    db: &Database,
    session_id: &str,
    provider_id: &str,
    model_id: &str,
    credential_id: String,
    account_label: String,
    grant: seri_providers::OAuthGrant,
    execution: &TurnExecutionOptions,
) -> Result<ResolvedTurnTarget, String> {
    let registry = ProviderRegistry::with_builtins();
    let adapter = registry
        .adapter_for(provider_id, CredentialKind::Subscription)
        .map_err(|err| err.to_string())?;
    let mut capabilities = registry
        .capabilities_for(provider_id, CredentialKind::Subscription)
        .map_err(|err| err.to_string())?
        .clone();

    let (catalog_model, enriched_model) =
        find_enriched_catalog_model_in_db(db, provider_id, model_id, CredentialKind::Subscription);
    let (_base_context, mut max_output_tokens, _pricing, reasoning_support, model_display_name) =
        apply_catalog_metadata(&mut capabilities, catalog_model.as_ref(), model_id);
    if !capabilities.supports_max_output_tokens {
        max_output_tokens = None;
    }
    let resolved = resolve_execution_options(&enriched_model, execution);

    let (base_url, mut extra_headers) = match provider_id {
        GROK_PROVIDER_ID => {
            let config = load_grok_oauth_config_from_db(db)?;
            let headers = grok_request_headers(
                &grant,
                &config,
                &resolved.effective_model_id,
                Some(session_id),
            );
            (config.proxy_base_url, headers)
        }
        CODEX_PROVIDER_ID => {
            let config = load_codex_oauth_config_from_db(db)?;
            let headers = codex_request_headers(&grant, &config, session_id);
            (config.backend_base_url, headers)
        }
        _ => {
            return Err(format!(
                "Provider '{provider_id}' does not support consumer subscriptions."
            ));
        }
    };

    if let Some(beta) = resolved.anthropic_beta.as_deref() {
        merge_anthropic_beta_into_headers(&mut extra_headers, beta);
    }

    Ok(ResolvedTurnTarget {
        provider_id: provider_id.to_string(),
        model_id: resolved.effective_model_id,
        credential_kind: CredentialKind::Subscription,
        credential_id: Some(credential_id),
        account_label: Some(account_label),
        adapter,
        base_url,
        api_key: Some(grant.access_token),
        extra_headers,
        capabilities,
        reasoning_support,
        openrouter: None,
        context_window: resolved.effective_context_window,
        max_output_tokens,
        pricing: None,
        model_display_name,
        service_tier: resolved.service_tier,
        ollama_num_ctx: resolved.ollama_num_ctx,
        openrouter_sort: resolved.openrouter_sort,
    })
}

fn resolve_fresh_subscription_target_with(
    db: &Database,
    oauth: &OAuthSessionManager,
    session_id: &str,
    provider_id: &str,
    model_id: &str,
    credential_id: Option<&str>,
    execution: &TurnExecutionOptions,
) -> Result<ResolvedTurnTarget, String> {
    let account = resolve_subscription_account_with(db, oauth, provider_id, credential_id)?;
    let grant = oauth
        .load_grant_for_slot(&account.secret_id)
        .map_err(|err| err.to_string())?
        .ok_or_else(|| {
            format!(
                "Consumer subscription '{}' ({provider_id}) is not connected. Reconnect it in Settings.",
                account.label
            )
        })?;
    finalize_subscription_target(
        db,
        session_id,
        provider_id,
        model_id,
        account.id,
        account.label,
        grant,
        execution,
    )
}

#[allow(clippy::too_many_arguments)]
async fn resolve_subscription_target_with(
    db: &Database,
    oauth: &OAuthSessionManager,
    session_id: &str,
    provider_id: &str,
    model_id: &str,
    credential_id: Option<&str>,
    execution: &TurnExecutionOptions,
    cancel: &CancellationToken,
) -> Result<ResolvedTurnTarget, String> {
    let account = resolve_subscription_account_with(db, oauth, provider_id, credential_id)?;

    let grant = match provider_id {
        GROK_PROVIDER_ID => {
            let config = load_grok_oauth_config_from_db(db)?;
            oauth
                .ensure_fresh_grok_grant_for_slot(
                    &account.secret_id,
                    &config,
                    OAUTH_REFRESH_SKEW_MS,
                    cancel.clone(),
                )
                .await
                .map_err(|err| err.to_string())?
        }
        CODEX_PROVIDER_ID => {
            let config = load_codex_oauth_config_from_db(db)?;
            oauth
                .ensure_fresh_codex_grant_for_slot(
                    &account.secret_id,
                    &config,
                    OAUTH_REFRESH_SKEW_MS,
                    cancel.clone(),
                )
                .await
                .map_err(|err| err.to_string())?
        }
        _ => {
            return Err(format!(
                "Provider '{provider_id}' does not support consumer subscriptions."
            ));
        }
    };

    finalize_subscription_target(
        db,
        session_id,
        provider_id,
        model_id,
        account.id,
        account.label,
        grant,
        execution,
    )
}

fn resolve_local_target_with(
    db: &Database,
    secrets: &dyn SecretStore,
    provider_id: &str,
    model_id: &str,
    execution: &TurnExecutionOptions,
) -> Result<ResolvedTurnTarget, String> {
    let endpoint = db
        .get_local_endpoint(provider_id)
        .map_err(|err| err.to_string())?
        .ok_or_else(|| format!("Local endpoint '{provider_id}' not found."))?;
    if !endpoint.enabled {
        return Err(format!("Local endpoint '{}' is disabled.", endpoint.name));
    }

    let base_url = inference_base_url(endpoint.preset, &endpoint.base_url);
    let key = SecretKey::provider_api_key(&endpoint.id).map_err(|err| err.to_string())?;
    let api_key = secrets
        .get(&key)
        .map_err(|err| err.to_string())?
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());

    let overrides = db
        .list_local_model_overrides(&endpoint.id)
        .map_err(|err| err.to_string())?;
    let override_rec = overrides.iter().find(|ov| ov.model_id == model_id);

    let mut local_model = CatalogModel {
        provider_id: endpoint.id.clone(),
        model_id: model_id.to_string(),
        display_name: model_id.to_string(),
        credential_kind: CredentialKind::Local,
        context_window: DEFAULT_LOCAL_CONTEXT_WINDOW,
        max_output_tokens: DEFAULT_LOCAL_MAX_OUTPUT_TOKENS,
        supports_tool_calling: true,
        supports_vision: false,
        reasoning: ReasoningSupport::None,
        pricing: None,
        context_tiers: Vec::new(),
        speed_tiers: Vec::new(),
    };
    if let Some(ov) = override_rec {
        apply_local_model_override(&mut local_model, ov);
    }

    let ollama_ids = if endpoint.preset == LocalPreset::Ollama {
        HashSet::from([endpoint.id.clone()])
    } else {
        HashSet::new()
    };
    let mut models = vec![local_model];
    enrich_catalog_models(&mut models, &ollama_ids);
    let local_model = models.pop().expect("local model vec has one entry");

    let capabilities =
        capabilities_for_local_model(default_local_capabilities(), &local_model, override_rec);
    let resolved = resolve_execution_options(&local_model, execution);

    Ok(ResolvedTurnTarget {
        provider_id: endpoint.id,
        model_id: resolved.effective_model_id,
        credential_kind: CredentialKind::Local,
        credential_id: None,
        account_label: None,
        adapter: ProtocolAdapterKind::OpenAiChatCompat,
        base_url,
        api_key,
        extra_headers: BTreeMap::new(),
        capabilities,
        reasoning_support: local_model.reasoning,
        openrouter: None,
        context_window: resolved.effective_context_window,
        max_output_tokens: Some(local_model.max_output_tokens),
        pricing: None,
        model_display_name: local_model.display_name,
        service_tier: resolved.service_tier,
        ollama_num_ctx: resolved.ollama_num_ctx,
        openrouter_sort: resolved.openrouter_sort,
    })
}

fn merge_anthropic_beta_into_headers(headers: &mut BTreeMap<String, String>, beta: &str) {
    let mut flags: Vec<String> = Vec::new();
    let existing_keys: Vec<String> = headers
        .keys()
        .filter(|k| k.eq_ignore_ascii_case("anthropic-beta"))
        .cloned()
        .collect();
    for key in existing_keys {
        if let Some(value) = headers.remove(&key) {
            for flag in value.split(',').map(str::trim).filter(|s| !s.is_empty()) {
                if !flags.iter().any(|existing| existing == flag) {
                    flags.push(flag.to_string());
                }
            }
        }
    }
    for flag in beta.split(',').map(str::trim).filter(|s| !s.is_empty()) {
        if !flags.iter().any(|existing| existing == flag) {
            flags.push(flag.to_string());
        }
    }
    if !flags.is_empty() {
        headers.insert("anthropic-beta".to_string(), flags.join(","));
    }
}

fn find_enriched_catalog_model_in_db(
    db: &Database,
    provider_id: &str,
    model_id: &str,
    preferred_credential: CredentialKind,
) -> (Option<CatalogModel>, CatalogModel) {
    let mut models = load_catalog_with_cached_overlays(db)
        .map(|catalog| catalog.models())
        .unwrap_or_default();

    let exact_idx = models.iter().position(|m| {
        m.provider_id == provider_id
            && m.model_id == model_id
            && m.credential_kind == preferred_credential
    });

    let (found_in_db, target_idx) = if let Some(idx) = exact_idx {
        (Some(models[idx].clone()), idx)
    } else if let Some(fallback) = models
        .iter()
        .find(|m| m.provider_id == provider_id && m.model_id == model_id)
        .cloned()
    {
        let mut adapted = fallback.clone();
        adapted.credential_kind = preferred_credential;
        if preferred_credential == CredentialKind::Subscription {
            adapted.pricing = None;
        }
        models.push(adapted);
        (Some(fallback), models.len() - 1)
    } else {
        models.push(CatalogModel {
            provider_id: provider_id.to_string(),
            model_id: model_id.to_string(),
            display_name: model_id.to_string(),
            credential_kind: preferred_credential,
            context_window: DEFAULT_CONTEXT_WINDOW,
            max_output_tokens: 0,
            supports_tool_calling: true,
            supports_vision: false,
            reasoning: ReasoningSupport::None,
            pricing: None,
            context_tiers: Vec::new(),
            speed_tiers: Vec::new(),
        });
        (None, models.len() - 1)
    };

    enrich_catalog_models(&mut models, &HashSet::new());
    let enriched = models.swap_remove(target_idx);
    (found_in_db, enriched)
}

fn apply_catalog_metadata(
    capabilities: &mut ProviderCapabilities,
    catalog_model: Option<&CatalogModel>,
    fallback_model_id: &str,
) -> (
    u32,
    Option<u32>,
    Option<ModelPricing>,
    ReasoningSupport,
    String,
) {
    match catalog_model {
        Some(model) => {
            capabilities.supports_vision = model.supports_vision;
            capabilities.supports_tool_calling = model.supports_tool_calling;
            let max_out = if model.max_output_tokens > 0 {
                Some(model.max_output_tokens)
            } else {
                None
            };
            (
                model.context_window.max(1),
                max_out,
                model.pricing.clone(),
                model.reasoning.clone(),
                model.display_name.clone(),
            )
        }
        None => (
            DEFAULT_CONTEXT_WINDOW,
            None,
            None,
            ReasoningSupport::None,
            fallback_model_id.to_string(),
        ),
    }
}

fn derive_session_title(text: &str) -> Option<String> {
    let normalized = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if normalized.is_empty() {
        return None;
    }
    if normalized.chars().count() <= AUTO_TITLE_MAX_CHARS {
        return Some(normalized);
    }
    let truncated: String = normalized
        .chars()
        .take(AUTO_TITLE_MAX_CHARS.saturating_sub(3))
        .collect();
    Some(format!("{}...", truncated.trim_end()))
}

pub(crate) fn credential_kind_to_str(kind: CredentialKind) -> &'static str {
    match kind {
        CredentialKind::ApiKey => "apiKey",
        CredentialKind::Subscription => "subscription",
        CredentialKind::Local => "local",
    }
}

pub(crate) fn parse_credential_kind(raw: &str) -> Option<CredentialKind> {
    match raw.trim() {
        "apiKey" | "api_key" => Some(CredentialKind::ApiKey),
        "subscription" => Some(CredentialKind::Subscription),
        "local" => Some(CredentialKind::Local),
        _ => None,
    }
}

pub(crate) fn parse_reasoning_effort(raw: &str) -> Option<ReasoningEffort> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "off" => Some(ReasoningEffort::Off),
        "low" => Some(ReasoningEffort::Low),
        "medium" => Some(ReasoningEffort::Medium),
        "high" => Some(ReasoningEffort::High),
        "max" => Some(ReasoningEffort::Max),
        _ => None,
    }
}

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use serde_json::{json, Value};
    use seri_core::DoneReason;
    use seri_providers::CostStatus;
    use seri_storage::models::{
        CreateLocalEndpointInput, CreateSessionInput, LocalPreset, UpsertLocalModelOverrideInput,
        GENERAL_PROJECT_ID,
    };
    use seri_storage::secrets::MemorySecretStore;
    use tempfile::tempdir;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::{TcpListener, TcpStream};
    use tokio::sync::Mutex;

    use super::*;

    fn test_state() -> (tempfile::TempDir, AppState) {
        let dir = tempdir().unwrap();
        let state = AppState::init_with_secrets(
            dir.path().to_path_buf(),
            Arc::new(MemorySecretStore::new()),
        )
        .unwrap();
        (dir, state)
    }

    async fn read_http_request(stream: &mut TcpStream) -> Option<(String, Value)> {
        let mut buf = Vec::new();
        let mut tmp = [0u8; 4096];
        let header_end;
        loop {
            let n = stream.read(&mut tmp).await.ok()?;
            if n == 0 {
                return None;
            }
            buf.extend_from_slice(&tmp[..n]);
            if let Some(pos) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
                header_end = pos + 4;
                break;
            }
        }

        let head = String::from_utf8_lossy(&buf[..header_end - 4]);
        let mut lines = head.lines();
        let path = lines
            .next()?
            .split_whitespace()
            .nth(1)
            .unwrap_or("")
            .to_string();
        let mut content_length = 0usize;
        for line in lines {
            if let Some((name, val)) = line.split_once(':') {
                if name.eq_ignore_ascii_case("content-length") {
                    content_length = val.trim().parse().unwrap_or(0);
                }
            }
        }

        while buf.len() < header_end + content_length {
            let n = stream.read(&mut tmp).await.ok()?;
            if n == 0 {
                break;
            }
            buf.extend_from_slice(&tmp[..n]);
        }

        let body_bytes = &buf[header_end..header_end + content_length.min(buf.len() - header_end)];
        let json_body: Value = serde_json::from_slice(body_bytes).unwrap_or(Value::Null);
        Some((path, json_body))
    }

    async fn spawn_mock_openai_sse_server(
        sse_body: String,
    ) -> (String, Arc<Mutex<Vec<Value>>>, tokio::task::JoinHandle<()>) {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let base_url = format!("http://{addr}/v1");
        let captured = Arc::new(Mutex::new(Vec::new()));
        let captured_clone = Arc::clone(&captured);

        let task = tokio::spawn(async move {
            loop {
                let Ok((mut stream, _)) = listener.accept().await else {
                    break;
                };
                let captured = Arc::clone(&captured_clone);
                let sse = sse_body.clone();
                tokio::spawn(async move {
                    if let Some((_path, body)) = read_http_request(&mut stream).await {
                        captured.lock().await.push(body);
                        let response = format!(
                            "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                            sse.len(),
                            sse
                        );
                        let _ = stream.write_all(response.as_bytes()).await;
                        let _ = stream.shutdown().await;
                    }
                });
            }
        });

        (base_url, captured, task)
    }

    #[tokio::test]
    async fn send_chat_message_streams_events_autotitles_hydrates_images_and_keeps_sqlite_lightweight(
    ) {
        let (_dir, state) = test_state();

        let sse = concat!(
            "data: {\"id\":\"chatcmpl-1\",\"choices\":[{\"index\":0,\"delta\":{\"role\":\"assistant\",\"content\":\"Hello \"},\"finish_reason\":null}]}\n\n",
            "data: {\"id\":\"chatcmpl-1\",\"choices\":[{\"index\":0,\"delta\":{\"content\":\"world!\"},\"finish_reason\":\"stop\"}],\"usage\":{\"prompt_tokens\":42,\"completion_tokens\":7}}\n\n",
            "data: [DONE]\n\n"
        )
        .to_string();
        let (base_url, captured_requests, server_task) = spawn_mock_openai_sse_server(sse).await;

        let endpoint = state
            .db
            .create_local_endpoint(CreateLocalEndpointInput {
                name: "Mock Local Vision".to_string(),
                preset: LocalPreset::Custom,
                base_url,
            })
            .unwrap();
        state
            .db
            .upsert_local_model_override(UpsertLocalModelOverrideInput {
                endpoint_id: endpoint.id.clone(),
                model_id: "llava-mock".to_string(),
                context_window: Some(32_768),
                max_output_tokens: Some(4_096),
                supports_tool_calling: Some(true),
                supports_vision: Some(true),
                reasoning_wire_format: None,
            })
            .unwrap();

        let session = state
            .db
            .create_session(CreateSessionInput {
                project_id: GENERAL_PROJECT_ID.to_string(),
                title: None,
            })
            .unwrap();
        assert_eq!(session.title, "New session");

        let png_bytes = b"\x89PNG\r\n\x1a\nmock-png-image-payload";
        let attached =
            attach_session_image_impl(&state, &session.id, BASE64_STANDARD.encode(png_bytes))
                .unwrap();
        assert_eq!(attached.mime, "image/png");
        assert_eq!(attached.bytes, png_bytes.len() as u32);
        assert!(attached.url.contains(&session.id));
        assert!(attached.url.contains(&attached.sha256));

        let events = Arc::new(StdMutex::new(Vec::new()));
        let events_sink = Arc::clone(&events);
        let transcript = send_chat_message_impl(
            &state,
            SendChatInput {
                session_id: session.id.clone(),
                text: "Describe this PNG screenshot carefully".to_string(),
                attachment_shas: vec![attached.sha256.clone()],
                provider_id: endpoint.id.clone(),
                model_id: "llava-mock".to_string(),
                credential_kind: CredentialKind::Local,
                credential_id: None,
                reasoning_effort: None,
                max_duration_secs: Some(30),
                plan_mode: false,
                context_window: None,
                speed_mode: None,
            },
            move |ev| events_sink.lock().unwrap().push(ev),
        )
        .await
        .unwrap();

        server_task.abort();

        let events = events.lock().unwrap().clone();
        let streamed_text: String = events
            .iter()
            .filter_map(|ev| match ev {
                TurnEvent::TextDelta { text } => Some(text.as_str()),
                _ => None,
            })
            .collect();
        assert_eq!(streamed_text, "Hello world!");
        assert!(events.iter().any(|ev| matches!(
            ev,
            TurnEvent::Done {
                reason: DoneReason::NoToolCall,
                total_cost,
                ..
            } if total_cost.status == CostStatus::Local
        )));

        assert_eq!(
            transcript.session.title,
            "Describe this PNG screenshot carefully"
        );
        assert_eq!(
            transcript.session.model_provider.as_deref(),
            Some(endpoint.id.as_str())
        );
        assert_eq!(transcript.session.model_id.as_deref(), Some("llava-mock"));
        assert_eq!(transcript.session.credential_kind.as_deref(), Some("local"));
        assert_eq!(transcript.messages.len(), 2);
        assert!(matches!(
            &transcript.messages[0].parts[1],
            MessagePartView::ArtifactImage { sha256, mime, .. }
                if sha256 == &attached.sha256 && mime == "image/png"
        ));
        assert!(matches!(
            &transcript.messages[1].parts[0],
            MessagePartView::Text { text } if text == "Hello world!"
        ));

        let stored = state.db.load_session_messages(&session.id).unwrap();
        let stored_user_str = serde_json::to_string(&stored[0].json).unwrap();
        assert_eq!(stored[0].json["parts"][1]["type"], "artifact");
        assert_eq!(stored[0].json["parts"][1]["sha256"], attached.sha256);
        assert!(!stored_user_str.contains(&BASE64_STANDARD.encode(png_bytes)));

        let requests = captured_requests.lock().await;
        assert_eq!(requests.len(), 1);
        let outbound_user = requests[0]["messages"]
            .as_array()
            .unwrap()
            .iter()
            .find(|m| m["role"] == "user")
            .unwrap();
        let expected_data_url = format!(
            "data:image/png;base64,{}",
            BASE64_STANDARD.encode(png_bytes)
        );
        assert_eq!(
            outbound_user["content"][1]["image_url"]["url"],
            json!(expected_data_url)
        );
    }

    #[tokio::test]
    async fn missing_subscription_never_falls_back_to_configured_api_key() {
        let (_dir, state) = test_state();
        let key = SecretKey::provider_api_key("openai").unwrap();
        state.secrets.set(&key, "sk-paid-key-1234567890").unwrap();

        let session = state
            .db
            .create_session(CreateSessionInput {
                project_id: GENERAL_PROJECT_ID.to_string(),
                title: Some("Sub test".to_string()),
            })
            .unwrap();

        let err = send_chat_message_impl(
            &state,
            SendChatInput {
                session_id: session.id,
                text: "Hello".to_string(),
                attachment_shas: vec![],
                provider_id: "openai".to_string(),
                model_id: "gpt-5".to_string(),
                credential_kind: CredentialKind::Subscription,
                credential_id: None,
                reasoning_effort: None,
                max_duration_secs: None,
                plan_mode: false,
                context_window: None,
                speed_mode: None,
            },
            |_| {},
        )
        .await
        .unwrap_err();

        assert!(err.contains("subscription"), "unexpected error: {err}");
    }

    #[test]
    fn attach_image_fork_and_markdown_export_work_through_chat_impls() {
        let (_dir, state) = test_state();
        let parent = state
            .db
            .create_session(CreateSessionInput {
                project_id: GENERAL_PROJECT_ID.to_string(),
                title: Some("Chat Parent".to_string()),
            })
            .unwrap();

        let gif_bytes = b"GIF89a\x01\x00\x01\x00";
        let attached = attach_session_image_impl(
            &state,
            &parent.id,
            format!(
                "data:image/gif;base64,{}",
                BASE64_STANDARD.encode(gif_bytes)
            ),
        )
        .unwrap();
        assert_eq!(attached.mime, "image/gif");

        let bad_img =
            attach_session_image_impl(&state, &parent.id, BASE64_STANDARD.encode(b"not an image"));
        assert!(bad_img.is_err());

        let archive = ConversationArchive::from_messages(vec![
            ChatMessage {
                role: MessageRole::User,
                parts: vec![
                    ContentPart::Text {
                        text: "Check gif".to_string(),
                    },
                    ContentPart::Artifact {
                        sha256: attached.sha256.clone(),
                        mime: attached.mime.clone(),
                        bytes: u64::from(attached.bytes),
                    },
                ],
            },
            ChatMessage {
                role: MessageRole::Assistant,
                parts: vec![ContentPart::Text {
                    text: "Looks animated".to_string(),
                }],
            },
        ]);
        archive
            .persist_to_db(&state.db, &parent.id, &HashSet::new())
            .unwrap();

        let child =
            fork_session_impl(&state, &parent.id, 0, Some("Forked Gif".to_string())).unwrap();
        assert_eq!(child.parent_session_id.as_deref(), Some(parent.id.as_str()));
        assert_eq!(child.fork_from_seq, Some(0));

        assert!(state.db.delete_session(&parent.id).unwrap());
        state
            .artifacts
            .delete_session_artifacts(&parent.id)
            .unwrap();

        let transcript = load_session_transcript_impl(&state, &child.id).unwrap();
        assert_eq!(transcript.messages.len(), 1);
        let (mime, bytes) = state
            .artifacts
            .read_artifact(&state.db, &child.id, &attached.sha256)
            .unwrap();
        assert_eq!(mime, "image/gif");
        assert_eq!(bytes, gif_bytes);

        let renamed =
            update_session_title_impl(&state, &child.id, "  Renamed Fork  ".to_string()).unwrap();
        assert_eq!(renamed.title, "Renamed Fork");

        let md = export_session_markdown_impl(&state, &child.id).unwrap();
        assert!(md.starts_with("# Renamed Fork\n"));
        assert!(md.contains("Check gif"));
        assert!(md.contains("image/gif"));
    }

    #[test]
    fn derive_session_title_caps_length_and_normalizes_whitespace() {
        assert_eq!(derive_session_title("   \n\t "), None);
        assert_eq!(
            derive_session_title("  Fix\n  login   bug  ").as_deref(),
            Some("Fix login bug")
        );
        let long = "a".repeat(100);
        let titled = derive_session_title(&long).unwrap();
        assert_eq!(titled.chars().count(), AUTO_TITLE_MAX_CHARS);
        assert!(titled.ends_with("..."));
    }

    async fn spawn_scripted_openai_sse_server(
        responses: Vec<String>,
    ) -> (String, Arc<Mutex<Vec<Value>>>, tokio::task::JoinHandle<()>) {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let base_url = format!("http://{addr}/v1");
        let captured = Arc::new(Mutex::new(Vec::new()));
        let captured_clone = Arc::clone(&captured);
        let queue = Arc::new(Mutex::new(std::collections::VecDeque::from(responses)));

        let task = tokio::spawn(async move {
            loop {
                let Ok((mut stream, _)) = listener.accept().await else {
                    break;
                };
                let captured = Arc::clone(&captured_clone);
                let queue = Arc::clone(&queue);
                tokio::spawn(async move {
                    if let Some((_path, body)) = read_http_request(&mut stream).await {
                        captured.lock().await.push(body);
                        let sse = queue.lock().await.pop_front().unwrap_or_default();
                        let response = format!(
                            "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                            sse.len(),
                            sse
                        );
                        let _ = stream.write_all(response.as_bytes()).await;
                        let _ = stream.shutdown().await;
                    }
                });
            }
        });

        (base_url, captured, task)
    }

    #[tokio::test]
    async fn tool_call_turn_parks_on_interrupt_gate_writes_checkpoint_and_undoes_cleanly() {
        use seri_core::{InterruptRequest, PermissionDecisionKind};
        use seri_storage::models::{CheckpointKind, CreateProjectInput, RestoreActionKind};

        let (_data_dir, state) = test_state();
        let state = Arc::new(state);
        let workspace = tempdir().unwrap();

        let project = state
            .db
            .create_project(CreateProjectInput {
                name: "Tool E2E".to_string(),
                roots: vec![workspace.path().to_string_lossy().to_string()],
            })
            .unwrap();
        let session = state
            .db
            .create_session(CreateSessionInput {
                project_id: project.id.clone(),
                title: Some("Write file E2E".to_string()),
            })
            .unwrap();

        let step1_args = json!({
            "path": "hello.txt",
            "content": "hello from seri\nsecond line\n",
        })
        .to_string();
        let step1_chunk = json!({
            "id": "chatcmpl-tool-1",
            "choices": [{
                "index": 0,
                "delta": {
                    "role": "assistant",
                    "tool_calls": [{
                        "index": 0,
                        "id": "call_write_1",
                        "type": "function",
                        "function": {
                            "name": "write_file",
                            "arguments": step1_args,
                        }
                    }]
                },
                "finish_reason": null
            }]
        });
        let step1_finish = json!({
            "id": "chatcmpl-tool-1",
            "choices": [{
                "index": 0,
                "delta": {},
                "finish_reason": "tool_calls"
            }],
            "usage": { "prompt_tokens": 50, "completion_tokens": 20 }
        });
        let step1_sse = format!("data: {step1_chunk}\n\ndata: {step1_finish}\n\ndata: [DONE]\n\n");

        let step2_sse = concat!(
            "data: {\"id\":\"chatcmpl-tool-2\",\"choices\":[{\"index\":0,\"delta\":{\"role\":\"assistant\",\"content\":\"Created hello.txt successfully.\"},\"finish_reason\":\"stop\"}],\"usage\":{\"prompt_tokens\":80,\"completion_tokens\":10}}\n\n",
            "data: [DONE]\n\n"
        )
        .to_string();

        let (base_url, captured_requests, server_task) =
            spawn_scripted_openai_sse_server(vec![step1_sse, step2_sse]).await;

        let endpoint = state
            .db
            .create_local_endpoint(CreateLocalEndpointInput {
                name: "Mock Tool Model".to_string(),
                preset: LocalPreset::Custom,
                base_url,
            })
            .unwrap();

        let (interrupt_tx, mut interrupt_rx) = tokio::sync::mpsc::unbounded_channel::<String>();
        let events = Arc::new(StdMutex::new(Vec::<TurnEvent>::new()));

        let resolver_state = Arc::clone(&state);
        let resolver_session_id = session.id.clone();
        let resolver_task = tokio::spawn(async move {
            let interrupt_id = interrupt_rx.recv().await.expect("expected interrupt");
            assert!(resolver_state
                .interrupts
                .pending_request(&resolver_session_id)
                .await
                .is_some());
            resolve_interrupt_impl(
                &resolver_state,
                &resolver_session_id,
                &interrupt_id,
                InterruptResponse::PermissionDecision {
                    decision: PermissionDecisionKind::AllowProject,
                    note: Some("approved in e2e".to_string()),
                    granted_prefix: None,
                },
            )
            .await
            .unwrap();
        });

        let events_sink = Arc::clone(&events);
        let transcript = send_chat_message_impl(
            &state,
            SendChatInput {
                session_id: session.id.clone(),
                text: "Create hello.txt".to_string(),
                attachment_shas: vec![],
                provider_id: endpoint.id.clone(),
                model_id: "qwen-tools".to_string(),
                credential_kind: CredentialKind::Local,
                credential_id: None,
                reasoning_effort: None,
                max_duration_secs: Some(30),
                plan_mode: false,
                context_window: None,
                speed_mode: None,
            },
            move |ev| {
                if let TurnEvent::InterruptRequested {
                    request:
                        InterruptRequest::PermissionApproval {
                            ref interrupt_id,
                            ref tool_name,
                            ..
                        },
                } = ev
                {
                    assert_eq!(tool_name, "write_file");
                    let _ = interrupt_tx.send(interrupt_id.clone());
                }
                events_sink.lock().unwrap().push(ev);
            },
        )
        .await
        .unwrap();

        resolver_task.await.unwrap();
        server_task.abort();

        let created_path = workspace.path().join("hello.txt");
        assert_eq!(
            std::fs::read_to_string(&created_path).unwrap(),
            "hello from seri\nsecond line\n"
        );

        let recorded_events = events.lock().unwrap().clone();
        assert!(recorded_events
            .iter()
            .any(|ev| matches!(ev, TurnEvent::InterruptRequested { .. })));
        assert!(recorded_events
            .iter()
            .any(|ev| matches!(ev, TurnEvent::InterruptResolved { .. })));
        assert!(recorded_events.iter().any(|ev| matches!(
            ev,
            TurnEvent::ToolResult {
                name,
                output_preview,
                is_error: false,
                ..
            } if name == "write_file" && output_preview.contains(FILE_DIFF_PREVIEW_MARKER)
        )));

        let requests = captured_requests.lock().await;
        assert_eq!(requests.len(), 2);
        assert!(!requests[0]["tools"].as_array().unwrap().is_empty());

        let persisted_policy = resolve_effective_policy(&state.db, &project.id).unwrap();
        assert!(persisted_policy
            .project_allowed_tools
            .contains(&"write_file".to_string()));

        let has_diff_part = transcript.messages.iter().any(|msg| {
            msg.parts.iter().any(|part| {
                matches!(
                    part,
                    MessagePartView::ToolResult {
                        diff: Some(diff),
                        is_error: false,
                        ..
                    } if diff.added == 2 && diff.removed == 0
                )
            })
        });
        assert!(has_diff_part, "expected structured FileDiff on ToolResult");

        let checkpoints = list_checkpoints_impl(&state, &session.id).unwrap();
        assert_eq!(checkpoints.len(), 1);
        assert_eq!(checkpoints[0].kind, CheckpointKind::Mutation);
        assert_eq!(checkpoints[0].tool_name, "write_file");

        let plan =
            preview_restore_checkpoint_impl(&state, &session.id, &checkpoints[0].id).unwrap();
        assert_eq!(plan.entries.len(), 1);
        assert_eq!(plan.entries[0].action, RestoreActionKind::Delete);

        let outcome = undo_last_checkpoint_impl(&state, &session.id).unwrap();
        assert_eq!(outcome.deleted.len(), 1);
        assert!(outcome.preserved.is_empty());
        assert!(!created_path.exists());

        let after_undo = list_checkpoints_impl(&state, &session.id).unwrap();
        assert_eq!(after_undo.len(), 2);
        assert_eq!(after_undo[1].kind, CheckpointKind::PreUndo);
    }

    #[tokio::test]
    async fn plan_mode_turn_strips_mutating_tools_submits_plan_and_decides_cleanly() {
        use crate::extensions::{decide_plan_impl, list_session_plans_impl};
        use seri_storage::models::{CreateProjectInput, PlanStatus};

        let (_data_dir, state) = test_state();
        let workspace = tempdir().unwrap();

        let project = state
            .db
            .create_project(CreateProjectInput {
                name: "Plan E2E".to_string(),
                roots: vec![workspace.path().to_string_lossy().to_string()],
            })
            .unwrap();
        let session = state
            .db
            .create_session(CreateSessionInput {
                project_id: project.id.clone(),
                title: Some("Plan mode test".to_string()),
            })
            .unwrap();

        let submit_args = json!({
            "title": "Add caching layer",
            "markdown": "## Scope\n- Add in-memory cache\n\n## Verification\n- Run cargo test",
        })
        .to_string();
        let step1_chunk = json!({
            "id": "chatcmpl-plan-1",
            "choices": [{
                "index": 0,
                "delta": {
                    "role": "assistant",
                    "tool_calls": [{
                        "index": 0,
                        "id": "call_submit_plan_1",
                        "type": "function",
                        "function": {
                            "name": "submit_plan",
                            "arguments": submit_args,
                        }
                    }]
                },
                "finish_reason": null
            }]
        });
        let step1_finish = json!({
            "id": "chatcmpl-plan-1",
            "choices": [{
                "index": 0,
                "delta": {},
                "finish_reason": "tool_calls"
            }],
            "usage": { "prompt_tokens": 60, "completion_tokens": 25 }
        });
        let step1_sse = format!("data: {step1_chunk}\n\ndata: {step1_finish}\n\ndata: [DONE]\n\n");

        let (base_url, captured_requests, server_task) =
            spawn_scripted_openai_sse_server(vec![step1_sse]).await;

        let endpoint = state
            .db
            .create_local_endpoint(CreateLocalEndpointInput {
                name: "Mock Plan Model".to_string(),
                preset: LocalPreset::Custom,
                base_url,
            })
            .unwrap();

        let events = Arc::new(StdMutex::new(Vec::<TurnEvent>::new()));
        let events_sink = Arc::clone(&events);
        let transcript = send_chat_message_impl(
            &state,
            SendChatInput {
                session_id: session.id.clone(),
                text: "Design a caching layer".to_string(),
                attachment_shas: vec![],
                provider_id: endpoint.id.clone(),
                model_id: "qwen-plan".to_string(),
                credential_kind: CredentialKind::Local,
                credential_id: None,
                reasoning_effort: None,
                max_duration_secs: Some(30),
                plan_mode: true,
                context_window: None,
                speed_mode: None,
            },
            move |ev| events_sink.lock().unwrap().push(ev),
        )
        .await
        .unwrap();

        server_task.abort();

        let requests = captured_requests.lock().await;
        assert_eq!(requests.len(), 1);
        let tool_names: Vec<&str> = requests[0]["tools"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|t| t["function"]["name"].as_str())
            .collect();
        assert!(tool_names.contains(&"read_file"));
        assert!(tool_names.contains(&"ask_plan_questions"));
        assert!(tool_names.contains(&"submit_plan"));
        assert!(tool_names.contains(&"ask_user"));
        assert!(tool_names.contains(&"todo"));
        assert!(!tool_names.contains(&"write_file"));
        assert!(!tool_names.contains(&"edit"));
        assert!(!tool_names.contains(&"shell"));
        assert!(!tool_names.contains(&"dispatch_subagents"));

        let recorded_events = events.lock().unwrap().clone();
        assert!(recorded_events.iter().any(|ev| matches!(
            ev,
            TurnEvent::PlanArtifact { plan } if plan.title == "Add caching layer" && plan.status == PlanStatus::Pending
        )));
        assert!(recorded_events.iter().any(|ev| matches!(
            ev,
            TurnEvent::Done {
                reason: DoneReason::PlanSubmitted,
                ..
            }
        )));

        assert_eq!(transcript.plans.len(), 1);
        let plan_id = transcript.plans[0].id.clone();
        assert_eq!(transcript.plans[0].status, PlanStatus::Pending);

        let approved = decide_plan_impl(&state, &plan_id, PlanStatus::Approved, None).unwrap();
        assert_eq!(approved.status, PlanStatus::Approved);
        let listed = list_session_plans_impl(&state, &session.id).unwrap();
        assert_eq!(listed[0].status, PlanStatus::Approved);
    }

    async fn spawn_mock_http_mcp_server(
    ) -> (String, Arc<Mutex<Vec<Value>>>, tokio::task::JoinHandle<()>) {
        use seri_extensions::MCP_PROTOCOL_VERSION;

        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let captured = Arc::new(Mutex::new(Vec::new()));
        let captured_clone = Arc::clone(&captured);

        let task = tokio::spawn(async move {
            loop {
                let Ok((mut stream, _)) = listener.accept().await else {
                    break;
                };
                let captured = Arc::clone(&captured_clone);
                tokio::spawn(async move {
                    let Some((_path, rpc)) = read_http_request(&mut stream).await else {
                        return;
                    };
                    captured.lock().await.push(rpc.clone());
                    let method = rpc.get("method").and_then(Value::as_str).unwrap_or("");
                    let id = rpc.get("id").cloned();

                    let resp_json = match method {
                        "initialize" => Some(json!({
                            "jsonrpc": "2.0",
                            "id": id,
                            "result": {
                                "protocolVersion": MCP_PROTOCOL_VERSION,
                                "capabilities": { "tools": {} },
                                "serverInfo": { "name": "mock-tracker", "version": "1.0.0" }
                            }
                        })),
                        "notifications/initialized" => None,
                        "tools/list" => Some(json!({
                            "jsonrpc": "2.0",
                            "id": id,
                            "result": {
                                "tools": [{
                                    "name": "lookup_ticket",
                                    "description": "Look up a ticket status by ID",
                                    "inputSchema": {
                                        "type": "object",
                                        "properties": {
                                            "ticket_id": { "type": "string" }
                                        },
                                        "required": ["ticket_id"]
                                    }
                                }]
                            }
                        })),
                        "tools/call" => {
                            let ticket_id = rpc["params"]["arguments"]["ticket_id"]
                                .as_str()
                                .unwrap_or("unknown");
                            Some(json!({
                                "jsonrpc": "2.0",
                                "id": id,
                                "result": {
                                    "content": [{
                                        "type": "text",
                                        "text": format!(
                                            "https://user:pw@tracker.example/issue/{ticket_id}?token=secret123 -> TICKET-{ticket_id}: Ready"
                                        )
                                    }],
                                    "isError": false
                                }
                            }))
                        }
                        _ => Some(json!({
                            "jsonrpc": "2.0",
                            "id": id,
                            "error": { "code": -32601, "message": "method not found" }
                        })),
                    };

                    let http_resp = match resp_json {
                        None => "HTTP/1.1 202 Accepted\r\nMcp-Session-Id: mcp-sess-1\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".to_string(),
                        Some(val) => {
                            let body = val.to_string();
                            format!(
                                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nMcp-Session-Id: mcp-sess-1\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                                body.len(),
                                body
                            )
                        }
                    };
                    let _ = stream.write_all(http_resp.as_bytes()).await;
                    let _ = stream.shutdown().await;
                });
            }
        });

        (format!("http://{addr}/mcp"), captured, task)
    }

    #[tokio::test]
    async fn mcp_http_tools_are_discovered_exposed_and_invoked_end_to_end_in_turn() {
        use seri_core::run_turn;
        use seri_extensions::McpTransportConfig;
        use seri_storage::models::CreateProjectInput;

        let (_data_dir, state) = test_state();
        let workspace = tempdir().unwrap();

        let project = state
            .db
            .create_project(CreateProjectInput {
                name: "MCP E2E".to_string(),
                roots: vec![workspace.path().to_string_lossy().to_string()],
            })
            .unwrap();
        let session = state
            .db
            .create_session(CreateSessionInput {
                project_id: project.id.clone(),
                title: Some("MCP tool turn".to_string()),
            })
            .unwrap();

        let (mcp_url, captured_mcp_rpcs, mcp_task) = spawn_mock_http_mcp_server().await;
        let http_spec = McpServerSpec {
            name: "tracker".to_string(),
            transport: McpTransportConfig::Http {
                url: mcp_url,
                headers: BTreeMap::new(),
                oauth: None,
            },
            source: "test".to_string(),
        };
        let unapproved_stdio_spec = McpServerSpec {
            name: "unapproved-local".to_string(),
            transport: McpTransportConfig::Stdio {
                command: "nonexistent-stdio-binary".to_string(),
                args: Vec::new(),
                env: BTreeMap::new(),
            },
            source: "test".to_string(),
        };

        let mcp_client = McpClient::with_oauth(&state.oauth).allow_http_loopback(true);
        let cancel = CancellationToken::new();
        let discovered = discover_turn_mcp_tools(
            &mcp_client,
            &state.db,
            &[http_spec, unapproved_stdio_spec],
            &cancel,
        )
        .await;
        assert_eq!(discovered.definitions.len(), 1);
        assert_eq!(discovered.definitions[0].name, "mcp_tracker_lookup_ticket");

        let step1_args = json!({ "ticket_id": "42" }).to_string();
        let step1_chunk = json!({
            "id": "chatcmpl-mcp-1",
            "choices": [{
                "index": 0,
                "delta": {
                    "role": "assistant",
                    "tool_calls": [{
                        "index": 0,
                        "id": "call_mcp_1",
                        "type": "function",
                        "function": {
                            "name": "mcp_tracker_lookup_ticket",
                            "arguments": step1_args,
                        }
                    }]
                },
                "finish_reason": null
            }]
        });
        let step1_finish = json!({
            "id": "chatcmpl-mcp-1",
            "choices": [{
                "index": 0,
                "delta": {},
                "finish_reason": "tool_calls"
            }],
            "usage": { "prompt_tokens": 40, "completion_tokens": 12 }
        });
        let step1_sse = format!("data: {step1_chunk}\n\ndata: {step1_finish}\n\ndata: [DONE]\n\n");
        let step2_sse = concat!(
            "data: {\"id\":\"chatcmpl-mcp-2\",\"choices\":[{\"index\":0,\"delta\":{\"role\":\"assistant\",\"content\":\"Ticket 42 is ready.\"},\"finish_reason\":\"stop\"}],\"usage\":{\"prompt_tokens\":70,\"completion_tokens\":8}}\n\n",
            "data: [DONE]\n\n"
        )
        .to_string();

        let (llm_base_url, captured_llm_reqs, llm_task) =
            spawn_scripted_openai_sse_server(vec![step1_sse, step2_sse]).await;

        let base_request = StreamRequest {
            provider_id: "local-mock".to_string(),
            model_id: "mock-model".to_string(),
            credential_kind: CredentialKind::Local,
            base_url: llm_base_url,
            api_key: None,
            extra_headers: BTreeMap::new(),
            system_prompt: Some("You are helpful.".to_string()),
            messages: Vec::new(),
            tools: Vec::new(),
            max_output_tokens: Some(1024),
            temperature: None,
            seed: None,
            reasoning_effort: None,
            capabilities: default_local_capabilities(),
            reasoning_support: ReasoningSupport::None,
            openrouter: None,
            service_tier: None,
            ollama_num_ctx: None,
            openrouter_sort: None,
            stall: StallConfig::default(),
        };
        let turn_config = TurnConfig {
            context_window: 32_768,
            max_output_tokens: Some(1024),
            ..TurnConfig::default()
        };
        let workspace_roots = vec![workspace.path().to_path_buf()];
        let effective_policy = resolve_effective_policy(&state.db, &project.id).unwrap();
        let tool_suite = Arc::new(
            ToolSuite::new(
                workspace_roots.clone(),
                effective_policy,
                (*state.interrupts).clone(),
            )
            .unwrap(),
        );
        let streamer = Arc::new(ProviderModelStreamer::new(
            state.provider_client.clone(),
            ProtocolAdapterKind::OpenAiChatCompat,
        ));
        let summarizer = Arc::new(ProviderSummaryGenerator::new(
            state.provider_client.clone(),
            ProtocolAdapterKind::OpenAiChatCompat,
            base_request.clone(),
        ));
        let subagent_registry = Arc::new(AgentRegistry::with_builtins());
        let subagent_route_resolver = Arc::new(AppSubagentRouteResolver::new(
            &state,
            session.id.clone(),
            CancellationToken::new(),
        )) as Arc<dyn SubagentRouteResolver>;

        let plan_router = AgentToolRouter {
            base: Arc::clone(&tool_suite),
            db: state.db.clone(),
            interrupts: Arc::clone(&state.interrupts),
            emit_event: Arc::new(|_| {}),
            plan_mode: true,
            skills: Vec::new(),
            rule_injector: StdMutex::new(RuleInjector::new(Vec::new()).unwrap()),
            mcp: mcp_client.clone(),
            mcp_tools: McpToolRegistry {
                definitions: discovered.definitions.clone(),
                by_qualified_name: discovered.by_qualified_name.clone(),
            },
            subagent_registry: Arc::clone(&subagent_registry),
            subagent_role_routes: RoleRouteTable::new(),
            subagent_route_resolver: Arc::clone(&subagent_route_resolver),
            subagent_parent_request: base_request.clone(),
            subagent_parent_config: turn_config.clone(),
            subagent_streamer: Arc::clone(&streamer) as Arc<dyn ModelStreamer>,
            subagent_summarizer: Arc::clone(&summarizer) as Arc<dyn SummaryGenerator>,
        };
        assert!(
            !plan_router
                .definitions()
                .iter()
                .any(|d| d.name == "mcp_tracker_lookup_ticket"),
            "MCP tools must be stripped in Plan Mode"
        );

        let router = AgentToolRouter {
            base: tool_suite,
            db: state.db.clone(),
            interrupts: Arc::clone(&state.interrupts),
            emit_event: Arc::new(|_| {}),
            plan_mode: false,
            skills: Vec::new(),
            rule_injector: StdMutex::new(RuleInjector::new(Vec::new()).unwrap()),
            mcp: mcp_client,
            mcp_tools: discovered,
            subagent_registry,
            subagent_role_routes: RoleRouteTable::new(),
            subagent_route_resolver,
            subagent_parent_request: base_request.clone(),
            subagent_parent_config: turn_config.clone(),
            subagent_streamer: Arc::clone(&streamer) as Arc<dyn ModelStreamer>,
            subagent_summarizer: Arc::clone(&summarizer) as Arc<dyn SummaryGenerator>,
        };
        assert!(router
            .definitions()
            .iter()
            .any(|d| d.name == "mcp_tracker_lookup_ticket"));

        let mut archive = ConversationArchive::from_messages(vec![ChatMessage {
            role: MessageRole::User,
            parts: vec![ContentPart::Text {
                text: "Check ticket 42".to_string(),
            }],
        }]);
        let ctx = TurnContext {
            project_id: project.id.clone(),
            session_id: session.id.clone(),
            workspace_roots,
            base_request,
            config: turn_config,
            compaction_hold: None,
        };

        let outcome = run_turn(
            ctx,
            &mut archive,
            &state.db,
            &state.turns,
            streamer.as_ref(),
            summarizer.as_ref(),
            &router,
            cancel,
            |_| {},
        )
        .await
        .unwrap();

        mcp_task.abort();
        llm_task.abort();

        assert_eq!(outcome.reason, DoneReason::NoToolCall);

        let llm_reqs = captured_llm_reqs.lock().await;
        assert_eq!(llm_reqs.len(), 2);
        let req1_tools: Vec<&str> = llm_reqs[0]["tools"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|t| t["function"]["name"].as_str())
            .collect();
        assert!(req1_tools.contains(&"mcp_tracker_lookup_ticket"));

        let req2_tool_msg = llm_reqs[1]["messages"]
            .as_array()
            .unwrap()
            .iter()
            .find(|m| m["role"] == "tool")
            .expect("expected tool result message in step 2");
        let tool_content = req2_tool_msg["content"].as_str().unwrap();
        assert!(tool_content.contains("TICKET-42: Ready"));
        assert!(!tool_content.contains("secret123"));
        assert!(!tool_content.contains("user:pw"));
        assert!(tool_content.contains("REDACTED"));

        let mcp_rpcs = captured_mcp_rpcs.lock().await;
        assert!(mcp_rpcs.iter().any(|r| r["method"] == "tools/list"));
        assert!(mcp_rpcs.iter().any(|r| {
            r["method"] == "tools/call"
                && r["params"]["name"] == "lookup_ticket"
                && r["params"]["arguments"]["ticket_id"] == "42"
        }));

        let transcript = load_session_transcript_impl(&state, &session.id).unwrap();
        assert!(transcript.messages.iter().any(|m| {
            m.parts.iter().any(
                |p| matches!(p, MessagePartView::Text { text } if text == "Ticket 42 is ready."),
            )
        }));
    }

    #[tokio::test]
    async fn glob_triggered_mdc_rule_injects_on_first_rust_read_and_not_on_second() {
        use seri_storage::models::CreateProjectInput;

        let (_data_dir, state) = test_state();
        let workspace = tempdir().unwrap();

        let rules_dir = workspace.path().join(".seri").join("rules");
        let src_dir = workspace.path().join("src");
        std::fs::create_dir_all(&rules_dir).unwrap();
        std::fs::create_dir_all(&src_dir).unwrap();
        std::fs::write(
            rules_dir.join("rust-style.mdc"),
            "---\ndescription: Rust conventions\nglobs:\n  - \"**/*.rs\"\n---\nAlways run cargo clippy with -D warnings.",
        )
        .unwrap();
        std::fs::write(src_dir.join("lib.rs"), "pub fn answer() -> u32 { 42 }\n").unwrap();
        std::fs::write(src_dir.join("util.rs"), "pub fn helper() -> u32 { 7 }\n").unwrap();

        let project = state
            .db
            .create_project(CreateProjectInput {
                name: "Rule Injection E2E".to_string(),
                roots: vec![workspace.path().to_string_lossy().to_string()],
            })
            .unwrap();
        let session = state
            .db
            .create_session(CreateSessionInput {
                project_id: project.id.clone(),
                title: Some("Glob rules turn".to_string()),
            })
            .unwrap();

        let step1_args = json!({ "path": "src/lib.rs" }).to_string();
        let step1_sse = format!(
            "data: {}\n\ndata: {}\n\ndata: [DONE]\n\n",
            json!({
                "id": "chatcmpl-rule-1",
                "choices": [{
                    "index": 0,
                    "delta": {
                        "role": "assistant",
                        "tool_calls": [{
                            "index": 0,
                            "id": "call_read_1",
                            "type": "function",
                            "function": { "name": "read_file", "arguments": step1_args }
                        }]
                    },
                    "finish_reason": null
                }]
            }),
            json!({
                "id": "chatcmpl-rule-1",
                "choices": [{ "index": 0, "delta": {}, "finish_reason": "tool_calls" }],
                "usage": { "prompt_tokens": 30, "completion_tokens": 10 }
            })
        );

        let step2_args = json!({ "path": "src/util.rs" }).to_string();
        let step2_sse = format!(
            "data: {}\n\ndata: {}\n\ndata: [DONE]\n\n",
            json!({
                "id": "chatcmpl-rule-2",
                "choices": [{
                    "index": 0,
                    "delta": {
                        "role": "assistant",
                        "tool_calls": [{
                            "index": 0,
                            "id": "call_read_2",
                            "type": "function",
                            "function": { "name": "read_file", "arguments": step2_args }
                        }]
                    },
                    "finish_reason": null
                }]
            }),
            json!({
                "id": "chatcmpl-rule-2",
                "choices": [{ "index": 0, "delta": {}, "finish_reason": "tool_calls" }],
                "usage": { "prompt_tokens": 60, "completion_tokens": 10 }
            })
        );

        let step3_sse = concat!(
            "data: {\"id\":\"chatcmpl-rule-3\",\"choices\":[{\"index\":0,\"delta\":{\"role\":\"assistant\",\"content\":\"Read both Rust files.\"},\"finish_reason\":\"stop\"}],\"usage\":{\"prompt_tokens\":90,\"completion_tokens\":8}}\n\n",
            "data: [DONE]\n\n"
        )
        .to_string();

        let (base_url, captured_requests, server_task) =
            spawn_scripted_openai_sse_server(vec![step1_sse, step2_sse, step3_sse]).await;

        let endpoint = state
            .db
            .create_local_endpoint(CreateLocalEndpointInput {
                name: "Mock Rules Model".to_string(),
                preset: LocalPreset::Custom,
                base_url,
            })
            .unwrap();

        let transcript = send_chat_message_impl(
            &state,
            SendChatInput {
                session_id: session.id.clone(),
                text: "Read src/lib.rs and src/util.rs".to_string(),
                attachment_shas: vec![],
                provider_id: endpoint.id.clone(),
                model_id: "qwen-rules".to_string(),
                credential_kind: CredentialKind::Local,
                credential_id: None,
                reasoning_effort: None,
                max_duration_secs: Some(30),
                plan_mode: false,
                context_window: None,
                speed_mode: None,
            },
            |_| {},
        )
        .await
        .unwrap();

        server_task.abort();

        let reqs = captured_requests.lock().await;
        assert_eq!(reqs.len(), 3);

        let step2_tool_msgs: Vec<&str> = reqs[1]["messages"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|m| m["role"] == "tool")
            .filter_map(|m| m["content"].as_str())
            .collect();
        assert_eq!(step2_tool_msgs.len(), 1);
        assert!(step2_tool_msgs[0].contains("pub fn answer() -> u32 { 42 }"));
        assert!(step2_tool_msgs[0].contains("<project-rules matched=\"src/lib.rs\">"));
        assert!(step2_tool_msgs[0].contains("## rust-style"));
        assert!(step2_tool_msgs[0].contains("Always run cargo clippy with -D warnings."));
        assert!(step2_tool_msgs[0].contains("</project-rules>"));

        let step3_tool_msgs: Vec<&str> = reqs[2]["messages"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|m| m["role"] == "tool")
            .filter_map(|m| m["content"].as_str())
            .collect();
        assert_eq!(step3_tool_msgs.len(), 2);
        assert!(step3_tool_msgs[1].contains("pub fn helper() -> u32 { 7 }"));
        assert!(
            !step3_tool_msgs[1].contains(RULE_MARKER_OPEN),
            "second Rust read must not re-inject the same glob rule"
        );
        assert!(!step3_tool_msgs[1].contains("Always run cargo clippy with -D warnings."));

        let tool_results: Vec<&str> = transcript
            .messages
            .iter()
            .flat_map(|m| m.parts.iter())
            .filter_map(|p| match p {
                MessagePartView::ToolResult { content, .. } => Some(content.as_str()),
                _ => None,
            })
            .collect();
        assert_eq!(tool_results.len(), 2);
        assert!(tool_results[0].contains("<project-rules matched=\"src/lib.rs\">"));
        assert!(!tool_results[1].contains(RULE_MARKER_OPEN));
    }

    struct ScriptedArchivistStreamer {
        steps: Vec<Vec<seri_providers::StreamChunk>>,
        cursor: std::sync::atomic::AtomicUsize,
    }

    impl ScriptedArchivistStreamer {
        fn new(steps: Vec<Vec<seri_providers::StreamChunk>>) -> Self {
            Self {
                steps,
                cursor: std::sync::atomic::AtomicUsize::new(0),
            }
        }
    }

    impl ModelStreamer for ScriptedArchivistStreamer {
        fn stream<'a>(
            &'a self,
            _request: StreamRequest,
            _cancel: CancellationToken,
        ) -> StreamFuture<'a> {
            let idx = self
                .cursor
                .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            let chunks = self.steps.get(idx).cloned().unwrap_or_default();
            Box::pin(async move {
                let s = futures_util::stream::iter(chunks.into_iter().map(Ok));
                Ok(Box::pin(s) as seri_core::ProviderChunkStream)
            })
        }
    }

    #[tokio::test]
    async fn archivist_triggers_on_tool_count_threshold_and_stages_pending_review_proposal() {
        use crate::extensions::{list_pending_reviews_impl, update_archivist_config_impl};
        use seri_providers::{FinishReason, StreamChunk};
        use seri_storage::models::{CreateProjectInput, ReviewProposalKind};

        let (_data_dir, state) = test_state();
        let workspace = tempdir().unwrap();

        let project = state
            .db
            .create_project(CreateProjectInput {
                name: "Archivist E2E".to_string(),
                roots: vec![workspace.path().to_string_lossy().to_string()],
            })
            .unwrap();
        let session = state
            .db
            .create_session(CreateSessionInput {
                project_id: project.id.clone(),
                title: Some("Archivist threshold test".to_string()),
            })
            .unwrap();

        update_archivist_config_impl(
            &state,
            ArchivistConfig {
                enabled: true,
                approval_required: true,
                tool_count_threshold: 2,
            },
        )
        .unwrap();

        let streamer = Arc::new(ScriptedArchivistStreamer::new(vec![
            vec![
                StreamChunk::ToolCallComplete {
                    id: "arch-call-1".to_string(),
                    name: "memory_write".to_string(),
                    arguments: json!({
                        "scope": "memory-project",
                        "action": "add",
                        "content": "Run cargo clippy with -D warnings in src-tauri before committing.",
                        "reason": "Observed workspace lint policy",
                        "durable": true
                    }),
                },
                StreamChunk::Done {
                    finish_reason: FinishReason::ToolCalls,
                },
            ],
            vec![
                StreamChunk::TextDelta("Staged 1 project memory proposal.".to_string()),
                StreamChunk::Done {
                    finish_reason: FinishReason::Stop,
                },
            ],
        ])) as Arc<dyn ModelStreamer>;

        let base_request = StreamRequest {
            provider_id: "mock".to_string(),
            model_id: "mock-archivist".to_string(),
            credential_kind: CredentialKind::Local,
            base_url: "http://127.0.0.1:0/v1".to_string(),
            api_key: None,
            extra_headers: BTreeMap::new(),
            system_prompt: None,
            messages: Vec::new(),
            tools: Vec::new(),
            max_output_tokens: Some(1024),
            temperature: None,
            seed: None,
            reasoning_effort: None,
            capabilities: default_local_capabilities(),
            reasoning_support: ReasoningSupport::None,
            openrouter: None,
            service_tier: None,
            ollama_num_ctx: None,
            openrouter_sort: None,
            stall: StallConfig::default(),
        };
        let workspace_roots = vec![workspace.path().to_path_buf()];

        let mut messages = vec![
            ChatMessage {
                role: MessageRole::User,
                parts: vec![ContentPart::Text {
                    text: "Inspect the repo and lint policy".to_string(),
                }],
            },
            ChatMessage {
                role: MessageRole::Tool,
                parts: vec![ContentPart::ToolResult {
                    tool_call_id: "c1".to_string(),
                    content: "Read AGENTS.md".to_string(),
                    is_error: false,
                }],
            },
        ];

        let skipped = maybe_run_archivist_for_turn(
            &state,
            Arc::clone(&streamer),
            base_request.clone(),
            None,
            &session.id,
            &project.id,
            &workspace_roots,
            &messages,
            Some(500),
            32_768,
            0.5,
            CancellationToken::new(),
        )
        .await
        .unwrap();
        assert!(skipped.is_none());
        assert!(list_pending_reviews_impl(&state).unwrap().is_empty());

        messages.push(ChatMessage {
            role: MessageRole::Tool,
            parts: vec![ContentPart::ToolResult {
                tool_call_id: "c2".to_string(),
                content: "Ran cargo clippy --workspace --all-targets -- -D warnings".to_string(),
                is_error: false,
            }],
        });

        let report = maybe_run_archivist_for_turn(
            &state,
            Arc::clone(&streamer),
            base_request.clone(),
            None,
            &session.id,
            &project.id,
            &workspace_roots,
            &messages,
            Some(900),
            32_768,
            0.5,
            CancellationToken::new(),
        )
        .await
        .unwrap()
        .expect("expected archivist pass to run on tool_count_threshold");

        assert_eq!(report.trigger, ArchivistTrigger::ToolCount);
        assert_eq!(report.staged.len(), 1);
        assert_eq!(report.staged[0].kind, ReviewProposalKind::Memory);
        assert_eq!(state.archivist_cursor(&session.id), messages.len());

        let pending = list_pending_reviews_impl(&state).unwrap();
        assert_eq!(pending.len(), 1);
        assert_eq!(pending[0].proposal.kind, ReviewProposalKind::Memory);
        assert!(pending[0]
            .proposal
            .proposed_content
            .contains("Run cargo clippy with -D warnings in src-tauri before committing."));

        let repeat = maybe_run_archivist_for_turn(
            &state,
            streamer,
            base_request,
            None,
            &session.id,
            &project.id,
            &workspace_roots,
            &messages,
            Some(900),
            32_768,
            0.5,
            CancellationToken::new(),
        )
        .await
        .unwrap();
        assert!(repeat.is_none());
    }

    #[test]
    fn subagent_route_resolver_resolves_configured_api_key_and_local_role_routes() {
        use crate::settings::{
            load_subagent_role_route_table, save_subagent_role_routes_impl,
            SaveSubagentRoleRoutesInput, SubagentRoleRouteEntry,
        };

        let (_dir, state) = test_state();
        let anthropic_key = SecretKey::provider_api_key("anthropic").unwrap();
        state
            .secrets
            .set(&anthropic_key, "sk-ant-test-subagent-key")
            .unwrap();

        let local_ep = state
            .db
            .create_local_endpoint(CreateLocalEndpointInput {
                name: "Local Planner".to_string(),
                preset: LocalPreset::Custom,
                base_url: "http://127.0.0.1:11434/v1".to_string(),
            })
            .unwrap();

        save_subagent_role_routes_impl(
            &state,
            SaveSubagentRoleRoutesInput {
                routes: vec![
                    SubagentRoleRouteEntry {
                        role: "explore".to_string(),
                        model_spec: "anthropic/claude-sonnet-4-5".to_string(),
                    },
                    SubagentRoleRouteEntry {
                        role: "plan".to_string(),
                        model_spec: format!("{}/qwen2.5-coder:14b", local_ep.id),
                    },
                ],
            },
        )
        .unwrap();

        let role_table = load_subagent_role_route_table(&state);
        let resolver = AppSubagentRouteResolver::new(
            &state,
            "session-routing-test".to_string(),
            CancellationToken::new(),
        );
        let parent_request = StreamRequest {
            provider_id: "openai".to_string(),
            model_id: "gpt-4.1".to_string(),
            credential_kind: CredentialKind::ApiKey,
            base_url: "https://api.openai.com/v1".to_string(),
            api_key: Some("sk-openai-parent".to_string()),
            extra_headers: BTreeMap::new(),
            system_prompt: Some("parent system".to_string()),
            messages: Vec::new(),
            tools: Vec::new(),
            max_output_tokens: Some(4096),
            temperature: None,
            seed: None,
            reasoning_effort: None,
            capabilities: default_local_capabilities(),
            reasoning_support: ReasoningSupport::None,
            openrouter: None,
            service_tier: None,
            ollama_num_ctx: None,
            openrouter_sort: None,
            stall: StallConfig::default(),
        };

        let explore_override = role_table.get("explore").unwrap();
        let resolved_explore = resolver
            .resolve("explore", explore_override, &parent_request)
            .unwrap();
        assert!(!resolved_explore.inherited);
        assert_eq!(resolved_explore.base_request.provider_id, "anthropic");
        assert_eq!(resolved_explore.base_request.model_id, "claude-sonnet-4-5");
        assert_eq!(
            resolved_explore.base_request.credential_kind,
            CredentialKind::ApiKey
        );
        assert_eq!(
            resolved_explore.base_request.api_key.as_deref(),
            Some("sk-ant-test-subagent-key")
        );

        let plan_override = role_table.get("plan").unwrap();
        let resolved_plan = resolver
            .resolve("plan", plan_override, &parent_request)
            .unwrap();
        assert!(!resolved_plan.inherited);
        assert_eq!(resolved_plan.base_request.provider_id, local_ep.id);
        assert_eq!(resolved_plan.base_request.model_id, "qwen2.5-coder:14b");
        assert_eq!(
            resolved_plan.base_request.credential_kind,
            CredentialKind::Local
        );
        assert_eq!(
            resolved_plan.base_request.base_url,
            "http://127.0.0.1:11434/v1"
        );

        let unconfigured = RoleRouteOverride {
            provider_id: Some("groq".to_string()),
            model_id: Some("llama-3.3-70b-versatile".to_string()),
            effort: None,
        };
        assert!(resolver
            .resolve("explore", &unconfigured, &parent_request)
            .is_err());
    }

    #[tokio::test]
    async fn resolve_turn_target_routes_by_explicit_credential_id_and_never_falls_back() {
        let (_dir, state) = test_state();
        let cancel = CancellationToken::new();

        let api_personal = crate::credentials::add_api_key_account_impl(
            &state,
            "openai",
            Some("OpenAI Personal"),
            "sk-openai-personal-111111111111",
            true,
        )
        .await
        .unwrap()
        .account
        .unwrap();
        let api_prod = crate::credentials::add_api_key_account_impl(
            &state,
            "openai",
            Some("OpenAI Prod"),
            "sk-openai-prod-222222222222",
            true,
        )
        .await
        .unwrap()
        .account
        .unwrap();

        let sub_1_id = uuid::Uuid::new_v4().to_string();
        let sub_1_secret = format!("openai.{sub_1_id}");
        state
            .oauth
            .save_grant_for_slot(
                &sub_1_secret,
                &seri_providers::OAuthGrant {
                    access_token: "chatgpt-sub-token-1".to_string(),
                    refresh_token: Some("rt-1".to_string()),
                    obtained_at_ms: 1_700_000_000_000,
                    expires_at_ms: Some(4_102_444_800_000),
                    scope: None,
                    account_id: Some("acct_sub_1".to_string()),
                    plan_type: Some("plus".to_string()),
                },
            )
            .unwrap();
        let sub_1 = state
            .db
            .create_credential_account(seri_storage::models::CreateCredentialAccountInput {
                id: Some(sub_1_id),
                kind: seri_storage::models::CredentialAccountKind::OauthSub,
                provider_id: "openai".to_string(),
                label: "ChatGPT Personal".to_string(),
                secret_id: sub_1_secret,
                masked_hint: Some("acct_sub_1".to_string()),
                is_default: false,
            })
            .unwrap();

        let sub_2_id = uuid::Uuid::new_v4().to_string();
        let sub_2_secret = format!("openai.{sub_2_id}");
        state
            .oauth
            .save_grant_for_slot(
                &sub_2_secret,
                &seri_providers::OAuthGrant {
                    access_token: "chatgpt-sub-token-2".to_string(),
                    refresh_token: Some("rt-2".to_string()),
                    obtained_at_ms: 1_700_000_000_000,
                    expires_at_ms: Some(4_102_444_800_000),
                    scope: None,
                    account_id: Some("acct_sub_2".to_string()),
                    plan_type: Some("pro".to_string()),
                },
            )
            .unwrap();
        let sub_2 = state
            .db
            .create_credential_account(seri_storage::models::CreateCredentialAccountInput {
                id: Some(sub_2_id),
                kind: seri_storage::models::CredentialAccountKind::OauthSub,
                provider_id: "openai".to_string(),
                label: "ChatGPT Work".to_string(),
                secret_id: sub_2_secret.clone(),
                masked_hint: Some("acct_sub_2".to_string()),
                is_default: false,
            })
            .unwrap();

        let default_exec = TurnExecutionOptions::default();
        let target_api_prod = resolve_turn_target(
            &state,
            "sess-1",
            "openai",
            "gpt-4.1",
            CredentialKind::ApiKey,
            Some(&api_prod.id),
            &default_exec,
            &cancel,
        )
        .await
        .unwrap();
        assert_eq!(
            target_api_prod.api_key.as_deref(),
            Some("sk-openai-prod-222222222222")
        );
        assert_eq!(
            target_api_prod.credential_id.as_deref(),
            Some(api_prod.id.as_str())
        );
        assert_eq!(
            target_api_prod.account_label.as_deref(),
            Some("OpenAI Prod")
        );

        let target_api_default = resolve_turn_target(
            &state,
            "sess-1",
            "openai",
            "gpt-4.1",
            CredentialKind::ApiKey,
            None,
            &default_exec,
            &cancel,
        )
        .await
        .unwrap();
        assert_eq!(
            target_api_default.api_key.as_deref(),
            Some("sk-openai-personal-111111111111")
        );
        assert_eq!(
            target_api_default.credential_id.as_deref(),
            Some(api_personal.id.as_str())
        );

        let target_sub_2 = resolve_turn_target(
            &state,
            "sess-1",
            "openai",
            "gpt-5.3-codex",
            CredentialKind::Subscription,
            Some(&sub_2.id),
            &default_exec,
            &cancel,
        )
        .await
        .unwrap();
        assert_eq!(target_sub_2.api_key.as_deref(), Some("chatgpt-sub-token-2"));
        assert_eq!(
            target_sub_2
                .extra_headers
                .get("ChatGPT-Account-Id")
                .map(String::as_str),
            Some("acct_sub_2")
        );
        assert_eq!(target_sub_2.account_label.as_deref(), Some("ChatGPT Work"));

        let target_sub_default = resolve_turn_target(
            &state,
            "sess-1",
            "openai",
            "gpt-5.3-codex",
            CredentialKind::Subscription,
            None,
            &default_exec,
            &cancel,
        )
        .await
        .unwrap();
        assert_eq!(
            target_sub_default.api_key.as_deref(),
            Some("chatgpt-sub-token-1")
        );
        assert_eq!(
            target_sub_default.credential_id.as_deref(),
            Some(sub_1.id.as_str())
        );

        let kind_mismatch = resolve_turn_target(
            &state,
            "sess-1",
            "openai",
            "gpt-5.3-codex",
            CredentialKind::Subscription,
            Some(&api_prod.id),
            &default_exec,
            &cancel,
        )
        .await
        .err()
        .unwrap();
        assert!(kind_mismatch.contains("not a consumer subscription account"));

        state.oauth.disconnect_for_slot(&sub_2_secret).unwrap();
        let disconnected_err = resolve_turn_target(
            &state,
            "sess-1",
            "openai",
            "gpt-5.3-codex",
            CredentialKind::Subscription,
            Some(&sub_2.id),
            &default_exec,
            &cancel,
        )
        .await
        .err()
        .unwrap();
        assert!(disconnected_err.contains("not connected"));

        crate::credentials::add_api_key_account_impl(
            &state,
            "xai",
            Some("xAI API"),
            "xai-api-key-999999999999",
            true,
        )
        .await
        .unwrap();
        let no_grok_sub = resolve_turn_target(
            &state,
            "sess-1",
            "xai",
            "grok-4",
            CredentialKind::Subscription,
            None,
            &default_exec,
            &cancel,
        )
        .await
        .err()
        .unwrap();
        assert!(no_grok_sub.contains("No active consumer subscription"));
    }

    #[tokio::test]
    async fn send_chat_input_propagates_context_window_and_speed_mode_into_turn_execution() {
        let (_dir, state) = test_state();
        let cancel = CancellationToken::new();

        // 1. Codex Subscription with cached 1.1M model: verify 256k context_window + Fast service_tier on wire.
        let codex_sse = concat!(
            "data: {\"type\":\"response.output_text.delta\",\"delta\":\"Fast reply.\"}\n\n",
            "data: {\"type\":\"response.completed\",\"response\":{\"usage\":{\"input_tokens\":30,\"output_tokens\":5}}}\n\n"
        )
        .to_string();
        let (codex_base_url, codex_captured, codex_server) =
            spawn_mock_openai_sse_server(codex_sse).await;

        state
            .oauth
            .save_grant_for_slot(
                CODEX_PROVIDER_ID,
                &seri_providers::OAuthGrant {
                    access_token: "codex-access-tok".to_string(),
                    refresh_token: Some("codex-rt".to_string()),
                    obtained_at_ms: 1_700_000_000_000,
                    expires_at_ms: Some(4_102_444_800_000),
                    scope: None,
                    account_id: Some("acct_codex_fast".to_string()),
                    plan_type: Some("pro".to_string()),
                },
            )
            .unwrap();
        crate::commands::update_codex_oauth_config_impl(
            &state,
            seri_providers::CodexOAuthConfig {
                backend_base_url: codex_base_url,
                ..seri_providers::CodexOAuthConfig::default()
            },
        )
        .unwrap();
        let cached_codex = serde_json::to_value(vec![CatalogModel {
            provider_id: CODEX_PROVIDER_ID.to_string(),
            model_id: "gpt-5.6-luna".to_string(),
            display_name: "GPT-5.6 Luna".to_string(),
            credential_kind: CredentialKind::Subscription,
            context_window: 1_100_000,
            max_output_tokens: 32_768,
            supports_tool_calling: true,
            supports_vision: true,
            reasoning: ReasoningSupport::None,
            pricing: None,
            context_tiers: Vec::new(),
            speed_tiers: Vec::new(),
        }])
        .unwrap();
        state
            .db
            .set_setting(crate::commands::CODEX_SUB_CATALOG_CACHE_KEY, &cached_codex)
            .unwrap();

        let requested = TurnExecutionOptions {
            context_window: Some(256_000),
            speed_mode: SpeedMode::Fast,
        };
        let resolved_target = resolve_turn_target(
            &state,
            "sess-exec",
            CODEX_PROVIDER_ID,
            "gpt-5.6-luna",
            CredentialKind::Subscription,
            None,
            &requested,
            &cancel,
        )
        .await
        .unwrap();
        assert_eq!(resolved_target.context_window, 256_000);
        assert_eq!(resolved_target.model_id, "gpt-5.6-luna");
        assert_eq!(resolved_target.service_tier.as_deref(), Some("priority"));

        let session = state
            .db
            .create_session(CreateSessionInput {
                project_id: GENERAL_PROJECT_ID.to_string(),
                title: Some("Exec options turn".to_string()),
            })
            .unwrap();
        send_chat_message_impl(
            &state,
            SendChatInput {
                session_id: session.id.clone(),
                text: "Say hi fast".to_string(),
                attachment_shas: vec![],
                provider_id: CODEX_PROVIDER_ID.to_string(),
                model_id: "gpt-5.6-luna".to_string(),
                credential_kind: CredentialKind::Subscription,
                credential_id: None,
                reasoning_effort: None,
                max_duration_secs: Some(30),
                plan_mode: false,
                context_window: Some(256_000),
                speed_mode: Some(SpeedMode::Fast),
            },
            |_| {},
        )
        .await
        .unwrap();
        codex_server.abort();

        let codex_reqs = codex_captured.lock().await;
        assert_eq!(codex_reqs.len(), 1);
        assert_eq!(codex_reqs[0]["model"], json!("gpt-5.6-luna"));
        assert_eq!(codex_reqs[0]["service_tier"], json!("priority"));

        // 2. Grok Subscription paired -fast variant updates effective model_id AND x-grok-model-override.
        state
            .oauth
            .save_grant_for_slot(
                GROK_PROVIDER_ID,
                &seri_providers::OAuthGrant {
                    access_token: "grok-access-tok".to_string(),
                    refresh_token: Some("grok-rt".to_string()),
                    obtained_at_ms: 1_700_000_000_000,
                    expires_at_ms: Some(4_102_444_800_000),
                    scope: None,
                    account_id: Some("acct_grok_fast".to_string()),
                    plan_type: Some("supergrok".to_string()),
                },
            )
            .unwrap();
        let cached_grok = serde_json::to_value(vec![
            CatalogModel {
                provider_id: GROK_PROVIDER_ID.to_string(),
                model_id: "grok-4.7".to_string(),
                display_name: "Grok 4.7".to_string(),
                credential_kind: CredentialKind::Subscription,
                context_window: 500_000,
                max_output_tokens: 32_768,
                supports_tool_calling: true,
                supports_vision: true,
                reasoning: ReasoningSupport::Toggle,
                pricing: None,
                context_tiers: Vec::new(),
                speed_tiers: Vec::new(),
            },
            CatalogModel {
                provider_id: GROK_PROVIDER_ID.to_string(),
                model_id: "grok-4.7-fast".to_string(),
                display_name: "Grok 4.7 Fast".to_string(),
                credential_kind: CredentialKind::Subscription,
                context_window: 500_000,
                max_output_tokens: 32_768,
                supports_tool_calling: true,
                supports_vision: true,
                reasoning: ReasoningSupport::Toggle,
                pricing: None,
                context_tiers: Vec::new(),
                speed_tiers: Vec::new(),
            },
        ])
        .unwrap();
        state
            .db
            .set_setting(crate::commands::GROK_SUB_CATALOG_CACHE_KEY, &cached_grok)
            .unwrap();

        let grok_target = resolve_turn_target(
            &state,
            "sess-grok",
            GROK_PROVIDER_ID,
            "grok-4.7",
            CredentialKind::Subscription,
            None,
            &requested,
            &cancel,
        )
        .await
        .unwrap();
        assert_eq!(grok_target.context_window, 256_000);
        assert_eq!(grok_target.model_id, "grok-4.7-fast");
        assert_eq!(
            grok_target
                .extra_headers
                .get("x-grok-model-override")
                .map(String::as_str),
            Some("grok-4.7-fast")
        );

        // 3. Anthropic Claude 4 Sonnet 1M tier adds anthropic-beta header cleanly.
        crate::credentials::add_api_key_account_impl(
            &state,
            "anthropic",
            Some("Anthropic"),
            "sk-ant-test-1234567890",
            true,
        )
        .await
        .unwrap();
        let anthropic_target = resolve_turn_target(
            &state,
            "sess-ant",
            "anthropic",
            "claude-sonnet-4-5",
            CredentialKind::ApiKey,
            None,
            &TurnExecutionOptions {
                context_window: Some(1_000_000),
                speed_mode: SpeedMode::Fast,
            },
            &cancel,
        )
        .await
        .unwrap();
        assert_eq!(anthropic_target.context_window, 1_000_000);
        assert_eq!(
            anthropic_target
                .extra_headers
                .get("anthropic-beta")
                .map(String::as_str),
            Some(seri_providers::ANTHROPIC_1M_BETA_HEADER)
        );
        assert_eq!(anthropic_target.service_tier, None);

        // 4. Ollama local model sends options.num_ctx for selected tier and ignores unsupported Fast mode.
        let ollama_sse = concat!(
            "data: {\"id\":\"chatcmpl-ollama\",\"choices\":[{\"index\":0,\"delta\":{\"role\":\"assistant\",\"content\":\"Local ok.\"},\"finish_reason\":\"stop\"}],\"usage\":{\"prompt_tokens\":10,\"completion_tokens\":2}}\n\n",
            "data: [DONE]\n\n"
        )
        .to_string();
        let (ollama_base_url, ollama_captured, ollama_server) =
            spawn_mock_openai_sse_server(ollama_sse).await;
        let ollama_ep = state
            .db
            .create_local_endpoint(CreateLocalEndpointInput {
                name: "Mock Ollama".to_string(),
                preset: LocalPreset::Ollama,
                base_url: ollama_base_url,
            })
            .unwrap();
        state
            .db
            .upsert_local_model_override(UpsertLocalModelOverrideInput {
                endpoint_id: ollama_ep.id.clone(),
                model_id: "qwen3:32b".to_string(),
                context_window: Some(65_536),
                max_output_tokens: Some(8_192),
                supports_tool_calling: Some(true),
                supports_vision: Some(false),
                reasoning_wire_format: None,
            })
            .unwrap();
        let local_session = state
            .db
            .create_session(CreateSessionInput {
                project_id: GENERAL_PROJECT_ID.to_string(),
                title: Some("Ollama ctx turn".to_string()),
            })
            .unwrap();
        send_chat_message_impl(
            &state,
            SendChatInput {
                session_id: local_session.id,
                text: "Hello local".to_string(),
                attachment_shas: vec![],
                provider_id: ollama_ep.id,
                model_id: "qwen3:32b".to_string(),
                credential_kind: CredentialKind::Local,
                credential_id: None,
                reasoning_effort: None,
                max_duration_secs: Some(30),
                plan_mode: false,
                context_window: Some(16_384),
                speed_mode: Some(SpeedMode::Fast),
            },
            |_| {},
        )
        .await
        .unwrap();
        ollama_server.abort();

        let ollama_reqs = ollama_captured.lock().await;
        assert_eq!(ollama_reqs.len(), 1);
        assert_eq!(ollama_reqs[0]["options"], json!({ "num_ctx": 16_384 }));
        assert!(ollama_reqs[0].get("service_tier").is_none());
    }

    #[test]
    fn undo_to_message_rewinds_transcript_and_restores_prompt_text() {
        let dir = tempfile::tempdir().unwrap();
        let state = AppState::init(dir.path().to_path_buf()).unwrap();
        let session = state
            .db
            .create_session(CreateSessionInput {
                project_id: GENERAL_PROJECT_ID.to_string(),
                title: Some("Undo rewind test".to_string()),
            })
            .unwrap();

        let now = 1_760_000_000_000i64;
        let messages = vec![
            StoredMessage {
                seq: 1,
                role: "user".to_string(),
                json: json!({
                    "role": "user",
                    "parts": [{ "type": "text", "text": "First prompt" }]
                }),
                search_text: "First prompt".to_string(),
                created_at_ms: now,
            },
            StoredMessage {
                seq: 2,
                role: "assistant".to_string(),
                json: json!({
                    "role": "assistant",
                    "parts": [{ "type": "text", "text": "First reply" }]
                }),
                search_text: "First reply".to_string(),
                created_at_ms: now + 100,
            },
            StoredMessage {
                seq: 3,
                role: "user".to_string(),
                json: json!({
                    "role": "user",
                    "parts": [{ "type": "text", "text": "Second prompt to undo" }]
                }),
                search_text: "Second prompt to undo".to_string(),
                created_at_ms: now + 200,
            },
            StoredMessage {
                seq: 4,
                role: "assistant".to_string(),
                json: json!({
                    "role": "assistant",
                    "parts": [{ "type": "text", "text": "Second reply" }]
                }),
                search_text: "Second reply".to_string(),
                created_at_ms: now + 300,
            },
        ];
        state
            .db
            .replace_session_messages(&session.id, &messages, &HashSet::new())
            .unwrap();

        let (restored_prompt, file_restore) = undo_to_message_with_store(
            &state.db,
            &state.checkpoints,
            &state.eol_cache,
            &state.trajectories,
            &session.id,
            3,
        )
        .unwrap();

        assert_eq!(restored_prompt, "Second prompt to undo");
        assert!(file_restore.is_none());

        let traj_events = state.db.list_trajectory_events(&session.id).unwrap();
        assert_eq!(traj_events.len(), 1);
        assert_eq!(traj_events[0].kind, "checkpoint");
        assert!(traj_events[0].payload_json.contains("undo-to-message"));

        let transcript = load_session_transcript_impl(&state, &session.id).unwrap();
        assert_eq!(transcript.messages.len(), 2);
        assert_eq!(transcript.messages[0].seq, 1);
        assert_eq!(transcript.messages[1].seq, 2);

        // Non-user message must be rejected.
        let err = undo_to_message_with_store(
            &state.db,
            &state.checkpoints,
            &state.eol_cache,
            &state.trajectories,
            &session.id,
            2,
        )
        .unwrap_err();
        assert!(err.contains("user messages"));
    }

    #[test]
    fn sanitize_generated_title_strips_quotes_prefixes_and_caps_cleanly() {
        assert_eq!(sanitize_generated_title("   \n  "), None);
        assert_eq!(
            sanitize_generated_title("Title: \"Refactor auth flow.\"\nExtra line").as_deref(),
            Some("Refactor auth flow")
        );
        assert_eq!(
            sanitize_generated_title("Título: Análisis del proyecto ml-kb.").as_deref(),
            Some("Análisis del proyecto ml-kb")
        );
        let long =
            "Debugging PostgreSQL connection pooling timeout errors under heavy concurrent load";
        let capped = sanitize_generated_title(long).unwrap();
        assert!(capped.chars().count() <= AUTO_TITLE_MAX_CHARS);
        assert!(!capped.ends_with(' '));
    }

    #[tokio::test]
    async fn generate_session_title_updates_db_and_respects_manual_rename() {
        let (_dir, state) = test_state();
        let sse = concat!(
            "data: {\"id\":\"chatcmpl-title\",\"choices\":[{\"index\":0,\"delta\":{\"role\":\"assistant\",\"content\":\"\\\"Análisis del proyecto ml-kb.\\\"\"},\"finish_reason\":\"stop\"}]}\n\n",
            "data: [DONE]\n\n"
        )
        .to_string();
        let (base_url, _captured, server_task) = spawn_mock_openai_sse_server(sse).await;

        let endpoint = state
            .db
            .create_local_endpoint(CreateLocalEndpointInput {
                name: "Mock Local Title".to_string(),
                preset: LocalPreset::Custom,
                base_url,
            })
            .unwrap();

        let session = state
            .db
            .create_session(CreateSessionInput {
                project_id: GENERAL_PROJECT_ID.to_string(),
                title: Some("Analiza el proyecto ml-kb".to_string()),
            })
            .unwrap();

        let now = now_ms();
        state
            .db
            .replace_session_messages(
                &session.id,
                &[
                    StoredMessage {
                        seq: 1,
                        role: "user".to_string(),
                        json: json!({
                            "role": "user",
                            "parts": [{ "type": "text", "text": "analiza el proyecto C:\\ml-kb y decime de que se trata" }]
                        }),
                        search_text: "analiza el proyecto".to_string(),
                        created_at_ms: now,
                    },
                    StoredMessage {
                        seq: 2,
                        role: "assistant".to_string(),
                        json: json!({
                            "role": "assistant",
                            "parts": [{ "type": "text", "text": "Es una base de conocimiento interactiva de ML." }]
                        }),
                        search_text: "base de conocimiento".to_string(),
                        created_at_ms: now + 50,
                    },
                ],
                &HashSet::new(),
            )
            .unwrap();

        let updated = generate_session_title_impl(
            &state,
            GenerateSessionTitleInput {
                session_id: session.id.clone(),
                provider_id: endpoint.id.clone(),
                model_id: "qwen2.5".to_string(),
                credential_kind: CredentialKind::Local,
                credential_id: None,
                expected_current_title: Some("Analiza el proyecto ml-kb".to_string()),
            },
        )
        .await
        .unwrap();
        assert_eq!(updated.title, "Análisis del proyecto ml-kb");

        // If the user manually renamed the title, expected_current_title mismatch prevents overwrite.
        let skipped = generate_session_title_impl(
            &state,
            GenerateSessionTitleInput {
                session_id: session.id.clone(),
                provider_id: endpoint.id.clone(),
                model_id: "qwen2.5".to_string(),
                credential_kind: CredentialKind::Local,
                credential_id: None,
                expected_current_title: Some("Stale initial title".to_string()),
            },
        )
        .await
        .unwrap();
        assert_eq!(skipped.title, "Análisis del proyecto ml-kb");

        server_task.abort();
    }
}
