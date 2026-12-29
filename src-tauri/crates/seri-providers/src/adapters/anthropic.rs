use std::collections::{BTreeMap, VecDeque};

use reqwest::{Client, RequestBuilder};
use serde_json::{json, Map, Value};

use crate::adapters::{
    apply_extra_headers, join_endpoint, merge_json_object, parse_tool_arguments,
    split_system_prompt_for_cache, SseDecoder,
};
use crate::error::ProviderError;
use crate::reasoning::build_reasoning_payload;
use crate::stream::{
    ChatMessage, ContentPart, FinishReason, MessageRole, SseEvent, StreamChunk, StreamRequest,
};
use crate::types::TokenUsage;

const DEFAULT_ANTHROPIC_VERSION: &str = "2023-06-01";
const DEFAULT_MAX_TOKENS: u32 = 4096;

pub(crate) fn build_request(
    client: &Client,
    req: &StreamRequest,
) -> Result<RequestBuilder, ProviderError> {
    let url = join_endpoint(&req.base_url, "messages");
    let body = build_body(req);

    let mut builder = client
        .post(url)
        .header("content-type", "application/json")
        .header("accept", "text/event-stream")
        .json(&body);

    if !req
        .extra_headers
        .keys()
        .any(|k| k.eq_ignore_ascii_case("anthropic-version"))
    {
        builder = builder.header("anthropic-version", DEFAULT_ANTHROPIC_VERSION);
    }

    if let Some(key) = req.api_key.as_deref().filter(|k| !k.is_empty()) {
        builder = builder.header("x-api-key", key);
    }

    let (merged_beta, filtered_headers) = extract_merged_anthropic_beta(&req.extra_headers);
    if let Some(beta) = merged_beta {
        builder = builder.header("anthropic-beta", beta);
    }

    apply_extra_headers(builder, &filtered_headers)
}

fn extract_merged_anthropic_beta(
    extra_headers: &BTreeMap<String, String>,
) -> (Option<String>, BTreeMap<String, String>) {
    let mut beta_flags: Vec<String> = Vec::new();
    let mut rest = BTreeMap::new();

    for (key, value) in extra_headers {
        if key.eq_ignore_ascii_case("anthropic-beta") {
            for flag in value.split(',').map(str::trim).filter(|s| !s.is_empty()) {
                if !beta_flags.iter().any(|existing| existing == flag) {
                    beta_flags.push(flag.to_string());
                }
            }
        } else {
            rest.insert(key.clone(), value.clone());
        }
    }

    let merged = (!beta_flags.is_empty()).then(|| beta_flags.join(","));
    (merged, rest)
}

pub(crate) fn build_body(req: &StreamRequest) -> Value {
    let mut body = Map::new();
    body.insert("model".to_string(), json!(req.model_id));
    body.insert("stream".to_string(), json!(true));

    let max_tokens = if req.capabilities.supports_max_output_tokens {
        req.max_output_tokens.unwrap_or(DEFAULT_MAX_TOKENS)
    } else {
        DEFAULT_MAX_TOKENS
    };
    body.insert("max_tokens".to_string(), json!(max_tokens));

    let mut system_blocks = Vec::new();
    if let Some(system) = req.system_prompt.as_deref().filter(|s| !s.is_empty()) {
        system_blocks.push(system.to_string());
    }

    let mut messages = Vec::new();
    for msg in &req.messages {
        encode_message(
            msg,
            req.capabilities.supports_vision,
            &mut system_blocks,
            &mut messages,
        );
    }

    let use_cache_control = req.capabilities.supports_prompt_cache_pinning;

    if !system_blocks.is_empty() {
        if use_cache_control {
            let mut blocks: Vec<Value> = Vec::new();
            for (idx, block) in system_blocks.iter().enumerate() {
                if idx == 0 {
                    let (stable, volatile) = split_system_prompt_for_cache(block);
                    blocks.push(json!({
                        "type": "text",
                        "text": stable,
                        "cache_control": { "type": "ephemeral" },
                    }));
                    if let Some(vol) = volatile {
                        blocks.push(json!({
                            "type": "text",
                            "text": vol,
                        }));
                    }
                } else {
                    blocks.push(json!({
                        "type": "text",
                        "text": block,
                    }));
                }
            }
            body.insert("system".to_string(), Value::Array(blocks));
        } else {
            body.insert("system".to_string(), json!(system_blocks.join("\n\n")));
        }
    }

    if use_cache_control && messages.len() >= 2 {
        attach_last_user_cache_breakpoint(&mut messages);
    }
    body.insert("messages".to_string(), Value::Array(messages));

    if req.capabilities.supports_tool_calling && !req.tools.is_empty() {
        let mut tools: Vec<Value> = req
            .tools
            .iter()
            .map(|tool| {
                json!({
                    "name": tool.name,
                    "description": tool.description,
                    "input_schema": tool.parameters,
                })
            })
            .collect();
        if use_cache_control {
            if let Some(last_tool) = tools.last_mut().and_then(Value::as_object_mut) {
                last_tool.insert("cache_control".to_string(), json!({ "type": "ephemeral" }));
            }
        }
        body.insert("tools".to_string(), Value::Array(tools));
    }

    if req.capabilities.supports_temperature {
        if let Some(temperature) = req.temperature {
            body.insert("temperature".to_string(), json!(temperature));
        }
    }

    if let Some(effort) = req.reasoning_effort {
        if let Some(payload) = build_reasoning_payload(
            req.capabilities.reasoning_wire_format,
            &req.reasoning_support,
            effort,
        ) {
            merge_json_object(&mut body, payload);
        }
    }

    Value::Object(body)
}

