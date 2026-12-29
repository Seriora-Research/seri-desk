use std::collections::{HashMap, VecDeque};

use reqwest::{Client, RequestBuilder};
use serde_json::{json, Map, Value};

use crate::adapters::{apply_extra_headers, join_endpoint, merge_json_object, SseDecoder};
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
    let url = format!(
        "{}?alt=sse",
        join_endpoint(
            &req.base_url,
            &format!("models/{}:streamGenerateContent", req.model_id)
        )
    );
    let body = build_body(req);

    let mut builder = client
        .post(url)
        .header("content-type", "application/json")
        .header("accept", "text/event-stream")
        .json(&body);

    if let Some(key) = req.api_key.as_deref().filter(|k| !k.is_empty()) {
        builder = builder.header("x-goog-api-key", key);
    }

    apply_extra_headers(builder, &req.extra_headers)
}

pub(crate) fn build_body(req: &StreamRequest) -> Value {
    let mut body = Map::new();

    let mut system_parts = Vec::new();
    if let Some(system) = req.system_prompt.as_deref().filter(|s| !s.is_empty()) {
        system_parts.push(json!({ "text": system }));
    }

    let mut contents = Vec::new();
    let mut tool_call_names: HashMap<String, String> = HashMap::new();
    for msg in &req.messages {
        encode_message(
            msg,
            req.capabilities.supports_vision,
            &mut system_parts,
            &mut tool_call_names,
            &mut contents,
        );
    }

    if !system_parts.is_empty() {
        body.insert(
            "systemInstruction".to_string(),
            json!({ "parts": system_parts }),
        );
    }
    body.insert("contents".to_string(), Value::Array(contents));

    if req.capabilities.supports_tool_calling && !req.tools.is_empty() {
        let declarations: Vec<Value> = req
            .tools
            .iter()
            .map(|tool| {
                json!({
                    "name": tool.name,
                    "description": tool.description,
                    "parameters": tool.parameters,
                })
            })
            .collect();
        body.insert(
            "tools".to_string(),
            json!([{ "functionDeclarations": declarations }]),
        );
    }

    let mut gen_config = Map::new();
    if req.capabilities.supports_max_output_tokens {
        if let Some(max_tokens) = req.max_output_tokens {
            gen_config.insert("maxOutputTokens".to_string(), json!(max_tokens));
        }
    }
    if req.capabilities.supports_temperature {
        if let Some(temperature) = req.temperature {
            gen_config.insert("temperature".to_string(), json!(temperature));
        }
    }
    if req.capabilities.supports_seed {
        if let Some(seed) = req.seed {
            gen_config.insert("seed".to_string(), json!(seed));
        }
    }
    if let Some(effort) = req.reasoning_effort {
        if let Some(payload) = build_reasoning_payload(
            req.capabilities.reasoning_wire_format,
            &req.reasoning_support,
            effort,
        ) {
            merge_json_object(&mut gen_config, payload);
        }
    }
    if !gen_config.is_empty() {
        body.insert("generationConfig".to_string(), Value::Object(gen_config));
    }

    Value::Object(body)
}

fn encode_message(
    msg: &ChatMessage,
    supports_vision: bool,
    system_parts: &mut Vec<Value>,
    tool_call_names: &mut HashMap<String, String>,
    out: &mut Vec<Value>,
) {
    match msg.role {
        MessageRole::System => {
            for part in &msg.parts {
                if let ContentPart::Text { text } = part {
                    if !text.is_empty() {
                        system_parts.push(json!({ "text": text }));
                    }
                }
            }
        }
        MessageRole::User => {
            let mut parts = Vec::new();
            for part in &msg.parts {
                match part {
                    ContentPart::Text { text } => parts.push(json!({ "text": text })),
                    ContentPart::Image {
                        media_type,
                        base64_data,
                    } if supports_vision => {
                        parts.push(json!({
                            "inlineData": {
                                "mimeType": media_type,
                                "data": base64_data,
                            }
                        }));
                    }
                    _ => {}
                }
            }
            if !parts.is_empty() {
                push_or_merge_user_parts(out, parts);
            }
        }
        MessageRole::Assistant => {
            let mut parts = Vec::new();
            for part in &msg.parts {
                match part {
                    ContentPart::Text { text } if !text.is_empty() => {
                        parts.push(json!({ "text": text }));
                    }
                    ContentPart::ToolCall {
                        id,
                        name,
                        arguments,
                    } => {
                        tool_call_names.insert(id.clone(), name.clone());
                        parts.push(json!({
                            "functionCall": {
                                "name": name,
                                "args": arguments,
                            }
                        }));
                    }
                    _ => {}
                }
            }
            if !parts.is_empty() {
                out.push(json!({ "role": "model", "parts": parts }));
            }
        }
        MessageRole::Tool => {
            let mut parts = Vec::new();
            for part in &msg.parts {
                match part {
                    ContentPart::ToolResult {
                        tool_call_id,
                        content,
                        is_error,
                    } => {
                        let func_name = tool_call_names
                            .get(tool_call_id)
                            .map(String::as_str)
                            .unwrap_or(tool_call_id.as_str());
                        parts.push(json!({
                            "functionResponse": {
                                "name": func_name,
                                "response": {
                                    "content": content,
                                    "isError": is_error,
                                }
                            }
                        }));
                    }
                    ContentPart::Image {
                        media_type,
                        base64_data,
                    } if supports_vision => {
                        parts.push(json!({
                            "inlineData": {
                                "mimeType": media_type,
                                "data": base64_data,
                            }
                        }));
                    }
                    _ => {}
                }
            }
            if !parts.is_empty() {
                push_or_merge_user_parts(out, parts);
            }
        }
    }
}

