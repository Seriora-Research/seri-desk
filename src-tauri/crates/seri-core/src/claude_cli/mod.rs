//! Bidirectional headless JSONL (`stream-json`) client for the official Anthropic Claude Code
//! CLI (`claude`), governed by a fail-closed Anthropic ToS Legal Gate (Phase 20 Scenario B).

pub mod client;
pub mod types;

pub use client::{
    discover_claude_models_from_init, probe_claude_auth_status, ClaudeInboundEvent,
    ClaudePermissionResponder, ClaudeStreamJsonClient, DEFAULT_CLAUDE_AUTH_TIMEOUT,
    DEFAULT_CLAUDE_DISCOVERY_TIMEOUT,
};
pub use types::{
    build_claude_spawn_args, evaluate_claude_legal_gate, parse_claude_auth_status,
    ClaudeAuthStatus, ClaudeError, ClaudeInitInfo, ClaudeLegalGateDecision, ClaudeModelInfo,
    ClaudePermissionDecision, ClaudePermissionRequest, ClaudeSpawnOptions, ClaudeTurnResult,
};

#[cfg(test)]
mod tests {
    use serde_json::{json, Value};
    use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};

    use crate::acp::StderrRingBuffer;

    use super::*;

    async fn send_line<W: AsyncWriteExt + Unpin>(writer: &mut W, payload: &Value) {
        let mut line = serde_json::to_string(payload).expect("serialize mock claude json");
        line.push('\n');
        writer.write_all(line.as_bytes()).await.expect("write line");
        writer.flush().await.expect("flush line");
    }

    #[test]
    fn legal_gate_blocks_consumer_oauth_and_allows_commercial_api_and_cloud() {
        let consumer_max = parse_claude_auth_status(
            r#"{"loggedIn":true,"authMethod":"claude.ai","apiProvider":"firstParty","subscriptionType":"max","email":"user@example.com"}"#,
        )
        .expect("parse consumer max");
        assert!(matches!(
            evaluate_claude_legal_gate(&consumer_max),
            ClaudeLegalGateDecision::BlockedConsumerSubscription { .. }
        ));

        let consumer_pro = ClaudeAuthStatus {
            logged_in: true,
            auth_method: "oauth_token".to_string(),
            api_provider: Some("firstParty".to_string()),
            subscription_type: Some("pro".to_string()),
            email: None,
        };
        assert!(matches!(
            evaluate_claude_legal_gate(&consumer_pro),
            ClaudeLegalGateDecision::BlockedConsumerSubscription { .. }
        ));

        let api_key = ClaudeAuthStatus {
            logged_in: true,
            auth_method: "api_key".to_string(),
            api_provider: Some("firstParty".to_string()),
            subscription_type: None,
            email: None,
        };
        assert!(evaluate_claude_legal_gate(&api_key).is_allowed());

        let bedrock = ClaudeAuthStatus {
            logged_in: true,
            auth_method: "third_party".to_string(),
            api_provider: Some("bedrock".to_string()),
            subscription_type: None,
            email: None,
        };
        assert!(evaluate_claude_legal_gate(&bedrock).is_allowed());

        let enterprise = ClaudeAuthStatus {
            logged_in: true,
            auth_method: "claude.ai".to_string(),
            api_provider: Some("firstParty".to_string()),
            subscription_type: Some("enterprise".to_string()),
            email: Some("eng@corp.com".to_string()),
        };
        assert!(evaluate_claude_legal_gate(&enterprise).is_allowed());

        let logged_out = ClaudeAuthStatus {
            logged_in: false,
            auth_method: "none".to_string(),
            api_provider: None,
            subscription_type: None,
            email: None,
        };
        assert!(matches!(
            evaluate_claude_legal_gate(&logged_out),
            ClaudeLegalGateDecision::NotAuthenticated { .. }
        ));
    }

    #[tokio::test]
    async fn full_claude_stream_json_turn_handles_init_streaming_permissions_and_result() {
        let (client_read, mut server_write) = tokio::io::duplex(64 * 1024);
        let (server_read, client_write) = tokio::io::duplex(64 * 1024);

        let (client, mut events) =
            ClaudeStreamJsonClient::from_io(client_read, client_write, StderrRingBuffer::default());

        let server = tokio::spawn(async move {
            let mut lines = BufReader::new(server_read).lines();

            send_line(
                &mut server_write,
                &json!({
                    "type": "system",
                    "subtype": "init",
                    "session_id": "cl_sess_01",
                    "model": "claude-sonnet-4-6",
                    "models": ["claude-sonnet-4-6", "claude-opus-4-6"]
                }),
            )
            .await;

            let user_msg: Value =
                serde_json::from_str(&lines.next_line().await.unwrap().unwrap()).unwrap();
            assert_eq!(user_msg["type"], "user");
            assert_eq!(user_msg["message"]["content"][0]["text"], "Run cargo check");

            send_line(
                &mut server_write,
                &json!({
                    "type": "stream_event",
                    "event": {
                        "type": "content_block_delta",
                        "delta": { "type": "thinking_delta", "thinking": "Checking workspace..." }
                    }
                }),
            )
            .await;

            send_line(
                &mut server_write,
                &json!({
                    "type": "control_request",
                    "request_id": "perm_1",
                    "request": {
                        "subtype": "can_use_tool",
                        "tool_name": "Bash",
                        "input": { "command": "cargo check" },
                        "description": "Run cargo check"
                    }
                }),
            )
            .await;

            let perm_reply: Value =
                serde_json::from_str(&lines.next_line().await.unwrap().unwrap()).unwrap();
            assert_eq!(perm_reply["type"], "control_response");
            assert_eq!(perm_reply["response"]["request_id"], "perm_1");
            assert_eq!(perm_reply["response"]["response"]["behavior"], "allow");

            send_line(
                &mut server_write,
                &json!({
                    "type": "assistant",
                    "message": {
                        "content": [{
                            "type": "tool_use",
                            "id": "tu_1",
                            "name": "Bash",
                            "input": { "command": "cargo check" }
                        }]
                    }
                }),
            )
            .await;

            send_line(
                &mut server_write,
                &json!({
                    "type": "user",
                    "message": {
                        "content": [{
                            "type": "tool_result",
                            "tool_use_id": "tu_1",
                            "content": "Finished dev profile",
                            "is_error": false
                        }]
                    }
                }),
            )
            .await;

            send_line(
                &mut server_write,
                &json!({
                    "type": "stream_event",
                    "event": {
                        "type": "content_block_delta",
                        "delta": { "type": "text_delta", "text": "Cargo check passed." }
                    }
                }),
            )
            .await;

            send_line(
                &mut server_write,
                &json!({
                    "type": "result",
                    "subtype": "success",
                    "session_id": "cl_sess_01",
                    "is_error": false,
                    "result": "Cargo check passed.",
                    "total_cost_usd": 0.012,
                    "usage": { "input_tokens": 300, "output_tokens": 45 }
                }),
            )
            .await;
        });

        client
            .send_user_message("Run cargo check", &[])
            .expect("send user prompt");

        let mut saw_init = false;
        let mut saw_thinking = false;
        let mut saw_tool_use = false;
        let mut saw_tool_result = false;
        let mut text = String::new();
        let mut final_result: Option<ClaudeTurnResult> = None;

        while let Some(ev) = events.recv().await {
            match ev {
                ClaudeInboundEvent::SystemInit(init) => {
                    assert_eq!(init.session_id.as_deref(), Some("cl_sess_01"));
                    assert_eq!(init.models.len(), 2);
                    saw_init = true;
                }
                ClaudeInboundEvent::ReasoningDelta { text: t } => {
                    if t.contains("Checking workspace") {
                        saw_thinking = true;
                    }
                }
                ClaudeInboundEvent::PermissionRequest { request, responder } => {
                    assert_eq!(request.tool_name, "Bash");
                    responder
                        .respond(ClaudePermissionDecision::Allow {
                            updated_input: None,
                        })
                        .expect("allow permission");
                }
                ClaudeInboundEvent::ToolUse { name, .. } => {
                    if name == "Bash" {
                        saw_tool_use = true;
                    }
                }
                ClaudeInboundEvent::ToolResult {
                    content, is_error, ..
                } => {
                    if content.contains("Finished") && !is_error {
                        saw_tool_result = true;
                    }
                }
                ClaudeInboundEvent::TextDelta { text: chunk } => text.push_str(&chunk),
                ClaudeInboundEvent::TurnResult(res) => {
                    final_result = Some(res);
                    break;
                }
                _ => {}
            }
        }

        assert!(saw_init);
        assert!(saw_thinking);
        assert!(saw_tool_use);
        assert!(saw_tool_result);
        assert_eq!(text, "Cargo check passed.");
        let res = final_result.expect("turn result");
        assert!(!res.is_error);
        assert_eq!(res.input_tokens, 300);
        assert_eq!(res.output_tokens, 45);
        assert_eq!(res.total_cost_usd, Some(0.012));

        server.await.expect("mock server exited cleanly");
    }

    #[tokio::test]
    async fn dropped_claude_permission_responder_sends_deny() {
        let (client_read, mut server_write) = tokio::io::duplex(16 * 1024);
        let (server_read, client_write) = tokio::io::duplex(16 * 1024);

        let (_client, mut events) =
            ClaudeStreamJsonClient::from_io(client_read, client_write, StderrRingBuffer::default());

        let server = tokio::spawn(async move {
            let mut lines = BufReader::new(server_read).lines();
            send_line(
                &mut server_write,
                &json!({
                    "type": "control_request",
                    "request_id": "perm_drop",
                    "request": {
                        "subtype": "can_use_tool",
                        "tool_name": "Write",
                        "input": { "file_path": "/tmp/a.txt" }
                    }
                }),
            )
            .await;

            let reply: Value =
                serde_json::from_str(&lines.next_line().await.unwrap().unwrap()).unwrap();
            assert_eq!(reply["response"]["request_id"], "perm_drop");
            assert_eq!(reply["response"]["response"]["behavior"], "deny");
        });

        let ev = events.recv().await.expect("permission event");
        match ev {
            ClaudeInboundEvent::PermissionRequest { responder, .. } => drop(responder),
            _ => panic!("expected permission request"),
        }

        server.await.expect("server received deny");
    }
}
