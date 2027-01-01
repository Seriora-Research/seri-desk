//! Bidirectional JSON-RPC 2.0 client for the official OpenAI Codex App-Server (`codex app-server`).

pub mod client;
pub mod types;

pub use client::{
    CodexAppServerClient, CodexApprovalResponder, CodexDynamicToolCallResponder, CodexInboundEvent,
    DEFAULT_CODEX_REQUEST_TIMEOUT,
};
pub use types::{
    CodexAccountInfo, CodexApprovalDecision, CodexApprovalKind, CodexApprovalPolicy,
    CodexApprovalRequest, CodexClientInfo, CodexDynamicToolCallRequest, CodexDynamicToolSpec,
    CodexError, CodexInitializeResult, CodexInputBlock, CodexLoginStartResult, CodexModelInfo,
    CodexModelListPage, CodexPlanEntry, CodexSandboxMode, CodexThreadHandle,
    CodexThreadStartParams, CodexTurnHandle, CodexTurnStartParams, SERI_CODEX_CLIENT_NAME,
    SERI_CODEX_CLIENT_TITLE,
};

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use serde_json::{json, Value};
    use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};

    use crate::acp::StderrRingBuffer;

    use super::*;

    async fn send_line<W: AsyncWriteExt + Unpin>(writer: &mut W, payload: &Value) {
        let mut line = serde_json::to_string(payload).expect("serialize mock json");
        line.push('\n');
        writer.write_all(line.as_bytes()).await.expect("write line");
        writer.flush().await.expect("flush line");
    }

    #[tokio::test]
    async fn full_codex_app_server_lifecycle_handles_auth_models_turn_and_approvals() {
        let (client_read, mut server_write) = tokio::io::duplex(64 * 1024);
        let (server_read, client_write) = tokio::io::duplex(64 * 1024);

        let (client, mut events) =
            CodexAppServerClient::from_io(client_read, client_write, StderrRingBuffer::default());

        let server = tokio::spawn(async move {
            let mut lines = BufReader::new(server_read).lines();

            // 1. initialize + initialized
            let init_req: Value =
                serde_json::from_str(&lines.next_line().await.unwrap().unwrap()).unwrap();
            assert_eq!(init_req["method"], "initialize");
            assert_eq!(init_req["params"]["clientInfo"]["name"], "seri-desk");
            send_line(
                &mut server_write,
                &json!({
                    "id": init_req["id"],
                    "result": { "userAgent": "codex/0.150.0" }
                }),
            )
            .await;

            let init_notif: Value =
                serde_json::from_str(&lines.next_line().await.unwrap().unwrap()).unwrap();
            assert_eq!(init_notif["method"], "initialized");

            // 2. account/read
            let acct_req: Value =
                serde_json::from_str(&lines.next_line().await.unwrap().unwrap()).unwrap();
            assert_eq!(acct_req["method"], "account/read");
            send_line(
                &mut server_write,
                &json!({
                    "id": acct_req["id"],
                    "result": {
                        "account": {
                            "type": "chatgpt",
                            "email": "dev@seriora.ai",
                            "planType": "plus"
                        },
                        "requiresOpenaiAuth": true
                    }
                }),
            )
            .await;

            // 3. model/list (paginated)
            let models_req_1: Value =
                serde_json::from_str(&lines.next_line().await.unwrap().unwrap()).unwrap();
            assert_eq!(models_req_1["method"], "model/list");
            send_line(
                &mut server_write,
                &json!({
                    "id": models_req_1["id"],
                    "result": {
                        "data": [
                            {
                                "id": "gpt-5.4",
                                "displayName": "GPT-5.4",
                                "supportedReasoningEfforts": [
                                    { "reasoningEffort": "medium" },
                                    { "reasoningEffort": "high" }
                                ],
                                "defaultReasoningEffort": "medium",
                                "isDefault": true
                            }
                        ],
                        "nextCursor": "page-2"
                    }
                }),
            )
            .await;

            let models_req_2: Value =
                serde_json::from_str(&lines.next_line().await.unwrap().unwrap()).unwrap();
            assert_eq!(models_req_2["params"]["cursor"], "page-2");
            send_line(
                &mut server_write,
                &json!({
                    "id": models_req_2["id"],
                    "result": {
                        "data": [
                            { "id": "gpt-5.3-codex", "displayName": "GPT-5.3 Codex" }
                        ],
                        "nextCursor": null
                    }
                }),
            )
            .await;

            // 4. thread/start
            let thread_req: Value =
                serde_json::from_str(&lines.next_line().await.unwrap().unwrap()).unwrap();
            assert_eq!(thread_req["method"], "thread/start");
            assert_eq!(thread_req["params"]["cwd"], "/workspace/demo");
            send_line(
                &mut server_write,
                &json!({
                    "id": thread_req["id"],
                    "result": { "thread": { "id": "thr_123" } }
                }),
            )
            .await;

            // 5. turn/start + streaming events + command approval + turn/completed
            let turn_req: Value =
                serde_json::from_str(&lines.next_line().await.unwrap().unwrap()).unwrap();
            assert_eq!(turn_req["method"], "turn/start");
            assert_eq!(turn_req["params"]["threadId"], "thr_123");
            send_line(
                &mut server_write,
                &json!({
                    "id": turn_req["id"],
                    "result": { "turn": { "id": "turn_456", "status": "inProgress" } }
                }),
            )
            .await;

            send_line(
                &mut server_write,
                &json!({
                    "method": "item/reasoning/summaryTextDelta",
                    "params": {
                        "threadId": "thr_123",
                        "turnId": "turn_456",
                        "itemId": "rs_1",
                        "delta": "Inspecting workspace..."
                    }
                }),
            )
            .await;

            send_line(
                &mut server_write,
                &json!({
                    "method": "item/started",
                    "params": {
                        "threadId": "thr_123",
                        "turnId": "turn_456",
                        "item": {
                            "id": "cmd_1",
                            "type": "commandExecution",
                            "command": "cargo test"
                        }
                    }
                }),
            )
            .await;

            // Reverse approval request
            send_line(
                &mut server_write,
                &json!({
                    "id": 99,
                    "method": "item/commandExecution/requestApproval",
                    "params": {
                        "threadId": "thr_123",
                        "turnId": "turn_456",
                        "itemId": "cmd_1",
                        "command": "cargo test",
                        "reason": "Run unit tests"
                    }
                }),
            )
            .await;

            let approval_reply: Value =
                serde_json::from_str(&lines.next_line().await.unwrap().unwrap()).unwrap();
            assert_eq!(approval_reply["id"], 99);
            assert_eq!(approval_reply["result"]["decision"], "accept");

            send_line(
                &mut server_write,
                &json!({
                    "method": "item/completed",
                    "params": {
                        "threadId": "thr_123",
                        "turnId": "turn_456",
                        "item": {
                            "id": "cmd_1",
                            "type": "commandExecution",
                            "status": "completed",
                            "exitCode": 0,
                            "aggregatedOutput": "test result: ok."
                        }
                    }
                }),
            )
            .await;

            send_line(
                &mut server_write,
                &json!({
                    "method": "item/agentMessage/delta",
                    "params": {
                        "threadId": "thr_123",
                        "turnId": "turn_456",
                        "itemId": "msg_1",
                        "delta": "Tests are green."
                    }
                }),
            )
            .await;

            send_line(
                &mut server_write,
                &json!({
                    "method": "turn/completed",
                    "params": {
                        "threadId": "thr_123",
                        "turn": { "id": "turn_456", "status": "completed" },
                        "usage": { "inputTokens": 420, "outputTokens": 55 }
                    }
                }),
            )
            .await;
        });

        let init = client
            .initialize(CodexClientInfo::seri_desktop(), Duration::from_secs(5))
            .await
            .expect("initialize");
        assert_eq!(init.user_agent.as_deref(), Some("codex/0.150.0"));

        let acct = client
            .account_read(false, Duration::from_secs(5))
            .await
            .expect("account/read");
        assert!(acct.authenticated);
        assert_eq!(acct.plan_type.as_deref(), Some("plus"));

        let models = client
            .model_list(Duration::from_secs(5))
            .await
            .expect("model/list");
        assert_eq!(models.len(), 2);
        assert_eq!(models[0].id, "gpt-5.4");
        assert_eq!(
            models[0].supported_reasoning_efforts,
            vec!["medium".to_string(), "high".to_string()]
        );

        let thread = client
            .thread_start(
                CodexThreadStartParams {
                    cwd: "/workspace/demo".to_string(),
                    model: Some("gpt-5.4".to_string()),
                    approval_policy: CodexApprovalPolicy::OnRequest,
                    sandbox: CodexSandboxMode::WorkspaceWrite,
                    ephemeral: false,
                    developer_instructions: None,
                    dynamic_tools: Vec::new(),
                },
                Duration::from_secs(5),
            )
            .await
            .expect("thread/start");
        assert_eq!(thread.thread_id, "thr_123");

        let turn = client
            .turn_start(
                CodexTurnStartParams {
                    thread_id: thread.thread_id.clone(),
                    input: vec![CodexInputBlock::Text {
                        text: "Run cargo test".to_string(),
                    }],
                    model: Some("gpt-5.4".to_string()),
                    effort: Some("high".to_string()),
                    cwd: None,
                    approval_policy: None,
                    sandbox: None,
                },
                Duration::from_secs(5),
            )
            .await
            .expect("turn/start");
        assert_eq!(turn.turn_id, "turn_456");

        let mut saw_reasoning = false;
        let mut saw_tool_start = false;
        let mut saw_tool_done = false;
        let mut text = String::new();
        let mut completed_tokens = (0u64, 0u64);

        while let Some(ev) = events.recv().await {
            match ev {
                CodexInboundEvent::ReasoningDelta { text: t, .. } => {
                    if t.contains("Inspecting workspace") {
                        saw_reasoning = true;
                    }
                }
                CodexInboundEvent::ItemStarted { item_id, .. } => {
                    if item_id == "cmd_1" {
                        saw_tool_start = true;
                    }
                }
                CodexInboundEvent::ApprovalRequest { request, responder } => {
                    assert_eq!(request.kind, CodexApprovalKind::CommandExecution);
                    assert_eq!(request.command.as_deref(), Some("cargo test"));
                    responder
                        .respond(CodexApprovalDecision::Accept)
                        .expect("respond approval");
                }
                CodexInboundEvent::ItemCompleted {
                    item_id, is_error, ..
                } => {
                    if item_id == "cmd_1" && !is_error {
                        saw_tool_done = true;
                    }
                }
                CodexInboundEvent::AgentMessageDelta { text: chunk, .. } => {
                    text.push_str(&chunk);
                }
                CodexInboundEvent::TurnCompleted {
                    status,
                    input_tokens,
                    output_tokens,
                    ..
                } => {
                    assert_eq!(status, "completed");
                    completed_tokens = (input_tokens, output_tokens);
                    break;
                }
                _ => {}
            }
        }

        assert!(saw_reasoning);
        assert!(saw_tool_start);
        assert!(saw_tool_done);
        assert_eq!(text, "Tests are green.");
        assert_eq!(completed_tokens, (420, 55));

        server.await.expect("mock server exited cleanly");
    }

    #[tokio::test]
    async fn dropped_codex_approval_responder_sends_cancel() {
        let (client_read, mut server_write) = tokio::io::duplex(16 * 1024);
        let (server_read, client_write) = tokio::io::duplex(16 * 1024);

        let (_client, mut events) =
            CodexAppServerClient::from_io(client_read, client_write, StderrRingBuffer::default());

        let server = tokio::spawn(async move {
            let mut lines = BufReader::new(server_read).lines();
            send_line(
                &mut server_write,
                &json!({
                    "id": 7,
                    "method": "item/fileChange/requestApproval",
                    "params": {
                        "threadId": "t1",
                        "turnId": "u1",
                        "itemId": "f1",
                        "reason": "Write config.toml"
                    }
                }),
            )
            .await;

            let reply: Value =
                serde_json::from_str(&lines.next_line().await.unwrap().unwrap()).unwrap();
            assert_eq!(reply["id"], 7);
            assert_eq!(reply["result"]["decision"], "cancel");
        });

        let ev = events.recv().await.expect("approval event");
        match ev {
            CodexInboundEvent::ApprovalRequest { responder, .. } => drop(responder),
            _ => panic!("expected approval request"),
        }

        server.await.expect("server received cancel decision");
    }

    #[tokio::test]
    async fn codex_app_server_dynamic_tools_and_item_tool_call_roundtrip() {
        let (client_read, mut server_write) = tokio::io::duplex(64 * 1024);
        let (server_read, client_write) = tokio::io::duplex(64 * 1024);

        let (client, mut events) =
            CodexAppServerClient::from_io(client_read, client_write, StderrRingBuffer::default());

        let server = tokio::spawn(async move {
            let mut lines = BufReader::new(server_read).lines();

            let init_req: Value =
                serde_json::from_str(&lines.next_line().await.unwrap().unwrap()).unwrap();
            assert_eq!(init_req["method"], "initialize");
            assert_eq!(init_req["params"]["capabilities"]["experimentalApi"], true);
            send_line(
                &mut server_write,
                &json!({ "id": init_req["id"], "result": { "userAgent": "codex/0.180.0" } }),
            )
            .await;

            let _init_notif: Value =
                serde_json::from_str(&lines.next_line().await.unwrap().unwrap()).unwrap();

            let thread_req: Value =
                serde_json::from_str(&lines.next_line().await.unwrap().unwrap()).unwrap();
            assert_eq!(thread_req["method"], "thread/start");
            assert_eq!(
                thread_req["params"]["developerInstructions"],
                "Use Seri Gmail tools directly."
            );
            assert_eq!(
                thread_req["params"]["dynamicTools"][0]["name"],
                "google_workspace_gmail_search"
            );
            assert_eq!(thread_req["params"]["dynamicTools"][0]["type"], "function");
            send_line(
                &mut server_write,
                &json!({ "id": thread_req["id"], "result": { "thread": { "id": "thr_dyn" } } }),
            )
            .await;

            // Server invokes dynamic tool on client
            send_line(
                &mut server_write,
                &json!({
                    "id": 201,
                    "method": "item/tool/call",
                    "params": {
                        "callId": "call_gmail_1",
                        "threadId": "thr_dyn",
                        "turnId": "turn_1",
                        "tool": "google_workspace_gmail_search",
                        "arguments": { "query": "newer_than:1d" }
                    }
                }),
            )
            .await;

            let reply: Value =
                serde_json::from_str(&lines.next_line().await.unwrap().unwrap()).unwrap();
            assert_eq!(reply["id"], 201);
            assert_eq!(reply["result"]["success"], true);
            assert_eq!(reply["result"]["contentItems"][0]["type"], "inputText");
            assert!(reply["result"]["contentItems"][0]["text"]
                .as_str()
                .unwrap()
                .contains("Invoice #42"));

            // Dropped responder sends failure fallback
            send_line(
                &mut server_write,
                &json!({
                    "id": 202,
                    "method": "item/tool/call",
                    "params": {
                        "callId": "call_gmail_2",
                        "threadId": "thr_dyn",
                        "turnId": "turn_1",
                        "tool": "google_workspace_gmail_search",
                        "arguments": {}
                    }
                }),
            )
            .await;

            let drop_reply: Value =
                serde_json::from_str(&lines.next_line().await.unwrap().unwrap()).unwrap();
            assert_eq!(drop_reply["id"], 202);
            assert_eq!(drop_reply["result"]["success"], false);
        });

        client
            .initialize(CodexClientInfo::seri_desktop(), Duration::from_secs(5))
            .await
            .expect("initialize");

        let thread = client
            .thread_start(
                CodexThreadStartParams {
                    cwd: "/workspace/demo".to_string(),
                    model: Some("gpt-5.4".to_string()),
                    approval_policy: CodexApprovalPolicy::OnRequest,
                    sandbox: CodexSandboxMode::ReadOnly,
                    ephemeral: true,
                    developer_instructions: Some("Use Seri Gmail tools directly.".to_string()),
                    dynamic_tools: vec![CodexDynamicToolSpec {
                        name: "google_workspace_gmail_search".to_string(),
                        description: "Search Gmail messages.".to_string(),
                        input_schema: json!({
                            "type": "object",
                            "properties": { "query": { "type": "string" } }
                        }),
                    }],
                },
                Duration::from_secs(5),
            )
            .await
            .expect("thread/start");
        assert_eq!(thread.thread_id, "thr_dyn");

        match events.recv().await.expect("first dynamic tool call") {
            CodexInboundEvent::DynamicToolCall { request, responder } => {
                assert_eq!(request.call_id, "call_gmail_1");
                assert_eq!(request.tool, "google_workspace_gmail_search");
                assert_eq!(request.arguments["query"], "newer_than:1d");
                responder
                    .respond(true, "1 email found: Invoice #42".to_string())
                    .expect("respond dynamic tool");
            }
            _ => panic!("expected DynamicToolCall"),
        }

        match events.recv().await.expect("second dynamic tool call") {
            CodexInboundEvent::DynamicToolCall { responder, .. } => drop(responder),
            _ => panic!("expected second DynamicToolCall"),
        }

        server.await.expect("mock server verified dynamic tools");
    }
}
