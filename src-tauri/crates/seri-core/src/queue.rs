use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, RwLock};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use specta_typescript::Number;
use tokio::sync::Notify;
use uuid::Uuid;

use crate::error::CoreError;
use crate::todo::{TodoItem, TodoStatus};

pub const MAX_QUEUED_MESSAGES_PER_SESSION: usize = 32;
const MAX_ORIGINAL_TASK_SUMMARY_CHARS: usize = 600;

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| i64::try_from(d.as_millis()).unwrap_or(i64::MAX))
        .unwrap_or(0)
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct QueuedAttachment {
    pub sha256: String,
    pub mime: String,
    pub url: String,
    pub bytes: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "kebab-case")]
pub enum QueuedMessageStatus {
    Queued,
    SendingEarly,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct QueuedMessage {
    pub id: String,
    pub session_id: String,
    pub text: String,
    pub attachments: Vec<QueuedAttachment>,
    pub status: QueuedMessageStatus,
    #[specta(type = Number)]
    pub created_at_ms: i64,
    #[specta(type = Number)]
    pub updated_at_ms: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct SessionQueueChangedPayload {
    pub session_id: String,
    pub items: Vec<QueuedMessage>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "kebab-case")]
pub enum SendEarlyOutcome {
    InjectedMidTurn,
    ReadyForImmediateTurn,
    BlockedByInterrupt,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct SendEarlyResult {
    pub outcome: SendEarlyOutcome,
    pub message: Option<QueuedMessage>,
    pub queue: Vec<QueuedMessage>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EarlySteerMessage {
    pub id: String,
    pub text: String,
    pub attachments: Vec<QueuedAttachment>,
    pub sent_at_ms: i64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SendEarlyDispatch {
    InjectedMidTurn {
        message: QueuedMessage,
        receiver_count: usize,
        matched_target: Option<String>,
    },
    ReadyForImmediateTurn(QueuedMessage),
}

pub type OnQueueChanged = Arc<dyn Fn(SessionQueueChangedPayload) + Send + Sync>;
pub type ActiveBgTasksProvider = Arc<dyn Fn(&str) -> Vec<String> + Send + Sync>;

struct SteeringReceiverSlot {
    receiver_id: u64,
    target_tag: Option<String>,
    inbox: Arc<Mutex<VecDeque<EarlySteerMessage>>>,
    notify: Arc<Notify>,
}

#[derive(Default)]
struct SessionQueueBucket {
    items: VecDeque<QueuedMessage>,
    receivers: Vec<SteeringReceiverSlot>,
}

#[derive(Clone, Default)]
pub struct SessionMessageQueue {
    next_receiver_id: Arc<AtomicU64>,
    buckets: Arc<Mutex<HashMap<String, SessionQueueBucket>>>,
    on_change: Arc<RwLock<Option<OnQueueChanged>>>,
}

impl std::fmt::Debug for SessionMessageQueue {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SessionMessageQueue")
            .finish_non_exhaustive()
    }
}

#[derive(Clone)]
pub struct TurnSteeringHandle {
    queue: SessionMessageQueue,
    session_id: String,
    inbox: Arc<Mutex<VecDeque<EarlySteerMessage>>>,
    notify: Arc<Notify>,
    mode_label: Option<String>,
    active_bg_provider: Option<ActiveBgTasksProvider>,
}

impl std::fmt::Debug for TurnSteeringHandle {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TurnSteeringHandle")
            .field("session_id", &self.session_id)
            .field("mode_label", &self.mode_label)
            .finish_non_exhaustive()
    }
}

impl TurnSteeringHandle {
    pub fn has_pending(&self) -> bool {
        self.inbox
            .lock()
            .map(|guard| !guard.is_empty())
            .unwrap_or(false)
    }

    pub fn notify_handle(&self) -> Arc<Notify> {
        Arc::clone(&self.notify)
    }

    pub fn mode_label(&self) -> Option<&str> {
        self.mode_label.as_deref()
    }

