use std::collections::HashSet;
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use serde_json::Value;
use seri_providers::{ChatMessage, ContentPart, MessageRole};
use seri_storage::models::StoredMessage;
use seri_storage::Database;

use crate::error::CoreError;

pub const COMPACT_HISTORY_PREFIX: &str = "[Compacted history —";

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct CompactCursor {
    pub window_start: usize,
    pub recap_json: Option<Value>,
}

impl CompactCursor {
    pub fn full() -> Self {
        Self {
            window_start: 0,
            recap_json: None,
        }
    }

    pub fn is_compacted(&self) -> bool {
        self.window_start > 0 && self.recap_json.is_some()
    }

    pub fn recap_message(&self) -> Result<Option<ChatMessage>, CoreError> {
        let Some(value) = &self.recap_json else {
            return Ok(None);
        };
        if let Ok(msg) = serde_json::from_value::<ChatMessage>(value.clone()) {
            return Ok(Some(msg));
        }
        if let Some(text) = value.as_str() {
            return Ok(Some(ChatMessage {
                role: MessageRole::User,
                parts: vec![ContentPart::Text {
                    text: text.to_string(),
                }],
            }));
        }
        Err(CoreError::InvalidState(
            "compact recap_json is neither a ChatMessage nor a string".to_string(),
        ))
    }