fn encode_message(
    msg: &ChatMessage,
    supports_vision: bool,
    system_blocks: &mut Vec<String>,
    out: &mut Vec<Value>,
) {
    match msg.role {
        MessageRole::System => {
            let mut text = String::new();
            for part in &msg.parts {
                if let ContentPart::Text { text: t } = part {
                    text.push_str(t);
                }
            }
            if !text.is_empty() {
                system_blocks.push(text);
            }
        }
        MessageRole::User => {
            let mut blocks = Vec::new();
            for part in &msg.parts {
                match part {
                    ContentPart::Text { text } => {
                        blocks.push(json!({ "type": "text", "text": text }));
                    }
                    ContentPart::Image {
                        media_type,
                        base64_data,
                    } if supports_vision => {
                        blocks.push(json!({
                            "type": "image",
                            "source": {
                                "type": "base64",
                                "media_type": media_type,
                                "data": base64_data,
                            }
                        }));
                    }
                    _ => {}
                }
            }
            if !blocks.is_empty() {
                push_or_merge_user_blocks(out, blocks);
            }
        }
        MessageRole::Assistant => {
            let mut blocks = Vec::new();
            for part in &msg.parts {
                match part {
                    ContentPart::Text { text } if !text.is_empty() => {
                        blocks.push(json!({ "type": "text", "text": text }));
                    }
                    ContentPart::ToolCall {
                        id,
                        name,
                        arguments,
                    } => {
                        blocks.push(json!({
                            "type": "tool_use",
                            "id": id,
                            "name": name,
                            "input": arguments,
                        }));
                    }
                    _ => {}
                }
            }
            if !blocks.is_empty() {
                out.push(json!({ "role": "assistant", "content": blocks }));
            }
        }
        MessageRole::Tool => {
            let mut blocks = Vec::new();
            for part in &msg.parts {
                match part {
                    ContentPart::ToolResult {
                        tool_call_id,
                        content,
                        is_error,
                    } => {
                        blocks.push(json!({
                            "type": "tool_result",
                            "tool_use_id": tool_call_id,
                            "content": content,
                            "is_error": is_error,
                        }));
                    }
                    ContentPart::Image {
                        media_type,
                        base64_data,
                    } if supports_vision => {
                        blocks.push(json!({
                            "type": "image",
                            "source": {
                                "type": "base64",
                                "media_type": media_type,
                                "data": base64_data,
                            }
                        }));
                    }
                    _ => {}
                }
            }
            if !blocks.is_empty() {
                push_or_merge_user_blocks(out, blocks);
            }
        }
    }
}

fn push_or_merge_user_blocks(out: &mut Vec<Value>, blocks: Vec<Value>) {
    if let Some(last) = out.last_mut() {
        let is_user = last.get("role").and_then(Value::as_str) == Some("user");
        if is_user {
            if let Some(arr) = last.get_mut("content").and_then(Value::as_array_mut) {
                arr.extend(blocks);
                return;
            }
        }
    }
    out.push(json!({ "role": "user", "content": blocks }));
}

#[derive(Debug)]
struct ActiveToolUse {
    id: String,
    name: String,
    arguments: String,
}

