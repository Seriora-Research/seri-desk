use std::collections::BTreeMap;
use std::future::Future;
use std::pin::Pin;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use futures_util::StreamExt;
use serde_json::{json, Value};
use seri_providers::{
    add_online_local_endpoints_to_snapshot, apply_discoveries_to_catalog,
    capabilities_for_local_model, compute_cost, default_local_capabilities, resolve_route,
    sync_local_endpoints_into_registry, CatalogService, ChatMessage, ContentPart, CostStatus,
    CredentialKind, CredentialSnapshot, FinishReason, LocalHealthStatus, LocalRuntimeService,
    MessageRole, ProtocolAdapterKind, ProviderClient, ProviderError, ProviderRegistry,
    ReasoningSupport, ReasoningWireFormat, StallConfig, StreamChunk, StreamRequest, TokenUsage,
    DEFAULT_LOCAL_CONTEXT_WINDOW, DEFAULT_LOCAL_PROBE_TIMEOUT, OLLAMA_SHOW_CONCURRENCY,
};
use seri_storage::models::{
    CreateLocalEndpointInput, LocalPreset, UpdateLocalEndpointInput, UpsertLocalModelOverrideInput,
};
use seri_storage::secrets::{MemorySecretStore, SecretKey, SecretStore};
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

async fn write_json_response(stream: &mut TcpStream, status: &str, body: &Value) {
    let payload = serde_json::to_string(body).unwrap();
    let response = format!(
        "HTTP/1.1 {status}\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{}",
        payload.len(),
        payload
    );
    let _ = stream.write_all(response.as_bytes()).await;
    let _ = stream.shutdown().await;
}

async fn write_sse_response(stream: &mut TcpStream, body: &str) {
    let response = format!(
        "HTTP/1.1 200 OK\r\ncontent-type: text/event-stream\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{}",
        body.len(),
        body
    );
    let _ = stream.write_all(response.as_bytes()).await;
    let _ = stream.shutdown().await;
}