fn push_or_merge_user_parts(out: &mut Vec<Value>, parts: Vec<Value>) {
    if let Some(last) = out.last_mut() {
        let is_user = last.get("role").and_then(Value::as_str) == Some("user");
        if is_user {
            if let Some(arr) = last.get_mut("parts").and_then(Value::as_array_mut) {
                arr.extend(parts);
                return;
            }
        }
    }
    out.push(json!({ "role": "user", "parts": parts }));
}

#[derive(Debug, Default)]
pub(crate) struct GoogleGeminiDecoder {
    next_tool_id: usize,
    saw_tool_calls: bool,
    finish_reason: Option<FinishReason>,
    emitted_done: bool,
}

impl GoogleGeminiDecoder {
    fn emit_done(&mut self, out: &mut VecDeque<Result<StreamChunk, ProviderError>>) {
        if self.emitted_done {
            return;
        }
        self.emitted_done = true;
        let default_reason = if self.saw_tool_calls {
            FinishReason::ToolCalls
        } else {
            FinishReason::Stop
        };
        let finish_reason = self.finish_reason.take().unwrap_or(default_reason);
        out.push_back(Ok(StreamChunk::Done { finish_reason }));
    }
}

impl SseDecoder for GoogleGeminiDecoder {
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

        let mut emitted_any = false;

        if let Some(candidate) = value
            .get("candidates")
            .and_then(Value::as_array)
            .and_then(|arr| arr.first())
        {
            if let Some(parts) = candidate
                .get("content")
                .and_then(|c| c.get("parts"))
                .and_then(Value::as_array)
            {
                for part in parts {
                    let is_thought = part.get("thought").and_then(Value::as_bool) == Some(true);
                    if let Some(text) = part
                        .get("text")
                        .and_then(Value::as_str)
                        .filter(|s| !s.is_empty())
                    {
                        if is_thought {
                            out.push_back(Ok(StreamChunk::ReasoningDelta(text.to_string())));
                        } else {
                            out.push_back(Ok(StreamChunk::TextDelta(text.to_string())));
                        }
                        emitted_any = true;
                    }

                    if let Some(fc) = part.get("functionCall").and_then(Value::as_object) {
                        let name = fc
                            .get("name")
                            .and_then(Value::as_str)
                            .unwrap_or("")
                            .to_string();
                        let id = fc
                            .get("id")
                            .and_then(Value::as_str)
                            .filter(|s| !s.is_empty())
                            .map(ToOwned::to_owned)
                            .unwrap_or_else(|| {
                                let seq = self.next_tool_id;
                                self.next_tool_id += 1;
                                format!("gemini-call-{seq}")
                            });
                        let arguments = fc
                            .get("args")
                            .cloned()
                            .unwrap_or_else(|| Value::Object(Map::new()));
                        self.saw_tool_calls = true;
                        out.push_back(Ok(StreamChunk::ToolCallComplete {
                            id,
                            name,
                            arguments,
                        }));
                        emitted_any = true;
                    }
                }
            }

            if let Some(reason) = candidate.get("finishReason").and_then(Value::as_str) {
                self.finish_reason = Some(map_finish_reason(reason, self.saw_tool_calls));
            }
        }

