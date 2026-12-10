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

#[derive(Debug, Default)]
pub struct SseParser {
    line_buf: Vec<u8>,
    event_name: Option<String>,
    data_lines: Vec<String>,
}

impl SseParser {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn push_str(&mut self, chunk: &str) -> Vec<SseEvent> {
        self.push_bytes(chunk.as_bytes())
    }

    pub fn push_bytes(&mut self, bytes: &[u8]) -> Vec<SseEvent> {
        self.line_buf.extend_from_slice(bytes);
        let mut events = Vec::new();
        let mut consumed = 0;

        while let Some(rel_nl) = self.line_buf[consumed..].iter().position(|&b| b == b'\n') {
            let line_end = consumed + rel_nl;
            let raw_line = &self.line_buf[consumed..line_end];
            let trimmed = raw_line.strip_suffix(b"\r").unwrap_or(raw_line);
            let line = String::from_utf8_lossy(trimmed).into_owned();
            if let Some(event) = self.process_line(&line) {
                events.push(event);
            }
            consumed = line_end + 1;
        }

        if consumed > 0 {
            self.line_buf.drain(..consumed);
        }

        events
    }

    pub fn finish(&mut self) -> Vec<SseEvent> {
        let mut events = Vec::new();
        if !self.line_buf.is_empty() {
            let raw = std::mem::take(&mut self.line_buf);
            let trimmed = raw.strip_suffix(b"\r").unwrap_or(&raw);
            let line = String::from_utf8_lossy(trimmed).into_owned();
            if let Some(event) = self.process_line(&line) {
                events.push(event);
            }
        }
        if let Some(event) = self.flush_event() {
            events.push(event);
        }
        events
    }

    fn process_line(&mut self, line: &str) -> Option<SseEvent> {
        if line.is_empty() {
            return self.flush_event();
        }
        if line.starts_with(':') {
            return None;
        }

        let (field, raw_value) = match line.split_once(':') {
            Some((field, rest)) => (field, rest.strip_prefix(' ').unwrap_or(rest)),
            None => (line, ""),
        };

        match field {
            "event" => {
                self.event_name = Some(raw_value.to_string());
            }
            "data" => {
                self.data_lines.push(raw_value.to_string());
            }
            _ => {}
        }

        None
    }

    fn flush_event(&mut self) -> Option<SseEvent> {
        if self.data_lines.is_empty() {
            self.event_name = None;
            return None;
        }
        let data = self.data_lines.join("\n");
        self.data_lines.clear();
        let event = self.event_name.take();
        Some(SseEvent { event, data })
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
}
