use std::collections::{BTreeMap, VecDeque};

use reqwest::{Client, RequestBuilder};
use serde_json::{json, Map, Value};

use crate::adapters::{
    apply_extra_headers, derive_openai_prompt_cache_key, join_endpoint, merge_json_object,
    parse_tool_arguments, SseDecoder,
};
use crate::error::ProviderError;
use crate::reasoning::build_reasoning_payload;
use crate::stream::{
    ChatMessage, ContentPart, FinishReason, MessageRole, SseEvent, StreamChunk, StreamRequest,
};
use crate::types::TokenUsage;

pub(crate) fn build_request(
    client: &Client,
    req: &StreamRequest,
) -> Result<RequestBuilder, ProviderError> {
    let url = join_endpoint(&req.base_url, "chat/completions");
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
    body.insert(
        "stream_options".to_string(),
        json!({ "include_usage": true }),
    );

    let sys_role = system_message_role(&req.model_id, &req.base_url);
    let mut messages = Vec::new();
    if let Some(system) = req.system_prompt.as_deref().filter(|s| !s.is_empty()) {
        messages.push(json!({ "role": sys_role, "content": system }));
    }
    for msg in &req.messages {
        encode_message(
            msg,
            req.capabilities.supports_vision,
            sys_role,
            &mut messages,
        );
    }
    body.insert("messages".to_string(), Value::Array(messages));

    if req.capabilities.supports_tool_calling && !req.tools.is_empty() {
        let tools: Vec<Value> = req
            .tools
            .iter()
            .map(|tool| {
                json!({
                    "type": "function",
                    "function": {
                        "name": tool.name,
                        "description": tool.description,
                        "parameters": tool.parameters,
                    }
                })
            })
            .collect();
        body.insert("tools".to_string(), Value::Array(tools));
    }

    if req.capabilities.supports_max_output_tokens {
        if let Some(max_tokens) = req.max_output_tokens {
            body.insert("max_tokens".to_string(), json!(max_tokens));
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
            merge_json_object(&mut body, payload);
        }
    }

    if req.capabilities.supports_prompt_cache_pinning {
        if let Some(openrouter) = &req.openrouter {
            let explicit_order: Vec<&str> = openrouter
                .provider_order
                .as_deref()
                .unwrap_or(&[])
                .iter()
                .map(|s| s.trim())
                .filter(|s| !s.is_empty())
                .collect();

            if !explicit_order.is_empty() {
                body.insert(
                    "provider".to_string(),
                    json!({
                        "order": explicit_order,
                        "allow_fallbacks": false,
                    }),
                );
            } else if let Some(session_id) = openrouter
                .session_id
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
            {
                body.insert("session_id".to_string(), json!(session_id));
            }
        } else if req.provider_id == "openai"
            && req.credential_kind == crate::types::CredentialKind::ApiKey
        {
            body.insert(
                "prompt_cache_key".to_string(),
                json!(derive_openai_prompt_cache_key(req)),
            );
        }
    }

    if let Some(service_tier) = req
        .service_tier
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        body.insert("service_tier".to_string(), json!(service_tier));
    }

    if let Some(num_ctx) = req.ollama_num_ctx.filter(|&n| n > 0) {
        match body.get_mut("options").and_then(Value::as_object_mut) {
            Some(options) => {
                options.insert("num_ctx".to_string(), json!(num_ctx));
            }
            None => {
                body.insert("options".to_string(), json!({ "num_ctx": num_ctx }));
            }
        }
    }

    if let Some(sort) = req
        .openrouter_sort
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        match body.get_mut("provider").and_then(Value::as_object_mut) {
            Some(provider) => {
                provider.insert("sort".to_string(), json!(sort));
            }
            None => {
                body.insert("provider".to_string(), json!({ "sort": sort }));
            }
        }
    }

    Value::Object(body)
}

pub(crate) fn system_message_role(model_id: &str, base_url: &str) -> &'static str {
    if is_openai_developer_role_model(model_id) && host_supports_developer_role(base_url) {
        "developer"
    } else {
        "system"
    }
}