    pub fn validate(&self, archive_len: usize) -> Result<(), CoreError> {
        if self.window_start == 0 && self.recap_json.is_none() {
            return Ok(());
        }
        if self.window_start == 0 || self.recap_json.is_none() {
            return Err(CoreError::InvalidState(
                "compact cursor requires both window_start > 0 and recap_json".to_string(),
            ));
        }
        if self.window_start > archive_len {
            return Err(CoreError::InvalidState(format!(
                "compact window_start {} exceeds archive length {}",
                self.window_start, archive_len
            )));
        }
        let recap = self.recap_message()?.ok_or_else(|| {
            CoreError::InvalidState("compact cursor missing recap message".to_string())
        })?;
        if !is_compact_summary_message(&recap) {
            return Err(CoreError::InvalidState(
                "compact recap must be a structured compacted-history user message".to_string(),
            ));
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ConversationArchive {
    pub messages: Vec<ChatMessage>,
    pub compact: CompactCursor,
    #[serde(skip)]
    created_at_ms: Vec<i64>,
    #[serde(skip)]
    persisted_len: usize,
    #[serde(skip)]
    dirty_from: usize,
    #[serde(skip)]
    token_estimates: Vec<Option<u32>>,
}

impl PartialEq for ConversationArchive {
    fn eq(&self, other: &Self) -> bool {
        self.messages == other.messages && self.compact == other.compact
    }
}

impl ConversationArchive {
    pub fn new(messages: Vec<ChatMessage>, compact: CompactCursor) -> Result<Self, CoreError> {
        compact.validate(messages.len())?;
        let len = messages.len();
        let now = now_ms();
        Ok(Self {
            messages,
            compact,
            created_at_ms: vec![now; len],
            persisted_len: 0,
            dirty_from: 0,
            token_estimates: vec![None; len],
        })
    }

    pub fn from_messages(messages: Vec<ChatMessage>) -> Self {
        let len = messages.len();
        let now = now_ms();
        Self {
            messages,
            compact: CompactCursor::full(),
            created_at_ms: vec![now; len],
            persisted_len: 0,
            dirty_from: 0,
            token_estimates: vec![None; len],
        }
    }

    fn sync_metadata_to_messages_len(&mut self) {
        let msg_len = self.messages.len();
        let ts_len = self.created_at_ms.len();
        if ts_len < msg_len {
            let now = now_ms();
            self.created_at_ms.resize(msg_len, now);
            self.dirty_from = self.dirty_from.min(ts_len);
        } else if ts_len > msg_len {
            self.created_at_ms.truncate(msg_len);
            self.dirty_from = self.dirty_from.min(msg_len);
        }

        let est_len = self.token_estimates.len();
        if est_len < msg_len {
            self.token_estimates.resize(msg_len, None);
        } else if est_len > msg_len {
            self.token_estimates.truncate(msg_len);
        }

        self.dirty_from = self.dirty_from.min(msg_len);
    }

    pub fn dirty_from(&self) -> usize {
        self.dirty_from.min(self.messages.len())
    }

    pub fn persisted_len(&self) -> usize {
        self.persisted_len
    }

    pub fn message_created_at_ms(&self, idx: usize) -> Option<i64> {
        self.created_at_ms.get(idx).copied()
    }

    pub fn cached_token_estimate(&self, idx: usize) -> Option<u32> {
        self.token_estimates.get(idx).copied().flatten()
    }

    pub fn mark_persisted(&mut self) {
        self.sync_metadata_to_messages_len();
        self.persisted_len = self.messages.len();
        self.dirty_from = self.messages.len();
    }

    pub fn mark_dirty_from(&mut self, idx: usize) {
        self.sync_metadata_to_messages_len();
        let clamped = idx.min(self.messages.len());
        self.dirty_from = self.dirty_from.min(clamped);
        for slot in &mut self.token_estimates[clamped..] {
            *slot = None;
        }
    }

    pub fn active_window(&self) -> Vec<ChatMessage> {
        if !self.compact.is_compacted() {
            return self.messages.clone();
        }
        let start = self.compact.window_start.min(self.messages.len());
        let mut window = Vec::with_capacity(1 + self.messages.len().saturating_sub(start));
        if let Ok(Some(recap)) = self.compact.recap_message() {
            window.push(recap);
        }
        window.extend_from_slice(&self.messages[start..]);
        window
    }

    pub fn push(&mut self, message: ChatMessage) {
        self.sync_metadata_to_messages_len();
        let new_idx = self.messages.len();
        self.messages.push(message);
        self.created_at_ms.push(now_ms());
        self.token_estimates.push(None);
        self.dirty_from = self.dirty_from.min(new_idx);
    }

    pub fn replace_message(&mut self, idx: usize, message: ChatMessage) -> Option<ChatMessage> {
        self.sync_metadata_to_messages_len();
        let slot = self.messages.get_mut(idx)?;
        let prev = std::mem::replace(slot, message);
        self.token_estimates[idx] = None;
        self.dirty_from = self.dirty_from.min(idx);
        Some(prev)
    }

    pub fn mutate_message<F, R>(&mut self, idx: usize, f: F) -> Option<R>
    where
        F: FnOnce(&mut ChatMessage) -> R,
    {
        self.sync_metadata_to_messages_len();
        let msg = self.messages.get_mut(idx)?;
        let out = f(msg);
        self.token_estimates[idx] = None;
        self.dirty_from = self.dirty_from.min(idx);
        Some(out)
    }

    pub fn truncate(&mut self, len: usize) {
        self.sync_metadata_to_messages_len();
        if len >= self.messages.len() {
            return;
        }
        self.messages.truncate(len);
        self.created_at_ms.truncate(len);
        self.token_estimates.truncate(len);
        self.dirty_from = self.dirty_from.min(len);
        if self.compact.window_start > len {
            self.compact = CompactCursor::full();
        }
    }

    pub fn estimate_message_tokens(&mut self, idx: usize) -> Option<u32> {
        self.sync_metadata_to_messages_len();
        let msg = self.messages.get(idx)?;
        if let Some(cached) = self.token_estimates[idx] {
            return Some(cached);
        }
        let computed = estimate_tokens(msg);
        self.token_estimates[idx] = Some(computed);
        Some(computed)
    }

    pub fn estimate_active_window_tokens(&mut self) -> u32 {
        self.sync_metadata_to_messages_len();
        let mut total = 0u32;
        let start = if self.compact.is_compacted() {
            if let Ok(Some(recap)) = self.compact.recap_message() {
                total = total.saturating_add(estimate_tokens(&recap));
            }
            self.compact.window_start.min(self.messages.len())
        } else {
            0
        };
        for idx in start..self.messages.len() {
            let tokens = match self.token_estimates[idx] {
                Some(cached) => cached,
                None => {
                    let computed = estimate_tokens(&self.messages[idx]);
                    self.token_estimates[idx] = Some(computed);
                    computed
                }
            };
            total = total.saturating_add(tokens);
        }
        total
    }

    pub fn drop_incomplete_tool_calls(&mut self) -> bool {
        self.sync_metadata_to_messages_len();
        let window_start = self.compact.window_start;
        let created_at_ms = &mut self.created_at_ms;
        let token_estimates = &mut self.token_estimates;
        let dirty_from = &mut self.dirty_from;
        drop_incomplete_tool_calls_inner(
            &mut self.messages,
            window_start,
            |mutation| match mutation {
                MessageMutation::Modified(idx) => {
                    if let Some(slot) = token_estimates.get_mut(idx) {
                        *slot = None;
                    }
                    *dirty_from = (*dirty_from).min(idx);
                }
                MessageMutation::Removed(idx) => {
                    if idx < created_at_ms.len() {
                        created_at_ms.remove(idx);
                    }
                    if idx < token_estimates.len() {
                        token_estimates.remove(idx);
                    }
                    *dirty_from = (*dirty_from).min(idx);
                }
                MessageMutation::Inserted(idx) => {
                    let insert_at = idx.min(created_at_ms.len());
                    created_at_ms.insert(insert_at, now_ms());
                    let est_at = idx.min(token_estimates.len());
                    token_estimates.insert(est_at, None);
                    *dirty_from = (*dirty_from).min(idx);
                }
            },
        )
    }

    pub fn close_unanswered_tool_calls(&mut self) -> bool {
        self.sync_metadata_to_messages_len();
        let created_at_ms = &mut self.created_at_ms;
        let token_estimates = &mut self.token_estimates;
        let dirty_from = &mut self.dirty_from;
        close_unanswered_tool_calls_inner(&mut self.messages, |mutation| match mutation {
            MessageMutation::Modified(idx) => {
                if let Some(slot) = token_estimates.get_mut(idx) {
                    *slot = None;
                }
                *dirty_from = (*dirty_from).min(idx);
            }
            MessageMutation::Removed(idx) => {
                if idx < created_at_ms.len() {
                    created_at_ms.remove(idx);
                }
                if idx < token_estimates.len() {
                    token_estimates.remove(idx);
                }
                *dirty_from = (*dirty_from).min(idx);
            }
            MessageMutation::Inserted(idx) => {
                let insert_at = idx.min(created_at_ms.len());
                created_at_ms.insert(insert_at, now_ms());
                let est_at = idx.min(token_estimates.len());
                token_estimates.insert(est_at, None);
                *dirty_from = (*dirty_from).min(idx);
            }
        })
    }

    pub fn apply_recap(
        &mut self,
        recap_msg: ChatMessage,
        window_evict_boundary: usize,
    ) -> Result<(), CoreError> {
        self.sync_metadata_to_messages_len();
        if window_evict_boundary < 1 {
            return Err(CoreError::Compaction(
                "evict boundary must be at least 1".to_string(),
            ));
        }
        if !is_compact_summary_message(&recap_msg) {
            return Err(CoreError::Compaction(
                "recap message must be a structured compacted-history user message".to_string(),
            ));
        }
        let archive_evicted = if self.compact.is_compacted() {
            window_evict_boundary - 1
        } else {
            window_evict_boundary
        };
        let new_window_start = self
            .compact
            .window_start
            .checked_add(archive_evicted)
            .ok_or_else(|| CoreError::Compaction("window_start overflow".to_string()))?;
        let recap_json = serde_json::to_value(&recap_msg)
            .map_err(|err| CoreError::Compaction(format!("failed to serialize recap: {err}")))?;
        let next_cursor = CompactCursor {
            window_start: new_window_start,
            recap_json: Some(recap_json),
        };
        next_cursor.validate(self.messages.len())?;
        self.compact = next_cursor;
        self.dirty_from = 0;
        Ok(())
    }

    pub fn trim_live_oversized(&mut self, usable_input_tokens: u32) -> Vec<(usize, u32)> {
        self.sync_metadata_to_messages_len();
        let start = if self.compact.is_compacted() {
            self.compact.window_start.min(self.messages.len())
        } else {
            0
        };
        let cap = max_message_tokens(usable_input_tokens);
        let mut trims = Vec::new();
        for idx in start..self.messages.len() {
            let est = match self.token_estimates[idx] {
                Some(cached) => cached,
                None => {
                    let computed = estimate_tokens(&self.messages[idx]);
                    self.token_estimates[idx] = Some(computed);
                    computed
                }
            };
            if est <= cap {
                continue;
            }
            if let Some(tokens_after) = trim_message_to_cap(&mut self.messages[idx], cap) {
                self.token_estimates[idx] = Some(tokens_after);
                self.dirty_from = self.dirty_from.min(idx);
                trims.push((idx, tokens_after));
            }
        }
        trims
    }

    pub fn load_from_db(db: &Database, session_id: &str) -> Result<Self, CoreError> {
        let stored = db.load_session_messages_raw(session_id)?;
        let compact_state = db.load_session_compact_state(session_id)?;
        let mut messages = Vec::with_capacity(stored.len());
        let mut created_at_ms = Vec::with_capacity(stored.len());
        for row in &stored {
            let msg: ChatMessage = serde_json::from_str(&row.json).map_err(|err| {
                CoreError::InvalidState(format!(
                    "failed to deserialize message seq {} in session '{}': {err}",
                    row.seq, session_id
                ))
            })?;
            messages.push(msg);
            created_at_ms.push(row.created_at_ms);
        }
        let compact = CompactCursor {
            window_start: compact_state.window_start.min(messages.len()),
            recap_json: compact_state.recap_json,
        };
        compact.validate(messages.len())?;
        let len = messages.len();
        Ok(Self {
            messages,
            compact,
            created_at_ms,
            persisted_len: len,
            dirty_from: len,
            token_estimates: vec![None; len],
        })
    }

    pub fn from_stored_rows(
        session_id: &str,
        stored: &[StoredMessage],
        compact_window_start: usize,
        compact_recap_json: Option<Value>,
    ) -> Result<Self, CoreError> {
        let mut messages = Vec::with_capacity(stored.len());
        let mut created_at_ms = Vec::with_capacity(stored.len());
        for row in stored {
            let msg: ChatMessage = serde_json::from_value(row.json.clone()).map_err(|err| {
                CoreError::InvalidState(format!(
                    "failed to deserialize message seq {} in session '{}': {err}",
                    row.seq, session_id
                ))
            })?;
            messages.push(msg);
            created_at_ms.push(row.created_at_ms);
        }
        let compact = CompactCursor {
            window_start: compact_window_start.min(messages.len()),
            recap_json: compact_recap_json,
        };
        compact.validate(messages.len())?;
        let len = messages.len();
        Ok(Self {
            messages,
            compact,
            created_at_ms,
            persisted_len: len,
            dirty_from: len,
            token_estimates: vec![None; len],
        })
    }

    pub fn build_stored_rows_from(
        &self,
        start_idx: usize,
    ) -> Result<Vec<StoredMessage>, CoreError> {
        if start_idx >= self.messages.len() {
            return Ok(Vec::new());
        }
        let fallback_now = now_ms();
        let mut rows = Vec::with_capacity(self.messages.len() - start_idx);
        for (idx, msg) in self.messages.iter().enumerate().skip(start_idx) {
            let seq = i64::try_from(idx)
                .map_err(|_| CoreError::InvalidState(format!("message index {idx} exceeds i64")))?;
            let json = serde_json::to_value(msg).map_err(|err| {
                CoreError::InvalidState(format!("failed to serialize message seq {seq}: {err}"))
            })?;
            rows.push(StoredMessage {
                seq,
                role: role_as_str(msg.role).to_string(),
                json,
                search_text: extract_search_text(msg),
                created_at_ms: self.created_at_ms.get(idx).copied().unwrap_or(fallback_now),
            });
        }
        Ok(rows)
    }

    pub fn persist_to_db(
        &self,
        db: &Database,
        session_id: &str,
        withheld_tool_call_ids: &HashSet<String>,
    ) -> Result<(), CoreError> {
        let dirty_from = self.dirty_from();
        let mut full_rows: Option<Vec<StoredMessage>> = None;

        if dirty_from == self.persisted_len
            && (dirty_from == 0 || withheld_tool_call_ids.is_empty())
        {
            let incremental_rows = self.build_stored_rows_from(dirty_from)?;
            if db.save_session_turn_state_incremental(
                session_id,
                &incremental_rows,
                dirty_from,
                self.compact.window_start,
                self.compact.recap_json.as_ref(),
                withheld_tool_call_ids,
            )? {
                return Ok(());
            }
            if dirty_from == 0 {
                full_rows = Some(incremental_rows);
            }
        }

        let rows = match full_rows {
            Some(rows) => rows,
            None => self.build_stored_rows_from(0)?,
        };
        db.save_session_turn_state(
            session_id,
            &rows,
            self.compact.window_start,
            self.compact.recap_json.as_ref(),
            withheld_tool_call_ids,
        )?;
        Ok(())
    }
}

pub fn is_compact_summary_message(message: &ChatMessage) -> bool {
    if message.role != MessageRole::User {
        return false;
    }
    message.parts.iter().any(|part| {
        matches!(
            part,
            ContentPart::Text { text } if text.starts_with(COMPACT_HISTORY_PREFIX)
        )
    })
}

pub fn chars_to_tokens(chars: usize) -> u32 {
    u32::try_from(chars.div_ceil(4)).unwrap_or(u32::MAX)
}

pub fn estimate_part_tokens(part: &ContentPart) -> u32 {
    match part {
        ContentPart::Text { text } => chars_to_tokens(text.chars().count()),
        ContentPart::Image { base64_data, .. } => chars_to_tokens(base64_data.len()),
        ContentPart::Artifact { bytes, .. } => {
            u32::try_from((bytes / 750).clamp(256, 2_048)).unwrap_or(2_048)
        }
        ContentPart::ToolCall { arguments, .. } => {
            let serialized = serde_json::to_string(arguments).unwrap_or_default();
            chars_to_tokens(serialized.chars().count())
        }
        ContentPart::ToolResult { content, .. } => chars_to_tokens(content.chars().count()),
    }
}

pub fn estimate_tokens(msg: &ChatMessage) -> u32 {
    msg.parts.iter().fold(0u32, |acc, part| {
        acc.saturating_add(estimate_part_tokens(part))
    })
}

pub fn estimate_window_tokens(messages: &[ChatMessage]) -> u32 {
    messages
        .iter()
        .fold(0u32, |acc, msg| acc.saturating_add(estimate_tokens(msg)))
}

pub fn is_incomplete_tool_call_arguments(arguments: &Value) -> bool {
    !arguments.is_object()
}

enum MessageMutation {
    Modified(usize),
    Removed(usize),
    Inserted(usize),
}

pub fn drop_incomplete_tool_calls(messages: &mut Vec<ChatMessage>, window_start: usize) -> bool {
    drop_incomplete_tool_calls_inner(messages, window_start, |_| {})
}

fn drop_incomplete_tool_calls_inner(
    messages: &mut Vec<ChatMessage>,
    window_start: usize,
    mut on_change: impl FnMut(MessageMutation),
) -> bool {
    let mut changed = false;
    let begin = window_start.min(messages.len());

    let mut i = messages.len();
    while i > begin {
        i -= 1;
        if messages[i].role != MessageRole::Assistant {
            continue;
        }
        let incomplete: HashSet<String> = messages[i]
            .parts
            .iter()
            .filter_map(|part| match part {
                ContentPart::ToolCall { id, arguments, .. }
                    if is_incomplete_tool_call_arguments(arguments) =>
                {
                    Some(id.clone())
                }
                _ => None,
            })
            .collect();
        if incomplete.is_empty() {
            continue;
        }

        if i + 1 < messages.len() && messages[i + 1].role == MessageRole::Tool {
            let before_len = messages[i + 1].parts.len();
            messages[i + 1].parts.retain(|part| match part {
                ContentPart::ToolResult { tool_call_id, .. } => !incomplete.contains(tool_call_id),
                _ => true,
            });
            if messages[i + 1].parts.len() != before_len {
                changed = true;
                if messages[i + 1].parts.is_empty() {
                    messages.remove(i + 1);
                    on_change(MessageMutation::Removed(i + 1));
                } else {
                    on_change(MessageMutation::Modified(i + 1));
                }
            }
        }

        let before_len = messages[i].parts.len();
        messages[i].parts.retain(|part| match part {
            ContentPart::ToolCall { id, .. } => !incomplete.contains(id),
            _ => true,
        });
        if messages[i].parts.len() != before_len {
            changed = true;
            if messages[i].parts.is_empty() {
                messages.remove(i);
                on_change(MessageMutation::Removed(i));
            } else {
                on_change(MessageMutation::Modified(i));
            }
        }
    }

    let mut known_calls: HashSet<String> = HashSet::new();
    let mut idx = 0;
    while idx < messages.len() {
        match messages[idx].role {
            MessageRole::Assistant => {
                for part in &messages[idx].parts {
                    if let ContentPart::ToolCall { id, arguments, .. } = part {
                        if !is_incomplete_tool_call_arguments(arguments) {
                            known_calls.insert(id.clone());
                        }
                    }
                }
                idx += 1;
            }
            MessageRole::Tool if idx >= begin => {
                let before_len = messages[idx].parts.len();
                messages[idx].parts.retain(|part| match part {
                    ContentPart::ToolResult { tool_call_id, .. } => {
                        known_calls.contains(tool_call_id)
                    }
                    _ => true,
                });
                let parts_changed = messages[idx].parts.len() != before_len;
                if parts_changed {
                    changed = true;
                }
                if messages[idx].parts.is_empty() {
                    changed = true;
                    messages.remove(idx);
                    on_change(MessageMutation::Removed(idx));
                } else {
                    if parts_changed {
                        on_change(MessageMutation::Modified(idx));
                    }
                    idx += 1;
                }
            }
            _ => {
                idx += 1;
            }
        }
    }

    changed
}

pub fn close_unanswered_tool_calls(messages: &mut Vec<ChatMessage>) -> bool {
    close_unanswered_tool_calls_inner(messages, |_| {})
}

fn close_unanswered_tool_calls_inner(
    messages: &mut Vec<ChatMessage>,
    mut on_change: impl FnMut(MessageMutation),
) -> bool {
    let mut answered: HashSet<String> = HashSet::new();
    for msg in messages.iter() {
        if msg.role != MessageRole::Tool {
            continue;
        }
        for part in &msg.parts {
            if let ContentPart::ToolResult { tool_call_id, .. } = part {
                answered.insert(tool_call_id.clone());
            }
        }
    }

    let mut changed = false;
    let mut i = 0;
    while i < messages.len() {
        if messages[i].role != MessageRole::Assistant {
            i += 1;
            continue;
        }

        let unanswered: Vec<(String, String)> = messages[i]
            .parts
            .iter()
            .filter_map(|part| match part {
                ContentPart::ToolCall { id, name, .. } if !answered.contains(id) => {
                    Some((id.clone(), name.clone()))
                }
                _ => None,
            })
            .collect();

        if unanswered.is_empty() {
            i += 1;
            continue;
        }

        let synthetic_rows: Vec<ContentPart> = unanswered
            .iter()
            .map(|(id, name)| ContentPart::ToolResult {
                tool_call_id: id.clone(),
                content: format!("Tool \"{name}\" was cancelled before completion."),
                is_error: true,
            })
            .collect();

        if i + 1 < messages.len() && messages[i + 1].role == MessageRole::Tool {
            messages[i + 1].parts.extend(synthetic_rows);
            on_change(MessageMutation::Modified(i + 1));
        } else {
            messages.insert(
                i + 1,
                ChatMessage {
                    role: MessageRole::Tool,
                    parts: synthetic_rows,
                },
            );
            on_change(MessageMutation::Inserted(i + 1));
            i += 1;
        }

        for (id, _) in unanswered {
            answered.insert(id);
        }
        changed = true;
        i += 1;
    }

    changed
}

pub fn max_message_tokens(usable_input_tokens: u32) -> u32 {
    if usable_input_tokens <= 1 {
        return 1;
    }
    let half = (usable_input_tokens / 2).max(1);
    half.min(usable_input_tokens - 1)
}

pub fn cap_text_with_omission(text: &str, max_chars: usize) -> String {
    let total_chars = text.chars().count();
    if total_chars <= max_chars {
        return text.to_string();
    }
    if max_chars == 0 {
        return String::new();
    }
    let marker_probe = format!("\n... [{total_chars} characters omitted] ...\n");
    let marker_chars = marker_probe.chars().count();
    if max_chars <= marker_chars {
        return text.chars().take(max_chars).collect();
    }
    let keep = max_chars - marker_chars;
    let head_len = keep.div_ceil(2);
    let tail_len = keep - head_len;
    let omitted = total_chars.saturating_sub(head_len + tail_len);
    let head: String = text.chars().take(head_len).collect();
    let tail: String = text
        .chars()
        .skip(total_chars.saturating_sub(tail_len))
        .collect();
    format!("{head}\n... [{omitted} characters omitted] ...\n{tail}")
}

fn cap_string_to_tokens(text: &str, allowed_tokens: u32) -> String {
    if chars_to_tokens(text.chars().count()) <= allowed_tokens {
        return text.to_string();
    }
    if allowed_tokens == 0 {
        return String::new();
    }
    let max_chars = usize::try_from(allowed_tokens)
        .unwrap_or(usize::MAX)
        .saturating_mul(4);
    let capped = cap_text_with_omission(text, max_chars);
    if chars_to_tokens(capped.chars().count()) > allowed_tokens
        || capped.chars().count() >= text.chars().count()
    {
        return String::new();
    }
    capped
}

fn shrink_text_parts(parts: &mut [ContentPart], cap: u32) -> bool {
    let mut changed = false;
    for _ in 0..=parts.len() {
        let total = parts.iter().fold(0u32, |acc, part| {
            acc.saturating_add(estimate_part_tokens(part))
        });
        if total <= cap {
            break;
        }
        let largest = parts
            .iter()
            .enumerate()
            .filter_map(|(idx, part)| match part {
                ContentPart::Text { text } if !text.is_empty() => Some((idx, text.chars().count())),
                _ => None,
            })
            .max_by_key(|&(_, len)| len);
        let Some((idx, _)) = largest else {
            break;
        };
        let part_tokens = estimate_part_tokens(&parts[idx]);
        let other_tokens = total.saturating_sub(part_tokens);
        let allowed = cap.saturating_sub(other_tokens);
        if let ContentPart::Text { text } = &mut parts[idx] {
            let next = cap_string_to_tokens(text, allowed);
            if next == *text {
                break;
            }
            *text = next;
            changed = true;
        }
    }
    changed
}

fn shrink_tool_result_parts(parts: &mut [ContentPart], cap: u32) -> bool {
    let mut changed = false;
    for _ in 0..=parts.len() {
        let total = parts.iter().fold(0u32, |acc, part| {
            acc.saturating_add(estimate_part_tokens(part))
        });
        if total <= cap {
            break;
        }
        let largest = parts
            .iter()
            .enumerate()
            .filter_map(|(idx, part)| match part {
                ContentPart::ToolResult { content, .. } if !content.is_empty() => {
                    Some((idx, content.chars().count()))
                }
                _ => None,
            })
            .max_by_key(|&(_, len)| len);
        let Some((idx, _)) = largest else {
            break;
        };
        let part_tokens = estimate_part_tokens(&parts[idx]);
        let other_tokens = total.saturating_sub(part_tokens);
        let allowed = cap.saturating_sub(other_tokens);
        if let ContentPart::ToolResult { content, .. } = &mut parts[idx] {
            let next = cap_string_to_tokens(content, allowed);
            if next == *content {
                break;
            }
            *content = next;
            changed = true;
        }
    }
    changed
}

fn shrink_largest_json_string(value: &mut Value, allowed_tokens: u32) -> bool {
    fn find_largest(value: &Value) -> usize {
        match value {
            Value::String(s) => s.chars().count(),
            Value::Array(items) => items.iter().map(find_largest).max().unwrap_or(0),
            Value::Object(map) => map.values().map(find_largest).max().unwrap_or(0),
            _ => 0,
        }
    }

    fn shrink_first_matching(value: &mut Value, target_len: usize, allowed_tokens: u32) -> bool {
        match value {
            Value::String(s) if s.chars().count() == target_len => {
                let next = cap_string_to_tokens(s, allowed_tokens);
                if next == *s {
                    return false;
                }
                *s = next;
                true
            }
            Value::Array(items) => items
                .iter_mut()
                .any(|item| shrink_first_matching(item, target_len, allowed_tokens)),
            Value::Object(map) => map
                .values_mut()
                .any(|v| shrink_first_matching(v, target_len, allowed_tokens)),
            _ => false,
        }
    }

    let max_len = find_largest(value);
    if max_len == 0 {
        return false;
    }
    shrink_first_matching(value, max_len, allowed_tokens)
}

fn shrink_tool_call_arguments(parts: &mut [ContentPart], cap: u32) -> bool {
    let mut changed = false;
    for _ in 0..16 {
        let total = parts.iter().fold(0u32, |acc, part| {
            acc.saturating_add(estimate_part_tokens(part))
        });
        if total <= cap {
            break;
        }
        let largest = parts
            .iter()
            .enumerate()
            .filter_map(|(idx, part)| match part {
                ContentPart::ToolCall { .. } => Some((idx, estimate_part_tokens(part))),
                _ => None,
            })
            .max_by_key(|&(_, tokens)| tokens);
        let Some((idx, part_tokens)) = largest else {
            break;
        };
        let excess = total.saturating_sub(cap);
        let allowed = part_tokens.saturating_sub(excess).saturating_sub(4);
        if let ContentPart::ToolCall { arguments, .. } = &mut parts[idx] {
            if !shrink_largest_json_string(arguments, allowed) {
                break;
            }
            changed = true;
        }
    }
    changed
}

fn replace_oversized_images(parts: &mut [ContentPart], cap: u32) -> bool {
    let mut changed = false;
    let total = parts.iter().fold(0u32, |acc, part| {
        acc.saturating_add(estimate_part_tokens(part))
    });
    if total <= cap {
        return false;
    }
    for part in parts.iter_mut() {
        let is_oversized_image = matches!(
            part,
            ContentPart::Image { base64_data, .. } if chars_to_tokens(base64_data.len()) > cap || total > cap
        );
        if is_oversized_image {
            let marker = "[image omitted]";
            let replacement = if chars_to_tokens(marker.len()) <= cap {
                marker.to_string()
            } else {
                String::new()
            };
            *part = ContentPart::Text { text: replacement };
            changed = true;
        }
    }
    changed
}

fn trim_message_to_cap(msg: &mut ChatMessage, cap: u32) -> Option<u32> {
    let mut changed = false;
    changed |= shrink_text_parts(&mut msg.parts, cap);
    changed |= shrink_tool_result_parts(&mut msg.parts, cap);
    changed |= shrink_tool_call_arguments(&mut msg.parts, cap);
    changed |= replace_oversized_images(&mut msg.parts, cap);
    if estimate_tokens(msg) > cap {
        changed |= shrink_text_parts(&mut msg.parts, cap);
    }
    if changed {
        Some(estimate_tokens(msg))
    } else {
        None
    }
}

pub fn trim_oversized_messages(
    messages: &mut [ChatMessage],
    usable_input_tokens: u32,
) -> Vec<(usize, u32)> {
    let cap = max_message_tokens(usable_input_tokens);
    let mut trims = Vec::new();
    for (idx, msg) in messages.iter_mut().enumerate() {
        if estimate_tokens(msg) <= cap {
            continue;
        }
        if let Some(tokens_after) = trim_message_to_cap(msg, cap) {
            trims.push((idx, tokens_after));
        }
    }
    trims
}

pub fn strip_unsupported_images(messages: &mut [ChatMessage], supports_vision: bool) -> usize {
    if supports_vision {
        return 0;
    }
    let mut removed = 0usize;
    for msg in messages.iter_mut() {
        let before = msg.parts.len();
        msg.parts.retain(|part| {
            !matches!(
                part,
                ContentPart::Image { .. } | ContentPart::Artifact { .. }
            )
        });
        let delta = before - msg.parts.len();
        if delta > 0 {
            removed += delta;
            if msg.parts.is_empty() && msg.role == MessageRole::User {
                msg.parts.push(ContentPart::Text {
                    text: "[image omitted]".to_string(),
                });
            }
        }
    }
    removed
}

fn role_as_str(role: MessageRole) -> &'static str {
    match role {
        MessageRole::System => "system",
        MessageRole::User => "user",
        MessageRole::Assistant => "assistant",
        MessageRole::Tool => "tool",
    }
}

fn extract_search_text(msg: &ChatMessage) -> String {
    let mut chunks = Vec::new();
    for part in &msg.parts {
        match part {
            ContentPart::Text { text } if !text.trim().is_empty() => chunks.push(text.as_str()),
            ContentPart::ToolResult { content, .. } if !content.trim().is_empty() => {
                chunks.push(content.as_str())
            }
            _ => {}
        }
    }
    chunks.join("\n")
}

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| i64::try_from(d.as_millis()).unwrap_or(i64::MAX))
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use seri_storage::models::{CreateSessionInput, GENERAL_PROJECT_ID};