#[tokio::test]
async fn ollama_discovery_strips_v1_probes_show_with_bounded_concurrency_and_extracts_metadata() {
    let in_flight = Arc::new(AtomicUsize::new(0));
    let max_in_flight = Arc::new(AtomicUsize::new(0));
    let in_flight_clone = Arc::clone(&in_flight);
    let max_in_flight_clone = Arc::clone(&max_in_flight);

    let handler: BoxHandler = Arc::new(move |req, mut stream| {
        let in_flight = Arc::clone(&in_flight_clone);
        let max_in_flight = Arc::clone(&max_in_flight_clone);
        Box::pin(async move {
            match (req.method.as_str(), req.path.as_str()) {
                ("GET", "/api/tags") => {
                    write_json_response(
                        &mut stream,
                        "200 OK",
                        &json!({
                            "models": [
                                { "name": "qwen2.5-coder:32b" },
                                { "name": "llama3.2-vision:11b" },
                                { "name": "deepseek-r1:14b" },
                                { "name": "tiny-fallback:latest" },
                                { "name": "extra-a:latest" },
                                { "name": "extra-b:latest" }
                            ]
                        }),
                    )
                    .await;
                }
                ("POST", "/api/show") => {
                    let current = in_flight.fetch_add(1, Ordering::SeqCst) + 1;
                    max_in_flight.fetch_max(current, Ordering::SeqCst);
                    tokio::time::sleep(Duration::from_millis(40)).await;

                    let body = req.json_body();
                    let name = body.get("name").and_then(Value::as_str).unwrap_or("");
                    match name {
                        "qwen2.5-coder:32b" => {
                            write_json_response(
                                &mut stream,
                                "200 OK",
                                &json!({
                                    "model_info": { "qwen2.context_length": 131072 },
                                    "capabilities": ["completion", "tools"]
                                }),
                            )
                            .await;
                        }
                        "llama3.2-vision:11b" => {
                            write_json_response(
                                &mut stream,
                                "200 OK",
                                &json!({
                                    "parameters": "num_ctx 65536\ntemperature 0.6",
                                    "model_info": { "llama.context_length": 131072 },
                                    "capabilities": ["completion", "tools", "vision"]
                                }),
                            )
                            .await;
                        }
                        "deepseek-r1:14b" => {
                            write_json_response(
                                &mut stream,
                                "200 OK",
                                &json!({
                                    "model_info": { "qwen2.context_length": 65536 },
                                    "capabilities": ["completion", "thinking"]
                                }),
                            )
                            .await;
                        }
                        "tiny-fallback:latest" => {
                            write_json_response(
                                &mut stream,
                                "404 Not Found",
                                &json!({ "error": "model show unavailable" }),
                            )
                            .await;
                        }
                        _ => {
                            write_json_response(
                                &mut stream,
                                "200 OK",
                                &json!({
                                    "model_info": { "llama.context_length": 8192 },
                                    "capabilities": ["completion", "tools"]
                                }),
                            )
                            .await;
                        }
                    }

                    in_flight.fetch_sub(1, Ordering::SeqCst);
                }
                _ => {
                    write_json_response(
                        &mut stream,
                        "404 Not Found",
                        &json!({ "error": format!("unexpected {} {}", req.method, req.path) }),
                    )
                    .await;
                }
            }
        })
    });

    let (base_url, server) = spawn_mock_server(handler).await;
    let db = Database::open_in_memory().unwrap();
    let endpoint = db
        .create_local_endpoint(CreateLocalEndpointInput {
            name: "Ollama".to_string(),
            preset: LocalPreset::Ollama,
            base_url: format!("{base_url}/v1"),
        })
        .unwrap();

    let service = LocalRuntimeService::new().unwrap();
    assert_eq!(service.probe_timeout(), DEFAULT_LOCAL_PROBE_TIMEOUT);

    let discovery = service.discover_endpoint(&endpoint, &[], None).await;
    server.abort();

    assert_eq!(discovery.status, LocalHealthStatus::Online);
    assert!(discovery.error.is_none());
    assert!(discovery.latency_ms.is_some());
    assert_eq!(discovery.models.len(), 6);
    assert!(
        max_in_flight.load(Ordering::SeqCst) <= OLLAMA_SHOW_CONCURRENCY,
        "expected bounded /api/show concurrency <= {}, saw {}",
        OLLAMA_SHOW_CONCURRENCY,
        max_in_flight.load(Ordering::SeqCst)
    );

    let by_id: BTreeMap<&str, _> = discovery
        .models
        .iter()
        .map(|m| (m.model_id.as_str(), m))
        .collect();

    let qwen = by_id["qwen2.5-coder:32b"];
    assert_eq!(qwen.provider_id, endpoint.id);
    assert_eq!(qwen.credential_kind, CredentialKind::Local);
    assert_eq!(qwen.context_window, 131_072);
    assert!(qwen.supports_tool_calling);
    assert!(!qwen.supports_vision);
    assert_eq!(qwen.reasoning, ReasoningSupport::None);
    assert!(qwen.pricing.is_none());

    let vision = by_id["llama3.2-vision:11b"];
    assert_eq!(vision.context_window, 65_536);
    assert!(vision.supports_tool_calling);
    assert!(vision.supports_vision);

    let r1 = by_id["deepseek-r1:14b"];
    assert_eq!(r1.context_window, 65_536);
    assert!(!r1.supports_tool_calling);
    assert_eq!(r1.reasoning, ReasoningSupport::Toggle);

    let fallback = by_id["tiny-fallback:latest"];
    assert_eq!(fallback.context_window, DEFAULT_LOCAL_CONTEXT_WINDOW);
    assert!(fallback.supports_tool_calling);
}