    pub fn with_mode_label(mut self, label: impl Into<String>) -> Self {
        self.mode_label = Some(label.into());
        self
    }

    pub fn with_active_bg_provider(mut self, provider: ActiveBgTasksProvider) -> Self {
        self.active_bg_provider = Some(provider);
        self
    }

    pub fn running_background_tasks(&self) -> Vec<String> {
        self.active_bg_provider
            .as_ref()
            .map(|f| f(&self.session_id))
            .unwrap_or_default()
    }

    /// Drains all pending early steering messages for this receiver and acknowledges
    /// consumption in the parent `SessionMessageQueue` so they leave the pending queue tray.
    pub fn drain_pending(&self) -> Vec<EarlySteerMessage> {
        let drained: Vec<EarlySteerMessage> = {
            let Ok(mut guard) = self.inbox.lock() else {
                return Vec::new();
            };
            guard.drain(..).collect()
        };
        if !drained.is_empty() {
            let ids: Vec<String> = drained.iter().map(|m| m.id.clone()).collect();
            self.queue.acknowledge_injected(&self.session_id, &ids);
        }
        drained
    }

    /// Waits asynchronously until at least one steering message arrives.
    pub async fn notified(&self) {
        loop {
            let fut = self.notify.notified();
            if self.has_pending() {
                return;
            }
            fut.await;
            if self.has_pending() {
                return;
            }
        }
    }
}

pub struct TurnSteeringRegistration {
    queue: SessionMessageQueue,
    session_id: String,
    receiver_id: u64,
    handle: TurnSteeringHandle,
}

impl TurnSteeringRegistration {
    pub fn handle(&self) -> TurnSteeringHandle {
        self.handle.clone()
    }

    pub fn notify_handle(&self) -> Arc<Notify> {
        self.handle.notify_handle()
    }
}

impl Drop for TurnSteeringRegistration {
    fn drop(&mut self) {
        self.queue
            .unregister_steering(&self.session_id, self.receiver_id);
    }
}

impl SessionMessageQueue {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn set_on_change(&self, callback: OnQueueChanged) {
        if let Ok(mut slot) = self.on_change.write() {
            *slot = Some(callback);
        }
    }

    fn emit_changed(&self, session_id: &str, items: Vec<QueuedMessage>) {
        let cb = self.on_change.read().ok().and_then(|slot| slot.clone());
        if let Some(cb) = cb {
            cb(SessionQueueChangedPayload {
                session_id: session_id.to_string(),
                items,
            });
        }
    }

    pub fn list(&self, session_id: &str) -> Vec<QueuedMessage> {
        let key = session_id.trim();
        let Ok(guard) = self.buckets.lock() else {
            return Vec::new();
        };
        guard
            .get(key)
            .map(|bucket| bucket.items.iter().cloned().collect())
            .unwrap_or_default()
    }

    pub fn has_active_steering_receivers(&self, session_id: &str) -> bool {
        let key = session_id.trim();
        let Ok(guard) = self.buckets.lock() else {
            return false;
        };
        guard
            .get(key)
            .is_some_and(|bucket| !bucket.receivers.is_empty())
    }