    fn text_msg(role: MessageRole, text: &str) -> ChatMessage {
        ChatMessage {
            role,
            parts: vec![ContentPart::Text {
                text: text.to_string(),
            }],
        }
    }

    #[test]
    fn active_window_prepends_recap_without_deleting_archive_history() {
        let mut archive = ConversationArchive::from_messages(vec![
            text_msg(MessageRole::User, "msg 0"),
            text_msg(MessageRole::Assistant, "msg 1"),
            text_msg(MessageRole::User, "msg 2"),
            text_msg(MessageRole::Assistant, "msg 3"),
        ]);
        let recap = text_msg(
            MessageRole::User,
            "[Compacted history — 2 earlier messages condensed]\nGoal: test",
        );
        archive.apply_recap(recap.clone(), 2).unwrap();

        assert_eq!(archive.messages.len(), 4);
        assert_eq!(archive.compact.window_start, 2);
        let window = archive.active_window();
        assert_eq!(window.len(), 3);
        assert_eq!(window[0], recap);
        assert_eq!(window[1], archive.messages[2]);
        assert_eq!(window[2], archive.messages[3]);

        let recap2 = text_msg(
            MessageRole::User,
            "[Compacted history — 2 earlier messages condensed]\nGoal: test 2",
        );
        archive.apply_recap(recap2.clone(), 2).unwrap();
        assert_eq!(archive.messages.len(), 4);
        assert_eq!(archive.compact.window_start, 3);
        let window2 = archive.active_window();
        assert_eq!(window2.len(), 2);
        assert_eq!(window2[0], recap2);
        assert_eq!(window2[1], archive.messages[3]);
    }