#[derive(Debug, Default)]
pub(crate) struct AnthropicDecoder {
    active_tools: BTreeMap<usize, ActiveToolUse>,
    usage: TokenUsage,
    saw_usage: bool,
    finish_reason: Option<FinishReason>,
    emitted_done: bool,
}

impl AnthropicDecoder {
    fn emit_done(&mut self, out: &mut VecDeque<Result<StreamChunk, ProviderError>>) {
        if self.emitted_done {
            return;
        }
        self.emitted_done = true;
        out.push_back(Ok(StreamChunk::Done {
            finish_reason: self.finish_reason.take().unwrap_or(FinishReason::Stop),
        }));
    }
}

impl SseDecoder for AnthropicDecoder {
    fn decode_event(
        &mut self,
        event: SseEvent,
        out: &mut VecDeque<Result<StreamChunk, ProviderError>>,
    ) -> bool {
        let Ok(value) = serde_json::from_str::<Value>(&event.data) else {
            return false;
        };

        let event_type = value
            .get("type")
            .and_then(Value::as_str)
            .or(event.event.as_deref())
            .unwrap_or("");

        match event_type {
            "message_start" => {
                if let Some(u) = value
                    .get("message")
                    .and_then(|m| m.get("usage"))
                    .and_then(Value::as_object)
                {
                    let non_cached = u.get("input_tokens").and_then(Value::as_u64).unwrap_or(0);
                    let cache_read = u
                        .get("cache_read_input_tokens")
                        .and_then(Value::as_u64)
                        .unwrap_or(0);
                    let cache_write = u
                        .get("cache_creation_input_tokens")
                        .and_then(Value::as_u64)
                        .unwrap_or(0);
                    // Normalize to total input tokens so cache-aware cost accounting subtracts cache buckets accurately.
                    self.usage.input_tokens = non_cached
                        .saturating_add(cache_read)
                        .saturating_add(cache_write);
                    self.usage.cache_read_tokens = cache_read;
                    self.usage.cache_write_tokens = cache_write;
                    if let Some(output) = u.get("output_tokens").and_then(Value::as_u64) {
                        self.usage.output_tokens = output;
                    }
                    self.saw_usage = true;
                }
                out.push_back(Ok(StreamChunk::Hold));
            }
            "content_block_start" => {
                let index = value.get("index").and_then(Value::as_u64).unwrap_or(0) as usize;
                if let Some(block) = value.get("content_block").and_then(Value::as_object) {
                    if block.get("type").and_then(Value::as_str) == Some("tool_use") {
                        let id = block
                            .get("id")
                            .and_then(Value::as_str)
                            .unwrap_or("")
                            .to_string();
                        let name = block
                            .get("name")
                            .and_then(Value::as_str)
                            .unwrap_or("")
                            .to_string();
                        self.active_tools.insert(
                            index,
                            ActiveToolUse {
                                id: id.clone(),
                                name: name.clone(),
                                arguments: String::new(),
                            },
                        );
                        out.push_back(Ok(StreamChunk::ToolCallDelta {
                            index,
                            id: Some(id),
                            name: Some(name),
                            arguments_delta: String::new(),
                        }));
                        return false;
                    }
                }
                out.push_back(Ok(StreamChunk::Hold));
            }
            "content_block_delta" => {
                let index = value.get("index").and_then(Value::as_u64).unwrap_or(0) as usize;
                let Some(delta) = value.get("delta").and_then(Value::as_object) else {
                    out.push_back(Ok(StreamChunk::Hold));
                    return false;
                };
                match delta.get("type").and_then(Value::as_str) {
                    Some("text_delta") => {
                        if let Some(text) = delta
                            .get("text")
                            .and_then(Value::as_str)
                            .filter(|s| !s.is_empty())
                        {
                            out.push_back(Ok(StreamChunk::TextDelta(text.to_string())));
                        } else {
                            out.push_back(Ok(StreamChunk::Hold));
                        }
                    }
                    Some("thinking_delta") => {
                        if let Some(thinking) = delta
                            .get("thinking")
                            .and_then(Value::as_str)
                            .filter(|s| !s.is_empty())
                        {
                            out.push_back(Ok(StreamChunk::ReasoningDelta(thinking.to_string())));
                        } else {
                            out.push_back(Ok(StreamChunk::Hold));
                        }
                    }
                    Some("input_json_delta") => {
                        let partial = delta
                            .get("partial_json")
                            .and_then(Value::as_str)
                            .unwrap_or("")
                            .to_string();
                        if let Some(tool) = self.active_tools.get_mut(&index) {
                            tool.arguments.push_str(&partial);
                        }
                        out.push_back(Ok(StreamChunk::ToolCallDelta {
                            index,
                            id: None,
                            name: None,
                            arguments_delta: partial,
                        }));
                    }
                    _ => {
                        out.push_back(Ok(StreamChunk::Hold));
                    }
                }
            }
            "content_block_stop" => {
                let index = value.get("index").and_then(Value::as_u64).unwrap_or(0) as usize;
                if let Some(tool) = self.active_tools.remove(&index) {
                    out.push_back(Ok(StreamChunk::ToolCallComplete {
                        id: tool.id,
                        name: tool.name,
                        arguments: parse_tool_arguments(&tool.arguments),
                    }));
                } else {
                    out.push_back(Ok(StreamChunk::Hold));
                }
            }
            "message_delta" => {
                if let Some(reason) = value
                    .get("delta")
                    .and_then(|d| d.get("stop_reason"))
                    .and_then(Value::as_str)
                {
                    self.finish_reason = Some(map_stop_reason(reason));
                }
                if let Some(u) = value.get("usage").and_then(Value::as_object) {
                    if let Some(output) = u.get("output_tokens").and_then(Value::as_u64) {
                        self.usage.output_tokens = output;
                    }
                    self.saw_usage = true;
                }
                if self.saw_usage {
                    out.push_back(Ok(StreamChunk::Usage {
                        usage: self.usage,
                        actual_cost_usd: None,
                        served_provider: None,
                    }));
                } else {
                    out.push_back(Ok(StreamChunk::Hold));
                }
            }
            "message_stop" => {
                self.emit_done(out);
                return true;
            }
            "error" => {
                let message = value
                    .get("error")
                    .and_then(|e| e.get("message").or(Some(e)))
                    .and_then(Value::as_str)
                    .map(ToOwned::to_owned)
                    .unwrap_or_else(|| value.to_string());
                out.push_back(Err(ProviderError::Protocol(message)));
                return true;
            }
            _ => {
                out.push_back(Ok(StreamChunk::Hold));
            }
        }

        false
    }

