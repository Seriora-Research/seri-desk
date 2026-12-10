//! Bidirectional JSON-RPC 2.0 Agent Client Protocol (ACP) stdio transport.

pub mod client;
pub mod process;
pub mod types;

pub use client::{AcpClient, AcpInboundEvent, AcpPermissionResponder, DEFAULT_ACP_REQUEST_TIMEOUT};
pub use process::{AcpProcessTreeGuard, StderrRingBuffer};
pub use types::{
    AcpAgentInfo, AcpAuthMethod, AcpClientInfo, AcpConfigOption, AcpConfigOptionValue, AcpError,
    AcpInitializeResult, AcpModeInfo, AcpModelInfo, AcpPermissionOption, AcpPermissionOutcome,
    AcpPermissionRequest, AcpPlanEntry, AcpPromptBlock, AcpPromptResult, AcpSessionNewParams,
    AcpSessionNewResult, AcpSessionUpdate, AcpSpawnSpec, ACP_PROTOCOL_VERSION,
    SERI_ACP_CLIENT_NAME,
};

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use serde_json::{json, Value};
    use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
    use tokio_util::sync::CancellationToken;

    use super::*;

    async fn send_line<W: AsyncWriteExt + Unpin>(writer: &mut W, payload: &Value) {
        let mut line = serde_json::to_string(payload).expect("serialize mock json");
        line.push('\n');
        writer.write_all(line.as_bytes()).await.expect("write line");
        writer.flush().await.expect("flush line");
    }

    #[tokio::test]
    async fn full_acp_lifecycle_streams_updates_handles_permission_and_cancel() {
        let (client_read, mut server_write) = tokio::io::duplex(64 * 1024);
        let (server_read, client_write) = tokio::io::duplex(64 * 1024);

        let stderr = StderrRingBuffer::default();
        let (client, mut events) = AcpClient::from_io(client_read, client_write, stderr);

        let server = tokio::spawn(async move {
            let mut lines = BufReader::new(server_read).lines();

            // 1. initialize
            let init_req: Value =
                serde_json::from_str(&lines.next_line().await.unwrap().unwrap()).unwrap();
            assert_eq!(init_req["method"], "initialize");
            assert_eq!(init_req["params"]["clientInfo"]["name"], "seri-desk");
            send_line(
                &mut server_write,
                &json!({
                    "jsonrpc": "2.0",
                    "id": init_req["id"],
                    "result": {
                        "protocolVersion": 1,
                        "agentInfo": { "name": "antigravity-mock", "version": "1.2.3" },
                        "authMethods": [{ "id": "google-oauth", "name": "Google Account" }],
                        "agentCapabilities": { "loadSession": true }
                    }
                }),
            )
            .await;

            // 2. authenticate
            let auth_req: Value =
                serde_json::from_str(&lines.next_line().await.unwrap().unwrap()).unwrap();
            assert_eq!(auth_req["method"], "authenticate");
            assert_eq!(auth_req["params"]["methodId"], "google-oauth");
            send_line(
                &mut server_write,
                &json!({ "jsonrpc": "2.0", "id": auth_req["id"], "result": {} }),
            )
            .await;

            // 3. session/new (modern configOptions + modes)
            let new_req: Value =
                serde_json::from_str(&lines.next_line().await.unwrap().unwrap()).unwrap();
            assert_eq!(new_req["method"], "session/new");
            assert_eq!(new_req["params"]["cwd"], "/workspace/demo");
            send_line(
                &mut server_write,
                &json!({
                    "jsonrpc": "2.0",
                    "id": new_req["id"],
                    "result": {
                        "sessionId": "acp-sess-1",
                        "configOptions": [
                            {
                                "id": "model",
                                "name": "Model",
                                "category": "model",
                                "currentValue": "gemini-3.1-pro",
                                "options": [
                                    { "value": "gemini-3.1-pro", "name": "Gemini 3.1 Pro" },
                                    { "value": "gemini-3.1-flash", "name": "Gemini 3.1 Flash" }
                                ]
                            }
                        ],
                        "modes": {
                            "currentModeId": "default",
                            "availableModes": [
                                { "id": "default", "name": "Default" },
                                { "id": "accept-edits", "name": "Accept Edits" },
                                { "id": "plan", "name": "Plan" }
                            ]
                        }
                    }
                }),
            )
            .await;

            // 4. session/set_config_option + session/set_mode
            let cfg_req: Value =
                serde_json::from_str(&lines.next_line().await.unwrap().unwrap()).unwrap();
            assert_eq!(cfg_req["method"], "session/set_config_option");
            send_line(
                &mut server_write,
                &json!({
                    "jsonrpc": "2.0",
                    "id": cfg_req["id"],
                    "result": { "configOptions": [] }
                }),
            )
            .await;

            let mode_req: Value =
                serde_json::from_str(&lines.next_line().await.unwrap().unwrap()).unwrap();
            assert_eq!(mode_req["method"], "session/set_mode");
            assert_eq!(mode_req["params"]["modeId"], "accept-edits");
            send_line(
                &mut server_write,
                &json!({ "jsonrpc": "2.0", "id": mode_req["id"], "result": {} }),
            )
            .await;

            // 5. session/prompt -> stream thought, tool_call, permission request, unsupported request, tool_call_update, plan, text chunk
            let prompt_req: Value =
                serde_json::from_str(&lines.next_line().await.unwrap().unwrap()).unwrap();
            assert_eq!(prompt_req["method"], "session/prompt");

            send_line(
                &mut server_write,
                &json!({
                    "jsonrpc": "2.0",
                    "method": "session/update",
                    "params": {
                        "sessionId": "acp-sess-1",
                        "update": {
                            "sessionUpdate": "agent_thought_chunk",
                            "content": { "type": "text", "text": "Checking files..." }
                        }
                    }
                }),
            )
            .await;

            send_line(
                &mut server_write,
                &json!({
                    "jsonrpc": "2.0",
                    "method": "session/update",
                    "params": {
                        "sessionId": "acp-sess-1",
                        "update": {
                            "sessionUpdate": "tool_call",
                            "toolCallId": "tc-1",
                            "title": "Run cargo test",
                            "kind": "execute",
                            "status": "pending",
                            "rawInput": { "command": "cargo test" }
                        }
                    }
                }),
            )
            .await;

            // Reverse Agent -> Client permission request
            send_line(
                &mut server_write,
                &json!({
                    "jsonrpc": "2.0",
                    "id": "perm-42",
                    "method": "session/request_permission",
                    "params": {
                        "sessionId": "acp-sess-1",
                        "toolCall": {
                            "toolCallId": "tc-1",
                            "title": "Run cargo test",
                            "kind": "execute",
                            "rawInput": { "command": "cargo test" }
                        },
                        "options": [
                            { "optionId": "allow_once", "name": "Allow once", "kind": "allow_once" },
                            { "optionId": "reject_once", "name": "Reject", "kind": "reject_once" }
                        ]
                    }
                }),
            )
            .await;

            let perm_reply: Value =
                serde_json::from_str(&lines.next_line().await.unwrap().unwrap()).unwrap();
            assert_eq!(perm_reply["id"], "perm-42");
            assert_eq!(perm_reply["result"]["outcome"]["outcome"], "selected");
            assert_eq!(perm_reply["result"]["outcome"]["optionId"], "allow_once");

            // Unsupported reverse Agent -> Client request should get -32601 cleanly
            send_line(
                &mut server_write,
                &json!({
                    "jsonrpc": "2.0",
                    "id": 999,
                    "method": "fs/read_text_file",
                    "params": { "path": "/etc/hosts" }
                }),
            )
            .await;
            let unsupported_reply: Value =
                serde_json::from_str(&lines.next_line().await.unwrap().unwrap()).unwrap();
            assert_eq!(unsupported_reply["id"], 999);
            assert_eq!(unsupported_reply["error"]["code"], -32601);

            send_line(
                &mut server_write,
                &json!({
                    "jsonrpc": "2.0",
                    "method": "session/update",
                    "params": {
                        "sessionId": "acp-sess-1",
                        "update": {
                            "sessionUpdate": "tool_call_update",
                            "toolCallId": "tc-1",
                            "status": "completed",
                            "content": { "type": "text", "text": "all tests passed" }
                        }
                    }
                }),
            )
            .await;

            send_line(
                &mut server_write,
                &json!({
                    "jsonrpc": "2.0",
                    "method": "session/update",
                    "params": {
                        "sessionId": "acp-sess-1",
                        "update": {
                            "sessionUpdate": "plan",
                            "entries": [
                                { "content": "Run test suite", "status": "completed", "priority": "high" }
                            ]
                        }
                    }
                }),
            )
            .await;

            send_line(
                &mut server_write,
                &json!({
                    "jsonrpc": "2.0",
                    "method": "session/update",
                    "params": {
                        "sessionId": "acp-sess-1",
                        "update": {
                            "sessionUpdate": "agent_message_chunk",
                            "content": { "type": "text", "text": "All checks passed." }
                        }
                    }
                }),
            )
            .await;

            send_line(
                &mut server_write,
                &json!({
                    "jsonrpc": "2.0",
                    "id": prompt_req["id"],
                    "result": { "stopReason": "end_turn" }
                }),
            )
            .await;

            // 6. Second prompt cancelled mid-flight
            let cancel_prompt: Value =
                serde_json::from_str(&lines.next_line().await.unwrap().unwrap()).unwrap();
            assert_eq!(cancel_prompt["method"], "session/prompt");

            let cancel_notif: Value =
                serde_json::from_str(&lines.next_line().await.unwrap().unwrap()).unwrap();
            assert_eq!(cancel_notif["method"], "session/cancel");
            assert_eq!(cancel_notif["params"]["sessionId"], "acp-sess-1");

            send_line(
                &mut server_write,
                &json!({
                    "jsonrpc": "2.0",
                    "id": cancel_prompt["id"],
                    "result": { "stopReason": "cancelled" }
                }),
            )
            .await;
        });

        let init = client
            .initialize(AcpClientInfo::seri_desktop(), Duration::from_secs(5))
            .await
            .expect("initialize");
        assert_eq!(init.protocol_version, 1);
        assert_eq!(
            init.agent_info.as_ref().map(|a| a.name.as_str()),
            Some("antigravity-mock")
        );
        assert_eq!(init.auth_methods.len(), 1);

        client
            .authenticate("google-oauth", Duration::from_secs(5))
            .await
            .expect("authenticate");

        let created = client
            .session_new(
                AcpSessionNewParams {
                    cwd: "/workspace/demo".to_string(),
                    mcp_servers: Vec::new(),
                },
                Duration::from_secs(5),
            )
            .await
            .expect("session/new");
        assert_eq!(created.session_id, "acp-sess-1");
        assert_eq!(created.models.len(), 2);
        assert_eq!(created.current_model_id.as_deref(), Some("gemini-3.1-pro"));
        assert_eq!(created.modes.len(), 3);

        client
            .session_set_config_option(
                "acp-sess-1",
                "model",
                "gemini-3.1-flash",
                Duration::from_secs(5),
            )
            .await
            .expect("set_config_option");
        client
            .session_set_mode("acp-sess-1", "accept-edits", Duration::from_secs(5))
            .await
            .expect("set_mode");

        // Handle inbound events concurrently while awaiting session/prompt
        let event_task = tokio::spawn(async move {
            let mut saw_thought = false;
            let mut saw_tool_start = false;
            let mut saw_tool_done = false;
            let mut saw_plan = false;
            let mut text = String::new();

            while let Some(ev) = events.recv().await {
                match ev {
                    AcpInboundEvent::SessionUpdate { update, .. } => match update {
                        AcpSessionUpdate::AgentThoughtChunk { text: t } => {
                            if t.contains("Checking files") {
                                saw_thought = true;
                            }
                        }
                        AcpSessionUpdate::ToolCall { tool_call_id, .. } => {
                            if tool_call_id == "tc-1" {
                                saw_tool_start = true;
                            }
                        }
                        AcpSessionUpdate::ToolCallUpdate {
                            tool_call_id,
                            status,
                            ..
                        } => {
                            if tool_call_id == "tc-1" && status.as_deref() == Some("completed") {
                                saw_tool_done = true;
                            }
                        }
                        AcpSessionUpdate::Plan { entries } => {
                            if entries.len() == 1 {
                                saw_plan = true;
                            }
                        }
                        AcpSessionUpdate::AgentMessageChunk { text: chunk } => {
                            text.push_str(&chunk);
                            if text.contains("All checks passed.") {
                                break;
                            }
                        }
                        _ => {}
                    },
                    AcpInboundEvent::PermissionRequest { request, responder } => {
                        assert_eq!(request.title, "Run cargo test");
                        assert_eq!(request.options.len(), 2);
                        responder
                            .respond(AcpPermissionOutcome::Selected {
                                option_id: "allow_once".to_string(),
                            })
                            .expect("reply permission");
                    }
                    AcpInboundEvent::TransportClosed { .. } => break,
                }
            }

            (saw_thought, saw_tool_start, saw_tool_done, saw_plan, text)
        });

        let result = client
            .session_prompt(
                "acp-sess-1",
                vec![AcpPromptBlock::Text {
                    text: "Run tests".to_string(),
                }],
                CancellationToken::new(),
                Duration::from_secs(5),
            )
            .await
            .expect("session/prompt");
        assert_eq!(result.stop_reason, "end_turn");

        let (saw_thought, saw_tool_start, saw_tool_done, saw_plan, text) =
            event_task.await.expect("event task");
        assert!(saw_thought);
        assert!(saw_tool_start);
        assert!(saw_tool_done);
        assert!(saw_plan);
        assert_eq!(text, "All checks passed.");

        // Second prompt cancelled via CancellationToken
        let cancel = CancellationToken::new();
        let cancel_clone = cancel.clone();
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(25)).await;
            cancel_clone.cancel();
        });
        let cancelled_res = client
            .session_prompt(
                "acp-sess-1",
                vec![AcpPromptBlock::Text {
                    text: "Long task".to_string(),
                }],
                cancel,
                Duration::from_secs(5),
            )
            .await
            .expect("cancelled prompt returns stopReason");
        assert_eq!(cancelled_res.stop_reason, "cancelled");

        server.await.expect("mock server exited cleanly");
    }

    #[tokio::test]
    async fn dropped_permission_responder_auto_sends_cancelled_outcome() {
        let (client_read, mut server_write) = tokio::io::duplex(16 * 1024);
        let (server_read, client_write) = tokio::io::duplex(16 * 1024);

        let (_client, mut events) =
            AcpClient::from_io(client_read, client_write, StderrRingBuffer::default());

        let server = tokio::spawn(async move {
            let mut lines = BufReader::new(server_read).lines();
            send_line(
                &mut server_write,
                &json!({
                    "jsonrpc": "2.0",
                    "id": 77,
                    "method": "session/request_permission",
                    "params": {
                        "sessionId": "s1",
                        "toolCall": { "title": "Delete temp file" },
                        "options": [{ "optionId": "allow", "name": "Allow" }]
                    }
                }),
            )
            .await;

            let reply: Value =
                serde_json::from_str(&lines.next_line().await.unwrap().unwrap()).unwrap();
            assert_eq!(reply["id"], 77);
            assert_eq!(reply["result"]["outcome"]["outcome"], "cancelled");
        });

        let ev = events.recv().await.expect("permission event");
        match ev {
            AcpInboundEvent::PermissionRequest { responder, .. } => {
                drop(responder);
            }
            _ => panic!("expected permission request"),
        }

        server.await.expect("server received cancelled outcome");
    }

    #[test]
    fn stderr_ring_buffer_bounds_size_and_redacts_secrets() {
        let ring = StderrRingBuffer::default();
        ring.push_bytes(&vec![b'x'; 20 * 1024]);
        ring.push_bytes(b"\nAuthorization: Bearer sk-ant-api03-secretvalue1234567890abcdef\n");
        let tail = ring.redacted_tail();
        assert!(tail.len() <= 16 * 1024 + 64);
        assert!(
            !tail.contains("secretvalue1234567890abcdef"),
            "secret must be redacted from stderr diagnostics: {tail}"
        );
    }

    #[tokio::test]
    async fn spawned_subprocess_shuts_down_cleanly_on_shutdown() {
        #[cfg(windows)]
        let spec = AcpSpawnSpec::new(
            "powershell.exe",
            vec![
                "-NoProfile".to_string(),
                "-Command".to_string(),
                "Start-Sleep -Seconds 30".to_string(),
            ],
        );
        #[cfg(unix)]
        let spec = AcpSpawnSpec::new("sleep", vec!["30".to_string()]);

        let (client, mut events) = AcpClient::spawn(&spec).expect("spawn child");
        assert!(client.is_alive());
        client.shutdown();
        assert!(!client.is_alive());

        let closed = tokio::time::timeout(Duration::from_secs(5), events.recv())
            .await
            .expect("transport closed within timeout");
        assert!(matches!(
            closed,
            Some(AcpInboundEvent::TransportClosed { .. })
        ));
    }
}