    #[test]
    fn drop_incomplete_tool_calls_strips_malformed_calls_orphaned_results_and_empty_messages() {
        let mut messages = vec![
            text_msg(MessageRole::User, "run tools"),
            ChatMessage {
                role: MessageRole::Assistant,
                parts: vec![
                    ContentPart::ToolCall {
                        id: "bad-1".to_string(),
                        name: "read_file".to_string(),
                        arguments: json!("truncated json"),
                    },
                    ContentPart::ToolCall {
                        id: "good-1".to_string(),
                        name: "read_file".to_string(),
                        arguments: json!({"path": "a.rs"}),
                    },
                ],
            },
            ChatMessage {
                role: MessageRole::Tool,
                parts: vec![
                    ContentPart::ToolResult {
                        tool_call_id: "bad-1".to_string(),
                        content: "error".to_string(),
                        is_error: true,
                    },
                    ContentPart::ToolResult {
                        tool_call_id: "good-1".to_string(),
                        content: "ok".to_string(),
                        is_error: false,
                    },
                ],
            },
            ChatMessage {
                role: MessageRole::Assistant,
                parts: vec![ContentPart::ToolCall {
                    id: "bad-only".to_string(),
                    name: "bash".to_string(),
                    arguments: json!(["not", "object"]),
                }],
            },
            ChatMessage {
                role: MessageRole::Tool,
                parts: vec![ContentPart::ToolResult {
                    tool_call_id: "orphan-99".to_string(),
                    content: "stray".to_string(),
                    is_error: false,
                }],
            },
        ];

        assert!(drop_incomplete_tool_calls(&mut messages, 0));
        assert_eq!(messages.len(), 3);
        assert_eq!(messages[1].parts.len(), 1);
        assert!(matches!(
            &messages[1].parts[0],
            ContentPart::ToolCall { id, .. } if id == "good-1"
        ));
        assert_eq!(messages[2].parts.len(), 1);
        assert!(matches!(
            &messages[2].parts[0],
            ContentPart::ToolResult { tool_call_id, .. } if tool_call_id == "good-1"
        ));
    }