    pub fn enqueue(
        &self,
        session_id: &str,
        text: String,
        attachments: Vec<QueuedAttachment>,
    ) -> Result<QueuedMessage, CoreError> {
        let key = session_id.trim().to_string();
        if key.is_empty() {
            return Err(CoreError::InvalidState(
                "Session ID cannot be empty.".to_string(),
            ));
        }
        let trimmed = text.trim().to_string();
        if trimmed.is_empty() && attachments.is_empty() {
            return Err(CoreError::InvalidState(
                "Queued message must contain text or at least one image attachment.".to_string(),
            ));
        }

        let now = now_ms();
        let msg = QueuedMessage {
            id: format!("qmsg-{}", Uuid::new_v4()),
            session_id: key.clone(),
            text: trimmed,
            attachments,
            status: QueuedMessageStatus::Queued,
            created_at_ms: now,
            updated_at_ms: now,
        };

        let snapshot = {
            let mut guard = self
                .buckets
                .lock()
                .map_err(|_| CoreError::InvalidState("message queue lock poisoned".to_string()))?;
            let bucket = guard.entry(key.clone()).or_default();
            if bucket.items.len() >= MAX_QUEUED_MESSAGES_PER_SESSION {
                return Err(CoreError::InvalidState(format!(
                    "Queue limit reached ({MAX_QUEUED_MESSAGES_PER_SESSION} messages per session)."
                )));
            }
            bucket.items.push_back(msg.clone());
            bucket.items.iter().cloned().collect::<Vec<_>>()
        };

        self.emit_changed(&key, snapshot);
        Ok(msg)
    }

    pub fn update(
        &self,
        session_id: &str,
        message_id: &str,
        new_text: String,
    ) -> Result<QueuedMessage, CoreError> {
        let key = session_id.trim();
        let msg_id = message_id.trim();
        let trimmed = new_text.trim().to_string();

        let (updated, snapshot) = {
            let mut guard = self
                .buckets
                .lock()
                .map_err(|_| CoreError::InvalidState("message queue lock poisoned".to_string()))?;
            let Some(bucket) = guard.get_mut(key) else {
                return Err(CoreError::InvalidState(format!(
                    "Queued message '{msg_id}' not found."
                )));
            };
            let Some(item) = bucket.items.iter_mut().find(|item| item.id == msg_id) else {
                return Err(CoreError::InvalidState(format!(
                    "Queued message '{msg_id}' not found."
                )));
            };
            if item.status == QueuedMessageStatus::SendingEarly {
                return Err(CoreError::InvalidState(
                    "Message is already being injected into the active run.".to_string(),
                ));
            }
            if trimmed.is_empty() && item.attachments.is_empty() {
                return Err(CoreError::InvalidState(
                    "Queued message cannot be empty.".to_string(),
                ));
            }
            item.text = trimmed;
            item.updated_at_ms = now_ms();
            let updated = item.clone();
            let snapshot = bucket.items.iter().cloned().collect::<Vec<_>>();
            (updated, snapshot)
        };

        self.emit_changed(key, snapshot);
        Ok(updated)
    }

    pub fn remove(&self, session_id: &str, message_id: &str) -> Option<QueuedMessage> {
        let key = session_id.trim();
        let msg_id = message_id.trim();
        let (removed, snapshot) = {
            let mut guard = self.buckets.lock().ok()?;
            let bucket = guard.get_mut(key)?;
            let pos = bucket.items.iter().position(|item| item.id == msg_id)?;
            let removed = bucket.items.remove(pos)?;

            // Also scrub from any unconsumed steering receiver inboxes if it had been marked SendingEarly.
            if removed.status == QueuedMessageStatus::SendingEarly {
                for receiver in &bucket.receivers {
                    if let Ok(mut inbox) = receiver.inbox.lock() {
                        inbox.retain(|entry| entry.id != msg_id);
                    }
                }
            }

            let snapshot = bucket.items.iter().cloned().collect::<Vec<_>>();
            if bucket.items.is_empty() && bucket.receivers.is_empty() {
                guard.remove(key);
            }
            (removed, snapshot)
        };

        self.emit_changed(key, snapshot);
        Some(removed)
    }

    pub fn pop_next_queued(&self, session_id: &str) -> Option<QueuedMessage> {
        let key = session_id.trim();
        let (popped, snapshot) = {
            let mut guard = self.buckets.lock().ok()?;
            let bucket = guard.get_mut(key)?;
            let pos = bucket
                .items
                .iter()
                .position(|item| item.status == QueuedMessageStatus::Queued)?;
            let popped = bucket.items.remove(pos)?;
            let snapshot = bucket.items.iter().cloned().collect::<Vec<_>>();
            if bucket.items.is_empty() && bucket.receivers.is_empty() {
                guard.remove(key);
            }
            (popped, snapshot)
        };

        self.emit_changed(key, snapshot);
        Some(popped)
    }