#[tokio::test]
async fn lm_studio_and_llama_cpp_discover_models_and_props_with_graceful_fallback() {
    let lm_handler: BoxHandler = Arc::new(|req, mut stream| {
        Box::pin(async move {
            if req.method == "GET" && req.path == "/v1/models" {
                write_json_response(
                    &mut stream,
                    "200 OK",
                    &json!({
                        "data": [
                            { "id": "qwen2.5-7b-instruct", "object": "model" },
                            { "id": "mistral-nemo-12b", "loaded_context_length": 16384 }
                        ]
                    }),
                )
                .await;
            } else {
                write_json_response(&mut stream, "404 Not Found", &json!({})).await;
            }
        })
    });
    let (lm_url, lm_server) = spawn_mock_server(lm_handler).await;

    let llama_handler: BoxHandler = Arc::new(|req, mut stream| {
        Box::pin(async move {
            match (req.method.as_str(), req.path.as_str()) {
                ("GET", "/v1/models") => {
                    write_json_response(
                        &mut stream,
                        "200 OK",
                        &json!({
                            "data": [
                                { "id": "ggml-qwen3-8b-q4_k_m.gguf" }
                            ]
                        }),
                    )
                    .await;
                }
                ("GET", "/props") => {
                    write_json_response(
                        &mut stream,
                        "200 OK",
                        &json!({
                            "default_generation_settings": { "n_ctx": 24576 },
                            "modalities": { "vision": true }
                        }),
                    )
                    .await;
                }
                _ => write_json_response(&mut stream, "404 Not Found", &json!({})).await,
            }
        })
    });
    let (llama_url, llama_server) = spawn_mock_server(llama_handler).await;

    let llama_no_props_handler: BoxHandler = Arc::new(|req, mut stream| {
        Box::pin(async move {
            if req.method == "GET" && req.path == "/v1/models" {
                write_json_response(
                    &mut stream,
                    "200 OK",
                    &json!({ "data": [{ "id": "phi-4.gguf" }] }),
                )
                .await;
            } else {
                write_json_response(&mut stream, "404 Not Found", &json!({})).await;
            }
        })
    });
    let (llama_no_props_url, llama_no_props_server) =
        spawn_mock_server(llama_no_props_handler).await;

    let db = Database::open_in_memory().unwrap();
    let lm_ep = db
        .create_local_endpoint(CreateLocalEndpointInput {
            name: "LM Studio".to_string(),
            preset: LocalPreset::LmStudio,
            base_url: format!("{lm_url}/v1"),
        })
        .unwrap();
    let llama_ep = db
        .create_local_endpoint(CreateLocalEndpointInput {
            name: "llama.cpp".to_string(),
            preset: LocalPreset::LlamaCpp,
            base_url: format!("{llama_url}/v1"),
        })
        .unwrap();
    let llama_no_props_ep = db
        .create_local_endpoint(CreateLocalEndpointInput {
            name: "llama.cpp legacy".to_string(),
            preset: LocalPreset::LlamaCpp,
            base_url: format!("{llama_no_props_url}/v1"),
        })
        .unwrap();

    let service = LocalRuntimeService::new().unwrap();
    let lm_disc = service.discover_endpoint(&lm_ep, &[], None).await;
    let llama_disc = service.discover_endpoint(&llama_ep, &[], None).await;
    let llama_no_props_disc = service
        .discover_endpoint(&llama_no_props_ep, &[], None)
        .await;

    lm_server.abort();
    llama_server.abort();
    llama_no_props_server.abort();

    assert_eq!(lm_disc.status, LocalHealthStatus::Online);
    assert_eq!(lm_disc.models.len(), 2);
    assert_eq!(lm_disc.models[0].model_id, "mistral-nemo-12b");
    assert_eq!(lm_disc.models[0].context_window, 16_384);
    assert_eq!(lm_disc.models[1].model_id, "qwen2.5-7b-instruct");
    assert_eq!(
        lm_disc.models[1].context_window,
        DEFAULT_LOCAL_CONTEXT_WINDOW
    );

    assert_eq!(llama_disc.status, LocalHealthStatus::Online);
    assert_eq!(llama_disc.models.len(), 1);
    assert_eq!(llama_disc.models[0].model_id, "ggml-qwen3-8b-q4_k_m.gguf");
    assert_eq!(llama_disc.models[0].context_window, 24_576);
    assert!(llama_disc.models[0].supports_vision);
    assert_eq!(llama_disc.models[0].credential_kind, CredentialKind::Local);

    assert_eq!(llama_no_props_disc.status, LocalHealthStatus::Online);
    assert_eq!(llama_no_props_disc.models.len(), 1);
    assert_eq!(
        llama_no_props_disc.models[0].context_window,
        DEFAULT_LOCAL_CONTEXT_WINDOW
    );
}

