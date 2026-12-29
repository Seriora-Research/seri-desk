use std::collections::{BTreeMap, VecDeque};

use reqwest::{Client, RequestBuilder};
use serde_json::{json, Map, Value};

use crate::adapters::{
    apply_extra_headers, derive_openai_prompt_cache_key, join_endpoint, merge_json_object,
    parse_tool_arguments, SseDecoder,
};
use crate::error::ProviderError;
use crate::reasoning::build_reasoning_payload;
use crate::refusal::RefusalTracker;
use crate::stream::{
    ChatMessage, ContentPart, FinishReason, MessageRole, SseEvent, StreamChunk, StreamRequest,
};
use crate::types::{CredentialKind, ReasoningWireFormat, TokenUsage};

pub(crate) fn build_request(
    client: &Client,
    req: &StreamRequest,
) -> Result<RequestBuilder, ProviderError> {
    let url = join_endpoint(&req.base_url, "responses");
    let body = build_body(req);

    let mut builder = client
        .post(url)
        .header("content-type", "application/json")
        .header("accept", "text/event-stream")
        .json(&body);

    if let Some(key) = req.api_key.as_deref().filter(|k| !k.is_empty()) {
        builder = builder.bearer_auth(key);
    }

    apply_extra_headers(builder, &req.extra_headers)
}

pub(crate) fn build_body(req: &StreamRequest) -> Value {
    let mut body = Map::new();
    body.insert("model".to_string(), json!(req.model_id));
    body.insert("stream".to_string(), json!(true));

    if req.credential_kind == CredentialKind::Subscription {
        body.insert("store".to_string(), json!(false));
        body.insert(
            "include".to_string(),
            json!(["reasoning.encrypted_content"]),
        );
    }

    if let Some(system) = req.system_prompt.as_deref().filter(|s| !s.is_empty()) {
        body.insert("instructions".to_string(), json!(system));
    }

    let mut input_items = Vec::new();
    for msg in &req.messages {
        encode_message(msg, req.capabilities.supports_vision, &mut input_items);
    }
    body.insert("input".to_string(), Value::Array(input_items));

    if req.capabilities.supports_tool_calling && !req.tools.is_empty() {
        let tools: Vec<Value> = req
            .tools
            .iter()
            .map(|tool| {
                json!({
                    "type": "function",
                    "name": tool.name,
                    "description": tool.description,
                    "parameters": tool.parameters,
                    "strict": false,
                })
            })
            .collect();
        body.insert("tools".to_string(), Value::Array(tools));
    }

    if req.capabilities.supports_max_output_tokens {
        if let Some(max_tokens) = req.max_output_tokens {
            body.insert("max_output_tokens".to_string(), json!(max_tokens));
        }
    }
    if req.capabilities.supports_temperature {
        if let Some(temperature) = req.temperature {
            body.insert("temperature".to_string(), json!(temperature));
        }
    }
    if req.capabilities.supports_seed {
        if let Some(seed) = req.seed {
            body.insert("seed".to_string(), json!(seed));
        }
    }

    if let Some(effort) = req.reasoning_effort {
        if let Some(payload) = build_reasoning_payload(
            req.capabilities.reasoning_wire_format,
            &req.reasoning_support,
            effort,
        ) {
            if req.capabilities.reasoning_wire_format == ReasoningWireFormat::OpenAiReasoningEffort
            {
                if let Some(effort_str) = payload.get("reasoning_effort").and_then(Value::as_str) {
                    body.insert("reasoning".to_string(), json!({ "effort": effort_str }));
                }
            } else {
                merge_json_object(&mut body, payload);
            }
        }
    }

    if req.capabilities.supports_prompt_cache_pinning
        && req.credential_kind == CredentialKind::ApiKey
    {
        body.insert(
            "prompt_cache_key".to_string(),
            json!(derive_openai_prompt_cache_key(req)),
        );
    }

    if let Some(service_tier) = req
        .service_tier
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        body.insert("service_tier".to_string(), json!(service_tier));
    }

    Value::Object(body)
}