    fn finish(&mut self, out: &mut VecDeque<Result<StreamChunk, ProviderError>>) {
        self.emit_done(out);
    }
}

fn attach_last_user_cache_breakpoint(messages: &mut [Value]) {
    for msg in messages.iter_mut().rev() {
        let is_user = msg
            .get("role")
            .and_then(Value::as_str)
            .is_some_and(|r| r == "user");
        if !is_user {
            continue;
        }
        if let Some(blocks) = msg.get_mut("content").and_then(Value::as_array_mut) {
            if let Some(last_block) = blocks.last_mut().and_then(Value::as_object_mut) {
                last_block.insert("cache_control".to_string(), json!({ "type": "ephemeral" }));
                return;
            }
        }
    }
}

fn map_stop_reason(raw: &str) -> FinishReason {
    match raw {
        "end_turn" | "stop_sequence" => FinishReason::Stop,
        "tool_use" => FinishReason::ToolCalls,
        "max_tokens" => FinishReason::Length,
        "refusal" => FinishReason::Refusal,
        other => FinishReason::Other(other.to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::registry::ProviderRegistry;
    use crate::stall::StallConfig;
    use crate::stream::ToolDefinition;
    use crate::types::{CredentialKind, ReasoningSupport};

    #[test]
    fn anthropic_emits_ephemeral_cache_breakpoints_on_stable_system_last_tool_and_last_user() {
        let caps = ProviderRegistry::with_builtins()
            .capabilities_for("anthropic", CredentialKind::ApiKey)
            .unwrap()
            .clone();
        assert!(caps.supports_prompt_cache_pinning);

        let req = StreamRequest {
            provider_id: "anthropic".to_string(),
            model_id: "claude-sonnet-4-6".to_string(),
            credential_kind: CredentialKind::ApiKey,
            base_url: "https://api.anthropic.com/v1".to_string(),
            api_key: Some("sk-ant-test".to_string()),
            extra_headers: BTreeMap::new(),
            system_prompt: Some(
                "You are Seri.\n\n# Environment\nDate: 2026-12-13\nBranch: dev".to_string(),
            ),
            messages: vec![
                ChatMessage {
                    role: MessageRole::User,
                    parts: vec![ContentPart::Text {
                        text: "First".to_string(),
                    }],
                },
                ChatMessage {
                    role: MessageRole::Assistant,
                    parts: vec![ContentPart::Text {
                        text: "Reply".to_string(),
                    }],
                },
                ChatMessage {
                    role: MessageRole::User,
                    parts: vec![ContentPart::Text {
                        text: "Follow up".to_string(),
                    }],
                },
            ],
            tools: vec![
                ToolDefinition {
                    name: "read_file".to_string(),
                    description: "Read".to_string(),
                    parameters: json!({ "type": "object" }),
                },
                ToolDefinition {
                    name: "edit".to_string(),
                    description: "Edit".to_string(),
                    parameters: json!({ "type": "object" }),
                },
            ],
            max_output_tokens: Some(1024),
            temperature: None,
            seed: None,
            reasoning_effort: None,
            capabilities: caps,
            reasoning_support: ReasoningSupport::None,
            openrouter: None,
            service_tier: None,
            ollama_num_ctx: None,
            openrouter_sort: None,
            stall: StallConfig::default(),
        };

        let body = build_body(&req);
        let system = body["system"].as_array().expect("system blocks array");
        assert_eq!(system.len(), 2);
        assert_eq!(system[0]["text"], "You are Seri.");
        assert_eq!(system[0]["cache_control"]["type"], "ephemeral");
        assert!(system[1].get("cache_control").is_none());
        assert!(system[1]["text"]
            .as_str()
            .unwrap()
            .contains("# Environment"));

        let tools = body["tools"].as_array().expect("tools array");
        assert!(tools[0].get("cache_control").is_none());
        assert_eq!(tools[1]["cache_control"]["type"], "ephemeral");

        let msgs = body["messages"].as_array().expect("messages array");
        assert!(msgs[0]["content"][0].get("cache_control").is_none());
        assert_eq!(msgs[2]["content"][0]["cache_control"]["type"], "ephemeral");
    }

    #[test]
    fn anthropic_merges_consecutive_tool_and_user_turns() {
        let caps = ProviderRegistry::with_builtins()
            .capabilities_for("anthropic", CredentialKind::ApiKey)
            .unwrap()
            .clone();

        let req = StreamRequest {
            provider_id: "anthropic".to_string(),
            model_id: "claude-sonnet-4-6".to_string(),
            credential_kind: CredentialKind::ApiKey,
            base_url: "https://api.anthropic.com/v1".to_string(),
            api_key: Some("sk-ant-test".to_string()),
            extra_headers: BTreeMap::new(),
            system_prompt: None,
            messages: vec![
                ChatMessage {
                    role: MessageRole::User,
                    parts: vec![ContentPart::Text {
                        text: "Task 1".to_string(),
                    }],
                },
                ChatMessage {
                    role: MessageRole::Assistant,
                    parts: vec![ContentPart::ToolCall {
                        id: "call_1".to_string(),
                        name: "read_file".to_string(),
                        arguments: json!({ "path": "a.rs" }),
                    }],
                },
                ChatMessage {
                    role: MessageRole::Tool,
                    parts: vec![ContentPart::ToolResult {
                        tool_call_id: "call_1".to_string(),
                        content: "fn main() {}".to_string(),
                        is_error: false,
                    }],
                },
                ChatMessage {
                    role: MessageRole::User,
                    parts: vec![ContentPart::Text {
                        text: "Early steering message".to_string(),
                    }],
                },
            ],
            tools: Vec::new(),
            max_output_tokens: Some(1024),
            temperature: None,
            seed: None,
            reasoning_effort: None,
            capabilities: caps,
            reasoning_support: ReasoningSupport::None,
            openrouter: None,
            service_tier: None,
            ollama_num_ctx: None,
            openrouter_sort: None,
            stall: StallConfig::default(),
        };

        let body = build_body(&req);
        let msgs = body["messages"].as_array().expect("messages array");
        assert_eq!(msgs.len(), 3);
        assert_eq!(msgs[2]["role"], "user");
        let content = msgs[2]["content"].as_array().expect("merged content");
        assert_eq!(content.len(), 2);
        assert_eq!(content[0]["type"], "tool_result");
        assert_eq!(content[1]["type"], "text");
        assert_eq!(content[1]["text"], "Early steering message");
    }
}
