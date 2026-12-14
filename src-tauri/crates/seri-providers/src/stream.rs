use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::stall::StallConfig;
use crate::types::{
    CredentialKind, ProviderCapabilities, ReasoningEffort, ReasoningSupport, TokenUsage,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum MessageRole {
    System,
    User,
    Assistant,
    Tool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum ContentPart {
    Text {
        text: String,
    },
    Image {
        media_type: String,
        base64_data: String,
    },
    Artifact {
        sha256: String,
        mime: String,
        bytes: u64,
    },
    ToolCall {
        id: String,
        name: String,
        arguments: Value,
    },
    ToolResult {
        tool_call_id: String,
        content: String,
        is_error: bool,
    },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ChatMessage {
    pub role: MessageRole,
    pub parts: Vec<ContentPart>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ToolDefinition {
    pub name: String,
    pub description: String,
    pub parameters: Value,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct OpenRouterOptions {
    pub session_id: Option<String>,
    pub provider_order: Option<Vec<String>>,
}

#[derive(Debug, Clone)]
pub struct StreamRequest {
    pub provider_id: String,
    pub model_id: String,
    pub credential_kind: CredentialKind,
    pub base_url: String,
    pub api_key: Option<String>,
    pub extra_headers: BTreeMap<String, String>,
    pub system_prompt: Option<String>,
    pub messages: Vec<ChatMessage>,
    pub tools: Vec<ToolDefinition>,
    pub max_output_tokens: Option<u32>,
    pub temperature: Option<f32>,
    pub seed: Option<u64>,
    pub reasoning_effort: Option<ReasoningEffort>,
    pub capabilities: ProviderCapabilities,
    pub reasoning_support: ReasoningSupport,
    pub openrouter: Option<OpenRouterOptions>,
    pub service_tier: Option<String>,
    pub ollama_num_ctx: Option<u32>,
    pub openrouter_sort: Option<String>,
    pub stall: StallConfig,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum FinishReason {
    Stop,
    ToolCalls,
    Length,
    Refusal,
    Other(String),
}

#[derive(Debug, Clone, PartialEq)]
pub enum StreamChunk {
    Hold,
    TextDelta(String),
    ReasoningDelta(String),
    ToolCallDelta {
        index: usize,
        id: Option<String>,
        name: Option<String>,
        arguments_delta: String,
    },
    ToolCallComplete {
        id: String,
        name: String,
        arguments: Value,
    },
    Usage {
        usage: TokenUsage,
        actual_cost_usd: Option<f64>,
        served_provider: Option<String>,
    },
    Refusal(String),
    Done {
        finish_reason: FinishReason,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum StreamPulse {
    Hold,
    Output,
    Complete,
}

impl StreamChunk {
    pub(crate) fn pulse(&self) -> StreamPulse {
        match self {
            Self::Hold => StreamPulse::Hold,
            Self::TextDelta(text) | Self::ReasoningDelta(text) => {
                if text.is_empty() {
                    StreamPulse::Hold
                } else {
                    StreamPulse::Output
                }
            }
            Self::ToolCallDelta {
                id,
                name,
                arguments_delta,
                ..
            } => {
                if id.is_none() && name.is_none() && arguments_delta.is_empty() {
                    StreamPulse::Hold
                } else {
                    StreamPulse::Output
                }
            }
            Self::ToolCallComplete { .. } | Self::Usage { .. } | Self::Refusal(_) => {
                StreamPulse::Output
            }
            Self::Done { .. } => StreamPulse::Complete,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SseEvent {
    pub event: Option<String>,
    pub data: String,
}

impl SseEvent {
    pub fn is_done(&self) -> bool {
        self.data.trim() == "[DONE]"
    }
}

const MAX_RETAINED_BUFFER_BYTES: usize = 64 * 1024;
const SHRINK_BUFFER_TARGET_BYTES: usize = 4 * 1024;

#[derive(Debug, Default)]
struct SseFrameState {
    event_name: Option<String>,
    data_buf: String,
    has_data: bool,
}

impl SseFrameState {
    fn process_line_bytes(&mut self, line: &[u8]) -> Option<SseEvent> {
        if line.is_empty() {
            return self.flush_event();
        }
        if line[0] == b':' {
            return None;
        }

        let (field, raw_value) = match line.iter().position(|&b| b == b':') {
            Some(colon) => {
                let rest = &line[colon + 1..];
                let value = rest.strip_prefix(b" ").unwrap_or(rest);
                (&line[..colon], value)
            }
            None => (line, &[][..]),
        };

        match field {
            b"event" => match std::str::from_utf8(raw_value) {
                Ok(value) => match &mut self.event_name {
                    Some(existing) => {
                        existing.clear();
                        existing.push_str(value);
                    }
                    None => {
                        self.event_name = Some(value.to_owned());
                    }
                },
                Err(_) => {
                    let lossy = String::from_utf8_lossy(raw_value);
                    match &mut self.event_name {
                        Some(existing) => {
                            existing.clear();
                            existing.push_str(&lossy);
                        }
                        None => {
                            self.event_name = Some(lossy.into_owned());
                        }
                    }
                }
            },
            b"data" => {
                if self.has_data {
                    self.data_buf.push('\n');
                }
                match std::str::from_utf8(raw_value) {
                    Ok(value) => self.data_buf.push_str(value),
                    Err(_) => self.data_buf.push_str(&String::from_utf8_lossy(raw_value)),
                }
                self.has_data = true;
            }
            _ => {}
        }

        None
    }

    fn flush_event(&mut self) -> Option<SseEvent> {
        if !self.has_data {
            self.event_name = None;
            return None;
        }
        self.has_data = false;
        let data = self.data_buf.clone();
        self.data_buf.clear();
        if self.data_buf.capacity() > MAX_RETAINED_BUFFER_BYTES {
            self.data_buf.shrink_to(SHRINK_BUFFER_TARGET_BYTES);
        }
        let event = self.event_name.take();
        Some(SseEvent { event, data })
    }
}

#[derive(Debug, Default)]
pub struct SseParser {
    line_buf: Vec<u8>,
    cursor: usize,
    frame: SseFrameState,
}

impl SseParser {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn push_str(&mut self, chunk: &str) -> Vec<SseEvent> {
        self.push_bytes(chunk.as_bytes())
    }

    pub fn push_bytes(&mut self, bytes: &[u8]) -> Vec<SseEvent> {
        if bytes.is_empty() {
            return Vec::new();
        }
        self.line_buf.extend_from_slice(bytes);
        let mut events = Vec::new();

        while let Some(rel_nl) = self.line_buf[self.cursor..]
            .iter()
            .position(|&b| b == b'\n')
        {
            let line_end = self.cursor + rel_nl;
            let raw_line = &self.line_buf[self.cursor..line_end];
            let trimmed = raw_line.strip_suffix(b"\r").unwrap_or(raw_line);
            if let Some(event) = self.frame.process_line_bytes(trimmed) {
                events.push(event);
            }
            self.cursor = line_end + 1;
        }

        self.compact_buffer();
        events
    }

    pub fn finish(&mut self) -> Vec<SseEvent> {
        let mut events = Vec::new();
        if self.cursor < self.line_buf.len() {
            let raw = &self.line_buf[self.cursor..];
            let trimmed = raw.strip_suffix(b"\r").unwrap_or(raw);
            if let Some(event) = self.frame.process_line_bytes(trimmed) {
                events.push(event);
            }
        }
        self.line_buf.clear();
        self.cursor = 0;
        if let Some(event) = self.frame.flush_event() {
            events.push(event);
        }
        events
    }

    fn compact_buffer(&mut self) {
        if self.cursor >= self.line_buf.len() {
            self.line_buf.clear();
            self.cursor = 0;
            if self.line_buf.capacity() > MAX_RETAINED_BUFFER_BYTES {
                self.line_buf.shrink_to(SHRINK_BUFFER_TARGET_BYTES);
            }
        } else if self.cursor > self.line_buf.len() / 2 {
            let remaining = self.line_buf.len() - self.cursor;
            self.line_buf.copy_within(self.cursor.., 0);
            self.line_buf.truncate(remaining);
            self.cursor = 0;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sse_parser_handles_crlf_lf_multiline_data_events_comments_and_done() {
        let mut parser = SseParser::new();
        let mut events = parser.push_str(
            ": OPENROUTER PROCESSING\r\n\
             event: message_delta\r\n\
             data: line one\r\n\
             data: line two\r\n\
             \r\n\
             data: {\"ok\":true}\n\
             \n\
             data: [DONE]\n\n",
        );
        events.extend(parser.finish());

        assert_eq!(events.len(), 3);
        assert_eq!(events[0].event.as_deref(), Some("message_delta"));
        assert_eq!(events[0].data, "line one\nline two");
        assert!(!events[0].is_done());

        assert_eq!(events[1].event, None);
        assert_eq!(events[1].data, "{\"ok\":true}");

        assert!(events[2].is_done());
    }

    #[test]
    fn sse_parser_preserves_multibyte_utf8_across_arbitrary_byte_splits() {
        let mut parser = SseParser::new();
        let payload = "data: {\"text\":\"héllo 🚀\"}\n\n".as_bytes();
        let mut events = Vec::new();
        for chunk in payload.chunks(3) {
            events.extend(parser.push_bytes(chunk));
        }
        events.extend(parser.finish());

        assert_eq!(events.len(), 1);
        assert_eq!(events[0].data, "{\"text\":\"héllo 🚀\"}");
    }

    #[test]
    fn sse_parser_flushes_trailing_event_without_final_newline() {
        let mut parser = SseParser::new();
        assert!(parser.push_str("data: {\"partial\":1}").is_empty());
        let events = parser.finish();
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].data, "{\"partial\":1}");
    }

    #[test]
    fn sse_parser_handles_empty_data_event_reset_and_invalid_utf8_fallback() {
        let mut parser = SseParser::new();
        let mut events = parser.push_str(
            "event: ignored_without_data\n\n\
             data:\n\n\
             data:\n\
             data:\n\n\
             event: first\n\
             event: second\n\
             data: payload\n\n",
        );
        // Invalid UTF-8 bytes in both event and data fall back to lossy U+FFFD
        events.extend(parser.push_bytes(b"event: bad\xFFname\ndata: hi \xFF\xFE!\n\n"));
        events.extend(parser.finish());

        assert_eq!(events.len(), 4);
        assert_eq!(
            events[0],
            SseEvent {
                event: None,
                data: String::new(),
            }
        );
        assert_eq!(
            events[1],
            SseEvent {
                event: None,
                data: "\n".to_string(),
            }
        );
        assert_eq!(
            events[2],
            SseEvent {
                event: Some("second".to_string()),
                data: "payload".to_string(),
            }
        );
        assert_eq!(
            events[3],
            SseEvent {
                event: Some("bad\u{FFFD}name".to_string()),
                data: "hi \u{FFFD}\u{FFFD}!".to_string(),
            }
        );
    }

    #[test]
    fn sse_parser_handles_split_crlf_and_deferred_cursor_compaction() {
        let mut parser = SseParser::new();
        // First line completes (cursor advances), while a long partial second line keeps
        // cursor <= line_buf.len() / 2 so compaction is deferred without shifting bytes.
        let mut chunk1 = b"data: a\r\n\r\ndata: ".to_vec();
        chunk1.extend_from_slice(&[b'x'; 80]);
        chunk1.push(b'\r'); // CRLF split across chunks

        let ev1 = parser.push_bytes(&chunk1);
        assert_eq!(ev1.len(), 1);
        assert_eq!(ev1[0].data, "a");
        assert!(
            parser.cursor > 0 && parser.cursor <= parser.line_buf.len() / 2,
            "expected deferred compaction with cursor={}, len={}",
            parser.cursor,
            parser.line_buf.len()
        );

        let ev2 = parser.push_bytes(b"\n\r\n");
        assert_eq!(ev2.len(), 1);
        assert_eq!(ev2[0].data, "x".repeat(80));
        assert_eq!(parser.cursor, 0);
        assert!(parser.line_buf.is_empty());
    }

    #[test]
    fn sse_parser_handles_large_burst_with_cursor_compaction_and_buffer_reuse() {
        let mut parser = SseParser::new();
        let mut wire = Vec::new();
        let count = 500usize;
        for i in 0..count {
            let sep = if i % 2 == 0 { "\r\n" } else { "\n" };
            wire.extend_from_slice(format!(": keepalive {i}{sep}").as_bytes());
            wire.extend_from_slice(format!("event: chunk_{i}{sep}").as_bytes());
            wire.extend_from_slice(format!("data: line1-{i}-héllo 🚀{sep}").as_bytes());
            wire.extend_from_slice(format!("data: line2-{i}-世界{sep}").as_bytes());
            wire.extend_from_slice(sep.as_bytes());
        }

        let mut events = Vec::new();
        let chunk_sizes = [17usize, 37, 101, 29, 73, 211];
        let mut offset = 0;
        let mut idx = 0;
        while offset < wire.len() {
            let step = chunk_sizes[idx % chunk_sizes.len()];
            let end = (offset + step).min(wire.len());
            events.extend(parser.push_bytes(&wire[offset..end]));
            offset = end;
            idx += 1;
        }
        events.extend(parser.finish());

        assert_eq!(events.len(), count);
        for (i, ev) in events.iter().enumerate() {
            assert_eq!(ev.event.as_deref(), Some(format!("chunk_{i}").as_str()));
            assert_eq!(ev.data, format!("line1-{i}-héllo 🚀\nline2-{i}-世界"));
        }
        assert_eq!(parser.cursor, 0);
        assert!(parser.line_buf.is_empty());
        assert!(parser.frame.data_buf.capacity() > 0);

        // Oversized payload shrinks retained buffers back down cleanly
        let huge = "a".repeat(MAX_RETAINED_BUFFER_BYTES + 8192);
        let huge_events = parser.push_str(&format!("data: {huge}\n\ndata: tiny\n\n"));
        assert_eq!(huge_events.len(), 2);
        assert_eq!(huge_events[0].data.len(), huge.len());
        assert_eq!(huge_events[1].data, "tiny");
        assert!(parser.line_buf.capacity() <= MAX_RETAINED_BUFFER_BYTES);
        assert!(parser.frame.data_buf.capacity() <= MAX_RETAINED_BUFFER_BYTES);
    }
}
