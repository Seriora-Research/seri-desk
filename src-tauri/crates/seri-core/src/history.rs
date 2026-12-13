use std::collections::{HashMap, HashSet};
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

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct ConversationArchive {
    pub messages: Vec<ChatMessage>,
    pub compact: CompactCursor,
}

impl ConversationArchive {
    pub fn new(messages: Vec<ChatMessage>, compact: CompactCursor) -> Result<Self, CoreError> {
        compact.validate(messages.len())?;
        Ok(Self { messages, compact })
    }

    pub fn from_messages(messages: Vec<ChatMessage>) -> Self {
        Self {
            messages,
            compact: CompactCursor::full(),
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
        self.messages.push(message);
    }

    pub fn apply_recap(
        &mut self,
        recap_msg: ChatMessage,
        window_evict_boundary: usize,
    ) -> Result<(), CoreError> {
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
        Ok(())
    }

    pub fn trim_live_oversized(&mut self, usable_input_tokens: u32) -> Vec<(usize, u32)> {
        let start = if self.compact.is_compacted() {
            self.compact.window_start.min(self.messages.len())
        } else {
            0
        };
        let trims = trim_oversized_messages(&mut self.messages[start..], usable_input_tokens);
        trims
            .into_iter()
            .map(|(rel_idx, tokens_after)| (start + rel_idx, tokens_after))
            .collect()
    }

    pub fn load_from_db(db: &Database, session_id: &str) -> Result<Self, CoreError> {
        let stored = db.load_session_messages(session_id)?;
        let compact_state = db.load_session_compact_state(session_id)?;
        Self::from_stored_rows(
            session_id,
            &stored,
            compact_state.window_start,
            compact_state.recap_json,
        )
    }

    pub fn from_stored_rows(
        session_id: &str,
        stored: &[StoredMessage],
        compact_window_start: usize,
        compact_recap_json: Option<Value>,
    ) -> Result<Self, CoreError> {
        let mut messages = Vec::with_capacity(stored.len());
        for row in stored {
            let msg: ChatMessage = serde_json::from_value(row.json.clone()).map_err(|err| {
                CoreError::InvalidState(format!(
                    "failed to deserialize message seq {} in session '{}': {err}",
                    row.seq, session_id
                ))
            })?;
            messages.push(msg);
        }
        let compact = CompactCursor {
            window_start: compact_window_start.min(messages.len()),
            recap_json: compact_recap_json,
        };
        Self::new(messages, compact)
    }

    pub fn persist_to_db(
        &self,
        db: &Database,
        session_id: &str,
        withheld_tool_call_ids: &HashSet<String>,
    ) -> Result<(), CoreError> {
        let existing_timestamps: HashMap<i64, i64> = db
            .load_session_messages(session_id)?
            .into_iter()
            .map(|row| (row.seq, row.created_at_ms))
            .collect();
        let now = now_ms();
        let mut rows = Vec::with_capacity(self.messages.len());
        for (idx, msg) in self.messages.iter().enumerate() {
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
                created_at_ms: existing_timestamps.get(&seq).copied().unwrap_or(now),
            });
        }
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

pub fn drop_incomplete_tool_calls(messages: &mut Vec<ChatMessage>, window_start: usize) -> bool {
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
                if messages[idx].parts.len() != before_len {
                    changed = true;
                }
                if messages[idx].parts.is_empty() {
                    changed = true;
                    messages.remove(idx);
                } else {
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
        } else {
            messages.insert(
                i + 1,
                ChatMessage {
                    role: MessageRole::Tool,
                    parts: synthetic_rows,
                },
            );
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
        let mut changed = false;
        changed |= shrink_text_parts(&mut msg.parts, cap);
        changed |= shrink_tool_result_parts(&mut msg.parts, cap);
        changed |= shrink_tool_call_arguments(&mut msg.parts, cap);
        changed |= replace_oversized_images(&mut msg.parts, cap);
        if estimate_tokens(msg) > cap {
            changed |= shrink_text_parts(&mut msg.parts, cap);
        }
        if changed {
            trims.push((idx, estimate_tokens(msg)));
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
}