    #[test]
    fn close_unanswered_tool_calls_inserts_or_appends_synthetic_error_results() {
        let mut messages = vec![
            ChatMessage {
                role: MessageRole::Assistant,
                parts: vec![ContentPart::ToolCall {
                    id: "call-1".to_string(),
                    name: "read_file".to_string(),
                    arguments: json!({"path": "a.rs"}),
                }],
            },
            text_msg(MessageRole::User, "next"),
            ChatMessage {
                role: MessageRole::Assistant,
                parts: vec![
                    ContentPart::ToolCall {
                        id: "call-2".to_string(),
                        name: "grep".to_string(),
                        arguments: json!({"pattern": "foo"}),
                    },
                    ContentPart::ToolCall {
                        id: "call-3".to_string(),
                        name: "glob".to_string(),
                        arguments: json!({"pattern": "*.rs"}),
                    },
                ],
            },
            ChatMessage {
                role: MessageRole::Tool,
                parts: vec![ContentPart::ToolResult {
                    tool_call_id: "call-2".to_string(),
                    content: "matched".to_string(),
                    is_error: false,
                }],
            },
        ];

        assert!(close_unanswered_tool_calls(&mut messages));
        assert_eq!(messages.len(), 5);
        assert_eq!(messages[1].role, MessageRole::Tool);
        assert!(matches!(
            &messages[1].parts[0],
            ContentPart::ToolResult { tool_call_id, is_error: true, content }
            if tool_call_id == "call-1" && content.contains("cancelled before completion")
        ));
        assert_eq!(messages[4].parts.len(), 2);
        assert!(matches!(
            &messages[4].parts[1],
            ContentPart::ToolResult { tool_call_id, is_error: true, .. }
            if tool_call_id == "call-3"
        ));
        assert!(!close_unanswered_tool_calls(&mut messages));
    }

