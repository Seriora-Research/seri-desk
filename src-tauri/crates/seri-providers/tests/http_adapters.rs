use std::collections::BTreeMap;
use std::future::Future;
use std::pin::Pin;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::Duration;

use futures_util::StreamExt;
use serde_json::{json, Value};
use seri_providers::{
    compute_cost, refresh_models_dev_catalog, validate_api_key, validate_api_key_with_timeout,
    CatalogRefreshOutcome, CatalogSource, ChatMessage, ContentPart, CostStatus, CredentialKind,
    FinishReason, MessageRole, ModelPricing, OpenRouterOptions, ProtocolAdapterKind,
    ProviderCapabilities, ProviderClient, ProviderError, ProviderRegistry, ReasoningEffort,
    ReasoningSupport, StallConfig, StallPhase, StreamChunk, StreamRequest, TokenUsage,
    ToolDefinition, MODELS_DEV_CACHE_SOURCE,
};
use seri_storage::Database;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::Mutex;
use tokio_util::sync::CancellationToken;

#[derive(Debug, Clone)]
struct CapturedRequest {
    method: String,
    path: String,
    headers: BTreeMap<String, String>,
    body: String,
}

impl CapturedRequest {
    fn json_body(&self) -> Value {
        serde_json::from_str(&self.body).expect("captured body should be valid JSON")
    }
}

type BoxHandler = Arc<
    dyn Fn(CapturedRequest, TcpStream) -> Pin<Box<dyn Future<Output = ()> + Send>> + Send + Sync,
>;

async fn spawn_mock_server(handler: BoxHandler) -> (String, tokio::task::JoinHandle<()>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let base_url = format!("http://{addr}");

    let task = tokio::spawn(async move {
        loop {
            let Ok((mut stream, _)) = listener.accept().await else {
                break;
            };
            let handler = Arc::clone(&handler);
            tokio::spawn(async move {
                if let Some(req) = read_http_request(&mut stream).await {
                    handler(req, stream).await;
                }
            });
        }
    });

    (base_url, task)
}

async fn read_http_request(stream: &mut TcpStream) -> Option<CapturedRequest> {
    let mut buf = Vec::new();
    let mut tmp = [0u8; 4096];
    let header_end;
    loop {
        let n = stream.read(&mut tmp).await.ok()?;
        if n == 0 {
            return None;
        }
        buf.extend_from_slice(&tmp[..n]);
        if let Some(pos) = find_bytes(&buf, b"\r\n\r\n") {
            header_end = pos + 4;
            break;
        }
    }

    let head = String::from_utf8_lossy(&buf[..header_end - 4]);
    let mut lines = head.split("\r\n");
    let request_line = lines.next()?;
    let mut parts = request_line.split_whitespace();
    let method = parts.next()?.to_string();
    let path = parts.next()?.to_string();

    let mut headers = BTreeMap::new();
    for line in lines {
        if let Some((k, v)) = line.split_once(':') {
            headers.insert(k.trim().to_ascii_lowercase(), v.trim().to_string());
        }
    }

    let content_length: usize = headers
        .get("content-length")
        .and_then(|v| v.parse().ok())
        .unwrap_or(0);

    while buf.len() < header_end + content_length {
        let n = stream.read(&mut tmp).await.ok()?;
        if n == 0 {
            break;
        }
        buf.extend_from_slice(&tmp[..n]);
    }

    let body_end = (header_end + content_length).min(buf.len());
    let body = String::from_utf8_lossy(&buf[header_end..body_end]).into_owned();

    Some(CapturedRequest {
        method,
        path,
        headers,
        body,
    })
}

fn find_bytes(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    haystack
        .windows(needle.len())
        .position(|window| window == needle)
}