fn is_openai_developer_role_model(model_id: &str) -> bool {
    let trimmed = model_id.trim();
    let lower = trimmed.to_ascii_lowercase();
    let bare = if let Some((prefix, rest)) = lower.rsplit_once('/') {
        if prefix != "openai" {
            return false;
        }
        rest
    } else {
        lower.as_str()
    };

    if matches!(bare, "o1-preview" | "o1-mini")
        || bare.starts_with("o1-preview-")
        || bare.starts_with("o1-mini-")
    {
        return false;
    }

    bare.starts_with("gpt-5")
        || bare == "codex"
        || bare.starts_with("codex-")
        || matches!(bare, "o1" | "o3" | "o4")
        || bare.starts_with("o1-")
        || bare.starts_with("o1.")
        || bare.starts_with("o3-")
        || bare.starts_with("o3.")
        || bare.starts_with("o4-")
        || bare.starts_with("o4.")
}

fn host_supports_developer_role(base_url: &str) -> bool {
    let Ok(url) = reqwest::Url::parse(base_url.trim()) else {
        return false;
    };
    let Some(host) = url.host_str() else {
        return false;
    };
    let host = host.to_ascii_lowercase();
    host == "openai.com"
        || host.ends_with(".openai.com")
        || host.ends_with(".openai.azure.com")
        || host == "openrouter.ai"
        || host.ends_with(".openrouter.ai")
}

