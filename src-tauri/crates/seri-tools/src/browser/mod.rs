//! Native Chromium browser automation engine speaking Chrome DevTools Protocol (CDP)
//! over WebSocket (`tokio-tungstenite`) with ephemeral isolated user profiles.

pub mod cdp;
pub mod detect;
pub mod manager;
pub mod proxy;
pub mod safety;
pub mod snapshot;
pub mod types;

pub use cdp::{
    CdpClient, CdpNavUrlCallback, CdpScreencastFrame, DEFAULT_CDP_REQUEST_TIMEOUT,
    DEFAULT_VIEWPORT_HEIGHT, DEFAULT_VIEWPORT_WIDTH,
};
pub use detect::{detect_chromium_browser, install_hint_for_platform};
pub use manager::{BrowserActionCallback, BrowserManager, BrowserUrlCallback};
pub use proxy::{BrowserProxyHandle, PINNED_DNS_CACHE_TTL};
pub use safety::{
    is_active_cdp_port, is_localhost_url, is_sensitive_auth_or_payment_url,
    register_active_cdp_port, validate_and_resolve_browser_target,
    validate_and_resolve_browser_url, validate_browser_url, ActiveCdpPortGuard,
};
pub use snapshot::build_ax_snapshot;
pub use types::{
    ActiveBrowserSessionView, BrowserActionEvent, BrowserConfig, BrowserInputEvent, BrowserKind,
    BrowserNavDirection, BrowserPageSummary, BrowserProfileMode, BrowserRuntimeStatus,
    BrowserScreencastFrame, BrowserScreenshot, BrowserScrollResult, BrowserSnapshot,
    BrowserViewportState, ScrollDirection, DEFAULT_AX_SNAPSHOT_MAX_CHARS,
    MAX_CONCURRENT_BROWSER_SESSIONS,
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
            "https://www.mercadopago.com.ar/checkout/v1/redirect"
        ));
        assert!(is_sensitive_auth_or_payment_url(
            "https://www.pedidosya.com.ar/pagar"
        ));
        assert!(is_sensitive_auth_or_payment_url(
            "https://www.airbnb.com/book/confirm/12345"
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

    #[test]
    fn ax_snapshot_builder_emits_placeholder_and_interactive_state_flags() {
        let nodes = vec![
            json!({
                "nodeId": "1",
                "ignored": false,
                "role": { "value": "RootWebArea" },
                "name": { "value": "Checkout" },
                "childIds": ["2", "3", "4"]
            }),
            json!({
                "nodeId": "2",
                "ignored": false,
                "role": { "value": "textbox" },
                "name": { "value": "" },
                "properties": [
                    { "name": "placeholder", "value": { "value": "Enter delivery address" } },
                    { "name": "focused", "value": { "value": true } }
                ],
                "backendDOMNodeId": 301,
                "childIds": []
            }),
            json!({
                "nodeId": "3",
                "ignored": false,
                "role": { "value": "checkbox" },
                "name": { "value": "Direct flights only" },
                "properties": [
                    { "name": "checked", "value": { "value": true } }
                ],
                "backendDOMNodeId": 302,
                "childIds": []
            }),
            json!({
                "nodeId": "4",
                "ignored": false,
                "role": { "value": "button" },
                "name": { "value": "Pay now" },
                "properties": [
                    { "name": "disabled", "value": { "value": true } }
                ],
                "backendDOMNodeId": 303,
                "childIds": []
            }),
        ];

        let (tree, refs, count, truncated) = build_ax_snapshot(&nodes, 4_000);
        assert!(!truncated);
        assert_eq!(count, 3);
        assert_eq!(refs.get("e1"), Some(&301));
        assert!(
            tree.contains("[e1] textbox placeholder=\"Enter delivery address\" (focused)"),
            "tree: {tree}"
        );
        assert!(
            tree.contains("[e2] checkbox \"Direct flights only\" (checked)"),
            "tree: {tree}"
        );
        assert!(
            tree.contains("[e3] button \"Pay now\" (disabled)"),
            "tree: {tree}"
        );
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
                    "Page.enable"
                    | "DOM.enable"
                    | "Accessibility.enable"
                    | "Runtime.enable"
                    | "Fetch.enable" => {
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
        client.enable_domains(true).await.unwrap();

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
            .type_ref("sess-browser-1", "e1", "hello world", true, true)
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
        assert!(methods.contains(&"Target.setAutoAttach".to_string()));
        assert!(methods.contains(&"Page.navigate".to_string()));
        assert!(methods.contains(&"Accessibility.getFullAXTree".to_string()));
        assert!(methods.contains(&"Input.insertText".to_string()));
        assert!(methods.contains(&"Input.dispatchMouseEvent".to_string()));
        assert!(methods.contains(&"Page.captureScreenshot".to_string()));
    }

    /// Manual/local end-of-phase verification against a real installed Chromium browser
    /// (Edge/Chrome/Brave/Chromium) in an isolated ephemeral profile.
    #[tokio::test]
    #[ignore]
    async fn real_local_chromium_cdp_e2e_open_snapshot_click_screenshot_ssrf_and_cleanup() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};

        let Some((kind, bin)) = detect_chromium_browser(None) else {
            panic!("No local Chromium browser installed for live CDP verification");
        };
        eprintln!(
            "[live-cdp] using {} at {}",
            kind.display_name(),
            bin.display()
        );

        let html = concat!(
            "<!doctype html><html><head><title>Seri Live CDP Page</title></head>",
            "<body><h1>Seri CDP Live Test</h1>",
            "<button id=\"action\" onclick=\"document.getElementById('status').textContent='Clicked OK'\">Run Action</button>",
            "<p id=\"status\">Idle</p></body></html>"
        );
        let http_response = format!(
            "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
            html.len(),
            html
        );

        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let server = tokio::spawn(async move {
            for _ in 0..8 {
                let Ok((mut sock, _)) = listener.accept().await else {
                    break;
                };
                let resp = http_response.clone();
                tokio::spawn(async move {
                    let mut buf = [0u8; 2048];
                    let _ = sock.read(&mut buf).await;
                    let _ = sock.write_all(resp.as_bytes()).await;
                    let _ = sock.shutdown().await;
                });
            }
        });

        let manager = BrowserManager::default();
        let cancel = CancellationToken::new();
        let session_id = "live-cdp-verify";

        // 1. Fail-closed SSRF / scheme checks
        assert!(manager
            .open_url(
                session_id,
                "http://169.254.169.254/latest/meta-data/",
                &cancel
            )
            .await
            .is_err());
        assert!(manager
            .open_url(session_id, "file:///etc/passwd", &cancel)
            .await
            .is_err());
        assert_eq!(manager.active_session_count().await, 0);

        // 2. Open real local HTTP page in headless ephemeral profile
        let url = format!("http://127.0.0.1:{port}/");
        let page = manager.open_url(session_id, &url, &cancel).await.unwrap();
        assert_eq!(page.title, "Seri Live CDP Page");
        assert_eq!(manager.active_session_count().await, 1);

        // 3. AXTree snapshot finds the button with [e1]
        let snap1 = manager.snapshot(session_id).await.unwrap();
        eprintln!("[live-cdp] snapshot 1:\n{}", snap1.tree_text);
        assert!(snap1.tree_text.contains("Seri CDP Live Test"));
        assert!(snap1.tree_text.contains("[e1] button \"Run Action\""));

        // 4. Click [e1] and verify DOM mutated to "Clicked OK"
        manager.click_ref(session_id, "e1").await.unwrap();
        tokio::time::sleep(Duration::from_millis(150)).await;
        let snap2 = manager.snapshot(session_id).await.unwrap();
        assert!(
            snap2.tree_text.contains("Clicked OK"),
            "expected Clicked OK after button click, got:\n{}",
            snap2.tree_text
        );

        // 5. Capture real PNG screenshot
        let shot = manager.screenshot(session_id).await.unwrap();
        assert!(
            shot.png_bytes.len() > 500,
            "PNG too small: {}",
            shot.png_bytes.len()
        );
        assert_eq!(
            &shot.png_bytes[..8],
            &[0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A]
        );
        eprintln!(
            "[live-cdp] captured real PNG screenshot ({} bytes)",
            shot.png_bytes.len()
        );

        // 5b. Live CDP screencast (real JPEG frame + interactive input + reload + stop)
        let (viewport, mut frame_rx, initial_frame) = manager
            .start_screencast(session_id, Some(1280), Some(800), Some(72))
            .await
            .unwrap();
        assert!(viewport.streaming);
        assert!(viewport.viewport_width >= 320);
        let init_jpg = base64::engine::general_purpose::STANDARD
            .decode(
                &initial_frame
                    .expect("expected initial JPEG frame")
                    .data_base64,
            )
            .unwrap();
        assert_eq!(&init_jpg[..3], &[0xFF, 0xD8, 0xFF]);

        // Reload triggers real painted Page.screencastFrame from headless Chromium
        let (reloaded, _) = manager
            .navigate_history(session_id, BrowserNavDirection::Reload)
            .await
            .unwrap();
        assert_eq!(reloaded.title, "Seri Live CDP Page");
        let live_frame = tokio::time::timeout(Duration::from_secs(5), frame_rx.recv())
            .await
            .expect("expected live screencast frame after reload")
            .expect("screencast channel stayed open");
        let live_jpg = base64::engine::general_purpose::STANDARD
            .decode(&live_frame.data_base64)
            .unwrap();
        assert_eq!(&live_jpg[..3], &[0xFF, 0xD8, 0xFF]);
        eprintln!(
            "[live-cdp] received live CDP screencast JPEG ({} bytes, {}x{})",
            live_jpg.len(),
            live_frame.device_width,
            live_frame.device_height
        );

        manager
            .dispatch_input(
                session_id,
                &BrowserInputEvent::MouseMove {
                    x: 100.0,
                    y: 100.0,
                    buttons: 0,
                },
            )
            .await
            .unwrap();
        let (resized, _) = manager
            .resize_viewport(session_id, 1024, 720, Some(68))
            .await
            .unwrap();
        assert_eq!(resized.viewport_width, 1024);
        assert_eq!(resized.viewport_height, 720);
        manager.stop_screencast(session_id).await;

        // 6. Close session & verify zero remaining ephemeral temp dirs for this session
        assert!(manager.close_session(session_id).await);
        assert_eq!(manager.active_session_count().await, 0);
        let leftovers: Vec<_> = std::fs::read_dir(std::env::temp_dir())
            .unwrap()
            .flatten()
            .filter(|e| {
                e.file_name()
                    .to_string_lossy()
                    .starts_with("seri-browser-live-cdp-verify-")
            })
            .collect();
        assert!(
            leftovers.is_empty(),
            "leftover ephemeral profiles: {leftovers:?}"
        );

        server.abort();
    }

    #[tokio::test]
    async fn cdp_fetch_interception_blocks_ssrf_redirects_and_detects_spa_sensitive_urls() {
        use crate::browser::safety::validate_intercepted_browser_request;
        use crate::ToolError;

        let cancel = CancellationToken::new();
        // Intercepted request validation rules
        assert!(validate_intercepted_browser_request(
            "http://169.254.169.254/latest/meta-data/",
            "Document",
            false,
            &cancel
        )
        .await
        .is_err());
        assert!(validate_intercepted_browser_request(
            "http://127.0.0.1:8080/admin",
            "Fetch",
            false,
            &cancel
        )
        .await
        .is_err());
        assert!(validate_intercepted_browser_request(
            "file:///etc/passwd",
            "Document",
            true,
            &cancel
        )
        .await
        .is_err());
        assert!(validate_intercepted_browser_request(
            "data:text/html,<script>alert(1)</script>",
            "Document",
            true,
            &cancel
        )
        .await
        .is_err());
        assert!(validate_intercepted_browser_request(
            "data:image/png;base64,iVBORw0KGgo=",
            "Image",
            false,
            &cancel
        )
        .await
        .is_ok());

        // SPA hash & OAuth query sensitive detection
        assert!(is_sensitive_auth_or_payment_url(
            "https://app.example.com/#/login"
        ));
        assert!(is_sensitive_auth_or_payment_url(
            "https://shop.example.com/#/checkout"
        ));
        assert!(is_sensitive_auth_or_payment_url(
            "https://sso.example.com/start?redirect_uri=https://app.example.com"
        ));

        // Live CDP Fetch.requestPaused interception against mock WebSocket server
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let ws_url = format!("ws://{addr}/devtools/page/fetch-test");
        let fetch_actions: Arc<Mutex<Vec<(String, String)>>> = Arc::new(Mutex::new(Vec::new()));
        let actions_clone = Arc::clone(&fetch_actions);

        let server_task = tokio::spawn(async move {
            let (stream, _) = listener.accept().await.unwrap();
            let ws = tokio_tungstenite::accept_async(stream).await.unwrap();
            let (mut write, mut read) = ws.split();

            while let Some(Ok(Message::Text(text))) = read.next().await {
                let req: Value = serde_json::from_str(&text).unwrap();
                let id = req.get("id").and_then(Value::as_u64).unwrap();
                let method = req.get("method").and_then(Value::as_str).unwrap_or("");
                match method {
                    "Page.enable"
                    | "DOM.enable"
                    | "Accessibility.enable"
                    | "Runtime.enable"
                    | "Fetch.enable" => {
                        write
                            .send(Message::Text(
                                json!({ "id": id, "result": {} }).to_string().into(),
                            ))
                            .await
                            .unwrap();
                    }
                    "Page.navigate" => {
                        // Simulate redirect to IMDS intercepted by Fetch.requestPaused!
                        write
                            .send(Message::Text(
                                json!({
                                    "method": "Fetch.requestPaused",
                                    "params": {
                                        "requestId": "req-imds",
                                        "request": { "url": "http://169.254.169.254/latest/meta-data/" },
                                        "resourceType": "Document"
                                    }
                                })
                                .to_string()
                                .into(),
                            ))
                            .await
                            .unwrap();
                        write
                            .send(Message::Text(
                                json!({
                                    "id": id,
                                    "result": { "frameId": "f1", "errorText": "net::ERR_BLOCKED_BY_CLIENT" }
                                })
                                .to_string()
                                .into(),
                            ))
                            .await
                            .unwrap();
                    }
                    "Fetch.failRequest" | "Fetch.continueRequest" => {
                        let req_id = req
                            .pointer("/params/requestId")
                            .and_then(Value::as_str)
                            .unwrap_or("")
                            .to_string();
                        actions_clone
                            .lock()
                            .unwrap()
                            .push((method.to_string(), req_id));
                        write
                            .send(Message::Text(
                                json!({ "id": id, "result": {} }).to_string().into(),
                            ))
                            .await
                            .unwrap();
                    }
                    _ => {
                        write
                            .send(Message::Text(
                                json!({ "id": id, "result": {} }).to_string().into(),
                            ))
                            .await
                            .unwrap();
                    }
                }
            }
        });

        let client = CdpClient::connect(&ws_url, Duration::from_secs(5))
            .await
            .unwrap();
        client.enable_domains(false).await.unwrap();

        let nav_err = client
            .navigate("https://redirecting.example.com/")
            .await
            .unwrap_err();
        tokio::time::sleep(Duration::from_millis(50)).await;

        assert!(
            matches!(nav_err, ToolError::Containment(_))
                || nav_err.to_string().contains("ERR_BLOCKED_BY_CLIENT"),
            "expected Containment or ERR_BLOCKED_BY_CLIENT, got {nav_err:?}"
        );
        let actions = fetch_actions.lock().unwrap().clone();
        assert!(
            actions
                .iter()
                .any(|(m, id)| m == "Fetch.failRequest" && id == "req-imds"),
            "expected Fetch.failRequest for IMDS redirect, got {actions:?}"
        );
        server_task.abort();
    }

    #[tokio::test]
    async fn active_cdp_ports_are_blocked_regardless_of_allow_localhost_and_click_type_revalidate_url(
    ) {
        use crate::browser::safety::validate_intercepted_browser_request;
        use crate::ToolError;

        let cancel = CancellationToken::new();
        let cdp_port: u16 = 59_222;
        let other_port: u16 = 59_223;
        {
            let _guard = register_active_cdp_port(cdp_port);
            assert!(is_active_cdp_port(cdp_port));
            assert!(!is_active_cdp_port(other_port));

            for cdp_url in [
                format!("http://127.0.0.1:{cdp_port}/json/list"),
                format!("http://localhost:{cdp_port}/json/version"),
                format!("http://[::1]:{cdp_port}/devtools/page/1"),
            ] {
                let err = validate_browser_url(&cdp_url, true, &cancel)
                    .await
                    .expect_err(&format!("expected active CDP URL blocked: {cdp_url}"));
                assert!(matches!(err, ToolError::Containment(_)));

                let intercepted_err =
                    validate_intercepted_browser_request(&cdp_url, "Fetch", true, &cancel)
                        .await
                        .expect_err("expected intercepted CDP request blocked");
                assert!(matches!(intercepted_err, ToolError::Containment(_)));
            }

            // Other localhost ports remain permitted when allow_localhost == true.
            assert!(validate_browser_url(
                &format!("http://127.0.0.1:{other_port}/app"),
                true,
                &cancel
            )
            .await
            .is_ok());
        }
        assert!(!is_active_cdp_port(cdp_port));

        // Verify click_ref and type_ref re-validate meta.url after navigation.
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let ws_url = format!("ws://{addr}/devtools/page/reval");
        let cdp_port_guard = register_active_cdp_port(cdp_port);

        let server_task = tokio::spawn(async move {
            let (stream, _) = listener.accept().await.unwrap();
            let ws = tokio_tungstenite::accept_async(stream).await.unwrap();
            let (mut write, mut read) = ws.split();
            let mut current_url = "http://127.0.0.1:4173/start".to_string();

            while let Some(Ok(Message::Text(text))) = read.next().await {
                let req: Value = serde_json::from_str(&text).unwrap();
                let id = req.get("id").and_then(Value::as_u64).unwrap();
                let method = req.get("method").and_then(Value::as_str).unwrap_or("");
                let result = match method {
                    "Page.navigate" => {
                        current_url = req
                            .pointer("/params/url")
                            .and_then(Value::as_str)
                            .unwrap_or("about:blank")
                            .to_string();
                        let reply = json!({ "id": id, "result": { "frameId": "f1" } }).to_string();
                        write.send(Message::Text(reply.into())).await.unwrap();
                        let evt =
                            json!({ "method": "Page.loadEventFired", "params": {} }).to_string();
                        write.send(Message::Text(evt.into())).await.unwrap();
                        continue;
                    }
                    "Accessibility.getFullAXTree" => {
                        json!({
                            "nodes": [
                                {
                                    "nodeId": "1",
                                    "ignored": false,
                                    "role": { "value": "button" },
                                    "name": { "value": "Pivot" },
                                    "backendDOMNodeId": 10,
                                    "childIds": []
                                },
                                {
                                    "nodeId": "2",
                                    "ignored": false,
                                    "role": { "value": "textbox" },
                                    "name": { "value": "RedirectInput" },
                                    "backendDOMNodeId": 20,
                                    "childIds": []
                                }
                            ]
                        })
                    }
                    "DOM.getBoxModel" => {
                        json!({ "model": { "content": [10.0, 20.0, 110.0, 20.0, 110.0, 60.0, 10.0, 60.0] } })
                    }
                    "Input.dispatchMouseEvent" => {
                        if req.pointer("/params/type").and_then(Value::as_str)
                            == Some("mouseReleased")
                        {
                            // Clicking navigates to an active CDP port!
                            current_url = format!("http://127.0.0.1:{cdp_port}/json/list");
                        }
                        json!({})
                    }
                    "Input.insertText" => {
                        // Typing/submitting navigates to IMDS!
                        current_url = "http://169.254.169.254/latest/meta-data/".to_string();
                        json!({})
                    }
                    "Runtime.evaluate" => {
                        json!({ "result": { "value": { "url": current_url, "title": "Nav" } } })
                    }
                    "Browser.close" => {
                        let _ = write
                            .send(Message::Text(
                                json!({ "id": id, "result": {} }).to_string().into(),
                            ))
                            .await;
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
        client.enable_domains(true).await.unwrap();
        let manager = BrowserManager::default();
        manager
            .register_session_for_test("sess-reval", client, None)
            .await;

        manager.snapshot("sess-reval").await.unwrap();
        let click_err = manager.click_ref("sess-reval", "e1").await.unwrap_err();
        assert!(
            matches!(click_err, ToolError::Containment(_)),
            "expected click_ref post-nav containment block, got {click_err:?}"
        );

        manager.snapshot("sess-reval").await.unwrap();
        let type_err = manager
            .type_ref("sess-reval", "e2", "go", true, true)
            .await
            .unwrap_err();
        assert!(
            matches!(type_err, ToolError::Containment(_)),
            "expected type_ref post-nav containment block, got {type_err:?}"
        );

        drop(cdp_port_guard);
        let _ = manager.close_session("sess-reval").await;
        server_task.abort();
    }

    #[tokio::test]
    async fn browser_proxy_blocks_private_ips_imds_and_active_cdp_ports() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        use tokio::net::TcpStream;

        async fn send_proxy_request(proxy_port: u16, raw_req: &str) -> String {
            let mut sock = TcpStream::connect(("127.0.0.1", proxy_port))
                .await
                .expect("connect to local proxy");
            sock.write_all(raw_req.as_bytes()).await.unwrap();
            sock.flush().await.unwrap();
            let mut buf = Vec::new();
            let _ = tokio::time::timeout(Duration::from_secs(3), sock.read_to_end(&mut buf)).await;
            String::from_utf8_lossy(&buf).to_string()
        }

        // Start proxy with allow_localhost = false: must block 127.0.0.1, IMDS, and private IPs.
        let proxy_no_local = BrowserProxyHandle::start(false).await.unwrap();
        let p = proxy_no_local.port();

        let resp_local_http = send_proxy_request(
            p,
            "GET http://127.0.0.1:8080/secret HTTP/1.1\r\nHost: 127.0.0.1:8080\r\n\r\n",
        )
        .await;
        assert!(
            resp_local_http.starts_with("HTTP/1.1 403 Forbidden"),
            "expected 403 for 127.0.0.1 with allow_localhost=false, got: {resp_local_http}"
        );

        let resp_local_connect = send_proxy_request(
            p,
            "CONNECT 127.0.0.1:8443 HTTP/1.1\r\nHost: 127.0.0.1:8443\r\n\r\n",
        )
        .await;
        assert!(
            resp_local_connect.starts_with("HTTP/1.1 403 Forbidden"),
            "expected 403 for CONNECT 127.0.0.1 with allow_localhost=false, got: {resp_local_connect}"
        );

        let resp_imds_http = send_proxy_request(
            p,
            "GET http://169.254.169.254/latest/meta-data/ HTTP/1.1\r\nHost: 169.254.169.254\r\n\r\n",
        )
        .await;
        assert!(
            resp_imds_http.starts_with("HTTP/1.1 403 Forbidden"),
            "expected 403 for IMDS HTTP, got: {resp_imds_http}"
        );

        let resp_imds_connect = send_proxy_request(
            p,
            "CONNECT 169.254.169.254:443 HTTP/1.1\r\nHost: 169.254.169.254:443\r\n\r\n",
        )
        .await;
        assert!(
            resp_imds_connect.starts_with("HTTP/1.1 403 Forbidden"),
            "expected 403 for IMDS CONNECT, got: {resp_imds_connect}"
        );

        let resp_metadata_host = send_proxy_request(
            p,
            "GET http://metadata.google.internal/computeMetadata/v1/ HTTP/1.1\r\nHost: metadata.google.internal\r\n\r\n",
        )
        .await;
        assert!(
            resp_metadata_host.starts_with("HTTP/1.1 403 Forbidden"),
            "expected 403 for metadata.google.internal, got: {resp_metadata_host}"
        );

        // Even after enabling allow_localhost=true, active CDP ports and proxy self-port stay blocked.
        proxy_no_local.set_allow_localhost(true);
        let cdp_port: u16 = 59_444;
        let _cdp_guard = register_active_cdp_port(cdp_port);

        let resp_cdp_http = send_proxy_request(
            p,
            &format!("GET http://127.0.0.1:{cdp_port}/json/list HTTP/1.1\r\nHost: 127.0.0.1:{cdp_port}\r\n\r\n"),
        )
        .await;
        assert!(
            resp_cdp_http.starts_with("HTTP/1.1 403 Forbidden"),
            "expected 403 for active CDP port HTTP, got: {resp_cdp_http}"
        );

        let resp_cdp_connect = send_proxy_request(
            p,
            &format!("CONNECT localhost:{cdp_port} HTTP/1.1\r\nHost: localhost:{cdp_port}\r\n\r\n"),
        )
        .await;
        assert!(
            resp_cdp_connect.starts_with("HTTP/1.1 403 Forbidden"),
            "expected 403 for active CDP port CONNECT, got: {resp_cdp_connect}"
        );

        let resp_self = send_proxy_request(
            p,
            &format!("GET http://127.0.0.1:{p}/ HTTP/1.1\r\nHost: 127.0.0.1:{p}\r\n\r\n"),
        )
        .await;
        assert!(
            resp_self.starts_with("HTTP/1.1 403 Forbidden"),
            "expected 403 for proxy self-recursion, got: {resp_self}"
        );

        proxy_no_local.shutdown();
    }

    #[tokio::test]
    async fn browser_proxy_tunnels_allowed_loopback_via_pinned_ip_without_dns_rebinding() {
        use std::net::{IpAddr, Ipv4Addr, SocketAddr};
        use std::sync::atomic::{AtomicUsize, Ordering};
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        use tokio::net::TcpStream;

        // 1. Plain HTTP target server on loopback.
        let http_listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let http_port = http_listener.local_addr().unwrap().port();
        let http_server = tokio::spawn(async move {
            for _ in 0..4 {
                let Ok((mut sock, _)) = http_listener.accept().await else {
                    break;
                };
                tokio::spawn(async move {
                    let mut req = [0u8; 2048];
                    let n = sock.read(&mut req).await.unwrap_or(0);
                    let req_text = String::from_utf8_lossy(&req[..n]);
                    assert!(
                        req_text.starts_with("GET /pinned-ok HTTP/1.1"),
                        "unexpected upstream HTTP request: {req_text}"
                    );
                    let body = "pinned-http-response";
                    let resp = format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: text/plain\r\nContent-Length: {}\r\n\r\n{body}",
                        body.len()
                    );
                    let _ = sock.write_all(resp.as_bytes()).await;
                    let _ = sock.shutdown().await;
                });
            }
        });

        // 2. Raw TCP echo target server for HTTPS CONNECT tunnel test.
        let tunnel_listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let tunnel_port = tunnel_listener.local_addr().unwrap().port();
        let tunnel_server = tokio::spawn(async move {
            if let Ok((mut sock, _)) = tunnel_listener.accept().await {
                let mut buf = [0u8; 64];
                if let Ok(n) = sock.read(&mut buf).await {
                    let _ = sock.write_all(&buf[..n]).await;
                }
                let _ = sock.shutdown().await;
            }
        });

        // 3. Adversarial DNS resolver simulating TTL=0 DNS rebinding:
        //    - First lookup for "rebind.seri.invalid" returns 127.0.0.1 (allowed with allow_localhost=true).
        //    - Any second lookup for "rebind.seri.invalid" would rebind to 169.254.169.254 (IMDS)!
        //    - "always-imds.seri.invalid" returns 169.254.169.254 on call 1, then 127.0.0.1 on call 2
        //      (proving blocked results are NEVER cached).
        let rebind_calls = Arc::new(AtomicUsize::new(0));
        let imds_calls = Arc::new(AtomicUsize::new(0));
        let rebind_calls_c = Arc::clone(&rebind_calls);
        let imds_calls_c = Arc::clone(&imds_calls);

        let resolver: crate::browser::proxy::HostLookupFn = Arc::new(move |host, port| {
            let rebind_calls = Arc::clone(&rebind_calls_c);
            let imds_calls = Arc::clone(&imds_calls_c);
            Box::pin(async move {
                match host.as_str() {
                    "rebind.seri.invalid" => {
                        let n = rebind_calls.fetch_add(1, Ordering::SeqCst);
                        let ip = if n == 0 {
                            IpAddr::V4(Ipv4Addr::LOCALHOST)
                        } else {
                            IpAddr::V4(Ipv4Addr::new(169, 254, 169, 254))
                        };
                        Ok(vec![SocketAddr::new(ip, port)])
                    }
                    "tunnel.seri.invalid" => {
                        Ok(vec![SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), port)])
                    }
                    "always-imds.seri.invalid" => {
                        let n = imds_calls.fetch_add(1, Ordering::SeqCst);
                        let ip = if n == 0 {
                            IpAddr::V4(Ipv4Addr::new(169, 254, 169, 254))
                        } else {
                            IpAddr::V4(Ipv4Addr::LOCALHOST)
                        };
                        Ok(vec![SocketAddr::new(ip, port)])
                    }
                    _ => Err(std::io::Error::new(
                        std::io::ErrorKind::NotFound,
                        "unexpected DNS host",
                    )),
                }
            })
        });

        let proxy = BrowserProxyHandle::start_with_resolver(true, PINNED_DNS_CACHE_TTL, resolver)
            .await
            .unwrap();

        // Two plain HTTP requests to "rebind.seri.invalid":
        // Both must connect directly to the pinned 127.0.0.1 SocketAddr (never re-resolving to IMDS!).
        for _ in 0..2 {
            let mut sock = TcpStream::connect(("127.0.0.1", proxy.port()))
                .await
                .unwrap();
            let req = format!(
                "GET http://rebind.seri.invalid:{http_port}/pinned-ok HTTP/1.1\r\nHost: rebind.seri.invalid:{http_port}\r\nProxy-Connection: keep-alive\r\n\r\n"
            );
            sock.write_all(req.as_bytes()).await.unwrap();
            let mut resp = Vec::new();
            tokio::time::timeout(Duration::from_secs(3), sock.read_to_end(&mut resp))
                .await
                .unwrap()
                .unwrap();
            let resp_text = String::from_utf8_lossy(&resp);
            assert!(
                resp_text.starts_with("HTTP/1.1 200 OK")
                    && resp_text.contains("pinned-http-response"),
                "expected pinned HTTP response, got: {resp_text}"
            );
        }
        assert_eq!(
            rebind_calls.load(Ordering::SeqCst),
            1,
            "pinned IP cache must prevent second DNS lookup and rebinding"
        );

        // HTTPS CONNECT tunnel to "tunnel.seri.invalid" (non-existent in OS DNS, pinned to 127.0.0.1):
        {
            let mut sock = TcpStream::connect(("127.0.0.1", proxy.port()))
                .await
                .unwrap();
            let connect_req = format!(
                "CONNECT tunnel.seri.invalid:{tunnel_port} HTTP/1.1\r\nHost: tunnel.seri.invalid:{tunnel_port}\r\n\r\n"
            );
            sock.write_all(connect_req.as_bytes()).await.unwrap();
            let mut head = [0u8; 128];
            let n = tokio::time::timeout(Duration::from_secs(3), sock.read(&mut head))
                .await
                .unwrap()
                .unwrap();
            let head_text = String::from_utf8_lossy(&head[..n]);
            assert!(
                head_text.starts_with("HTTP/1.1 200 Connection Established"),
                "expected 200 Connection Established, got: {head_text}"
            );

            sock.write_all(b"hello-pinned-tunnel").await.unwrap();
            let mut echoed = [0u8; 64];
            let en = tokio::time::timeout(Duration::from_secs(3), sock.read(&mut echoed))
                .await
                .unwrap()
                .unwrap();
            assert_eq!(&echoed[..en], b"hello-pinned-tunnel");
        }

        // Blocked DNS result ("always-imds.seri.invalid" -> 169.254.169.254) must be rejected AND never cached.
        {
            let mut sock = TcpStream::connect(("127.0.0.1", proxy.port()))
                .await
                .unwrap();
            let req = format!(
                "GET http://always-imds.seri.invalid:{http_port}/pinned-ok HTTP/1.1\r\nHost: always-imds.seri.invalid:{http_port}\r\n\r\n"
            );
            sock.write_all(req.as_bytes()).await.unwrap();
            let mut resp = Vec::new();
            tokio::time::timeout(Duration::from_secs(3), sock.read_to_end(&mut resp))
                .await
                .unwrap()
                .unwrap();
            let resp_text = String::from_utf8_lossy(&resp);
            assert!(
                resp_text.starts_with("HTTP/1.1 403 Forbidden"),
                "expected 403 when DNS resolves to IMDS, got: {resp_text}"
            );
        }
        // Second call re-resolves (not cached) and now succeeds with 127.0.0.1.
        {
            let mut sock = TcpStream::connect(("127.0.0.1", proxy.port()))
                .await
                .unwrap();
            let req = format!(
                "GET http://always-imds.seri.invalid:{http_port}/pinned-ok HTTP/1.1\r\nHost: always-imds.seri.invalid:{http_port}\r\n\r\n"
            );
            sock.write_all(req.as_bytes()).await.unwrap();
            let mut resp = Vec::new();
            tokio::time::timeout(Duration::from_secs(3), sock.read_to_end(&mut resp))
                .await
                .unwrap()
                .unwrap();
            let resp_text = String::from_utf8_lossy(&resp);
            assert!(
                resp_text.starts_with("HTTP/1.1 200 OK"),
                "expected uncached retry to succeed, got: {resp_text}"
            );
        }
        assert_eq!(imds_calls.load(Ordering::SeqCst), 2);

        proxy.shutdown();
        http_server.abort();
        tunnel_server.abort();
    }

    #[test]
    fn detect_chromium_browser_bypasses_auto_detect_cache_when_custom_path_changes() {
        let dir = tempfile::tempdir().unwrap();
        let custom_a = dir.path().join("custom-chrome-a.exe");
        let custom_b = dir.path().join("custom-chrome-b.exe");
        std::fs::write(&custom_a, b"mock-a").unwrap();
        std::fs::write(&custom_b, b"mock-b").unwrap();

        crate::browser::detect::clear_browser_detect_cache();
        let _ = detect_chromium_browser(None);

        let found_a = detect_chromium_browser(Some(custom_a.to_string_lossy().as_ref()));
        assert_eq!(found_a, Some((BrowserKind::Custom, custom_a)));

        let found_b = detect_chromium_browser(Some(custom_b.to_string_lossy().as_ref()));
        assert_eq!(found_b, Some((BrowserKind::Custom, custom_b)));

        let missing = detect_chromium_browser(Some(
            dir.path()
                .join("does-not-exist.exe")
                .to_string_lossy()
                .as_ref(),
        ));
        assert_eq!(missing, None);
    }

    #[tokio::test]
    async fn cdp_screencast_streams_frames_acks_history_input_and_action_pulses() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let ws_url = format!("ws://{addr}/devtools/page/screencast");

        let recorded_methods: Arc<Mutex<Vec<String>>> = Arc::new(Mutex::new(Vec::new()));
        let recorded_clone = Arc::clone(&recorded_methods);
        let acked_sessions: Arc<Mutex<Vec<i64>>> = Arc::new(Mutex::new(Vec::new()));
        let acked_clone = Arc::clone(&acked_sessions);
        let sample_jpg_b64 =
            base64::engine::general_purpose::STANDARD.encode(b"\xff\xd8\xff\xe0mock-jpeg");
        let frame_jpg_b64 = sample_jpg_b64.clone();

        let server_task = tokio::spawn(async move {
            let (stream, _) = listener.accept().await.unwrap();
            let ws = tokio_tungstenite::accept_async(stream).await.unwrap();
            let (mut write, mut read) = ws.split();
            let mut current_idx: i64 = 1;
            let entries = vec![
                json!({ "id": 10, "url": "http://127.0.0.1:4173/step-1", "title": "Step 1" }),
                json!({ "id": 11, "url": "http://127.0.0.1:4173/step-2", "title": "Step 2" }),
                json!({ "id": 12, "url": "http://127.0.0.1:4173/step-3", "title": "Step 3" }),
            ];

            while let Some(Ok(Message::Text(text))) = read.next().await {
                let req: Value = serde_json::from_str(&text).unwrap();
                let id = req.get("id").and_then(Value::as_u64).unwrap();
                let method = req.get("method").and_then(Value::as_str).unwrap_or("");
                recorded_clone.lock().unwrap().push(method.to_string());

                let result = match method {
                    "Page.startScreencast" => {
                        write
                            .send(Message::Text(
                                json!({ "id": id, "result": {} }).to_string().into(),
                            ))
                            .await
                            .unwrap();
                        write
                            .send(Message::Text(
                                json!({
                                    "method": "Page.screencastFrame",
                                    "params": {
                                        "data": frame_jpg_b64,
                                        "sessionId": 42,
                                        "metadata": {
                                            "deviceWidth": 1280,
                                            "deviceHeight": 800,
                                            "pageScaleFactor": 1.0,
                                            "scrollOffsetX": 0,
                                            "scrollOffsetY": 120
                                        }
                                    }
                                })
                                .to_string()
                                .into(),
                            ))
                            .await
                            .unwrap();
                        continue;
                    }
                    "Page.screencastFrameAck" => {
                        if let Some(sid) = req.pointer("/params/sessionId").and_then(Value::as_i64)
                        {
                            acked_clone.lock().unwrap().push(sid);
                        }
                        json!({})
                    }
                    "Page.captureScreenshot" => json!({ "data": sample_jpg_b64 }),
                    "Page.getNavigationHistory" => {
                        json!({ "currentIndex": current_idx, "entries": entries })
                    }
                    "Page.navigateToHistoryEntry" => {
                        let target_id = req
                            .pointer("/params/entryId")
                            .and_then(Value::as_i64)
                            .unwrap_or(11);
                        current_idx = entries
                            .iter()
                            .position(|e| e.get("id").and_then(Value::as_i64) == Some(target_id))
                            .unwrap_or(1) as i64;
                        let nav_url = entries[current_idx as usize]["url"]
                            .as_str()
                            .unwrap_or("")
                            .to_string();
                        write
                            .send(Message::Text(
                                json!({ "id": id, "result": {} }).to_string().into(),
                            ))
                            .await
                            .unwrap();
                        write
                            .send(Message::Text(
                                json!({
                                    "method": "Page.frameNavigated",
                                    "params": { "frame": { "id": "main", "url": nav_url } }
                                })
                                .to_string()
                                .into(),
                            ))
                            .await
                            .unwrap();
                        write
                            .send(Message::Text(
                                json!({ "method": "Page.loadEventFired", "params": {} })
                                    .to_string()
                                    .into(),
                            ))
                            .await
                            .unwrap();
                        continue;
                    }
                    "Page.reload" => {
                        write
                            .send(Message::Text(
                                json!({ "id": id, "result": {} }).to_string().into(),
                            ))
                            .await
                            .unwrap();
                        write
                            .send(Message::Text(
                                json!({ "method": "Page.loadEventFired", "params": {} })
                                    .to_string()
                                    .into(),
                            ))
                            .await
                            .unwrap();
                        continue;
                    }
                    "Runtime.evaluate" => {
                        let expr = req
                            .pointer("/params/expression")
                            .and_then(Value::as_str)
                            .unwrap_or("");
                        if expr.contains("innerWidth") {
                            json!({ "result": { "value": { "w": 1280, "h": 800 } } })
                        } else {
                            let e = &entries[current_idx as usize];
                            json!({ "result": { "value": { "url": e["url"], "title": e["title"] } } })
                        }
                    }
                    "Accessibility.getFullAXTree" => json!({
                        "nodes": [{
                            "nodeId": "1",
                            "ignored": false,
                            "role": { "value": "button" },
                            "name": { "value": "Submit" },
                            "backendDOMNodeId": 99,
                            "childIds": []
                        }]
                    }),
                    "DOM.getBoxModel" => json!({
                        "model": { "content": [100.0, 200.0, 200.0, 200.0, 200.0, 240.0, 100.0, 240.0] }
                    }),
                    "Browser.close" => {
                        let _ = write
                            .send(Message::Text(
                                json!({ "id": id, "result": {} }).to_string().into(),
                            ))
                            .await;
                        break;
                    }
                    _ => json!({}),
                };
                write
                    .send(Message::Text(
                        json!({ "id": id, "result": result }).to_string().into(),
                    ))
                    .await
                    .unwrap();
            }
        });

        let client = CdpClient::connect(&ws_url, Duration::from_secs(5))
            .await
            .unwrap();
        client.enable_domains(true).await.unwrap();

        let actions: Arc<Mutex<Vec<BrowserActionEvent>>> = Arc::new(Mutex::new(Vec::new()));
        let actions_clone = Arc::clone(&actions);
        let nav_urls: Arc<Mutex<Vec<(String, String)>>> = Arc::new(Mutex::new(Vec::new()));
        let nav_urls_clone = Arc::clone(&nav_urls);

        let manager = BrowserManager::default();
        manager.set_on_action(Arc::new(move |evt| {
            actions_clone.lock().unwrap().push(evt);
        }));
        manager.set_on_url_changed(Arc::new(move |sid, url| {
            nav_urls_clone
                .lock()
                .unwrap()
                .push((sid.to_string(), url.to_string()));
        }));
        manager
            .register_session_for_test("sess-live", client, None)
            .await;

        let (viewport, mut rx, initial) = manager
            .start_screencast("sess-live", Some(1280), Some(800), Some(72))
            .await
            .unwrap();
        assert!(viewport.streaming);
        assert!(viewport.can_go_back);
        assert!(viewport.can_go_forward);
        assert_eq!(viewport.viewport_width, 1280);
        assert!(initial.is_some());

        let streamed = tokio::time::timeout(Duration::from_secs(2), rx.recv())
            .await
            .unwrap()
            .expect("expected live screencast frame");
        assert_eq!(streamed.device_width, 1280);
        assert_eq!(streamed.scroll_offset_y, 120.0);

        tokio::time::sleep(Duration::from_millis(50)).await;
        assert!(acked_sessions.lock().unwrap().contains(&42));

        // Navigate back via history
        let (back_state, _) = manager
            .navigate_history("sess-live", BrowserNavDirection::Back)
            .await
            .unwrap();
        assert_eq!(back_state.url, "http://127.0.0.1:4173/step-1");
        assert!(!back_state.can_go_back);
        assert!(back_state.can_go_forward);

        // User URL navigation enforces SSRF containment
        let cancel = CancellationToken::new();
        let ssrf_err = manager
            .navigate_user_url(
                "sess-live",
                "http://169.254.169.254/latest/meta-data/",
                &cancel,
            )
            .await
            .unwrap_err();
        assert!(matches!(ssrf_err, crate::ToolError::Containment(_)));

        // Interactive input events dispatch cleanly and reject NaN coordinates
        manager
            .dispatch_input(
                "sess-live",
                &BrowserInputEvent::MouseDown {
                    x: 150.0,
                    y: 220.0,
                    button: "left".to_string(),
                    click_count: 1,
                },
            )
            .await
            .unwrap();
        manager
            .dispatch_input(
                "sess-live",
                &BrowserInputEvent::Wheel {
                    x: 150.0,
                    y: 220.0,
                    delta_x: 0.0,
                    delta_y: 240.0,
                },
            )
            .await
            .unwrap();
        manager
            .dispatch_input(
                "sess-live",
                &BrowserInputEvent::InsertText {
                    text: "hello".to_string(),
                },
            )
            .await
            .unwrap();
        assert!(manager
            .dispatch_input(
                "sess-live",
                &BrowserInputEvent::MouseMove {
                    x: f64::NAN,
                    y: 10.0,
                    buttons: 0,
                },
            )
            .await
            .is_err());

        let (resized, _) = manager
            .resize_viewport("sess-live", 1024, 900, Some(68))
            .await
            .unwrap();
        assert!(resized.streaming);

        // Agent click emits (x, y) action pulse
        manager.snapshot("sess-live").await.unwrap();
        manager.click_ref("sess-live", "e1").await.unwrap();
        let captured_actions = actions.lock().unwrap().clone();
        let click_evt = captured_actions
            .iter()
            .find(|e| e.kind == "click")
            .expect("expected click action pulse");
        assert_eq!(click_evt.x, Some(150.0));
        assert_eq!(click_evt.y, Some(220.0));
        assert_eq!(click_evt.label.as_deref(), Some("e1"));

        manager.stop_screencast("sess-live").await;
        let _ = manager.close_session("sess-live").await;
        let _ = tokio::time::timeout(Duration::from_secs(2), server_task).await;

        let methods = recorded_methods.lock().unwrap();
        assert!(methods.contains(&"Page.startScreencast".to_string()));
        assert!(methods.contains(&"Page.screencastFrameAck".to_string()));
        assert!(methods.contains(&"Page.stopScreencast".to_string()));
        assert!(methods.contains(&"Page.getNavigationHistory".to_string()));
        assert!(methods.contains(&"Page.navigateToHistoryEntry".to_string()));
        assert!(methods.contains(&"Input.dispatchMouseEvent".to_string()));
        assert!(methods.contains(&"Input.insertText".to_string()));
        assert!(!nav_urls.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn visible_window_screencast_clears_device_metrics_and_respects_maximized_state() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let ws_url = format!("ws://{addr}/devtools/page/visible");

        let recorded_methods: Arc<Mutex<Vec<String>>> = Arc::new(Mutex::new(Vec::new()));
        let recorded_clone = Arc::clone(&recorded_methods);
        let window_state: Arc<Mutex<String>> = Arc::new(Mutex::new("normal".to_string()));
        let state_clone = Arc::clone(&window_state);
        let sample_jpeg_b64 = base64::engine::general_purpose::STANDARD.encode(b"\xff\xd8\xff\xd9");

        let server_task = tokio::spawn(async move {
            let (stream, _) = listener.accept().await.unwrap();
            let ws = tokio_tungstenite::accept_async(stream).await.unwrap();
            let (mut write, mut read) = ws.split();

            while let Some(Ok(Message::Text(text))) = read.next().await {
                let req: Value = serde_json::from_str(&text).unwrap();
                let id = req.get("id").and_then(Value::as_u64).unwrap();
                let method = req.get("method").and_then(Value::as_str).unwrap_or("");
                recorded_clone.lock().unwrap().push(method.to_string());

                let result = match method {
                    "Browser.getWindowForTarget" => {
                        let st = state_clone.lock().unwrap().clone();
                        json!({
                            "windowId": 42,
                            "bounds": {
                                "width": 800,
                                "height": 700,
                                "windowState": st
                            }
                        })
                    }
                    "Runtime.evaluate" => {
                        let expr = req
                            .pointer("/params/expression")
                            .and_then(Value::as_str)
                            .unwrap_or("");
                        if expr.contains("outerWidth") {
                            json!({
                                "result": {
                                    "value": {
                                        "innerW": 784,
                                        "innerH": 604,
                                        "outerW": 800,
                                        "outerH": 700,
                                        "availW": 1920,
                                        "availH": 1040
                                    }
                                }
                            })
                        } else {
                            json!({ "result": { "value": { "w": 1100, "h": 900 } } })
                        }
                    }
                    "Page.captureScreenshot" => json!({ "data": sample_jpeg_b64 }),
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
        client.enable_domains(true).await.unwrap();

        // Visible window mode: emulate_viewport = false
        let (_rx, _) = client.start_screencast(1080, 880, 72, false).await.unwrap();
        let _ = client.resize_viewport(1100, 900, 68, false).await.unwrap();
        let _ = client.refresh_screencast_after_navigation().await;

        let normal_bounds_calls = recorded_methods
            .lock()
            .unwrap()
            .iter()
            .filter(|m| m.as_str() == "Browser.setWindowBounds")
            .count();
        assert!(
            normal_bounds_calls >= 1,
            "expected native window resize while windowState is normal"
        );

        // Explicit split-pane resize restores a maximized window to normal and resizes it.
        *window_state.lock().unwrap() = "maximized".to_string();
        let _ = client.resize_viewport(860, 900, 68, false).await.unwrap();
        let after_max_resize_calls = recorded_methods
            .lock()
            .unwrap()
            .iter()
            .filter(|m| m.as_str() == "Browser.setWindowBounds")
            .count();
        assert_eq!(
            after_max_resize_calls,
            normal_bounds_calls + 2,
            "explicit split-pane resize should restore maximized window then apply target bounds"
        );

        // Minimized windows are never disturbed.
        *window_state.lock().unwrap() = "minimized".to_string();
        let _ = client.resize_viewport(760, 900, 68, false).await.unwrap();
        let after_min_bounds_calls = recorded_methods
            .lock()
            .unwrap()
            .iter()
            .filter(|m| m.as_str() == "Browser.setWindowBounds")
            .count();
        assert_eq!(
            after_min_bounds_calls, after_max_resize_calls,
            "minimized visible window must not be resized"
        );

        client.stop_screencast().await;
        client.close_browser().await;
        let _ = tokio::time::timeout(Duration::from_secs(2), server_task).await;

        let methods = recorded_methods.lock().unwrap();
        assert!(
            !methods.contains(&"Emulation.setDeviceMetricsOverride".to_string()),
            "visible window mode must never lock Emulation.setDeviceMetricsOverride: {methods:?}"
        );
        assert!(
            methods.contains(&"Emulation.clearDeviceMetricsOverride".to_string()),
            "expected Emulation.clearDeviceMetricsOverride in visible mode"
        );
    }

    #[test]
    fn ax_snapshot_strips_pua_icons_deduplicates_ancestor_text_and_collapses_closed_selects() {
        let mut nodes = vec![
            json!({
                "nodeId": "root",
                "ignored": false,
                "role": { "value": "RootWebArea" },
                "name": { "value": "Flights" },
                "childIds": ["icon_only", "link1", "closed_sel", "open_sel"]
            }),
            json!({
                "nodeId": "icon_only",
                "ignored": false,
                "role": { "value": "StaticText" },
                "name": { "value": "\u{F113}" },
                "childIds": []
            }),
            json!({
                "nodeId": "link1",
                "ignored": false,
                "role": { "value": "link" },
                "name": { "value": "\u{F095} Ventas 0810-220-1031" },
                "backendDOMNodeId": 10,
                "childIds": ["link1_t1", "link1_t2", "link1_comma"]
            }),
            json!({
                "nodeId": "link1_t1",
                "ignored": false,
                "role": { "value": "StaticText" },
                "name": { "value": "Ventas" },
                "childIds": []
            }),
            json!({
                "nodeId": "link1_t2",
                "ignored": false,
                "role": { "value": "StaticText" },
                "name": { "value": "0810-220-1031" },
                "childIds": []
            }),
            json!({
                "nodeId": "link1_comma",
                "ignored": false,
                "role": { "value": "StaticText" },
                "name": { "value": "," },
                "childIds": []
            }),
            json!({
                "nodeId": "closed_sel",
                "ignored": false,
                "role": { "value": "combobox" },
                "name": { "value": "Country" },
                "backendDOMNodeId": 20,
                "childIds": ["c1", "c2", "c3", "c4", "c5", "c6", "c7", "c8", "c9"]
            }),
            json!({
                "nodeId": "open_sel",
                "ignored": false,
                "role": { "value": "combobox" },
                "name": { "value": "Airport" },
                "properties": [{ "name": "expanded", "value": { "value": true } }],
                "backendDOMNodeId": 30,
                "childIds": ["o1", "o2", "o3", "o4", "o5", "o6", "o7"]
            }),
        ];
        for i in 1..=9 {
            let mut props = Vec::new();
            if i == 9 {
                props.push(json!({ "name": "selected", "value": { "value": true } }));
            }
            nodes.push(json!({
                "nodeId": format!("c{i}"),
                "ignored": false,
                "role": { "value": "option" },
                "name": { "value": format!("Country {i}") },
                "properties": props,
                "backendDOMNodeId": 100 + i,
                "childIds": []
            }));
        }
        for i in 1..=7 {
            nodes.push(json!({
                "nodeId": format!("o{i}"),
                "ignored": false,
                "role": { "value": "option" },
                "name": { "value": format!("Tokyo Option {i}") },
                "backendDOMNodeId": 200 + i,
                "childIds": []
            }));
        }

        let (tree, _refs, _count, truncated) = build_ax_snapshot(&nodes, 4_000);
        assert!(!truncated);
        assert!(!tree.contains('\u{F113}'), "PUA icon leaked: {tree}");
        assert!(!tree.contains('\u{F095}'), "PUA icon leaked: {tree}");
        assert!(
            tree.contains("[e1] link \"Ventas 0810-220-1031\""),
            "{tree}"
        );
        assert!(!tree.contains("StaticText \"Ventas\""), "{tree}");
        assert!(!tree.contains("StaticText \"0810-220-1031\""), "{tree}");
        assert!(tree.contains("Country 9"), "selected option kept: {tree}");
        assert!(
            tree.contains("(+2 more options; use browser_select on [e2])"),
            "closed combobox should collapse non-selected options: {tree}"
        );
        assert!(
            tree.contains("Tokyo Option 7"),
            "expanded combobox must keep all options: {tree}"
        );
    }

    #[tokio::test]
    async fn sub_iframe_dns_failure_does_not_abort_valid_top_level_navigation_and_wait_rejects_impossible_args(
    ) {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let ws_url = format!("ws://{addr}/devtools/page/subframe-test");
        let failed_ids: Arc<Mutex<Vec<String>>> = Arc::new(Mutex::new(Vec::new()));
        let failed_ids_c = Arc::clone(&failed_ids);

        let server_task = tokio::spawn(async move {
            let (stream, _) = listener.accept().await.unwrap();
            let ws = tokio_tungstenite::accept_async(stream).await.unwrap();
            let (mut write, mut read) = ws.split();

            while let Some(Ok(Message::Text(text))) = read.next().await {
                let req: Value = serde_json::from_str(&text).unwrap();
                let id = req.get("id").and_then(Value::as_u64).unwrap();
                let method = req.get("method").and_then(Value::as_str).unwrap_or("");
                match method {
                    "Page.getFrameTree" => {
                        write
                            .send(Message::Text(
                                json!({ "id": id, "result": { "frameTree": { "frame": { "id": "main-frame-1" } } } })
                                    .to_string()
                                    .into(),
                            ))
                            .await
                            .unwrap();
                    }
                    "Page.navigate" => {
                        write
                            .send(Message::Text(
                                json!({ "id": id, "result": { "frameId": "main-frame-1" } })
                                    .to_string()
                                    .into(),
                            ))
                            .await
                            .unwrap();
                        // Hidden sub-iframe probes an unresolvable host like __bridge_loaded__.
                        write
                            .send(Message::Text(
                                json!({
                                    "method": "Fetch.requestPaused",
                                    "params": {
                                        "requestId": "req-subframe-bridge",
                                        "frameId": "sub-iframe-99",
                                        "request": { "url": "https://__bridge_loaded__/" },
                                        "resourceType": "Document"
                                    }
                                })
                                .to_string()
                                .into(),
                            ))
                            .await
                            .unwrap();
                        tokio::time::sleep(Duration::from_millis(60)).await;
                        write
                            .send(Message::Text(
                                json!({ "method": "Page.loadEventFired", "params": {} })
                                    .to_string()
                                    .into(),
                            ))
                            .await
                            .unwrap();
                    }
                    "Fetch.failRequest" => {
                        if let Some(rid) = req.pointer("/params/requestId").and_then(Value::as_str)
                        {
                            failed_ids_c.lock().unwrap().push(rid.to_string());
                        }
                        write
                            .send(Message::Text(
                                json!({ "id": id, "result": {} }).to_string().into(),
                            ))
                            .await
                            .unwrap();
                    }
                    "Runtime.evaluate" => {
                        let expr = req
                            .pointer("/params/expression")
                            .and_then(Value::as_str)
                            .unwrap_or("");
                        let val = if expr.contains("innerText") {
                            json!("Airline fallback visible text")
                        } else {
                            json!({ "url": "http://127.0.0.1:4173/airline", "title": "Airline Home" })
                        };
                        write
                            .send(Message::Text(
                                json!({ "id": id, "result": { "result": { "value": val } } })
                                    .to_string()
                                    .into(),
                            ))
                            .await
                            .unwrap();
                    }
                    "Accessibility.getFullAXTree" => {
                        write
                            .send(Message::Text(
                                json!({ "id": id, "result": { "nodes": [] } })
                                    .to_string()
                                    .into(),
                            ))
                            .await
                            .unwrap();
                    }
                    _ => {
                        write
                            .send(Message::Text(
                                json!({ "id": id, "result": {} }).to_string().into(),
                            ))
                            .await
                            .unwrap();
                    }
                }
            }
        });

        let client = CdpClient::connect(&ws_url, Duration::from_secs(5))
            .await
            .unwrap();
        client.enable_domains(true).await.unwrap();

        let page = client
            .navigate("http://127.0.0.1:4173/airline")
            .await
            .expect("sub-iframe DNS failure must not abort valid main-frame navigation");
        assert_eq!(page.title, "Airline Home");

        let deadline = tokio::time::Instant::now() + Duration::from_secs(5);
        while !failed_ids
            .lock()
            .unwrap()
            .contains(&"req-subframe-bridge".to_string())
        {
            assert!(
                tokio::time::Instant::now() < deadline,
                "sub-iframe request must still fail closed via Fetch.failRequest"
            );
            tokio::time::sleep(Duration::from_millis(50)).await;
        }

        // Identical text and text_gone fails fast with InvalidInput.
        let wait_err = client
            .wait_for(
                Some("Loading"),
                Some("loading"),
                None,
                5_000,
                &CancellationToken::new(),
            )
            .await
            .unwrap_err();
        assert!(
            matches!(wait_err, crate::ToolError::InvalidInput(_)),
            "expected InvalidInput for contradictory wait_for args, got {wait_err:?}"
        );

        // Empty AXTree falls back cleanly to visible body text.
        let manager = BrowserManager::default();
        manager
            .register_session_for_test("sess-fallback", client, None)
            .await;
        let snap = manager.snapshot("sess-fallback").await.unwrap();
        assert!(
            snap.tree_text.contains("Airline fallback visible text"),
            "expected visible text fallback when AXTree is empty: {}",
            snap.tree_text
        );
        server_task.abort();
    }
}