    #[test]
    fn trim_oversized_messages_caps_text_first_and_replaces_oversized_media() {
        let mut messages = vec![
            text_msg(MessageRole::User, &"x".repeat(4_000)),
            ChatMessage {
                role: MessageRole::User,
                parts: vec![
                    ContentPart::Text {
                        text: "look at this".to_string(),
                    },
                    ContentPart::Image {
                        media_type: "image/png".to_string(),
                        base64_data: "A".repeat(4_000),
                    },
                ],
            },
            text_msg(MessageRole::Assistant, "small reply"),
        ];

        let trims = trim_oversized_messages(&mut messages, 400);
        assert_eq!(trims.len(), 2);
        assert_eq!(trims[0].0, 0);
        assert!(trims[0].1 <= 200);
        assert_eq!(trims[1].0, 1);
        assert!(trims[1].1 <= 200);
        assert!(matches!(
            &messages[0].parts[0],
            ContentPart::Text { text } if text.contains("characters omitted")
        ));
        assert!(matches!(
            &messages[1].parts[1],
            ContentPart::Text { text } if text == "[image omitted]"
        ));
    }

    #[test]
    fn strip_unsupported_images_removes_images_when_vision_disabled() {
        let mut messages = vec![ChatMessage {
            role: MessageRole::User,
            parts: vec![
                ContentPart::Image {
                    media_type: "image/png".to_string(),
                    base64_data: "AAAA".to_string(),
                },
                ContentPart::Text {
                    text: "caption".to_string(),
                },
            ],
        }];

        assert_eq!(strip_unsupported_images(&mut messages, true), 0);
        assert_eq!(messages[0].parts.len(), 2);

        assert_eq!(strip_unsupported_images(&mut messages, false), 1);
        assert_eq!(messages[0].parts.len(), 1);
        assert!(matches!(&messages[0].parts[0], ContentPart::Text { text } if text == "caption"));
    }

    #[test]
    fn archive_roundtrips_through_sqlite_with_compact_cursor() {
        let db = Database::open_in_memory().unwrap();
        let session = db
            .create_session(CreateSessionInput {
                project_id: GENERAL_PROJECT_ID.to_string(),
                title: Some("Archive DB test".to_string()),
            })
            .unwrap();

        let mut archive = ConversationArchive::from_messages(vec![
            text_msg(MessageRole::User, "hello"),
            text_msg(MessageRole::Assistant, "hi there"),
        ]);
        let recap = text_msg(
            MessageRole::User,
            "[Compacted history — 1 earlier messages condensed]\nGoal: greet",
        );
        archive.apply_recap(recap, 1).unwrap();
        archive
            .persist_to_db(&db, &session.id, &HashSet::new())
            .unwrap();

        let reloaded = ConversationArchive::load_from_db(&db, &session.id).unwrap();
        assert_eq!(reloaded, archive);
    }

