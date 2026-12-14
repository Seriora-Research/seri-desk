use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex as StdMutex};

use seri_core::{ModelStreamer, ProviderModelStreamer, TrajectoryRecorder};
use seri_extensions::{
    run_archivist_pass, should_trigger_archivist, ArchivistConfig, ArchivistModelContext,
    ArchivistRunReport, ArchivistTrigger, ExtensionError, MemoryStore, ReviewInbox,
};
use seri_providers::{
    classify_model_tier_with_metadata, ChatMessage, ContentPart, ModelPricing, ModelTier,
    ReasoningSupport, StallConfig, StreamRequest, TurnExecutionOptions,
};
use tokio_util::sync::CancellationToken;

use crate::chat::routing::resolve_turn_target;
use crate::extensions::{get_archivist_config_impl, record_memory_auto_writes_impl};
use crate::state::{AppState, ArchivistSessionState, MemoryUpdatedPayload, MEMORY_UPDATED_EVENT};

struct ArchivistSessionGuard {
    db: seri_storage::Database,
    sessions: Arc<StdMutex<HashMap<String, ArchivistSessionState>>>,
    session_id: String,
    cursor: usize,
    finished: bool,
}

impl ArchivistSessionGuard {
    fn begin(
        db: seri_storage::Database,
        sessions: Arc<StdMutex<HashMap<String, ArchivistSessionState>>>,
        session_id: String,
    ) -> Option<Self> {
        let persisted_cursor = db.get_archivist_cursor(&session_id).unwrap_or(0);
        let cursor = {
            let mut map = sessions.lock().ok()?;
            let entry = map.entry(session_id.clone()).or_default();
            if entry.in_flight {
                return None;
            }
            entry.cursor = entry.cursor.max(persisted_cursor);
            entry.in_flight = true;
            entry.cursor
        };
        Some(Self {
            db,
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
        let resolved = if let Ok(mut map) = self.sessions.lock() {
            let entry = map.entry(self.session_id.clone()).or_default();
            entry.cursor = entry.cursor.max(next_cursor);
            entry.in_flight = false;
            entry.cursor
        } else {
            next_cursor
        };
        let _ = self.db.set_archivist_cursor(&self.session_id, resolved);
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

fn classify_request_tier(request: &StreamRequest, pricing: Option<&ModelPricing>) -> ModelTier {
    classify_model_tier_with_metadata(
        &request.provider_id,
        &request.model_id,
        request.credential_kind,
        pricing,
        !matches!(request.reasoning_support, ReasoningSupport::None),
        Some(&request.reasoning_support),
    )
}

pub(super) struct InheritedArchivistTarget {
    pub streamer: Arc<dyn ModelStreamer>,
    pub base_request: StreamRequest,
    pub pricing: Option<ModelPricing>,
}

struct ResolvedArchivistTarget {
    streamer: Arc<dyn ModelStreamer>,
    base_request: StreamRequest,
    pricing: Option<ModelPricing>,
    tier: ModelTier,
    curator_label: String,
}

async fn resolve_archivist_execution_target(
    state: &AppState,
    config: &ArchivistConfig,
    session_id: &str,
    inherited: Option<InheritedArchivistTarget>,
    cancel: &CancellationToken,
) -> Option<ResolvedArchivistTarget> {
    if let Some(ref curator) = config.curator_model {
        if crate::mode_runner::is_acp_provider_id(&curator.provider_id) {
            return None;
        }
        match resolve_turn_target(
            state,
            &format!("archivist-{session_id}"),
            &curator.provider_id,
            &curator.model_id,
            curator.credential_kind,
            curator.credential_id.as_deref(),
            &TurnExecutionOptions::default(),
            cancel,
        )
        .await
        {
            Ok(target) => {
                let base_request = StreamRequest {
                    provider_id: target.provider_id.clone(),
                    model_id: target.model_id.clone(),
                    credential_kind: target.credential_kind,
                    base_url: target.base_url.clone(),
                    api_key: target.api_key.clone(),
                    extra_headers: target.extra_headers.clone(),
                    system_prompt: None,
                    messages: Vec::new(),
                    tools: Vec::new(),
                    max_output_tokens: Some(
                        target.max_output_tokens.map_or(2_048, |n| n.min(4_096)),
                    ),
                    temperature: Some(0.1),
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
                let streamer: Arc<dyn ModelStreamer> = Arc::new(ProviderModelStreamer::new(
                    state.provider_client.clone(),
                    target.adapter,
                ));
                let curator_label = if curator.label.trim().is_empty() {
                    target.model_display_name
                } else {
                    curator.label.clone()
                };
                return Some(ResolvedArchivistTarget {
                    streamer,
                    base_request,
                    pricing: target.pricing,
                    tier: target.model_tier,
                    curator_label,
                });
            }
            Err(err) => {
                eprintln!(
                    "[seri-archivist] failed to resolve dedicated curator model '{}' for session '{session_id}': {err}",
                    curator.model_id
                );
                return None;
            }
        }
    }

    let inh = inherited?;
    let tier = classify_request_tier(&inh.base_request, inh.pricing.as_ref());
    if tier == ModelTier::LocalSmall && config.skip_on_local_small {
        return None;
    }
    let curator_label = inh.base_request.model_id.clone();
    Some(ResolvedArchivistTarget {
        streamer: inh.streamer,
        base_request: inh.base_request,
        pricing: inh.pricing,
        tier,
        curator_label,
    })
}

struct ArchivistJob {
    state: AppState,
    streamer: Arc<dyn ModelStreamer>,
    curator_label: String,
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
            self.state.db.clone(),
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
        self.trajectories.record_archivist(
            &self.model_ctx.session_id,
            project_id,
            &self.model_ctx.base_request.provider_id,
            &self.model_ctx.base_request.model_id,
            self.model_ctx.curator_tier,
            self.model_ctx.base_request.credential_kind,
            &report.usage,
            &report.cost,
            report.staged.len() + report.applied_direct.len(),
        );
        self.trajectories.flush().await;
        if !report.direct_memory_writes.is_empty() {
            let _ = record_memory_auto_writes_impl(
                &self.state,
                &self.curator_label,
                &report.direct_memory_writes,
            );
        }
        if !report.direct_memory_writes.is_empty() || !report.staged.is_empty() {
            self.state.emit_ui_event(
                MEMORY_UPDATED_EVENT,
                &MemoryUpdatedPayload {
                    project_id: self.model_ctx.project_id.clone(),
                    auto_saved_count: u32::try_from(report.direct_memory_writes.len())
                        .unwrap_or(u32::MAX),
                    staged_count: u32::try_from(report.staged.len()).unwrap_or(u32::MAX),
                    curator_model: self.curator_label.clone(),
                    summary: report.summary.clone(),
                },
            );
        }
        guard.finish(report.next_cursor);
        Ok(Some(report))
    }
}

#[allow(clippy::too_many_arguments)]
fn build_archivist_job(
    state: &AppState,
    resolved: ResolvedArchivistTarget,
    session_id: &str,
    project_id: &str,
    workspace_roots: &[PathBuf],
    messages: Vec<ChatMessage>,
    trigger: ArchivistTrigger,
    config: ArchivistConfig,
    cancel: CancellationToken,
) -> ArchivistJob {
    let mut model_ctx = ArchivistModelContext::new(
        resolved.base_request,
        session_id,
        Some(project_id.to_string()),
        config,
        trigger,
    );
    model_ctx.curator_tier = resolved.tier;
    model_ctx.pricing = resolved.pricing;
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
        state: state.clone(),
        streamer: resolved.streamer,
        curator_label: resolved.curator_label,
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

#[allow(clippy::too_many_arguments)]
fn spawn_resolved_archivist(
    state: AppState,
    config: ArchivistConfig,
    inherited: Option<InheritedArchivistTarget>,
    session_id: String,
    project_id: String,
    workspace_roots: Vec<PathBuf>,
    messages: Vec<ChatMessage>,
    trigger: ArchivistTrigger,
) {
    let cancel = state.scheduler_cancel.child_token();
    tokio::spawn(async move {
        let Some(resolved) =
            resolve_archivist_execution_target(&state, &config, &session_id, inherited, &cancel)
                .await
        else {
            return;
        };
        let job = build_archivist_job(
            &state,
            resolved,
            &session_id,
            &project_id,
            &workspace_roots,
            messages,
            trigger,
            config,
            cancel,
        );
        if let Err(err) = job.run().await {
            eprintln!("[seri-archivist] background pass failed for session '{session_id}': {err}");
        }
    });
}

#[allow(clippy::too_many_arguments)]
pub(super) fn maybe_spawn_archivist_for_turn(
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
    spawn_resolved_archivist(
        state.clone(),
        config,
        Some(InheritedArchivistTarget {
            streamer,
            base_request,
            pricing,
        }),
        session_id.to_string(),
        project_id.to_string(),
        workspace_roots.to_vec(),
        messages.to_vec(),
        trigger,
    );
}

#[allow(clippy::too_many_arguments)]
pub(super) fn maybe_spawn_archivist_for_compaction(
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
    spawn_resolved_archivist(
        state.clone(),
        config,
        Some(InheritedArchivistTarget {
            streamer,
            base_request,
            pricing,
        }),
        session_id.to_string(),
        project_id.to_string(),
        workspace_roots.to_vec(),
        messages,
        ArchivistTrigger::NearCompaction,
    );
}

/// Triggers the background Archivist for non-HTTP or multi-turn autonomous sessions
/// (Google Antigravity ACP turns, `/persistent` completions, and `/swarm` completions).
/// Requires a configured dedicated `curator_model` so we never silently fall back to
/// an unauthorized provider or API key.
pub(crate) fn maybe_spawn_archivist_for_session_completion(
    state: &AppState,
    session_id: &str,
    project_id: &str,
    workspace_roots: &[PathBuf],
    messages: Vec<ChatMessage>,
    enforce_tool_threshold: bool,
) {
    let Ok(config) = get_archivist_config_impl(state) else {
        return;
    };
    if !config.enabled || messages.is_empty() || config.curator_model.is_none() {
        return;
    }
    if enforce_tool_threshold {
        let cursor = state.archivist_cursor(session_id);
        let tool_calls_since_run = count_tool_calls_since(&messages, cursor);
        if should_trigger_archivist(&config, tool_calls_since_run, None, 0, 1.0).is_none() {
            return;
        }
    }
    spawn_resolved_archivist(
        state.clone(),
        config,
        None,
        session_id.to_string(),
        project_id.to_string(),
        workspace_roots.to_vec(),
        messages,
        ArchivistTrigger::SessionComplete,
    );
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
    let Some(resolved) = resolve_archivist_execution_target(
        state,
        &config,
        session_id,
        Some(InheritedArchivistTarget {
            streamer,
            base_request,
            pricing,
        }),
        &cancel,
    )
    .await
    else {
        return Ok(None);
    };
    let job = build_archivist_job(
        state,
        resolved,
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