async fn write_http_response(stream: &mut TcpStream, status: &str, content_type: &str, body: &str) {
    let resp = format!(
        "HTTP/1.1 {status}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    let _ = stream.write_all(resp.as_bytes()).await;
    let _ = stream.flush().await;
}

fn sample_request(
    provider_id: &str,
    model_id: &str,
    credential_kind: CredentialKind,
    base_url: String,
    capabilities: ProviderCapabilities,
) -> StreamRequest {
    StreamRequest {
        provider_id: provider_id.to_string(),
        model_id: model_id.to_string(),
        credential_kind,
        base_url,
        api_key: Some("test-secret-key".to_string()),
        extra_headers: BTreeMap::new(),
        system_prompt: Some("You are concise.".to_string()),
        messages: vec![ChatMessage {
            role: MessageRole::User,
            parts: vec![ContentPart::Text {
                text: "Read Cargo.toml".to_string(),
            }],
        }],
        tools: vec![ToolDefinition {
            name: "read_file".to_string(),
            description: "Read a file".to_string(),
            parameters: json!({
                "type": "object",
                "properties": { "path": { "type": "string" } },
                "required": ["path"]
            }),
        }],
        max_output_tokens: Some(1024),
        temperature: Some(0.2),
        seed: Some(42),
        reasoning_effort: Some(ReasoningEffort::High),
        capabilities,
        reasoning_support: ReasoningSupport::Effort {
            values: vec![
                ReasoningEffort::Off,
                ReasoningEffort::Low,
                ReasoningEffort::Medium,
                ReasoningEffort::High,
            ],
        },
        openrouter: None,
        service_tier: None,
        ollama_num_ctx: None,
        openrouter_sort: None,
        stall: StallConfig {
            first_byte_timeout: Duration::from_secs(5),
            idle_timeout: Duration::from_secs(5),
            max_first_byte_retries: 1,
        },
    }
}

#[tokio::test]
async fn openai_chat_compat_streams_text_reasoning_tool_calls_usage_and_openrouter_options() {
    let captured = Arc::new(Mutex::new(Vec::<CapturedRequest>::new()));
    let captured_ref = Arc::clone(&captured);

    let sse_body = concat!(
        ": OPENROUTER PROCESSING\n\n",
        "data: {\"provider\":\"Anthropic\",\"choices\":[{\"delta\":{\"reasoning_content\":\"Checking file...\"}}]}\n\n",
        "data: {\"provider\":\"Anthropic\",\"choices\":[{\"delta\":{\"content\":\"Reading now.\"}}]}\n\n",
        "data: {\"choices\":[{\"delta\":{\"tool_calls\":[{\"index\":0,\"id\":\"call_1\",\"function\":{\"name\":\"read_file\",\"arguments\":\"{\\\"path\\\":\"}}]}}]}\n\n",
        "data: {\"choices\":[{\"delta\":{\"tool_calls\":[{\"index\":0,\"function\":{\"arguments\":\"\\\"Cargo.toml\\\"}\"}}]},\"finish_reason\":\"tool_calls\"}]}\n\n",
        "data: {\"provider\":\"Anthropic\",\"choices\":[],\"usage\":{\"prompt_tokens\":100,\"completion_tokens\":25,\"prompt_tokens_details\":{\"cached_tokens\":40},\"cost\":0.00125}}\n\n",
        "data: [DONE]\n\n"
    );

    let (base_url, server) = spawn_mock_server(Arc::new(move |req, mut stream| {
        let captured_ref = Arc::clone(&captured_ref);
        Box::pin(async move {
            captured_ref.lock().await.push(req);
            write_http_response(&mut stream, "200 OK", "text/event-stream", sse_body).await;
        })
    }))
    .await;

    let registry = ProviderRegistry::with_builtins();
    let caps = registry
        .capabilities_for("openrouter", CredentialKind::ApiKey)
        .unwrap()
        .clone();

    let client = ProviderClient::new().unwrap();

    // 1. Sticky session_id mode.
    let mut req_sticky = sample_request(
        "openrouter",
        "anthropic/claude-sonnet-4.5",
        CredentialKind::ApiKey,
        base_url.clone(),
        caps.clone(),
    );
    req_sticky.openrouter = Some(OpenRouterOptions {
        session_id: Some("sess-sticky-1".to_string()),
        provider_order: None,
    });

    let mut stream = client
        .stream(
            ProtocolAdapterKind::OpenAiChatCompat,
            req_sticky,
            CancellationToken::new(),
        )
        .await
        .unwrap();

    let mut chunks = Vec::new();
    while let Some(item) = stream.next().await {
        chunks.push(item.unwrap());
    }

    assert!(chunks.contains(&StreamChunk::ReasoningDelta("Checking file...".to_string())));
    assert!(chunks.contains(&StreamChunk::TextDelta("Reading now.".to_string())));
    assert!(chunks.contains(&StreamChunk::ToolCallComplete {
        id: "call_1".to_string(),
        name: "read_file".to_string(),
        arguments: json!({ "path": "Cargo.toml" }),
    }));
    assert!(chunks.contains(&StreamChunk::Usage {
        usage: TokenUsage {
            input_tokens: 100,
            output_tokens: 25,
            cache_read_tokens: 40,
            cache_write_tokens: 0,
        },
        actual_cost_usd: Some(0.00125),
        served_provider: Some("Anthropic".to_string()),
    }));
    assert_eq!(
        chunks.last(),
        Some(&StreamChunk::Done {
            finish_reason: FinishReason::ToolCalls,
        })
    );

    // 2. Explicit upstream order mode (mutually exclusive with session_id even if both set).
    let mut req_order = sample_request(
        "openrouter",
        "anthropic/claude-sonnet-4.5",
        CredentialKind::ApiKey,
        base_url,
        caps,
    );
    req_order.openrouter = Some(OpenRouterOptions {
        session_id: Some("must-be-omitted".to_string()),
        provider_order: Some(vec!["Anthropic".to_string(), "Bedrock".to_string()]),
    });

    let mut stream2 = client
        .stream(
            ProtocolAdapterKind::OpenAiChatCompat,
            req_order,
            CancellationToken::new(),
        )
        .await
        .unwrap();
    while let Some(item) = stream2.next().await {
        item.unwrap();
    }

    let requests = captured.lock().await;
    assert_eq!(requests.len(), 2);
    assert_eq!(requests[0].method, "POST");
    assert_eq!(requests[0].path, "/chat/completions");
    assert_eq!(
        requests[0].headers.get("authorization").map(String::as_str),
        Some("Bearer test-secret-key")
    );

    let sticky_body = requests[0].json_body();
    assert_eq!(sticky_body["session_id"], json!("sess-sticky-1"));
    assert!(sticky_body.get("provider").is_none());
    assert_eq!(sticky_body["reasoning"], json!({ "effort": "high" }));

    let order_body = requests[1].json_body();
    assert!(order_body.get("session_id").is_none());
    assert_eq!(
        order_body["provider"],
        json!({ "order": ["Anthropic", "Bedrock"], "allow_fallbacks": false })
    );

    server.abort();
}

#[tokio::test]
async fn openrouter_402_and_context_overflow_return_typed_errors() {
    let calls = Arc::new(AtomicUsize::new(0));
    let calls_ref = Arc::clone(&calls);

    let (base_url, server) = spawn_mock_server(Arc::new(move |_req, mut stream| {
        let n = calls_ref.fetch_add(1, Ordering::SeqCst);
        Box::pin(async move {
            match n {
                0 => {
                    write_http_response(
                        &mut stream,
                        "402 Payment Required",
                        "application/json",
                        r#"{"error":{"message":"This request requires more credits, or fewer max_tokens. You requested up to 16384 tokens, but can only afford 2048."}}"#,
                    )
                    .await;
                }
                1 => {
                    write_http_response(
                        &mut stream,
                        "400 Bad Request",
                        "application/json",
                        r#"{"error":{"code":"context_length_exceeded","message":"This model's maximum context length is 128000 tokens."}}"#,
                    )
                    .await;
                }
                _ => {
                    write_http_response(
                        &mut stream,
                        "413 Payload Too Large",
                        "application/json",
                        r#"{"error":{"message":"request entity too large"}}"#,
                    )
                    .await;
                }
            }
        })
    }))
    .await;

    let registry = ProviderRegistry::with_builtins();
    let caps = registry
        .capabilities_for("openrouter", CredentialKind::ApiKey)
        .unwrap()
        .clone();
    let client = ProviderClient::new().unwrap();

    let err_402 = client
        .stream(
            ProtocolAdapterKind::OpenAiChatCompat,
            sample_request(
                "openrouter",
                "openai/gpt-5",
                CredentialKind::ApiKey,
                base_url.clone(),
                caps.clone(),
            ),
            CancellationToken::new(),
        )
        .await
        .err()
        .expect("expected 402 error");
    assert!(matches!(
        err_402,
        ProviderError::InsufficientCredits {
            affordable_output_tokens: Some(2048),
            ..
        }
    ));

    let err_400 = client
        .stream(
            ProtocolAdapterKind::OpenAiChatCompat,
            sample_request(
                "openrouter",
                "openai/gpt-5",
                CredentialKind::ApiKey,
                base_url.clone(),
                caps.clone(),
            ),
            CancellationToken::new(),
        )
        .await
        .err()
        .expect("expected 400 context overflow");
    assert!(matches!(err_400, ProviderError::ContextOverflow(_)));

    let err_413 = client
        .stream(
            ProtocolAdapterKind::OpenAiChatCompat,
            sample_request(
                "openrouter",
                "openai/gpt-5",
                CredentialKind::ApiKey,
                base_url,
                caps,
            ),
            CancellationToken::new(),
        )
        .await
        .err()
        .expect("expected 413 context overflow");
    assert!(matches!(err_413, ProviderError::ContextOverflow(_)));

    server.abort();
}

#[tokio::test]
async fn openai_responses_handles_subscription_flags_tool_calls_and_refusal_recovery() {
    let captured = Arc::new(Mutex::new(Vec::<CapturedRequest>::new()));
    let captured_ref = Arc::clone(&captured);
    let calls = Arc::new(AtomicUsize::new(0));
    let calls_ref = Arc::clone(&calls);

    let sse_normal = concat!(
        "data: {\"type\":\"response.created\",\"response\":{\"id\":\"resp_1\"}}\n\n",
        "data: {\"type\":\"response.reasoning_summary_text.delta\",\"delta\":\"Thinking...\"}\n\n",
        "data: {\"type\":\"response.output_text.delta\",\"delta\":\"Done!\"}\n\n",
        "data: {\"type\":\"response.output_item.added\",\"item\":{\"id\":\"fc_1\",\"type\":\"function_call\",\"call_id\":\"call_abc\",\"name\":\"read_file\"}}\n\n",
        "data: {\"type\":\"response.function_call_arguments.delta\",\"item_id\":\"fc_1\",\"delta\":\"{\\\"path\\\":\\\"README.md\\\"}\"}\n\n",
        "data: {\"type\":\"response.function_call_arguments.done\",\"item_id\":\"fc_1\",\"arguments\":\"{\\\"path\\\":\\\"README.md\\\"}\"}\n\n",
        "data: {\"type\":\"response.completed\",\"response\":{\"usage\":{\"input_tokens\":80,\"output_tokens\":20,\"input_tokens_details\":{\"cached_tokens\":30}}}}\n\n"
    );

    let sse_refusal = concat!(
        "data: {malformed json frame\n\n",
        "data: {\"type\":\"response.refusal.delta\",\"delta\":\"I cannot \"}\n\n",
        "data: {\"type\":\"response.refusal.done\",\"refusal\":\"I cannot comply.\"}\n\n",
        "data: {\"type\":\"response.output_item.done\",\"item\":{\"type\":\"message\",\"content\":[{\"type\":\"refusal\",\"refusal\":\"Authoritative refusal.\"}]}}\n\n",
        "data: {\"type\":\"response.completed\",\"response\":{\"output\":[{\"type\":\"message\",\"content\":[{\"type\":\"refusal\",\"refusal\":\"Completed refusal.\"}]}]}}\n\n"
    );

    let (base_url, server) = spawn_mock_server(Arc::new(move |req, mut stream| {
        let captured_ref = Arc::clone(&captured_ref);
        let n = calls_ref.fetch_add(1, Ordering::SeqCst);
        Box::pin(async move {
            captured_ref.lock().await.push(req);
            let body = if n == 0 { sse_normal } else { sse_refusal };
            write_http_response(&mut stream, "200 OK", "text/event-stream", body).await;
        })
    }))
    .await;

    let registry = ProviderRegistry::with_builtins();
    let sub_caps = registry
        .capabilities_for("openai", CredentialKind::Subscription)
        .unwrap()
        .clone();
    let client = ProviderClient::new().unwrap();

    // 1. Normal subscription stream with reasoning + text + tool call + usage.
    let req = sample_request(
        "openai",
        "gpt-5-codex",
        CredentialKind::Subscription,
        base_url.clone(),
        sub_caps.clone(),
    );
    let mut stream = client
        .stream(
            ProtocolAdapterKind::OpenAiResponses,
            req,
            CancellationToken::new(),
        )
        .await
        .unwrap();

    let mut chunks = Vec::new();
    while let Some(item) = stream.next().await {
        chunks.push(item.unwrap());
    }

    assert!(chunks.contains(&StreamChunk::ReasoningDelta("Thinking...".to_string())));
    assert!(chunks.contains(&StreamChunk::TextDelta("Done!".to_string())));
    assert!(chunks.contains(&StreamChunk::ToolCallComplete {
        id: "call_abc".to_string(),
        name: "read_file".to_string(),
        arguments: json!({ "path": "README.md" }),
    }));
    assert!(chunks.contains(&StreamChunk::Usage {
        usage: TokenUsage {
            input_tokens: 80,
            output_tokens: 20,
            cache_read_tokens: 30,
            cache_write_tokens: 0,
        },
        actual_cost_usd: None,
        served_provider: None,
    }));
    assert_eq!(
        chunks.last(),
        Some(&StreamChunk::Done {
            finish_reason: FinishReason::ToolCalls,
        })
    );

    // 2. Refusal recovery with malformed JSON resilience and exact item_parts precedence.
    let req_refusal = sample_request(
        "openai",
        "gpt-5-codex",
        CredentialKind::Subscription,
        base_url,
        sub_caps,
    );
    let mut refusal_stream = client
        .stream(
            ProtocolAdapterKind::OpenAiResponses,
            req_refusal,
            CancellationToken::new(),
        )
        .await
        .unwrap();

    let mut refusal_chunks = Vec::new();
    while let Some(item) = refusal_stream.next().await {
        refusal_chunks.push(item.unwrap());
    }

    assert!(refusal_chunks.contains(&StreamChunk::Refusal("Authoritative refusal.".to_string())));
    assert_eq!(
        refusal_chunks.last(),
        Some(&StreamChunk::Done {
            finish_reason: FinishReason::Refusal,
        })
    );

    let requests = captured.lock().await;
    assert_eq!(requests[0].path, "/responses");
    let body = requests[0].json_body();
    assert_eq!(body["store"], json!(false));
    assert_eq!(body["include"], json!(["reasoning.encrypted_content"]));
    assert_eq!(body["reasoning"], json!({ "effort": "high" }));
    assert!(body.get("max_output_tokens").is_none());
    assert!(body.get("temperature").is_none());
    assert!(body.get("seed").is_none());

    server.abort();
}

#[tokio::test]
async fn anthropic_messages_streams_thinking_text_tools_and_normalizes_cache_usage() {
    let captured = Arc::new(Mutex::new(Vec::<CapturedRequest>::new()));
    let captured_ref = Arc::clone(&captured);

    let sse_body = concat!(
        "event: message_start\n",
        "data: {\"type\":\"message_start\",\"message\":{\"usage\":{\"input_tokens\":200,\"cache_read_input_tokens\":600,\"cache_creation_input_tokens\":200,\"output_tokens\":1}}}\n\n",
        "event: content_block_start\n",
        "data: {\"type\":\"content_block_start\",\"index\":0,\"content_block\":{\"type\":\"thinking\",\"thinking\":\"\"}}\n\n",
        "event: content_block_delta\n",
        "data: {\"type\":\"content_block_delta\",\"index\":0,\"delta\":{\"type\":\"thinking_delta\",\"thinking\":\"Inspecting.\"}}\n\n",
        "event: content_block_stop\n",
        "data: {\"type\":\"content_block_stop\",\"index\":0}\n\n",
        "event: content_block_start\n",
        "data: {\"type\":\"content_block_start\",\"index\":1,\"content_block\":{\"type\":\"text\",\"text\":\"\"}}\n\n",
        "event: content_block_delta\n",
        "data: {\"type\":\"content_block_delta\",\"index\":1,\"delta\":{\"type\":\"text_delta\",\"text\":\"Let me read it.\"}}\n\n",
        "event: content_block_stop\n",
        "data: {\"type\":\"content_block_stop\",\"index\":1}\n\n",
        "event: content_block_start\n",
        "data: {\"type\":\"content_block_start\",\"index\":2,\"content_block\":{\"type\":\"tool_use\",\"id\":\"toolu_1\",\"name\":\"read_file\",\"input\":{}}}\n\n",
        "event: content_block_delta\n",
        "data: {\"type\":\"content_block_delta\",\"index\":2,\"delta\":{\"type\":\"input_json_delta\",\"partial_json\":\"{\\\"path\\\":\\\"lib.rs\\\"}\"}}\n\n",
        "event: content_block_stop\n",
        "data: {\"type\":\"content_block_stop\",\"index\":2}\n\n",
        "event: message_delta\n",
        "data: {\"type\":\"message_delta\",\"delta\":{\"stop_reason\":\"tool_use\"},\"usage\":{\"output_tokens\":50}}\n\n",
        "event: message_stop\n",
        "data: {\"type\":\"message_stop\"}\n\n"
    );

    let (base_url, server) = spawn_mock_server(Arc::new(move |req, mut stream| {
        let captured_ref = Arc::clone(&captured_ref);
        Box::pin(async move {
            captured_ref.lock().await.push(req);
            write_http_response(&mut stream, "200 OK", "text/event-stream", sse_body).await;
        })
    }))
    .await;

    let registry = ProviderRegistry::with_builtins();
    let caps = registry
        .capabilities_for("anthropic", CredentialKind::ApiKey)
        .unwrap()
        .clone();
    let client = ProviderClient::new().unwrap();

    let req = sample_request(
        "anthropic",
        "claude-sonnet-4-5",
        CredentialKind::ApiKey,
        base_url,
        caps,
    );

    let mut stream = client
        .stream(
            ProtocolAdapterKind::AnthropicMessages,
            req,
            CancellationToken::new(),
        )
        .await
        .unwrap();

    let mut chunks = Vec::new();
    while let Some(item) = stream.next().await {
        chunks.push(item.unwrap());
    }

    assert!(chunks.contains(&StreamChunk::ReasoningDelta("Inspecting.".to_string())));
    assert!(chunks.contains(&StreamChunk::TextDelta("Let me read it.".to_string())));
    assert!(chunks.contains(&StreamChunk::ToolCallComplete {
        id: "toolu_1".to_string(),
        name: "read_file".to_string(),
        arguments: json!({ "path": "lib.rs" }),
    }));

    let usage = chunks
        .iter()
        .find_map(|c| match c {
            StreamChunk::Usage { usage, .. } => Some(*usage),
            _ => None,
        })
        .expect("usage chunk expected");
    assert_eq!(usage.input_tokens, 1_000);
    assert_eq!(usage.cache_read_tokens, 600);
    assert_eq!(usage.cache_write_tokens, 200);
    assert_eq!(usage.output_tokens, 50);

    // Verify normalized Anthropic usage flows accurately into compute_cost without undercounting.
    let pricing = ModelPricing {
        input_per_million_usd: 3.0,
        output_per_million_usd: 15.0,
        cache_read_per_million_usd: Some(0.3),
        cache_write_per_million_usd: Some(3.75),
    };
    let report = compute_cost(CredentialKind::ApiKey, Some(&pricing), &usage, None);
    assert_eq!(report.status, CostStatus::Estimated);
    let expected = (200.0 * 3.0 + 600.0 * 0.3 + 200.0 * 3.75 + 50.0 * 15.0) / 1_000_000.0;
    assert!((report.amount_usd.unwrap() - expected).abs() < 1e-12);

    assert_eq!(
        chunks.last(),
        Some(&StreamChunk::Done {
            finish_reason: FinishReason::ToolCalls,
        })
    );

    let requests = captured.lock().await;
    assert_eq!(requests[0].path, "/messages");
    assert_eq!(
        requests[0].headers.get("x-api-key").map(String::as_str),
        Some("test-secret-key")
    );
    assert_eq!(
        requests[0]
            .headers
            .get("anthropic-version")
            .map(String::as_str),
        Some("2023-06-01")
    );
    let body = requests[0].json_body();
    assert_eq!(
        body["thinking"],
        json!({ "type": "enabled", "budget_tokens": 20000 })
    );
    assert!(body.get("seed").is_none());

    server.abort();
}

#[tokio::test]
async fn google_gemini_streams_thoughts_text_function_calls_and_usage() {
    let captured = Arc::new(Mutex::new(Vec::<CapturedRequest>::new()));
    let captured_ref = Arc::clone(&captured);

    let sse_body = concat!(
        "data: {\"candidates\":[{\"content\":{\"parts\":[{\"text\":\"Weighing options\",\"thought\":true}]}}]}\n\n",
        "data: {\"candidates\":[{\"content\":{\"parts\":[{\"text\":\"Calling tool.\"}]}}]}\n\n",
        "data: {\"candidates\":[{\"content\":{\"parts\":[{\"functionCall\":{\"name\":\"read_file\",\"args\":{\"path\":\"main.rs\"}}}]},\"finishReason\":\"STOP\"}],\"usageMetadata\":{\"promptTokenCount\":120,\"candidatesTokenCount\":30,\"thoughtsTokenCount\":10,\"cachedContentTokenCount\":50}}\n\n"
    );

    let (base_url, server) = spawn_mock_server(Arc::new(move |req, mut stream| {
        let captured_ref = Arc::clone(&captured_ref);
        Box::pin(async move {
            captured_ref.lock().await.push(req);
            write_http_response(&mut stream, "200 OK", "text/event-stream", sse_body).await;
        })
    }))
    .await;

    let registry = ProviderRegistry::with_builtins();
    let caps = registry
        .capabilities_for("google", CredentialKind::ApiKey)
        .unwrap()
        .clone();
    let client = ProviderClient::new().unwrap();

    let req = sample_request(
        "google",
        "gemini-2.5-flash",
        CredentialKind::ApiKey,
        base_url,
        caps,
    );

    let mut stream = client
        .stream(
            ProtocolAdapterKind::GoogleGemini,
            req,
            CancellationToken::new(),
        )
        .await
        .unwrap();

    let mut chunks = Vec::new();
    while let Some(item) = stream.next().await {
        chunks.push(item.unwrap());
    }

    assert!(chunks.contains(&StreamChunk::ReasoningDelta("Weighing options".to_string())));
    assert!(chunks.contains(&StreamChunk::TextDelta("Calling tool.".to_string())));
    assert!(chunks.contains(&StreamChunk::ToolCallComplete {
        id: "gemini-call-0".to_string(),
        name: "read_file".to_string(),
        arguments: json!({ "path": "main.rs" }),
    }));
    assert!(chunks.contains(&StreamChunk::Usage {
        usage: TokenUsage {
            input_tokens: 120,
            output_tokens: 40,
            cache_read_tokens: 50,
            cache_write_tokens: 0,
        },
        actual_cost_usd: None,
        served_provider: None,
    }));
    assert_eq!(
        chunks.last(),
        Some(&StreamChunk::Done {
            finish_reason: FinishReason::ToolCalls,
        })
    );

    let requests = captured.lock().await;
    assert_eq!(
        requests[0].path,
        "/models/gemini-2.5-flash:streamGenerateContent?alt=sse"
    );
    assert_eq!(
        requests[0]
            .headers
            .get("x-goog-api-key")
            .map(String::as_str),
        Some("test-secret-key")
    );
    let body = requests[0].json_body();
    assert_eq!(
        body["generationConfig"]["thinkingConfig"],
        json!({ "thinkingLevel": "high" })
    );
    assert_eq!(body["generationConfig"]["maxOutputTokens"], json!(1024));

    server.abort();
}

#[tokio::test]
async fn provider_client_retries_first_byte_stall_and_enforces_idle_timeout_over_tcp() {
    let attempts = Arc::new(AtomicUsize::new(0));
    let attempts_ref = Arc::clone(&attempts);

    let (base_url, server) = spawn_mock_server(Arc::new(move |_req, mut stream| {
        let attempt = attempts_ref.fetch_add(1, Ordering::SeqCst) + 1;
        Box::pin(async move {
            if attempt == 1 {
                // Hold connection open silently past first_byte_timeout.
                tokio::time::sleep(Duration::from_secs(5)).await;
                return;
            }
            // Attempt 2: immediately send headers + one text chunk, then only keep-alives / empty holds.
            let headers =
                "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nConnection: close\r\n\r\n";
            if stream.write_all(headers.as_bytes()).await.is_err() {
                return;
            }
            let first = "data: {\"choices\":[{\"delta\":{\"content\":\"alive\"}}]}\n\n";
            if stream.write_all(first.as_bytes()).await.is_err() {
                return;
            }
            let _ = stream.flush().await;

            // Emit Hold pulses (empty content + comments) that must NOT reset idle_timeout.
            for _ in 0..20 {
                tokio::time::sleep(Duration::from_millis(25)).await;
                let pulse =
                    ": keep-alive\n\ndata: {\"choices\":[{\"delta\":{\"content\":\"\"}}]}\n\n";
                if stream.write_all(pulse.as_bytes()).await.is_err() {
                    break;
                }
                let _ = stream.flush().await;
            }
        })
    }))
    .await;

    let registry = ProviderRegistry::with_builtins();
    let caps = registry
        .capabilities_for("groq", CredentialKind::ApiKey)
        .unwrap()
        .clone();
    let client = ProviderClient::new().unwrap();
    let caller = CancellationToken::new();

    let mut req = sample_request(
        "groq",
        "llama-3.1-8b-instant",
        CredentialKind::ApiKey,
        base_url,
        caps,
    );
    req.stall = StallConfig {
        first_byte_timeout: Duration::from_millis(80),
        idle_timeout: Duration::from_millis(90),
        max_first_byte_retries: 1,
    };

    let mut stream = client
        .stream(ProtocolAdapterKind::OpenAiChatCompat, req, caller.clone())
        .await
        .expect("attempt 2 should recover from first-byte stall");

    assert_eq!(attempts.load(Ordering::SeqCst), 2);
    assert_eq!(
        stream.next().await.unwrap().unwrap(),
        StreamChunk::TextDelta("alive".to_string())
    );

    let mut saw_idle_stall = false;
    while let Some(item) = stream.next().await {
        match item {
            Ok(StreamChunk::Hold) => continue,
            Err(ProviderError::Stalled {
                phase: StallPhase::Idle,
                ..
            }) => {
                saw_idle_stall = true;
                break;
            }
            other => panic!("unexpected item: {other:?}"),
        }
    }
    assert!(saw_idle_stall);
    assert!(!caller.is_cancelled());

    server.abort();
}

#[tokio::test]
async fn validate_api_key_handles_200_401_403_500_timeout_and_empty_key() {
    let calls = Arc::new(AtomicUsize::new(0));
    let calls_ref = Arc::clone(&calls);
    let captured = Arc::new(Mutex::new(Vec::<CapturedRequest>::new()));
    let captured_ref = Arc::clone(&captured);

    let (base_url, server) = spawn_mock_server(Arc::new(move |req, mut stream| {
        let n = calls_ref.fetch_add(1, Ordering::SeqCst);
        let captured_ref = Arc::clone(&captured_ref);
        Box::pin(async move {
            captured_ref.lock().await.push(req);
            match n {
                0 => {
                    write_http_response(
                        &mut stream,
                        "200 OK",
                        "text/event-stream",
                        "data: {\"choices\":[{\"delta\":{\"content\":\"ok\"},\"finish_reason\":\"stop\"}]}\n\ndata: [DONE]\n\n",
                    )
                    .await;
                }
                1 => {
                    write_http_response(
                        &mut stream,
                        "401 Unauthorized",
                        "application/json",
                        r#"{"error":{"message":"Invalid API key"}}"#,
                    )
                    .await;
                }
                2 => {
                    write_http_response(
                        &mut stream,
                        "403 Forbidden",
                        "application/json",
                        r#"{"error":{"message":"Account lacks access"}}"#,
                    )
                    .await;
                }
                3 => {
                    write_http_response(
                        &mut stream,
                        "500 Internal Server Error",
                        "application/json",
                        r#"{"error":{"message":"upstream temporary outage"}}"#,
                    )
                    .await;
                }
                _ => {
                    tokio::time::sleep(Duration::from_secs(5)).await;
                }
            }
        })
    }))
    .await;

    let registry = ProviderRegistry::with_builtins();
    let groq = registry.get("groq").unwrap();
    let client = ProviderClient::new().unwrap();

    // Empty key fails without hitting network.
    let empty = validate_api_key(&client, groq, "   ", Some(&base_url)).await;
    assert!(!empty.ok);
    assert!(empty.checked);
    assert!(empty.error.is_some());

    // 200 OK succeeds and records checked: true.
    let ok = validate_api_key(&client, groq, "gsk_valid", Some(&base_url)).await;
    assert!(ok.ok);
    assert!(ok.checked);
    assert!(ok.warning.is_none());
    assert!(ok.error.is_none());

    // 401 blocks saving.
    let unauth = validate_api_key(&client, groq, "gsk_bad", Some(&base_url)).await;
    assert!(!unauth.ok);
    assert!(unauth.checked);
    assert!(unauth.error.as_deref().unwrap().contains("401"));

    // 403 blocks saving.
    let forbidden = validate_api_key(&client, groq, "gsk_denied", Some(&base_url)).await;
    assert!(!forbidden.ok);
    assert!(forbidden.checked);
    assert!(forbidden.error.as_deref().unwrap().contains("403"));

    // 500 allows saving with warning.
    let server_err = validate_api_key(&client, groq, "gsk_temp", Some(&base_url)).await;
    assert!(server_err.ok);
    assert!(!server_err.checked);
    assert!(server_err.warning.is_some());
    assert!(server_err.error.is_none());

    // Timeout allows saving with warning.
    let timed_out = validate_api_key_with_timeout(
        &client,
        groq,
        "gsk_slow",
        Some(&base_url),
        Duration::from_millis(80),
    )
    .await;
    assert!(timed_out.ok);
    assert!(!timed_out.checked);
    assert!(timed_out.warning.is_some());
    assert!(timed_out.error.is_none());

    let requests = captured.lock().await;
    let first_body = requests[0].json_body();
    assert_eq!(first_body["model"], json!("llama-3.1-8b-instant"));
    assert_eq!(first_body["max_tokens"], json!(1));

    server.abort();
}

#[tokio::test]
async fn refresh_models_dev_catalog_handles_200_304_etag_and_network_fallback() {
    let seen_if_none_match = Arc::new(Mutex::new(Vec::<Option<String>>::new()));
    let seen_ref = Arc::clone(&seen_if_none_match);

    let catalog_json = r#"{
        "openai": {
            "models": {
                "gpt-5-live": {
                    "id": "gpt-5-live",
                    "name": "GPT-5 Live",
                    "tool_call": true,
                    "limit": { "context": 400000, "output": 128000 },
                    "cost": { "input": 2.0, "output": 10.0 }
                }
            }
        }
    }"#;

    let (base_url, server) = spawn_mock_server(Arc::new(move |req, mut stream| {
        let seen_ref = Arc::clone(&seen_ref);
        Box::pin(async move {
            let inm = req.headers.get("if-none-match").cloned();
            seen_ref.lock().await.push(inm.clone());
            if inm.as_deref() == Some("\"etag-v1\"") {
                let resp = "HTTP/1.1 304 Not Modified\r\nETag: \"etag-v1\"\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";
                let _ = stream.write_all(resp.as_bytes()).await;
                let _ = stream.flush().await;
            } else {
                let resp = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nETag: \"etag-v1\"\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{catalog_json}",
                    catalog_json.len()
                );
                let _ = stream.write_all(resp.as_bytes()).await;
                let _ = stream.flush().await;
            }
        })
    }))
    .await;

    let url = format!("{base_url}/api.json");
    let db = Database::open_in_memory().unwrap();
    let client = ProviderClient::new().unwrap();

    // 1. Initial 200 OK populates cache with ETag.
    let (service_1, outcome_1) =
        refresh_models_dev_catalog(client.http_client(), &db, Some(&url), 10_000)
            .await
            .unwrap();
    assert_eq!(outcome_1, CatalogRefreshOutcome::Updated);
    assert_eq!(service_1.source(), CatalogSource::LiveRefresh);
    assert_eq!(service_1.etag(), Some("\"etag-v1\""));
    assert_eq!(service_1.fetched_at_ms(), Some(10_000));
    assert!(service_1
        .find_model("openai", "gpt-5-live", CredentialKind::ApiKey)
        .is_some());

    let cached_before = db
        .get_catalog_cache(MODELS_DEV_CACHE_SOURCE)
        .unwrap()
        .unwrap();

    // 2. Second request sends If-None-Match and receives 304 Not Modified -> timestamp updated, payload preserved.
    let (service_2, outcome_2) =
        refresh_models_dev_catalog(client.http_client(), &db, Some(&url), 25_000)
            .await
            .unwrap();
    assert_eq!(outcome_2, CatalogRefreshOutcome::NotModified);
    assert_eq!(service_2.source(), CatalogSource::SqliteCache);
    assert_eq!(service_2.etag(), Some("\"etag-v1\""));
    assert_eq!(service_2.fetched_at_ms(), Some(25_000));
    assert!(service_2
        .find_model("openai", "gpt-5-live", CredentialKind::ApiKey)
        .is_some());

    let cached_after = db
        .get_catalog_cache(MODELS_DEV_CACHE_SOURCE)
        .unwrap()
        .unwrap();
    assert_eq!(cached_after.payload_json, cached_before.payload_json);
    assert_eq!(cached_after.fetched_at_ms, 25_000);

    let inm_headers = seen_if_none_match.lock().await;
    assert_eq!(
        inm_headers.as_slice(),
        &[None, Some("\"etag-v1\"".to_string())]
    );

    // 3. Network failure falls back gracefully to SQLite cache without failing.
    server.abort();
    drop(inm_headers);
    let dead_listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let dead_url = format!("http://{}/api.json", dead_listener.local_addr().unwrap());
    drop(dead_listener);

    let (service_3, outcome_3) =
        refresh_models_dev_catalog(client.http_client(), &db, Some(&dead_url), 40_000)
            .await
            .unwrap();
    assert_eq!(outcome_3, CatalogRefreshOutcome::Fallback);
    assert_eq!(service_3.source(), CatalogSource::SqliteCache);
    assert!(service_3
        .find_model("openai", "gpt-5-live", CredentialKind::ApiKey)
        .is_some());
}