    pub fn drain_all_queued(&self, session_id: &str) -> Vec<QueuedMessage> {
        let key = session_id.trim();
        let (drained, snapshot) = {
            let Ok(mut guard) = self.buckets.lock() else {
                return Vec::new();
            };
            let Some(bucket) = guard.get_mut(key) else {
                return Vec::new();
            };
            let mut drained = Vec::new();
            let mut kept = VecDeque::new();
            while let Some(item) = bucket.items.pop_front() {
                if item.status == QueuedMessageStatus::Queued {
                    drained.push(item);
                } else {
                    kept.push_back(item);
                }
            }
            bucket.items = kept;
            let snapshot = bucket.items.iter().cloned().collect::<Vec<_>>();
            if bucket.items.is_empty() && bucket.receivers.is_empty() {
                guard.remove(key);
            }
            (drained, snapshot)
        };

        if !drained.is_empty() {
            self.emit_changed(key, snapshot);
        }
        drained
    }

    pub fn clear_session(&self, session_id: &str) {
        let key = session_id.trim();
        let had_items = {
            let Ok(mut guard) = self.buckets.lock() else {
                return;
            };
            let Some(bucket) = guard.get_mut(key) else {
                return;
            };
            let had = !bucket.items.is_empty();
            bucket.items.clear();
            for receiver in &bucket.receivers {
                if let Ok(mut inbox) = receiver.inbox.lock() {
                    inbox.clear();
                }
            }
            if bucket.receivers.is_empty() {
                guard.remove(key);
            }
            had
        };
        if had_items {
            self.emit_changed(key, Vec::new());
        }
    }

    pub fn register_steering(
        &self,
        session_id: &str,
        target_tag: Option<String>,
    ) -> TurnSteeringRegistration {
        let key = session_id.trim().to_string();
        let receiver_id = self.next_receiver_id.fetch_add(1, Ordering::Relaxed) + 1;
        let normalized_tag = target_tag
            .map(|t| t.trim().trim_start_matches('@').to_ascii_lowercase())
            .filter(|t| !t.is_empty());
        let inbox = Arc::new(Mutex::new(VecDeque::new()));
        let notify = Arc::new(Notify::new());

        if let Ok(mut guard) = self.buckets.lock() {
            let bucket = guard.entry(key.clone()).or_default();
            bucket.receivers.push(SteeringReceiverSlot {
                receiver_id,
                target_tag: normalized_tag,
                inbox: Arc::clone(&inbox),
                notify: Arc::clone(&notify),
            });
        }

        let handle = TurnSteeringHandle {
            queue: self.clone(),
            session_id: key.clone(),
            inbox,
            notify,
            mode_label: None,
            active_bg_provider: None,
        };

        TurnSteeringRegistration {
            queue: self.clone(),
            session_id: key,
            receiver_id,
            handle,
        }
    }

    fn unregister_steering(&self, session_id: &str, receiver_id: u64) {
        let key = session_id.trim();
        let reverted_snapshot: Option<Vec<QueuedMessage>> = {
            let Ok(mut guard) = self.buckets.lock() else {
                return;
            };
            let Some(bucket) = guard.get_mut(key) else {
                return;
            };
            bucket
                .receivers
                .retain(|slot| slot.receiver_id != receiver_id);

            let mut changed = false;
            if bucket.receivers.is_empty() {
                // Any item still marked SendingEarly was never absorbed before the active turn exited;
                // revert it to Queued so nothing is ever lost.
                for item in &mut bucket.items {
                    if item.status == QueuedMessageStatus::SendingEarly {
                        item.status = QueuedMessageStatus::Queued;
                        changed = true;
                    }
                }
            }

            let snapshot = if changed {
                Some(bucket.items.iter().cloned().collect())
            } else {
                None
            };
            if bucket.items.is_empty() && bucket.receivers.is_empty() {
                guard.remove(key);
            }
            snapshot
        };

        if let Some(snapshot) = reverted_snapshot {
            self.emit_changed(key, snapshot);
        }
    }

