use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex as StdMutex};

use seri_core::{ModelStreamer, TrajectoryRecorder};
use seri_extensions::{
    run_archivist_pass, should_trigger_archivist, ArchivistConfig, ArchivistModelContext,
    ArchivistRunReport, ArchivistTrigger, ExtensionError, MemoryStore, ReviewInbox,
};
use seri_providers::{
    classify_model_tier_with_metadata, ChatMessage, ContentPart, ModelPricing, ReasoningSupport,
    StreamRequest,
};
use tokio_util::sync::CancellationToken;

use crate::extensions::get_archivist_config_impl;
use crate::state::{AppState, ArchivistSessionState};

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

struct ArchivistJob {
    db: seri_storage::Database,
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
            self.db.clone(),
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
        let tier = classify_model_tier_with_metadata(
            &self.model_ctx.base_request.provider_id,
            &self.model_ctx.base_request.model_id,
            self.model_ctx.base_request.credential_kind,
            self.model_ctx.pricing.as_ref(),
            !matches!(
                self.model_ctx.base_request.reasoning_support,
                ReasoningSupport::None
            ),
            Some(&self.model_ctx.base_request.reasoning_support),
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
        db: state.db.clone(),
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