#[tokio::test]
async fn adapters_translate_service_tier_ollama_num_ctx_openrouter_sort_and_anthropic_beta() {
    let captured = Arc::new(Mutex::new(Vec::<CapturedRequest>::new()));
    let captured_ref = Arc::clone(&captured);

    let (base_url, server) = spawn_mock_server(Arc::new(move |req, mut stream| {
        let captured_ref = Arc::clone(&captured_ref);
        Box::pin(async move {
            let path = req.path.clone();
            captured_ref.lock().await.push(req);
            let sse = if path.ends_with("/messages") {
                "event: message_stop\ndata: {\"type\":\"message_stop\"}\n\n"
            } else if path.ends_with("/responses") {
                "data: {\"type\":\"response.completed\",\"response\":{}}\n\n"
            } else {
                "data: [DONE]\n\n"
            };
            write_http_response(&mut stream, "200 OK", "text/event-stream", sse).await;
        })
    }))
    .await;

    let registry = ProviderRegistry::with_builtins();
    let client = ProviderClient::new().unwrap();

    // 1. OpenAI Responses emits service_tier: "priority" (both API key and Subscription paths).
    let mut responses_req = sample_request(
        "openai",
        "gpt-5.6-luna",
        CredentialKind::Subscription,
        base_url.clone(),
        registry
            .capabilities_for("openai", CredentialKind::Subscription)
            .unwrap()
            .clone(),
    );
    responses_req.service_tier = Some("priority".to_string());
    let mut stream = client
        .stream(
            ProtocolAdapterKind::OpenAiResponses,
            responses_req,
            CancellationToken::new(),
        )
        .await
        .unwrap();
    while let Some(item) = stream.next().await {
        item.unwrap();
    }

    // 2. OpenAI Chat Compat emits service_tier and Ollama options.num_ctx.
    let mut ollama_req = sample_request(
        "local-ollama",
        "qwen3:32b",
        CredentialKind::Local,
        base_url.clone(),
        seri_providers::default_local_capabilities(),
    );
    ollama_req.service_tier = Some("priority".to_string());
    ollama_req.ollama_num_ctx = Some(32_768);
    let mut stream = client
        .stream(
            ProtocolAdapterKind::OpenAiChatCompat,
            ollama_req,
            CancellationToken::new(),
        )
        .await
        .unwrap();
    while let Some(item) = stream.next().await {
        item.unwrap();
    }

    // 3. OpenRouter merges provider.sort = "throughput" alongside existing provider.order without overwriting.
    let mut or_req = sample_request(
        "openrouter",
        "anthropic/claude-sonnet-4.5",
        CredentialKind::ApiKey,
        base_url.clone(),
        registry
            .capabilities_for("openrouter", CredentialKind::ApiKey)
            .unwrap()
            .clone(),
    );
    or_req.openrouter = Some(OpenRouterOptions {
        session_id: None,
        provider_order: Some(vec!["Anthropic".to_string()]),
    });
    or_req.openrouter_sort = Some("throughput".to_string());
    let mut stream = client
        .stream(
            ProtocolAdapterKind::OpenAiChatCompat,
            or_req,
            CancellationToken::new(),
        )
        .await
        .unwrap();
    while let Some(item) = stream.next().await {
        item.unwrap();
    }

    // 4. Anthropic merges multiple / duplicate anthropic-beta headers cleanly.
    let mut anthropic_req = sample_request(
        "anthropic",
        "claude-sonnet-4-5",
        CredentialKind::ApiKey,
        base_url,
        registry
            .capabilities_for("anthropic", CredentialKind::ApiKey)
            .unwrap()
            .clone(),
    );
    anthropic_req.extra_headers.insert(
        "Anthropic-Beta".to_string(),
        "interleaved-thinking-2025-05-14".to_string(),
    );
    anthropic_req.extra_headers.insert(
        "anthropic-beta".to_string(),
        "context-1m-2025-08-07, interleaved-thinking-2025-05-14".to_string(),
    );
    let mut stream = client
        .stream(
            ProtocolAdapterKind::AnthropicMessages,
            anthropic_req,
            CancellationToken::new(),
        )
        .await
        .unwrap();
    while let Some(item) = stream.next().await {
        item.unwrap();
    }

    let requests = captured.lock().await;
    assert_eq!(requests.len(), 4);

    let responses_body = requests[0].json_body();
    assert_eq!(responses_body["service_tier"], json!("priority"));

    let ollama_body = requests[1].json_body();
    assert_eq!(ollama_body["service_tier"], json!("priority"));
    assert_eq!(ollama_body["options"], json!({ "num_ctx": 32_768 }));

    let or_body = requests[2].json_body();
    assert_eq!(
        or_body["provider"],
        json!({
            "order": ["Anthropic"],
            "allow_fallbacks": false,
            "sort": "throughput"
        })
    );

    assert_eq!(
        requests[3]
            .headers
            .get("anthropic-beta")
            .map(String::as_str),
        Some("interleaved-thinking-2025-05-14,context-1m-2025-08-07")
    );

    server.abort();
}