        if let Some(usage) = value.get("usageMetadata").and_then(Value::as_object) {
            let input_tokens = usage
                .get("promptTokenCount")
                .and_then(Value::as_u64)
                .unwrap_or(0);
            let candidates_tokens = usage
                .get("candidatesTokenCount")
                .and_then(Value::as_u64)
                .unwrap_or(0);
            let thoughts_tokens = usage
                .get("thoughtsTokenCount")
                .and_then(Value::as_u64)
                .unwrap_or(0);
            let cache_read_tokens = usage
                .get("cachedContentTokenCount")
                .and_then(Value::as_u64)
                .unwrap_or(0);
            out.push_back(Ok(StreamChunk::Usage {
                usage: TokenUsage {
                    input_tokens,
                    output_tokens: candidates_tokens.saturating_add(thoughts_tokens),
                    cache_read_tokens,
                    cache_write_tokens: 0,
                },
                actual_cost_usd: None,
                served_provider: None,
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

fn map_finish_reason(raw: &str, saw_tool_calls: bool) -> FinishReason {
    match raw {
        "STOP" => {
            if saw_tool_calls {
                FinishReason::ToolCalls
            } else {
                FinishReason::Stop
            }
        }
        "MAX_TOKENS" => FinishReason::Length,
        "SAFETY" | "RECITATION" | "PROHIBITED_CONTENT" | "BLOCKLIST" | "SPII" => {
            FinishReason::Refusal
        }
        other => FinishReason::Other(other.to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::registry::ProviderRegistry;
    use crate::stall::StallConfig;
    use crate::types::{CredentialKind, ReasoningSupport};
    use std::collections::BTreeMap;

    #[test]
    fn gemini_function_response_uses_tool_name_instead_of_tool_call_id() {
        let req = StreamRequest {
            provider_id: "google".to_string(),
            model_id: "gemini-2.5-pro".to_string(),
            credential_kind: CredentialKind::ApiKey,
            base_url: "https://generativelanguage.googleapis.com/v1beta".to_string(),
            api_key: Some("test-key".to_string()),
            extra_headers: BTreeMap::new(),
            system_prompt: None,
            messages: vec![
                ChatMessage {
                    role: MessageRole::User,
                    parts: vec![ContentPart::Text {
                        text: "Read Cargo.toml".to_string(),
                    }],
                },
                ChatMessage {
                    role: MessageRole::Assistant,
                    parts: vec![ContentPart::ToolCall {
                        id: "gemini-call-0".to_string(),
                        name: "read_file".to_string(),
                        arguments: json!({ "path": "Cargo.toml" }),
                    }],
                },
                ChatMessage {
                    role: MessageRole::Tool,
                    parts: vec![ContentPart::ToolResult {
                        tool_call_id: "gemini-call-0".to_string(),
                        content: "[package]\nname = \"demo\"".to_string(),
                        is_error: false,
                    }],
                },
            ],
            tools: Vec::new(),
            max_output_tokens: Some(1024),
            temperature: None,
            seed: None,
            reasoning_effort: None,
            capabilities: ProviderRegistry::with_builtins()
                .capabilities_for("google", CredentialKind::ApiKey)
                .unwrap()
                .clone(),
            reasoning_support: ReasoningSupport::None,
            openrouter: None,
            service_tier: None,
            ollama_num_ctx: None,
            openrouter_sort: None,
            stall: StallConfig::default(),
        };

        let body = build_body(&req);
        let response_name = body
            .pointer("/contents/2/parts/0/functionResponse/name")
            .and_then(Value::as_str);
        assert_eq!(response_name, Some("read_file"));
    }

    #[test]
    fn gemini_merges_consecutive_tool_and_user_turns() {
        let req = StreamRequest {
            provider_id: "google".to_string(),
            model_id: "gemini-2.5-pro".to_string(),
            credential_kind: CredentialKind::ApiKey,
            base_url: "https://generativelanguage.googleapis.com/v1beta".to_string(),
            api_key: Some("test-key".to_string()),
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
                        id: "gemini-call-0".to_string(),
                        name: "read_file".to_string(),
                        arguments: json!({ "path": "Cargo.toml" }),
                    }],
                },
                ChatMessage {
                    role: MessageRole::Tool,
                    parts: vec![ContentPart::ToolResult {
                        tool_call_id: "gemini-call-0".to_string(),
                        content: "ok".to_string(),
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
            capabilities: ProviderRegistry::with_builtins()
                .capabilities_for("google", CredentialKind::ApiKey)
                .unwrap()
                .clone(),
            reasoning_support: ReasoningSupport::None,
            openrouter: None,
            service_tier: None,
            ollama_num_ctx: None,
            openrouter_sort: None,
            stall: StallConfig::default(),
        };

        let body = build_body(&req);
        let contents = body["contents"].as_array().expect("contents array");
        assert_eq!(contents.len(), 3);
        assert_eq!(contents[2]["role"], "user");
        let parts = contents[2]["parts"].as_array().expect("merged parts");
        assert_eq!(parts.len(), 2);
        assert_eq!(parts[0]["functionResponse"]["name"], "read_file");
        assert_eq!(parts[1]["text"], "Early steering message");
    }
}
