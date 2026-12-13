//! Native Chromium browser automation engine speaking Chrome DevTools Protocol (CDP)
//! over WebSocket (`tokio-tungstenite`) with ephemeral isolated user profiles.

pub mod cdp;
pub mod detect;
pub mod manager;
pub mod safety;
pub mod snapshot;
pub mod types;

pub use cdp::{CdpClient, DEFAULT_CDP_REQUEST_TIMEOUT};
pub use detect::{detect_chromium_browser, install_hint_for_platform};
pub use manager::BrowserManager;
pub use safety::{is_localhost_url, is_sensitive_auth_or_payment_url, validate_browser_url};
pub use snapshot::build_ax_snapshot;
pub use types::{
    ActiveBrowserSessionView, BrowserConfig, BrowserKind, BrowserPageSummary, BrowserRuntimeStatus,
    BrowserScreenshot, BrowserScrollResult, BrowserSnapshot, ScrollDirection,
    DEFAULT_AX_SNAPSHOT_MAX_CHARS, MAX_CONCURRENT_BROWSER_SESSIONS,
};

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};
    use std::time::Duration;

    use base64::Engine as _;
    use futures_util::{SinkExt, StreamExt};
    use serde_json::{json, Value};
    use tokio::net::TcpListener;
    use tokio_tungstenite::tungstenite::Message;
    use tokio_util::sync::CancellationToken;

    use super::*;

    #[tokio::test]
    async fn browser_url_validator_enforces_fail_closed_ssrf_metadata_schemes_and_localhost_toggle()
    {
        let cancel = CancellationToken::new();

        for blocked in [
            "file:///etc/passwd",
            "chrome://settings",
            "edge://settings",
            "javascript:alert(1)",
            "data:text/html,<h1>x</h1>",
            "http://169.254.169.254/latest/meta-data/",
            "http://metadata.google.internal/computeMetadata/v1/",
            "http://10.0.0.1/admin",
            "http://192.168.1.1/",
        ] {
            let err = validate_browser_url(blocked, true, &cancel)
                .await
                .expect_err(&format!("expected {blocked} to be blocked"));
            assert!(
                matches!(err, crate::error::ToolError::Containment(_)),
                "expected Containment error for {blocked}, got {err:?}"
            );
        }

        // Localhost allowed only when allow_localhost == true
        assert!(
            validate_browser_url("http://127.0.0.1:3000/app", true, &cancel)
                .await
                .is_ok()
        );
        assert!(
            validate_browser_url("http://127.0.0.1:3000/app", false, &cancel)
                .await
                .is_err()
        );

        assert!(is_sensitive_auth_or_payment_url(
            "https://checkout.stripe.com/c/pay/cs_test"
        ));
        assert!(is_sensitive_auth_or_payment_url(
            "https://example.com/account/login"
        ));
        assert!(!is_sensitive_auth_or_payment_url("http://127.0.0.1:3000/"));
    }

    #[test]
    fn ax_snapshot_builder_assigns_short_refs_and_skips_ignored_or_duplicate_static_text() {
        let nodes = vec![
            json!({
                "nodeId": "1",
                "ignored": false,
                "role": { "value": "RootWebArea" },
                "name": { "value": "Demo App" },
                "childIds": ["2", "3", "4"]
            }),
            json!({
                "nodeId": "2",
                "ignored": false,
                "role": { "value": "heading" },
                "name": { "value": "Welcome" },
                "childIds": ["2a"]
            }),
            json!({
                "nodeId": "2a",
                "ignored": false,
                "role": { "value": "StaticText" },
                "name": { "value": "Welcome" },
                "childIds": []
            }),
            json!({
                "nodeId": "3",
                "ignored": false,
                "role": { "value": "textbox" },
                "name": { "value": "Search" },
                "backendDOMNodeId": 101,
                "childIds": []
            }),
            json!({
                "nodeId": "4",
                "ignored": false,
                "role": { "value": "button" },
                "name": { "value": "Submit" },
                "backendDOMNodeId": 202,
                "childIds": []
            }),
        ];

        let (tree, refs, count, truncated) = build_ax_snapshot(&nodes, 4_000);
        assert!(!truncated);
        assert_eq!(count, 2);
        assert_eq!(refs.get("e1"), Some(&101));
        assert_eq!(refs.get("e2"), Some(&202));
        assert!(tree.contains("heading \"Welcome\""), "tree: {tree}");
        assert!(!tree.contains("StaticText \"Welcome\""), "tree: {tree}");
        assert!(tree.contains("[e1] textbox \"Search\""), "tree: {tree}");
        assert!(tree.contains("[e2] button \"Submit\""), "tree: {tree}");
    }

    #[tokio::test]
    async fn cdp_client_and_browser_manager_drive_mock_websocket_and_clean_ephemeral_profile() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let ws_url = format!("ws://{addr}/devtools/page/1");

        let recorded_methods: Arc<Mutex<Vec<String>>> = Arc::new(Mutex::new(Vec::new()));
        let recorded_clone = Arc::clone(&recorded_methods);
        let sample_png = vec![0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0x01, 0x02];
        let sample_png_b64 = base64::engine::general_purpose::STANDARD.encode(&sample_png);

        let server_task = tokio::spawn(async move {
            let (stream, _) = listener.accept().await.unwrap();
            let ws = tokio_tungstenite::accept_async(stream).await.unwrap();
            let (mut write, mut read) = ws.split();
            let mut current_url = "about:blank".to_string();

            while let Some(Ok(Message::Text(text))) = read.next().await {
                let req: Value = serde_json::from_str(&text).unwrap();
                let id = req.get("id").and_then(Value::as_u64).unwrap();
                let method = req.get("method").and_then(Value::as_str).unwrap_or("");
                recorded_clone.lock().unwrap().push(method.to_string());

                let result = match method {
                    "Page.enable" | "DOM.enable" | "Accessibility.enable" | "Runtime.enable" => {
                        json!({})
                    }
                    "Page.navigate" => {
                        current_url = req
                            .pointer("/params/url")
                            .and_then(Value::as_str)
                            .unwrap_or("")
                            .to_string();
                        let reply = json!({ "id": id, "result": { "frameId": "f1" } }).to_string();
                        write.send(Message::Text(reply.into())).await.unwrap();
                        let evt =
                            json!({ "method": "Page.loadEventFired", "params": {} }).to_string();
                        write.send(Message::Text(evt.into())).await.unwrap();
                        continue;
                    }
                    "Runtime.evaluate" => {
                        let expr = req
                            .pointer("/params/expression")
                            .and_then(Value::as_str)
                            .unwrap_or("");
                        if expr.contains("scrollBy") {
                            json!({ "result": { "value": { "scrollY": 400, "scrollHeight": 2000, "viewportHeight": 800 } } })
                        } else {
                            json!({ "result": { "value": { "url": current_url, "title": "Mock Local App" } } })
                        }
                    }
                    "Accessibility.getFullAXTree" => {
                        json!({
                            "nodes": [
                                {
                                    "nodeId": "1",
                                    "ignored": false,
                                    "role": { "value": "textbox" },
                                    "name": { "value": "Query" },
                                    "backendDOMNodeId": 55,
                                    "childIds": []
                                },
                                {
                                    "nodeId": "2",
                                    "ignored": false,
                                    "role": { "value": "button" },
                                    "name": { "value": "Go" },
                                    "backendDOMNodeId": 77,
                                    "childIds": []
                                }
                            ]
                        })
                    }
                    "DOM.getBoxModel" => {
                        json!({ "model": { "content": [10.0, 20.0, 110.0, 20.0, 110.0, 60.0, 10.0, 60.0] } })
                    }
                    "Page.captureScreenshot" => {
                        json!({ "data": sample_png_b64 })
                    }
                    "Browser.close" => {
                        let reply = json!({ "id": id, "result": {} }).to_string();
                        let _ = write.send(Message::Text(reply.into())).await;
                        break;
                    }
                    _ => json!({}),
                };

                let reply = json!({ "id": id, "result": result }).to_string();
                write.send(Message::Text(reply.into())).await.unwrap();
            }
        });

        let client = CdpClient::connect(&ws_url, Duration::from_secs(5))
            .await
            .unwrap();
        client.enable_domains().await.unwrap();

        let temp_profile =
            std::env::temp_dir().join(format!("seri-browser-test-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&temp_profile).unwrap();
        assert!(temp_profile.exists());

        let manager = BrowserManager::default();
        assert_eq!(manager.active_session_count().await, 0);
        manager
            .register_session_for_test("sess-browser-1", client, Some(temp_profile.clone()))
            .await;
        assert_eq!(manager.active_session_count().await, 1);

        let cancel = CancellationToken::new();
        let page = manager
            .open_url("sess-browser-1", "http://127.0.0.1:4173/demo", &cancel)
            .await
            .unwrap();
        assert_eq!(page.title, "Mock Local App");
        assert_eq!(page.url, "http://127.0.0.1:4173/demo");

        let snap = manager.snapshot("sess-browser-1").await.unwrap();
        assert_eq!(snap.element_count, 2);
        assert!(snap.tree_text.contains("[e1] textbox \"Query\""));
        assert!(snap.tree_text.contains("[e2] button \"Go\""));

        manager
            .type_ref("sess-browser-1", "e1", "hello world", true)
            .await
            .unwrap();
        manager.click_ref("sess-browser-1", "[e2]").await.unwrap();

        let scrolled = manager
            .scroll("sess-browser-1", ScrollDirection::Down, 400)
            .await
            .unwrap();
        assert_eq!(scrolled.scroll_y, 400);

        let shot = manager.screenshot("sess-browser-1").await.unwrap();
        assert_eq!(shot.mime, "image/png");
        assert_eq!(shot.png_bytes, sample_png);

        assert!(manager.close_session("sess-browser-1").await);
        assert_eq!(manager.active_session_count().await, 0);
        assert!(
            !temp_profile.exists(),
            "ephemeral profile should be deleted on close"
        );

        let _ = tokio::time::timeout(Duration::from_secs(2), server_task).await;
        let methods = recorded_methods.lock().unwrap();
        assert!(methods.contains(&"Page.navigate".to_string()));
        assert!(methods.contains(&"Accessibility.getFullAXTree".to_string()));
        assert!(methods.contains(&"Input.insertText".to_string()));
        assert!(methods.contains(&"Input.dispatchMouseEvent".to_string()));
        assert!(methods.contains(&"Page.captureScreenshot".to_string()));
    }
}
