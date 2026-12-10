use std::collections::HashSet;

use serde::{Deserialize, Serialize};
use seri_core::{ConversationArchive, TrajectoryRecorder};
use seri_storage::models::{
    CheckpointKind, CheckpointRecord, RestoreOutcome, RestorePlan, StoredMessage,
};
use seri_storage::Database;

use crate::state::AppState;

use super::{stored_message_to_view, MessagePartView, SessionTranscriptView};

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