    fn acknowledge_injected(&self, session_id: &str, message_ids: &[String]) {
        if message_ids.is_empty() {
            return;
        }
        let key = session_id.trim();
        let id_set: HashSet<&str> = message_ids.iter().map(String::as_str).collect();
        let changed_snapshot: Option<Vec<QueuedMessage>> = {
            let Ok(mut guard) = self.buckets.lock() else {
                return;
            };
            let Some(bucket) = guard.get_mut(key) else {
                return;
            };
            let before = bucket.items.len();
            bucket
                .items
                .retain(|item| !id_set.contains(item.id.as_str()));
            let changed = bucket.items.len() != before;
            let snapshot = if changed {
                Some(bucket.items.iter().cloned().collect())
            } else {
                None
            };
            if bucket.items.is_empty() && bucket.receivers.is_empty() {
                guard.remove(key);
            }
            snapshot
        };

        if let Some(snapshot) = changed_snapshot {
            self.emit_changed(key, snapshot);
        }
    }

    pub fn request_send_early(
        &self,
        session_id: &str,
        message_id: &str,
    ) -> Result<SendEarlyDispatch, CoreError> {
        let key = session_id.trim();
        let msg_id = message_id.trim();

        let (dispatch, snapshot, notifies) = {
            let mut guard = self
                .buckets
                .lock()
                .map_err(|_| CoreError::InvalidState("message queue lock poisoned".to_string()))?;
            let Some(bucket) = guard.get_mut(key) else {
                return Err(CoreError::InvalidState(format!(
                    "Queued message '{msg_id}' not found."
                )));
            };
            let Some(pos) = bucket.items.iter().position(|item| item.id == msg_id) else {
                return Err(CoreError::InvalidState(format!(
                    "Queued message '{msg_id}' not found."
                )));
            };

            if bucket.receivers.is_empty() {
                let removed = bucket.items.remove(pos).expect("validated index");
                let snapshot = bucket.items.iter().cloned().collect::<Vec<_>>();
                if bucket.items.is_empty() {
                    guard.remove(key);
                }
                (
                    SendEarlyDispatch::ReadyForImmediateTurn(removed),
                    snapshot,
                    Vec::new(),
                )
            } else {
                let item = &mut bucket.items[pos];
                if item.status == QueuedMessageStatus::SendingEarly {
                    let msg = item.clone();
                    let count = bucket.receivers.len();
                    return Ok(SendEarlyDispatch::InjectedMidTurn {
                        message: msg,
                        receiver_count: count,
                        matched_target: None,
                    });
                }

                let (mention_target, stripped_body) = extract_leading_mention(&item.text);
                let targeted_indices: Vec<usize> = match mention_target.as_deref() {
                    Some(handle) => {
                        let matched: Vec<usize> = bucket
                            .receivers
                            .iter()
                            .enumerate()
                            .filter(|(_, slot)| slot.target_tag.as_deref() == Some(handle))
                            .map(|(idx, _)| idx)
                            .collect();
                        if matched.is_empty() {
                            (0..bucket.receivers.len()).collect()
                        } else {
                            matched
                        }
                    }
                    None => (0..bucket.receivers.len()).collect(),
                };
                let matched_target = mention_target.as_deref().and_then(|handle| {
                    bucket
                        .receivers
                        .iter()
                        .any(|slot| slot.target_tag.as_deref() == Some(handle))
                        .then(|| handle.to_string())
                });

                let effective_text = if matched_target.is_some() && !stripped_body.is_empty() {
                    stripped_body
                } else {
                    item.text.clone()
                };

                item.status = QueuedMessageStatus::SendingEarly;
                item.updated_at_ms = now_ms();
                let updated_msg = item.clone();

                let steer = EarlySteerMessage {
                    id: updated_msg.id.clone(),
                    text: effective_text,
                    attachments: updated_msg.attachments.clone(),
                    sent_at_ms: updated_msg.updated_at_ms,
                };

                let mut notifies = Vec::with_capacity(targeted_indices.len());
                for idx in &targeted_indices {
                    if let Some(slot) = bucket.receivers.get(*idx) {
                        if let Ok(mut inbox) = slot.inbox.lock() {
                            inbox.push_back(steer.clone());
                        }
                        notifies.push(Arc::clone(&slot.notify));
                    }
                }

                let snapshot = bucket.items.iter().cloned().collect::<Vec<_>>();
                (
                    SendEarlyDispatch::InjectedMidTurn {
                        message: updated_msg,
                        receiver_count: targeted_indices.len(),
                        matched_target,
                    },
                    snapshot,
                    notifies,
                )
            }
        };

        for notify in notifies {
            notify.notify_waiters();
        }
        self.emit_changed(key, snapshot);
        Ok(dispatch)
    }
}

pub fn extract_leading_mention(text: &str) -> (Option<String>, String) {
    let trimmed = text.trim();
    let Some(rest) = trimmed.strip_prefix('@') else {
        return (None, trimmed.to_string());
    };
    let handle_end = rest
        .find(|ch: char| !(ch.is_ascii_alphanumeric() || ch == '_' || ch == '-'))
        .unwrap_or(rest.len());
    if handle_end == 0 {
        return (None, trimmed.to_string());
    }
    let handle = rest[..handle_end].to_ascii_lowercase();
    let body = rest[handle_end..].trim().to_string();
    if body.is_empty() {
        return (None, trimmed.to_string());
    }
    (Some(handle), body)
}

#[derive(Debug, Clone, Default)]
pub struct MidTurnContextSnapshot<'a> {
    pub original_task: Option<&'a str>,
    pub todos: &'a [TodoItem],
    pub running_bg_tasks: &'a [String],
    pub deferred_tools: &'a [String],
    pub mode_label: Option<&'a str>,
}

/// Builds the ephemeral steering envelope sent to the LLM when a user sends a
/// message early while an agent run is already in progress. The persisted transcript
/// stores only the clean user message; this structured context ensures task continuity.
pub fn format_mid_turn_steering_envelope(
    user_text: &str,
    snapshot: &MidTurnContextSnapshot<'_>,
) -> String {
    let mut sections = Vec::new();
    sections.push("<mid_turn_user_message>".to_string());
    sections.push(
        "The user sent this message EARLY while you were still working on an active task. \
This does NOT automatically cancel your ongoing task unless the user explicitly asks you to stop, cancel, or replace it."
            .to_string(),
    );

    let mut state_lines = Vec::new();
    if let Some(mode) = snapshot.mode_label.filter(|s| !s.trim().is_empty()) {
        state_lines.push(format!("- Active execution mode: {mode}"));
    }
    if let Some(task) = snapshot
        .original_task
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        let compact = truncate_chars_compact(task, MAX_ORIGINAL_TASK_SUMMARY_CHARS);
        state_lines.push(format!("- Ongoing task: {compact}"));
    }