fn encode_message(msg: &ChatMessage, supports_vision: bool, out: &mut Vec<Value>) {
    match msg.role {
        MessageRole::System => {
            let text = join_text_parts(&msg.parts);
            if !text.is_empty() {
                out.push(json!({ "role": "system", "content": text }));
            }
        }
        MessageRole::User => {
            let mut content = Vec::new();
            for part in &msg.parts {
                match part {
                    ContentPart::Text { text } => {
                        content.push(json!({ "type": "input_text", "text": text }));
                    }
                    ContentPart::Image {
                        media_type,
                        base64_data,
                    } if supports_vision => {
                        content.push(json!({
                            "type": "input_image",
                            "image_url": format!("data:{media_type};base64,{base64_data}"),
                        }));
                    }
                    _ => {}
                }
            }
            if !content.is_empty() {
                out.push(json!({ "role": "user", "content": content }));
            }
        }
        MessageRole::Assistant => {
            let mut text_parts = Vec::new();
            let mut tool_calls = Vec::new();
            for part in &msg.parts {
                match part {
                    ContentPart::Text { text } if !text.is_empty() => {
                        text_parts.push(json!({ "type": "output_text", "text": text }));
                    }
                    ContentPart::ToolCall {
                        id,
                        name,
                        arguments,
                    } => {
                        let args = serde_json::to_string(arguments).unwrap_or_default();
                        tool_calls.push(json!({
                            "type": "function_call",
                            "call_id": id,
                            "name": name,
                            "arguments": args,
                        }));
                    }
                    _ => {}
                }
            }
            if !text_parts.is_empty() {
                out.push(json!({
                    "type": "message",
                    "role": "assistant",
                    "content": text_parts,
                }));
            }
            out.extend(tool_calls);
        }
        MessageRole::Tool => {
            let mut attached_images = Vec::new();
            for part in &msg.parts {
                match part {
                    ContentPart::ToolResult {
                        tool_call_id,
                        content,
                        ..
                    } => {
                        out.push(json!({
                            "type": "function_call_output",
                            "call_id": tool_call_id,
                            "output": content,
                        }));
                    }
                    ContentPart::Image {
                        media_type,
                        base64_data,
                    } if supports_vision => {
                        attached_images.push(json!({
                            "type": "input_image",
                            "image_url": format!("data:{media_type};base64,{base64_data}"),
                        }));
                    }
                    _ => {}
                }
            }
            if !attached_images.is_empty() {
                let mut content = Vec::with_capacity(attached_images.len() + 1);
                content.push(json!({
                    "type": "input_text",
                    "text": "Visual capture attached from the preceding tool result:",
                }));
                content.extend(attached_images);
                out.push(json!({
                    "role": "user",
                    "content": content,
                }));
            }
        }
    }
}

fn join_text_parts(parts: &[ContentPart]) -> String {
    let mut out = String::new();
    for part in parts {
        if let ContentPart::Text { text } = part {
            out.push_str(text);
        }
    }
    out
}

#[derive(Debug)]
struct PendingToolCall {
    index: usize,
    call_id: String,
    name: String,
    arguments: String,
    emitted: bool,
}

#[derive(Debug)]
pub(crate) struct OpenAiResponsesDecoder {
    needs_refusal_recovery: bool,
    refusal_tracker: RefusalTracker,
    tool_calls: BTreeMap<String, PendingToolCall>,
    next_tool_index: usize,
    saw_tool_calls: bool,
    finish_reason: Option<FinishReason>,
    emitted_done: bool,
}

impl OpenAiResponsesDecoder {
    pub(crate) fn new(needs_refusal_recovery: bool) -> Self {
        Self {
            needs_refusal_recovery,
            refusal_tracker: RefusalTracker::new(),
            tool_calls: BTreeMap::new(),
            next_tool_index: 0,
            saw_tool_calls: false,
            finish_reason: None,
            emitted_done: false,
        }
    }