fn encode_message(
    msg: &ChatMessage,
    supports_vision: bool,
    system_role: &str,
    out: &mut Vec<Value>,
) {
    match msg.role {
        MessageRole::System => {
            let text = join_text_parts(&msg.parts);
            if !text.is_empty() {
                out.push(json!({ "role": system_role, "content": text }));
            }
        }
        MessageRole::User => {
            let has_images = supports_vision
                && msg
                    .parts
                    .iter()
                    .any(|p| matches!(p, ContentPart::Image { .. }));
            if !has_images {
                out.push(json!({ "role": "user", "content": join_text_parts(&msg.parts) }));
            } else {
                let mut parts = Vec::new();
                for part in &msg.parts {
                    match part {
                        ContentPart::Text { text } => {
                            parts.push(json!({ "type": "text", "text": text }));
                        }
                        ContentPart::Image {
                            media_type,
                            base64_data,
                        } => {
                            parts.push(json!({
                                "type": "image_url",
                                "image_url": {
                                    "url": format!("data:{media_type};base64,{base64_data}")
                                }
                            }));
                        }
                        _ => {}
                    }
                }
                out.push(json!({ "role": "user", "content": parts }));
            }
        }
        MessageRole::Assistant => {
            let text = join_text_parts(&msg.parts);
            let mut tool_calls = Vec::new();
            for part in &msg.parts {
                if let ContentPart::ToolCall {
                    id,
                    name,
                    arguments,
                } = part
                {
                    let args_str = serde_json::to_string(arguments).unwrap_or_default();
                    tool_calls.push(json!({
                        "id": id,
                        "type": "function",
                        "function": {
                            "name": name,
                            "arguments": args_str,
                        }
                    }));
                }
            }
            let mut obj = Map::new();
            obj.insert("role".to_string(), json!("assistant"));
            if !text.is_empty() || tool_calls.is_empty() {
                obj.insert("content".to_string(), json!(text));
            } else {
                obj.insert("content".to_string(), Value::Null);
            }
            if !tool_calls.is_empty() {
                obj.insert("tool_calls".to_string(), Value::Array(tool_calls));
            }
            out.push(Value::Object(obj));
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
                            "role": "tool",
                            "tool_call_id": tool_call_id,
                            "content": content,
                        }));
                    }
                    ContentPart::Image {
                        media_type,
                        base64_data,
                    } if supports_vision => {
                        attached_images.push(json!({
                            "type": "image_url",
                            "image_url": {
                                "url": format!("data:{media_type};base64,{base64_data}")
                            }
                        }));
                    }
                    _ => {}
                }
            }
            if !attached_images.is_empty() {
                let mut content = Vec::with_capacity(attached_images.len() + 1);
                content.push(json!({
                    "type": "text",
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

#[derive(Debug, Default)]
struct PendingToolCall {
    id: String,
    name: String,
    arguments: String,
}

#[derive(Debug, Default)]
pub(crate) struct OpenAiChatDecoder {
    pending_tool_calls: BTreeMap<usize, PendingToolCall>,
    finish_reason: Option<FinishReason>,
    served_provider: Option<String>,
    emitted_done: bool,
}

impl OpenAiChatDecoder {
    fn flush_tool_calls(&mut self, out: &mut VecDeque<Result<StreamChunk, ProviderError>>) {
        let pending = std::mem::take(&mut self.pending_tool_calls);
        for (index, call) in pending {
            let id = if call.id.is_empty() {
                format!("call_{index}")
            } else {
                call.id
            };
            out.push_back(Ok(StreamChunk::ToolCallComplete {
                id,
                name: call.name,
                arguments: parse_tool_arguments(&call.arguments),
            }));
        }
    }

    fn emit_done(&mut self, out: &mut VecDeque<Result<StreamChunk, ProviderError>>) {
        if self.emitted_done {
            return;
        }
        self.flush_tool_calls(out);
        let reason = self.finish_reason.take().unwrap_or(FinishReason::Stop);
        self.emitted_done = true;
        out.push_back(Ok(StreamChunk::Done {
            finish_reason: reason,
        }));
    }
}

impl SseDecoder for OpenAiChatDecoder {
    fn decode_event(
        &mut self,
        event: SseEvent,
        out: &mut VecDeque<Result<StreamChunk, ProviderError>>,
    ) -> bool {
        if event.is_done() {
            self.emit_done(out);
            return true;
        }

        let Ok(value) = serde_json::from_str::<Value>(&event.data) else {
            return false;
        };

        if let Some(err_obj) = value.get("error").filter(|v| !v.is_null()) {
            let msg = err_obj
                .get("message")
                .and_then(Value::as_str)
                .map(ToOwned::to_owned)
                .unwrap_or_else(|| err_obj.to_string());
            out.push_back(Err(ProviderError::Protocol(msg)));
            return true;
        }

        if let Some(provider) = value
            .get("provider")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
        {
            self.served_provider = Some(provider.to_string());
        }

        let mut emitted_any = false;

        if let Some(choices) = value.get("choices").and_then(Value::as_array) {
            if let Some(choice) = choices.first() {
                if let Some(delta) = choice.get("delta").and_then(Value::as_object) {
                    if let Some(reasoning) = delta
                        .get("reasoning_content")
                        .or_else(|| delta.get("reasoning"))
                        .and_then(Value::as_str)
                        .filter(|s| !s.is_empty())
                    {
                        out.push_back(Ok(StreamChunk::ReasoningDelta(reasoning.to_string())));
                        emitted_any = true;
                    }

                    if let Some(content) = delta
                        .get("content")
                        .and_then(Value::as_str)
                        .filter(|s| !s.is_empty())
                    {
                        out.push_back(Ok(StreamChunk::TextDelta(content.to_string())));
                        emitted_any = true;
                    }

                    if let Some(refusal) = delta
                        .get("refusal")
                        .and_then(Value::as_str)
                        .filter(|s| !s.is_empty())
                    {
                        out.push_back(Ok(StreamChunk::Refusal(refusal.to_string())));
                        emitted_any = true;
                    }

                    if let Some(tool_calls) = delta.get("tool_calls").and_then(Value::as_array) {
                        for tc in tool_calls {
                            let index =
                                tc.get("index").and_then(Value::as_u64).unwrap_or(0) as usize;
                            let id = tc
                                .get("id")
                                .and_then(Value::as_str)
                                .filter(|s| !s.is_empty())
                                .map(ToOwned::to_owned);
                            let func = tc.get("function").and_then(Value::as_object);
                            let name = func
                                .and_then(|f| f.get("name"))
                                .and_then(Value::as_str)
                                .filter(|s| !s.is_empty())
                                .map(ToOwned::to_owned);
                            let arguments_delta = func
                                .and_then(|f| f.get("arguments"))
                                .and_then(Value::as_str)
                                .unwrap_or("")
                                .to_string();

                            let entry = self.pending_tool_calls.entry(index).or_default();
                            if let Some(ref id_val) = id {
                                entry.id.clone_from(id_val);
                            }
                            if let Some(ref name_val) = name {
                                entry.name.clone_from(name_val);
                            }
                            entry.arguments.push_str(&arguments_delta);

                            out.push_back(Ok(StreamChunk::ToolCallDelta {
                                index,
                                id,
                                name,
                                arguments_delta,
                            }));
                            emitted_any = true;
                        }
                    }
                }

                if let Some(reason) = choice.get("finish_reason").and_then(Value::as_str) {
                    self.finish_reason = Some(map_finish_reason(reason));
                }
            }
        }

        if let Some(usage_obj) = value.get("usage").and_then(Value::as_object) {
            let input_tokens = usage_obj
                .get("prompt_tokens")
                .and_then(Value::as_u64)
                .unwrap_or(0);
            let output_tokens = usage_obj
                .get("completion_tokens")
                .and_then(Value::as_u64)
                .unwrap_or(0);
            let prompt_details = usage_obj
                .get("prompt_tokens_details")
                .and_then(Value::as_object);
            let cache_read_tokens = prompt_details
                .and_then(|d| d.get("cached_tokens"))
                .and_then(Value::as_u64)
                .or_else(|| {
                    usage_obj
                        .get("cache_read_input_tokens")
                        .and_then(Value::as_u64)
                })
                .unwrap_or(0);
            let cache_write_tokens = prompt_details
                .and_then(|d| d.get("cache_write_tokens"))
                .and_then(Value::as_u64)
                .or_else(|| {
                    usage_obj
                        .get("cache_creation_input_tokens")
                        .and_then(Value::as_u64)
                })
                .unwrap_or(0);
            let actual_cost_usd = usage_obj
                .get("cost")
                .and_then(Value::as_f64)
                .filter(|c| c.is_finite() && *c >= 0.0);

            out.push_back(Ok(StreamChunk::Usage {
                usage: TokenUsage {
                    input_tokens,
                    output_tokens,
                    cache_read_tokens,
                    cache_write_tokens,
                },
                actual_cost_usd,
                served_provider: self.served_provider.clone(),
            }));
            emitted_any = true;
        }

        if !emitted_any {
            out.push_back(Ok(StreamChunk::Hold));
        }

        false
    }

    fn finish(&mut self, out: &mut VecDeque<Result<StreamChunk, ProviderError>>) {
        self.emit_done(out);
    }
}

fn map_finish_reason(raw: &str) -> FinishReason {
    match raw {
        "stop" => FinishReason::Stop,
        "tool_calls" | "function_call" => FinishReason::ToolCalls,
        "length" => FinishReason::Length,
        "content_filter" | "refusal" => FinishReason::Refusal,
        other => FinishReason::Other(other.to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn uses_developer_role_for_openai_reasoning_and_gpt5_on_compatible_hosts() {
        assert_eq!(
            system_message_role("gpt-5.4", "https://api.openai.com/v1"),
            "developer"
        );
        assert_eq!(
            system_message_role("gpt-5-codex", "https://my-res.openai.azure.com/openai/v1"),
            "developer"
        );
        assert_eq!(
            system_message_role("openai/o3-mini", "https://openrouter.ai/api/v1"),
            "developer"
        );
        assert_eq!(
            system_message_role("o4-mini", "https://api.openai.com/v1"),
            "developer"
        );
        assert_eq!(
            system_message_role("codex-mini-latest", "https://api.openai.com/v1"),
            "developer"
        );
    }

    #[test]
    fn keeps_system_role_for_older_models_and_third_party_endpoints() {
        assert_eq!(
            system_message_role("gpt-4o", "https://api.openai.com/v1"),
            "system"
        );
        assert_eq!(
            system_message_role("o1-mini", "https://api.openai.com/v1"),
            "system"
        );
        assert_eq!(
            system_message_role("anthropic/claude-sonnet-4", "https://openrouter.ai/api/v1"),
            "system"
        );
        assert_eq!(
            system_message_role("gpt-5.4", "http://localhost:11434/v1"),
            "system"
        );
        assert_eq!(
            system_message_role("gpt-5.4", "https://proxy.example.internal/v1"),
            "system"
        );
    }
}