#[tokio::test]
async fn custom_endpoint_uses_optional_bearer_api_key_from_secret_store() {
    let seen_auth_headers = Arc::new(Mutex::new(Vec::<Option<String>>::new()));
    let seen_clone = Arc::clone(&seen_auth_headers);

    let handler: BoxHandler = Arc::new(move |req, mut stream| {
        let seen = Arc::clone(&seen_clone);
        Box::pin(async move {
            let auth = req.headers.get("authorization").cloned();
            seen.lock().await.push(auth.clone());

            if req.path == "/v1/models" && auth.as_deref() == Some("Bearer local-secret-xyz") {
                write_json_response(
                    &mut stream,
                    "200 OK",
                    &json!({ "data": [{ "id": "vllm-qwen3-coder" }] }),
                )
                .await;
            } else {
                write_json_response(
                    &mut stream,
                    "401 Unauthorized",
                    &json!({ "error": "missing or invalid token" }),
                )
                .await;
            }
        })
    });

    let (base_url, server) = spawn_mock_server(handler).await;
    let db = Database::open_in_memory().unwrap();
    let endpoint = db
        .create_local_endpoint(CreateLocalEndpointInput {
            name: "LAN vLLM".to_string(),
            preset: LocalPreset::Custom,
            base_url: format!("{base_url}/v1"),
        })
        .unwrap();

    let secrets = MemorySecretStore::new();
    let service = LocalRuntimeService::new().unwrap();

    let unauthed = service
        .discover_endpoint(&endpoint, &[], Some(&secrets))
        .await;
    assert_eq!(unauthed.status, LocalHealthStatus::Offline);
    assert!(unauthed
        .error
        .as_deref()
        .is_some_and(|msg| msg.contains("401")));
    assert!(unauthed.models.is_empty());

    let key = SecretKey::provider_api_key(&endpoint.id).unwrap();
    secrets.set(&key, "local-secret-xyz").unwrap();

    let authed = service
        .discover_endpoint(&endpoint, &[], Some(&secrets))
        .await;
    server.abort();

    assert_eq!(authed.status, LocalHealthStatus::Online);
    assert_eq!(authed.models.len(), 1);
    assert_eq!(authed.models[0].model_id, "vllm-qwen3-coder");
    assert_eq!(authed.models[0].credential_kind, CredentialKind::Local);

    let captured = seen_auth_headers.lock().await;
    assert_eq!(captured.len(), 2);
    assert_eq!(captured[0], None);
    assert_eq!(captured[1].as_deref(), Some("Bearer local-secret-xyz"));
}

#[tokio::test]
async fn offline_and_hanging_endpoints_fail_fast_without_blocking_discovery() {
    let closed_listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let closed_addr = closed_listener.local_addr().unwrap();
    drop(closed_listener);

    let hanging_listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let hanging_addr = hanging_listener.local_addr().unwrap();
    let hanging_server = tokio::spawn(async move {
        let mut sockets = Vec::new();
        while let Ok((socket, _)) = hanging_listener.accept().await {
            sockets.push(socket);
            tokio::time::sleep(Duration::from_secs(30)).await;
        }
    });

    let db = Database::open_in_memory().unwrap();
    let refused_ep = db
        .create_local_endpoint(CreateLocalEndpointInput {
            name: "Offline Ollama".to_string(),
            preset: LocalPreset::Ollama,
            base_url: format!("http://{closed_addr}"),
        })
        .unwrap();
    let hanging_ep = db
        .create_local_endpoint(CreateLocalEndpointInput {
            name: "Hanging Server".to_string(),
            preset: LocalPreset::Custom,
            base_url: format!("http://{hanging_addr}/v1"),
        })
        .unwrap();
    let disabled_ep = db
        .create_local_endpoint(CreateLocalEndpointInput {
            name: "Disabled Endpoint".to_string(),
            preset: LocalPreset::LmStudio,
            base_url: format!("http://{hanging_addr}/v1"),
        })
        .unwrap();
    db.update_local_endpoint(
        &disabled_ep.id,
        UpdateLocalEndpointInput {
            enabled: Some(false),
            ..Default::default()
        },
    )
    .unwrap();

    let fast_service = LocalRuntimeService::with_timeout(Duration::from_millis(250)).unwrap();
    let started = Instant::now();
    let discoveries = fast_service.discover_all(&db, None).await.unwrap();
    let elapsed = started.elapsed();
    hanging_server.abort();

    assert_eq!(discoveries.len(), 3);
    assert!(
        elapsed < Duration::from_millis(1_500),
        "expected concurrent fast failure, took {:?}",
        elapsed
    );

    let by_id: BTreeMap<&str, _> = discoveries
        .iter()
        .map(|d| (d.endpoint.id.as_str(), d))
        .collect();

    let refused = by_id[refused_ep.id.as_str()];
    assert_eq!(refused.status, LocalHealthStatus::Offline);
    assert!(refused.error.is_some());
    assert!(refused.models.is_empty());

    let hanging = by_id[hanging_ep.id.as_str()];
    assert_eq!(hanging.status, LocalHealthStatus::Offline);
    assert!(hanging.error.is_some());
    assert!(hanging.models.is_empty());

    let disabled = by_id[disabled_ep.id.as_str()];
    assert_eq!(disabled.status, LocalHealthStatus::Offline);
    assert_eq!(disabled.latency_ms, None);
    assert!(disabled.models.is_empty());
}