    let open_todos: Vec<String> = snapshot
        .todos
        .iter()
        .filter(|item| item.status != TodoStatus::Done)
        .map(|item| {
            let status = match item.status {
                TodoStatus::InProgress => "in_progress",
                TodoStatus::Pending => "pending",
                TodoStatus::Done => "done",
            };
            format!("[{status}] {}", item.content)
        })
        .collect();
    if !open_todos.is_empty() {
        state_lines.push(format!("- Open todo items: {}", open_todos.join(" | ")));
    }

    if !snapshot.running_bg_tasks.is_empty() {
        state_lines.push(format!(
            "- Running background tasks (still alive): {}",
            snapshot.running_bg_tasks.join("; ")
        ));
    }

    if !snapshot.deferred_tools.is_empty() {
        state_lines.push(format!(
            "- Deferred tool calls paused to read this message first: {}",
            snapshot.deferred_tools.join(", ")
        ));
    }

    if !state_lines.is_empty() {
        sections.push(format!("Active work state:\n{}", state_lines.join("\n")));
    }

    sections.push(
        "How to handle:\n\
1. Additive / second task: keep the ongoing task alive — parallelize independent read-only/planning work with `dispatch_subagents` (or an independent concurrent task with `spawn_agent_session` when non-conflicting), OR update `todo` and complete both sequentially in clear order.\n\
2. Refinement / constraint on current task: incorporate it immediately and continue to completion.\n\
3. Quick question / status check / follow-up request: address it concisely and finish the ongoing task.\n\
4. Explicit stop / pivot: leave workspace state clean and switch fully to the new task."
            .to_string(),
    );