    fn emit_done(&mut self, out: &mut VecDeque<Result<StreamChunk, ProviderError>>) {
        if self.emitted_done {
            return;
        }
        self.emitted_done = true;

        if self.needs_refusal_recovery {
            if let Some(refusal) = self.refusal_tracker.finish() {
                out.push_back(Ok(StreamChunk::Refusal(refusal)));
                out.push_back(Ok(StreamChunk::Done {
                    finish_reason: FinishReason::Refusal,
                }));
                return;
            }
        }

        let default_reason = if self.saw_tool_calls {
            FinishReason::ToolCalls
        } else {
            FinishReason::Stop
        };
        let finish_reason = self.finish_reason.take().unwrap_or(default_reason);
        out.push_back(Ok(StreamChunk::Done { finish_reason }));
    }
}

impl SseDecoder for OpenAiResponsesDecoder {
    fn decode_event(
        &mut self,
        event: SseEvent,
        out: &mut VecDeque<Result<StreamChunk, ProviderError>>,
    ) -> bool {
        if event.is_done() {
            self.emit_done(out);
            return true;
        }

        if self.needs_refusal_recovery {
            self.refusal_tracker.observe_sse_data(&event.data);
        }

        let Ok(value) = serde_json::from_str::<Value>(&event.data) else {
            return false;
        };

        let event_type = value
            .get("type")
            .and_then(Value::as_str)
            .or(event.event.as_deref())
            .unwrap_or("");

        match event_type {
            "response.output_text.delta" => {
                if let Some(delta) = value
                    .get("delta")
                    .and_then(Value::as_str)
                    .filter(|s| !s.is_empty())
                {
                    out.push_back(Ok(StreamChunk::TextDelta(delta.to_string())));
                } else {
                    out.push_back(Ok(StreamChunk::Hold));
                }
            }
            "response.reasoning_summary_text.delta"
            | "response.reasoning_text.delta"
            | "response.reasoning.delta" => {
                if let Some(delta) = value
                    .get("delta")
                    .and_then(Value::as_str)
                    .filter(|s| !s.is_empty())
                {
                    out.push_back(Ok(StreamChunk::ReasoningDelta(delta.to_string())));
                } else {
                    out.push_back(Ok(StreamChunk::Hold));
                }
            }
            "response.output_item.added" => {
                if let Some(item) = value.get("item").and_then(Value::as_object) {
                    if item.get("type").and_then(Value::as_str) == Some("function_call") {
                        let item_id = item
                            .get("id")
                            .and_then(Value::as_str)
                            .or_else(|| item.get("call_id").and_then(Value::as_str))
                            .unwrap_or("call_0")
                            .to_string();
                        let call_id = item
                            .get("call_id")
                            .and_then(Value::as_str)
                            .unwrap_or(&item_id)
                            .to_string();
                        let name = item
                            .get("name")
                            .and_then(Value::as_str)
                            .unwrap_or("")
                            .to_string();
                        let index = self.next_tool_index;
                        self.next_tool_index += 1;
                        self.saw_tool_calls = true;
                        self.tool_calls.insert(
                            item_id,
                            PendingToolCall {
                                index,
                                call_id: call_id.clone(),
                                name: name.clone(),
                                arguments: String::new(),
                                emitted: false,
                            },
                        );
                        out.push_back(Ok(StreamChunk::ToolCallDelta {
                            index,
                            id: Some(call_id),
                            name: Some(name),
                            arguments_delta: String::new(),
                        }));
                        return false;
                    }
                }
                out.push_back(Ok(StreamChunk::Hold));
            }
            "response.function_call_arguments.delta" => {
                let item_id = value
                    .get("item_id")
                    .and_then(Value::as_str)
                    .unwrap_or("call_0");
                let delta = value
                    .get("delta")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string();
                let entry = self
                    .tool_calls
                    .entry(item_id.to_string())
                    .or_insert_with(|| {
                        let index = self.next_tool_index;
                        self.next_tool_index += 1;
                        self.saw_tool_calls = true;
                        PendingToolCall {
                            index,
                            call_id: item_id.to_string(),
                            name: String::new(),
                            arguments: String::new(),
                            emitted: false,
                        }
                    });
                entry.arguments.push_str(&delta);
                out.push_back(Ok(StreamChunk::ToolCallDelta {
                    index: entry.index,
                    id: None,
                    name: None,
                    arguments_delta: delta,
                }));
            }
            "response.function_call_arguments.done" => {
                let item_id = value
                    .get("item_id")
                    .and_then(Value::as_str)
                    .unwrap_or("call_0");
                if let Some(entry) = self.tool_calls.get_mut(item_id) {
                    if !entry.emitted {
                        let raw_args = value
                            .get("arguments")
                            .and_then(Value::as_str)
                            .unwrap_or(&entry.arguments);
                        entry.emitted = true;
                        out.push_back(Ok(StreamChunk::ToolCallComplete {
                            id: entry.call_id.clone(),
                            name: entry.name.clone(),
                            arguments: parse_tool_arguments(raw_args),
                        }));
                    }
                }
            }
            "response.output_item.done" => {
                if let Some(item) = value.get("item").and_then(Value::as_object) {
                    if item.get("type").and_then(Value::as_str) == Some("function_call") {
                        let item_id = item
                            .get("id")
                            .and_then(Value::as_str)
                            .or_else(|| item.get("call_id").and_then(Value::as_str))
                            .unwrap_or("call_0");
                        let already_emitted = self
                            .tool_calls
                            .get(item_id)
                            .is_some_and(|entry| entry.emitted);
                        if !already_emitted {
                            let call_id = item
                                .get("call_id")
                                .and_then(Value::as_str)
                                .or_else(|| {
                                    self.tool_calls.get(item_id).map(|e| e.call_id.as_str())
                                })
                                .unwrap_or(item_id)
                                .to_string();
                            let name = item
                                .get("name")
                                .and_then(Value::as_str)
                                .or_else(|| self.tool_calls.get(item_id).map(|e| e.name.as_str()))
                                .unwrap_or("")
                                .to_string();
                            let raw_args = item
                                .get("arguments")
                                .and_then(Value::as_str)
                                .or_else(|| {
                                    self.tool_calls.get(item_id).map(|e| e.arguments.as_str())
                                })
                                .unwrap_or("");
                            let arguments = parse_tool_arguments(raw_args);
                            if let Some(entry) = self.tool_calls.get_mut(item_id) {
                                entry.emitted = true;
                            }
                            self.saw_tool_calls = true;
                            out.push_back(Ok(StreamChunk::ToolCallComplete {
                                id: call_id,
                                name,
                                arguments,
                            }));
                            return false;
                        }
                    }
                }
                out.push_back(Ok(StreamChunk::Hold));
            }
            "response.completed" | "response.incomplete" => {
                if let Some(resp) = value.get("response").and_then(Value::as_object) {
                    if let Some(usage_obj) = resp.get("usage").and_then(Value::as_object) {
                        let input_tokens = usage_obj
                            .get("input_tokens")
                            .and_then(Value::as_u64)
                            .unwrap_or(0);
                        let output_tokens = usage_obj
                            .get("output_tokens")
                            .and_then(Value::as_u64)
                            .unwrap_or(0);
                        let cache_read_tokens = usage_obj
                            .get("input_tokens_details")
                            .and_then(Value::as_object)
                            .and_then(|d| d.get("cached_tokens"))
                            .and_then(Value::as_u64)
                            .unwrap_or(0);
                        out.push_back(Ok(StreamChunk::Usage {
                            usage: TokenUsage {
                                input_tokens,
                                output_tokens,
                                cache_read_tokens,
                                cache_write_tokens: 0,
                            },
                            actual_cost_usd: None,
                            served_provider: None,
                        }));
                    }

                    if event_type == "response.incomplete" {
                        let reason = resp
                            .get("incomplete_details")
                            .and_then(Value::as_object)
                            .and_then(|d| d.get("reason"))
                            .and_then(Value::as_str);
                        self.finish_reason = Some(match reason {
                            Some("max_output_tokens") => FinishReason::Length,
                            Some("content_filter") => FinishReason::Refusal,
                            Some(other) => FinishReason::Other(other.to_string()),
                            None => FinishReason::Length,
                        });
                    }
                }

                self.emit_done(out);
                return true;
            }
            "response.failed" | "error" => {
                let message = value
                    .get("response")
                    .and_then(|r| r.get("error"))
                    .or_else(|| value.get("error"))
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::registry::ProviderRegistry;
    use crate::stall::StallConfig;
    use crate::types::ReasoningSupport;

    fn mk_req(credential_kind: CredentialKind, volatile_date: &str) -> StreamRequest {
        let caps = ProviderRegistry::with_builtins()
            .capabilities_for("openai", credential_kind)
            .unwrap()
            .clone();
        StreamRequest {
            provider_id: "openai".to_string(),
            model_id: "gpt-5".to_string(),
            credential_kind,
            base_url: "https://api.openai.com/v1".to_string(),
            api_key: Some("sk-test".to_string()),
            extra_headers: BTreeMap::new(),
            system_prompt: Some(format!(
                "You are Seri.\n\n# Environment\nDate: {volatile_date}"
            )),
            messages: vec![ChatMessage {
                role: MessageRole::User,
                parts: vec![ContentPart::Text {
                    text: "Hi".to_string(),
                }],
            }],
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
        }
    }

    #[test]
    fn openai_responses_emits_stable_prompt_cache_key_for_api_key_and_omits_for_subscription() {
        let b1 = build_body(&mk_req(CredentialKind::ApiKey, "2026-12-13"));
        let b2 = build_body(&mk_req(CredentialKind::ApiKey, "2026-12-14"));
        let k1 = b1["prompt_cache_key"].as_str().expect("prompt_cache_key");
        let k2 = b2["prompt_cache_key"].as_str().expect("prompt_cache_key");
        assert!(k1.starts_with("seri-"));
        assert_eq!(k1, k2, "volatile environment date must not bust cache key");

        let sub = build_body(&mk_req(CredentialKind::Subscription, "2026-12-13"));
        assert!(sub.get("prompt_cache_key").is_none());
    }

    #[test]
    fn openai_responses_forwards_tool_attached_images_when_vision_enabled() {
        let mut req = mk_req(CredentialKind::Subscription, "2026-12-16");
        req.capabilities.supports_vision = true;
        req.messages.push(ChatMessage {
            role: MessageRole::Tool,
            parts: vec![
                ContentPart::ToolResult {
                    tool_call_id: "call_1".to_string(),
                    content: r#"{"kind":"browser_screenshot"}"#.to_string(),
                    is_error: false,
                },
                ContentPart::Image {
                    media_type: "image/png".to_string(),
                    base64_data: "iVBORw0KGgo=".to_string(),
                },
            ],
        });

        let body = build_body(&req);
        let input = body["input"].as_array().expect("input array");
        assert!(
            input
                .iter()
                .any(|item| item["type"] == "function_call_output" && item["call_id"] == "call_1"),
            "missing function_call_output: {input:?}"
        );
        assert!(
            input.iter().any(|item| {
                item["role"] == "user"
                    && item["content"]
                        .as_array()
                        .is_some_and(|arr| arr.iter().any(|p| p["type"] == "input_image"))
            }),
            "expected input_image user follow-up for tool-attached vision image: {input:?}"
        );
    }

    #[test]
    fn openai_responses_marks_function_tools_non_strict_for_optional_mcp_schemas() {
        let mut req = mk_req(CredentialKind::Subscription, "2026-12-29");
        req.tools.push(crate::stream::ToolDefinition {
            name: "conn_cloudflare_dns_records".to_string(),
            description: "Read DNS records for a zone.".to_string(),
            parameters: json!({
                "type": "object",
                "properties": {
                    "zone": { "type": "string", "minLength": 1 },
                    "mail": { "type": "boolean" },
                    "name": { "type": "string", "minLength": 1 }
                },
                "required": ["zone"],
                "additionalProperties": false
            }),
        });

        let body = build_body(&req);
        let tools = body["tools"].as_array().expect("tools array");
        assert_eq!(tools.len(), 1);
        assert_eq!(tools[0]["type"], "function");
        assert_eq!(tools[0]["name"], "conn_cloudflare_dns_records");
        assert_eq!(
            tools[0]["strict"],
            json!(false),
            "Responses API defaults strict to true when omitted, which coerces optional MCP parameters into required fields"
        );
        assert_eq!(tools[0]["parameters"]["required"], json!(["zone"]));
    }
}