    #[test]
    fn artifact_part_roundtrips_sqlite_as_lightweight_ref_and_strips_without_vision() {
        let db = Database::open_in_memory().unwrap();
        let session = db
            .create_session(CreateSessionInput {
                project_id: GENERAL_PROJECT_ID.to_string(),
                title: Some("Artifact roundtrip".to_string()),
            })
            .unwrap();

        let sha = "f".repeat(64);
        let archive = ConversationArchive::from_messages(vec![ChatMessage {
            role: MessageRole::User,
            parts: vec![
                ContentPart::Text {
                    text: "Check screenshot".to_string(),
                },
                ContentPart::Artifact {
                    sha256: sha.clone(),
                    mime: "image/png".to_string(),
                    bytes: 4096,
                },
            ],
        }]);
        archive
            .persist_to_db(&db, &session.id, &HashSet::new())
            .unwrap();

        let stored = db.load_session_messages(&session.id).unwrap();
        assert_eq!(stored[0].json["parts"][1]["type"], "artifact");
        assert_eq!(stored[0].json["parts"][1]["sha256"], sha);
        assert_eq!(stored[0].json["parts"][1]["mime"], "image/png");
        assert_eq!(stored[0].json["parts"][1]["bytes"], 4096);

        let mut reloaded = ConversationArchive::load_from_db(&db, &session.id).unwrap();
        assert_eq!(reloaded, archive);
        assert_eq!(strip_unsupported_images(&mut reloaded.messages, false), 1);
        assert_eq!(reloaded.messages[0].parts.len(), 1);
    }

    #[test]
    fn from_stored_rows_preserves_timestamps_without_db_reload_and_builds_incremental_rows() {
        let db = Database::open_in_memory().unwrap();
        let source_session = db
            .create_session(CreateSessionInput {
                project_id: GENERAL_PROJECT_ID.to_string(),
                title: Some("Timestamp source".to_string()),
            })
            .unwrap();
        let target_session = db
            .create_session(CreateSessionInput {
                project_id: GENERAL_PROJECT_ID.to_string(),
                title: Some("Timestamp target".to_string()),
            })
            .unwrap();

        let seed_rows = vec![
            StoredMessage {
                seq: 0,
                role: "user".to_string(),
                json: serde_json::to_value(text_msg(MessageRole::User, "first")).unwrap(),
                search_text: "first".to_string(),
                created_at_ms: 1_700_000_001_000,
            },
            StoredMessage {
                seq: 1,
                role: "assistant".to_string(),
                json: serde_json::to_value(text_msg(MessageRole::Assistant, "second")).unwrap(),
                search_text: "second".to_string(),
                created_at_ms: 1_700_000_002_000,
            },
        ];
        db.save_session_turn_state(&source_session.id, &seed_rows, 0, None, &HashSet::new())
            .unwrap();

        let mut archive = ConversationArchive::load_from_db(&db, &source_session.id).unwrap();
        assert_eq!(archive.persisted_len(), 2);
        assert_eq!(archive.dirty_from(), 2);
        assert_eq!(archive.message_created_at_ms(0), Some(1_700_000_001_000));
        assert_eq!(archive.message_created_at_ms(1), Some(1_700_000_002_000));
        assert_eq!(archive.message_created_at_ms(2), None);

        archive.push(text_msg(MessageRole::User, "third"));
        archive.push(text_msg(MessageRole::Assistant, "fourth"));
        assert_eq!(archive.persisted_len(), 2);
        assert_eq!(archive.dirty_from(), 2);

        let ts2 = archive.message_created_at_ms(2).unwrap();
        let ts3 = archive.message_created_at_ms(3).unwrap();
        assert!(ts2 > 1_700_000_002_000);
        assert!(ts3 >= ts2);

        let delta_rows = archive
            .build_stored_rows_from(archive.dirty_from())
            .unwrap();
        assert_eq!(delta_rows.len(), 2);
        assert_eq!(delta_rows[0].seq, 2);
        assert_eq!(delta_rows[0].created_at_ms, ts2);
        assert_eq!(delta_rows[1].seq, 3);
        assert_eq!(delta_rows[1].created_at_ms, ts3);

        // Incremental persistence into source_session appends only seq 2..4 while
        // preserving seq 0..2 timestamps intact.
        archive
            .persist_to_db(&db, &source_session.id, &HashSet::new())
            .unwrap();
        let source_persisted = db.load_session_messages(&source_session.id).unwrap();
        assert_eq!(source_persisted.len(), 4);
        assert_eq!(source_persisted[0].created_at_ms, 1_700_000_001_000);
        assert_eq!(source_persisted[1].created_at_ms, 1_700_000_002_000);
        assert_eq!(source_persisted[2].created_at_ms, ts2);
        assert_eq!(source_persisted[3].created_at_ms, ts3);

        // Persisting into a brand-new empty session falls back cleanly and proves
        // persist_to_db uses in-memory timestamps rather than reloading rows from SQLite.
        archive
            .persist_to_db(&db, &target_session.id, &HashSet::new())
            .unwrap();
        let persisted = db.load_session_messages(&target_session.id).unwrap();
        assert_eq!(persisted.len(), 4);
        assert_eq!(persisted[0].created_at_ms, 1_700_000_001_000);
        assert_eq!(persisted[1].created_at_ms, 1_700_000_002_000);
        assert_eq!(persisted[2].created_at_ms, ts2);
        assert_eq!(persisted[3].created_at_ms, ts3);

        archive.mark_persisted();
        assert_eq!(archive.persisted_len(), 4);
        assert_eq!(archive.dirty_from(), 4);
        assert!(archive
            .build_stored_rows_from(archive.dirty_from())
            .unwrap()
            .is_empty());
    }