#[tokio::test]
async fn metadata_overrides_take_precedence_over_discovered_metadata() {
    let handler: BoxHandler = Arc::new(|req, mut stream| {
        Box::pin(async move {
            match (req.method.as_str(), req.path.as_str()) {
                ("GET", "/api/tags") => {
                    write_json_response(
                        &mut stream,
                        "200 OK",
                        &json!({ "models": [{ "name": "qwen2.5-coder:32b" }] }),
                    )
                    .await;
                }
                ("POST", "/api/show") => {
                    write_json_response(
                        &mut stream,
                        "200 OK",
                        &json!({
                            "model_info": { "qwen2.context_length": 32768 },
                            "capabilities": ["completion"]
                        }),
                    )
                    .await;
                }
                _ => write_json_response(&mut stream, "404 Not Found", &json!({})).await,
            }
        })
    });

    let (base_url, server) = spawn_mock_server(handler).await;
    let db = Database::open_in_memory().unwrap();
    let endpoint = db
        .create_local_endpoint(CreateLocalEndpointInput {
            name: "Ollama".to_string(),
            preset: LocalPreset::Ollama,
            base_url,
        })
        .unwrap();

    db.upsert_local_model_override(UpsertLocalModelOverrideInput {
        endpoint_id: endpoint.id.clone(),
        model_id: "qwen2.5-coder:32b".to_string(),
        context_window: Some(131_072),
        max_output_tokens: Some(32_768),
        supports_tool_calling: Some(true),
        supports_vision: Some(true),
        reasoning_wire_format: Some("openAiReasoningEffort".to_string()),
    })
    .unwrap();

    let service = LocalRuntimeService::new().unwrap();
    let discoveries = service.discover_all(&db, None).await.unwrap();
    server.abort();

    assert_eq!(discoveries.len(), 1);
    assert_eq!(discoveries[0].status, LocalHealthStatus::Online);
    assert_eq!(discoveries[0].overrides.len(), 1);

    let model = &discoveries[0].models[0];
    assert_eq!(model.context_window, 131_072);
    assert_eq!(model.max_output_tokens, 32_768);
    assert!(model.supports_tool_calling);
    assert!(model.supports_vision);
    assert_eq!(model.reasoning, ReasoningSupport::Toggle);

    let caps = capabilities_for_local_model(
        default_local_capabilities(),
        model,
        Some(&discoveries[0].overrides[0]),
    );
    assert_eq!(
        caps.reasoning_wire_format,
        ReasoningWireFormat::OpenAiReasoningEffort
    );
}