    sections.push(format!("User message:\n{}", user_text.trim()));
    sections.push("</mid_turn_user_message>".to_string());
    sections.join("\n\n")
}

fn truncate_chars_compact(text: &str, max_chars: usize) -> String {
    let single_line = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if single_line.chars().count() <= max_chars {
        single_line
    } else {
        let prefix: String = single_line
            .chars()
            .take(max_chars.saturating_sub(1))
            .collect();
        format!("{prefix}…")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn enqueue_update_remove_and_fifo_pop_work() {
        let queue = SessionMessageQueue::new();
        let events = Arc::new(Mutex::new(Vec::<SessionQueueChangedPayload>::new()));
        let events_writer = Arc::clone(&events);
        queue.set_on_change(Arc::new(move |payload| {
            events_writer.lock().unwrap().push(payload);
        }));

        let first = queue
            .enqueue("sess-1", "First task".to_string(), Vec::new())
            .unwrap();
        let second = queue
            .enqueue("sess-1", "Second task".to_string(), Vec::new())
            .unwrap();

        let edited = queue
            .update("sess-1", &first.id, "First task edited".to_string())
            .unwrap();
        assert_eq!(edited.text, "First task edited");

        let list = queue.list("sess-1");
        assert_eq!(list.len(), 2);
        assert_eq!(list[0].text, "First task edited");
        assert_eq!(list[1].text, "Second task");

        let popped = queue.pop_next_queued("sess-1").unwrap();
        assert_eq!(popped.id, first.id);
        assert_eq!(queue.list("sess-1").len(), 1);

        let removed = queue.remove("sess-1", &second.id).unwrap();
        assert_eq!(removed.id, second.id);
        assert!(queue.list("sess-1").is_empty());
        assert!(events.lock().unwrap().len() >= 5);
    }

    #[test]
    fn send_early_when_idle_pops_for_immediate_turn() {
        let queue = SessionMessageQueue::new();
        let item = queue
            .enqueue("sess-1", "Check build".to_string(), Vec::new())
            .unwrap();
        let dispatch = queue.request_send_early("sess-1", &item.id).unwrap();
        match dispatch {
            SendEarlyDispatch::ReadyForImmediateTurn(msg) => assert_eq!(msg.id, item.id),
            other => panic!("expected ReadyForImmediateTurn, got {other:?}"),
        }
        assert!(queue.list("sess-1").is_empty());
    }

    #[test]
    fn send_early_delivers_to_active_receiver_and_acknowledges_on_drain() {
        let queue = SessionMessageQueue::new();
        let reg = queue.register_steering("sess-1", None);
        let handle = reg.handle();

        let item = queue
            .enqueue("sess-1", "Also check tests".to_string(), Vec::new())
            .unwrap();

        let dispatch = queue.request_send_early("sess-1", &item.id).unwrap();
        assert!(matches!(
            dispatch,
            SendEarlyDispatch::InjectedMidTurn {
                receiver_count: 1,
                ..
            }
        ));
        assert_eq!(
            queue.list("sess-1")[0].status,
            QueuedMessageStatus::SendingEarly
        );
        assert!(handle.has_pending());

        let drained = handle.drain_pending();
        assert_eq!(drained.len(), 1);
        assert_eq!(drained[0].text, "Also check tests");
        assert!(queue.list("sess-1").is_empty());
    }

    #[test]
    fn dropping_last_receiver_reverts_unconsumed_sending_early_to_queued() {
        let queue = SessionMessageQueue::new();
        let reg = queue.register_steering("sess-1", None);
        let item = queue
            .enqueue("sess-1", "Do not lose me".to_string(), Vec::new())
            .unwrap();

        queue.request_send_early("sess-1", &item.id).unwrap();
        assert_eq!(
            queue.list("sess-1")[0].status,
            QueuedMessageStatus::SendingEarly
        );

        drop(reg);
        let remaining = queue.list("sess-1");
        assert_eq!(remaining.len(), 1);
        assert_eq!(remaining[0].status, QueuedMessageStatus::Queued);
    }

    #[test]
    fn multi_receiver_routes_mentions_and_broadcasts_untargeted_messages() {
        let queue = SessionMessageQueue::new();
        let reg_api = queue.register_steering("swarm-1", Some("api".to_string()));
        let reg_ui = queue.register_steering("swarm-1", Some("ui".to_string()));

        let targeted = queue
            .enqueue(
                "swarm-1",
                "@ui Make table borderless".to_string(),
                Vec::new(),
            )
            .unwrap();
        let dispatch = queue.request_send_early("swarm-1", &targeted.id).unwrap();
        assert!(matches!(
            dispatch,
            SendEarlyDispatch::InjectedMidTurn {
                receiver_count: 1,
                matched_target: Some(ref tag),
                ..
            } if tag == "ui"
        ));

        assert!(!reg_api.handle().has_pending());
        let ui_msgs = reg_ui.handle().drain_pending();
        assert_eq!(ui_msgs.len(), 1);
        assert_eq!(ui_msgs[0].text, "Make table borderless");

        let broadcast = queue
            .enqueue("swarm-1", "Keep dark palette".to_string(), Vec::new())
            .unwrap();
        let b_dispatch = queue.request_send_early("swarm-1", &broadcast.id).unwrap();
        assert!(matches!(
            b_dispatch,
            SendEarlyDispatch::InjectedMidTurn {
                receiver_count: 2,
                matched_target: None,
                ..
            }
        ));
        assert_eq!(reg_api.handle().drain_pending().len(), 1);
        assert_eq!(reg_ui.handle().drain_pending().len(), 1);
        assert!(queue.list("swarm-1").is_empty());
    }

    #[test]
    fn mid_turn_envelope_includes_state_snapshot() {
        let todos = vec![
            TodoItem {
                id: "1".to_string(),
                content: "Refactor auth".to_string(),
                status: TodoStatus::InProgress,
            },
            TodoItem {
                id: "2".to_string(),
                content: "Run tests".to_string(),
                status: TodoStatus::Pending,
            },
        ];
        let bg = vec!["bg-1: cargo test (running)".to_string()];
        let deferred = vec!["write_file".to_string()];
        let envelope = format_mid_turn_steering_envelope(
            "Also check login page",
            &MidTurnContextSnapshot {
                original_task: Some("Fix OAuth token refresh"),
                todos: &todos,
                running_bg_tasks: &bg,
                deferred_tools: &deferred,
                mode_label: None,
            },
        );
        assert!(envelope.contains("<mid_turn_user_message>"));
        assert!(envelope.contains("Fix OAuth token refresh"));
        assert!(envelope.contains("[in_progress] Refactor auth"));
        assert!(envelope.contains("bg-1: cargo test (running)"));
        assert!(envelope.contains("write_file"));
        assert!(envelope.contains("Also check login page"));
    }
}