    #[test]
    fn dirty_from_tracks_push_mutate_trim_compact_truncate_and_tool_cleanup() {
        let stored: Vec<StoredMessage> = (0..4)
            .map(|i| {
                let role = if i % 2 == 0 {
                    MessageRole::User
                } else {
                    MessageRole::Assistant
                };
                let msg = text_msg(role, &format!("msg {i}"));
                StoredMessage {
                    seq: i as i64,
                    role: role_as_str(role).to_string(),
                    json: serde_json::to_value(&msg).unwrap(),
                    search_text: format!("msg {i}"),
                    created_at_ms: 1_700_000_000_000 + i as i64 * 1000,
                }
            })
            .collect();

        let mut archive =
            ConversationArchive::from_stored_rows("sess-1", &stored, 0, None).unwrap();
        assert_eq!(archive.dirty_from(), 4);
        assert_eq!(archive.persisted_len(), 4);

        // Push marks only the newly appended suffix dirty.
        archive.push(text_msg(MessageRole::User, &"z".repeat(4_000)));
        assert_eq!(archive.dirty_from(), 4);
        archive.mark_persisted();
        assert_eq!(archive.dirty_from(), 5);
        assert_eq!(archive.persisted_len(), 5);

        // Populate token cache before mutations.
        let _ = archive.estimate_active_window_tokens();
        assert!(archive.cached_token_estimate(2).is_some());
        assert!(archive.cached_token_estimate(3).is_some());

        // Replace preserves timestamp, clears token cache, and lowers dirty_from.
        let orig_ts3 = archive.message_created_at_ms(3);
        archive.replace_message(3, text_msg(MessageRole::Assistant, "replaced 3"));
        assert_eq!(archive.dirty_from(), 3);
        assert_eq!(archive.message_created_at_ms(3), orig_ts3);
        assert_eq!(archive.cached_token_estimate(3), None);
        archive.mark_persisted();

        // In-place mutation lowers dirty_from and invalidates that slot's token cache.
        archive.mutate_message(2, |m| {
            m.parts = vec![ContentPart::Text {
                text: "mutated 2".to_string(),
            }];
        });
        assert_eq!(archive.dirty_from(), 2);
        assert_eq!(archive.cached_token_estimate(2), None);
        archive.mark_persisted();

        // Live trimming lowers dirty_from to the trimmed index and updates the cache.
        let trims = archive.trim_live_oversized(400);
        assert_eq!(trims.len(), 1);
        assert_eq!(trims[0].0, 4);
        assert_eq!(archive.dirty_from(), 4);
        assert_eq!(archive.cached_token_estimate(4), Some(trims[0].1));
        archive.mark_persisted();

        // Compaction conservatively marks dirty_from = 0.
        let recap = text_msg(
            MessageRole::User,
            "[Compacted history — 2 earlier messages condensed]\nGoal: compact",
        );
        archive.apply_recap(recap, 2).unwrap();
        assert_eq!(archive.dirty_from(), 0);
        archive.mark_persisted();
        assert_eq!(archive.dirty_from(), 5);

        // Truncate lowers dirty_from and resets invalid compact cursor.
        archive.truncate(1);
        assert_eq!(archive.messages.len(), 1);
        assert_eq!(archive.dirty_from(), 1);
        assert_eq!(archive.message_created_at_ms(1), None);
        assert!(!archive.compact.is_compacted());
        archive.mark_persisted();

        // Archive-aware tool call cleanup keeps metadata aligned and updates dirty_from.
        archive.push(ChatMessage {
            role: MessageRole::Assistant,
            parts: vec![
                ContentPart::ToolCall {
                    id: "bad-call".to_string(),
                    name: "read_file".to_string(),
                    arguments: json!("truncated"),
                },
                ContentPart::ToolCall {
                    id: "good-call".to_string(),
                    name: "read_file".to_string(),
                    arguments: json!({"path": "lib.rs"}),
                },
            ],
        });
        archive.mark_persisted();
        assert!(archive.drop_incomplete_tool_calls());
        assert_eq!(archive.dirty_from(), 1);
        archive.mark_persisted();
        assert!(archive.close_unanswered_tool_calls());
        assert_eq!(archive.dirty_from(), 2);
        assert_eq!(archive.messages.len(), 3);
        assert!(archive.message_created_at_ms(2).is_some());
    }

    #[test]
    fn cached_token_estimates_match_uncached_across_parts_and_compaction() {
        let mut archive = ConversationArchive::from_messages(vec![
            text_msg(
                MessageRole::User,
                "Inspect the workspace and analyze files.",
            ),
            ChatMessage {
                role: MessageRole::Assistant,
                parts: vec![
                    ContentPart::Text {
                        text: "Calling tools now.".to_string(),
                    },
                    ContentPart::ToolCall {
                        id: "tc-1".to_string(),
                        name: "edit_file".to_string(),
                        arguments: json!({
                            "path": "src/main.rs",
                            "old_text": "fn main() {}",
                            "new_text": "fn main() { println!(\"hello\"); }",
                            "nested": {"flags": [1, 2, 3, true, null]}
                        }),
                    },
                ],
            },
            ChatMessage {
                role: MessageRole::Tool,
                parts: vec![ContentPart::ToolResult {
                    tool_call_id: "tc-1".to_string(),
                    content: "Edited src/main.rs successfully.".to_string(),
                    is_error: false,
                }],
            },
            ChatMessage {
                role: MessageRole::User,
                parts: vec![
                    ContentPart::Image {
                        media_type: "image/png".to_string(),
                        base64_data: "A".repeat(512),
                    },
                    ContentPart::Artifact {
                        sha256: "a".repeat(64),
                        mime: "image/png".to_string(),
                        bytes: 150_000,
                    },
                ],
            },
        ]);

        let expected_initial = estimate_window_tokens(&archive.active_window());
        assert_eq!(archive.estimate_active_window_tokens(), expected_initial);
        for idx in 0..archive.messages.len() {
            assert_eq!(
                archive.cached_token_estimate(idx),
                Some(estimate_tokens(&archive.messages[idx]))
            );
        }

        // Second call hits cache and matches uncached identically.
        assert_eq!(archive.estimate_active_window_tokens(), expected_initial);

        // Mutating a message invalidates its cache entry and recomputes accurately.
        archive.mutate_message(1, |msg| {
            msg.parts.push(ContentPart::Text {
                text: "Additional explanation for the edit.".to_string(),
            });
        });
        assert_eq!(archive.cached_token_estimate(1), None);
        let expected_mutated = estimate_window_tokens(&archive.active_window());
        assert_eq!(archive.estimate_active_window_tokens(), expected_mutated);
        assert_eq!(
            archive.cached_token_estimate(1),
            Some(estimate_tokens(&archive.messages[1]))
        );

        // Compaction window calculation matches uncached estimate identically.
        let recap = text_msg(
            MessageRole::User,
            "[Compacted history — 2 earlier messages condensed]\nGoal: edit main.rs",
        );
        archive.apply_recap(recap, 2).unwrap();
        let expected_compacted = estimate_window_tokens(&archive.active_window());
        assert_eq!(archive.estimate_active_window_tokens(), expected_compacted);

        // Oversized message trimming keeps cached estimate in sync with uncached estimate.
        archive.push(text_msg(MessageRole::User, &"x".repeat(4_000)));
        let trims = archive.trim_live_oversized(400);
        assert_eq!(trims.len(), 2);
        for (idx, after) in trims {
            assert_eq!(archive.cached_token_estimate(idx), Some(after));
            assert_eq!(
                archive.cached_token_estimate(idx),
                Some(estimate_tokens(&archive.messages[idx]))
            );
        }
        let expected_trimmed = estimate_window_tokens(&archive.active_window());
        assert_eq!(archive.estimate_active_window_tokens(), expected_trimmed);
    }
}