#[tokio::test]
async fn end_to_end_registry_routing_streaming_cost_and_strict_local_cloud_isolation() {
    let handler: BoxHandler = Arc::new(|req, mut stream| {
        Box::pin(async move {
            match (req.method.as_str(), req.path.as_str()) {
                ("GET", "/api/tags") => {
                    write_json_response(
                        &mut stream,
                        "200 OK",
                        &json!({
                            "models": [{ "name": "anthropic/claude-sonnet-4-5" }]
                        }),
                    )
                    .await;
                }
                ("POST", "/api/show") => {
                    write_json_response(
                        &mut stream,
                        "200 OK",
                        &json!({
                            "model_info": { "llama.context_length": 65536 },
                            "capabilities": ["completion", "tools"]
                        }),
                    )
                    .await;
                }
                ("POST", "/v1/chat/completions") => {
                    let sse = concat!(
                        "data: {\"id\":\"chatcmpl-local\",\"choices\":[{\"index\":0,\"delta\":{\"content\":\"Local hello\"}}]}\n\n",
                        "data: {\"id\":\"chatcmpl-local\",\"choices\":[{\"index\":0,\"delta\":{},\"finish_reason\":\"stop\"}],\"usage\":{\"prompt_tokens\":42,\"completion_tokens\":7}}\n\n",
                        "data: [DONE]\n\n"
                    );
                    write_sse_response(&mut stream, sse).await;
                }
                _ => write_json_response(&mut stream, "404 Not Found", &json!({})).await,
            }
        })
    });

    let (base_url, server) = spawn_mock_server(handler).await;
    let db = Database::open_in_memory().unwrap();
    let endpoint = db
        .create_local_endpoint(CreateLocalEndpointInput {
            name: "Local Ollama".to_string(),
            preset: LocalPreset::Ollama,
            base_url: base_url.clone(),
        })
        .unwrap();

    let service = LocalRuntimeService::new().unwrap();
    let discoveries = service.discover_all(&db, None).await.unwrap();
    assert_eq!(discoveries[0].status, LocalHealthStatus::Online);

    let mut registry = ProviderRegistry::with_builtins();
    let all_endpoints = db.list_local_endpoints().unwrap();
    sync_local_endpoints_into_registry(&mut registry, &all_endpoints).unwrap();
    assert_eq!(
        registry
            .base_url_for(&endpoint.id, CredentialKind::Local)
            .unwrap(),
        format!("{base_url}/v1")
    );

    let mut catalog = CatalogService::from_bundled().unwrap();
    apply_discoveries_to_catalog(&mut catalog, &discoveries);
    let local_model = catalog
        .find_model(
            &endpoint.id,
            "anthropic/claude-sonnet-4-5",
            CredentialKind::Local,
        )
        .unwrap()
        .clone();

    let online_creds = add_online_local_endpoints_to_snapshot(
        CredentialSnapshot::default().with_api_key("anthropic"),
        &discoveries,
    );
    let route = resolve_route(
        &registry,
        &catalog,
        &online_creds,
        &endpoint.id,
        "anthropic/claude-sonnet-4-5",
    )
    .unwrap();
    assert_eq!(route.provider_id, endpoint.id);
    assert_eq!(route.credential_kind, CredentialKind::Local);
    assert_eq!(route.adapter, ProtocolAdapterKind::OpenAiChatCompat);
    assert!(!route.rerouted);

    let client = ProviderClient::new().unwrap();
    let caps = capabilities_for_local_model(
        registry
            .capabilities_for(&route.provider_id, route.credential_kind)
            .unwrap()
            .clone(),
        &local_model,
        None,
    );
    let req = StreamRequest {
        provider_id: route.provider_id.clone(),
        credential_kind: route.credential_kind,
        base_url: registry
            .base_url_for(&route.provider_id, route.credential_kind)
            .unwrap()
            .to_string(),
        api_key: None,
        model_id: route.model_id.clone(),
        system_prompt: None,
        messages: vec![ChatMessage {
            role: MessageRole::User,
            parts: vec![ContentPart::Text {
                text: "Say hi".to_string(),
            }],
        }],
        tools: Vec::new(),
        capabilities: caps,
        reasoning_support: local_model.reasoning.clone(),
        reasoning_effort: None,
        max_output_tokens: Some(64),
        temperature: Some(0.0),
        seed: None,
        extra_headers: BTreeMap::new(),
        openrouter: None,
        service_tier: None,
        ollama_num_ctx: None,
        openrouter_sort: None,
        stall: StallConfig::default(),
    };

    let mut stream = client
        .stream(route.adapter, req, CancellationToken::new())
        .await
        .unwrap();
    let mut text = String::new();
    let mut usage = TokenUsage::default();
    let mut finish = None;
    while let Some(chunk) = stream.next().await {
        match chunk.unwrap() {
            StreamChunk::TextDelta(delta) => text.push_str(&delta),
            StreamChunk::Usage { usage: u, .. } => usage = u,
            StreamChunk::Done { finish_reason } => finish = Some(finish_reason),
            _ => {}
        }
    }
    server.abort();

    assert_eq!(text, "Local hello");
    assert_eq!(usage.input_tokens, 42);
    assert_eq!(usage.output_tokens, 7);
    assert_eq!(finish, Some(FinishReason::Stop));

    let cost = compute_cost(
        route.credential_kind,
        local_model.pricing.as_ref(),
        &usage,
        None,
    );
    assert_eq!(cost.status, CostStatus::Local);
    assert_eq!(cost.amount_usd, Some(0.0));

    let cloud_only = CredentialSnapshot::default().with_api_key("anthropic");
    let offline_err = resolve_route(
        &registry,
        &catalog,
        &cloud_only,
        &endpoint.id,
        "anthropic/claude-sonnet-4-5",
    )
    .unwrap_err();
    assert!(matches!(
        offline_err,
        ProviderError::MissingCredential { provider_id, .. } if provider_id == endpoint.id
    ));

    let local_only =
        add_online_local_endpoints_to_snapshot(CredentialSnapshot::default(), &discoveries);
    let cloud_err = resolve_route(
        &registry,
        &catalog,
        &local_only,
        "anthropic",
        "claude-sonnet-4-5",
    )
    .unwrap_err();
    assert!(matches!(
        cloud_err,
        ProviderError::MissingCredential { provider_id, .. } if provider_id == "anthropic"
    ));
}
