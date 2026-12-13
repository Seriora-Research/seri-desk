//! Native Language Server Protocol (LSP 3.17) client and lazy per-workspace manager.

pub mod client;
pub mod manager;
pub mod types;

pub use client::{read_lsp_frame, LspClient, DEFAULT_LSP_REQUEST_TIMEOUT};
pub use manager::{resolve_binary_for_language, LspManager};
pub use types::{
    file_uri_to_path, format_diagnostics_block, normalize_uri_key, path_to_file_uri, LspConfig,
    LspDiagnostic, LspLanguage, LspLocation, LspServerStatusView, LspSeverity, LspStatusOverview,
    DEFAULT_POST_EDIT_DIAGNOSTIC_WAIT_MS, MAX_DIAGNOSTICS_PER_FILE,
};

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use serde_json::{json, Value};
    use tempfile::tempdir;
    use tokio::io::{AsyncWriteExt, BufReader};
    use tokio_util::sync::CancellationToken;

    use super::*;

    async fn write_frame<W: AsyncWriteExt + Unpin>(writer: &mut W, payload: &Value) {
        let body = serde_json::to_string(payload).expect("serialize lsp json");
        let header = format!("Content-Length: {}\r\n\r\n", body.len());
        writer.write_all(header.as_bytes()).await.expect("header");
        writer.write_all(body.as_bytes()).await.expect("body");
        writer.flush().await.expect("flush");
    }

    #[tokio::test]
    async fn lsp_client_handles_framing_diagnostics_definition_references_hover_and_server_requests(
    ) {
        let dir = tempdir().unwrap();
        let file_path = dir.path().join("lib.rs");
        std::fs::write(&file_path, "pub fn add(a: i32, b: i32) -> i32 { a + b }\n").unwrap();
        let file_uri = path_to_file_uri(&file_path).unwrap();

        let (client_read, mut server_write) = tokio::io::duplex(64 * 1024);
        let (server_read, client_write) = tokio::io::duplex(64 * 1024);

        let client = LspClient::from_io(
            client_read,
            client_write,
            dir.path().to_path_buf(),
            LspLanguage::Rust,
            "rust-analyzer-mock",
        );

        let uri_for_server = file_uri.clone();
        let server = tokio::spawn(async move {
            let mut reader = BufReader::new(server_read);
            let mut saw_cfg_reply = false;
            let mut saw_hover = false;

            while let Ok(Some(msg)) = read_lsp_frame(&mut reader).await {
                if msg.get("method").is_none() && msg.get("id") == Some(&json!(9001)) {
                    assert_eq!(msg["result"], json!([null]));
                    saw_cfg_reply = true;
                    if saw_hover {
                        break;
                    }
                    continue;
                }

                let method = msg.get("method").and_then(Value::as_str).unwrap_or("");
                let id = msg.get("id").cloned();
                match method {
                    "initialize" => {
                        assert_eq!(msg["params"]["clientInfo"]["name"], "seri-desk");
                        write_frame(
                            &mut server_write,
                            &json!({
                                "jsonrpc": "2.0",
                                "id": id,
                                "result": { "capabilities": { "hoverProvider": true } }
                            }),
                        )
                        .await;
                    }
                    "initialized" => {
                        write_frame(
                            &mut server_write,
                            &json!({
                                "jsonrpc": "2.0",
                                "id": 9001,
                                "method": "workspace/configuration",
                                "params": { "items": [{ "section": "rust-analyzer" }] }
                            }),
                        )
                        .await;
                    }
                    "textDocument/didOpen" => {
                        assert_eq!(msg["params"]["textDocument"]["languageId"], "rust");
                        write_frame(
                            &mut server_write,
                            &json!({
                                "jsonrpc": "2.0",
                                "method": "textDocument/publishDiagnostics",
                                "params": {
                                    "uri": uri_for_server,
                                    "diagnostics": [
                                        {
                                            "range": {
                                                "start": { "line": 0, "character": 7 },
                                                "end": { "line": 0, "character": 10 }
                                            },
                                            "severity": 2,
                                            "code": "dead_code",
                                            "message": "function `add` is never used"
                                        },
                                        {
                                            "range": {
                                                "start": { "line": 0, "character": 38 },
                                                "end": { "line": 0, "character": 43 }
                                            },
                                            "severity": 1,
                                            "code": "E0308",
                                            "message": "mismatched types"
                                        }
                                    ]
                                }
                            }),
                        )
                        .await;
                    }
                    "textDocument/definition" => {
                        assert_eq!(msg["params"]["position"]["line"], 0);
                        assert_eq!(msg["params"]["position"]["character"], 7);
                        write_frame(
                            &mut server_write,
                            &json!({
                                "jsonrpc": "2.0",
                                "id": id,
                                "result": [{
                                    "targetUri": uri_for_server,
                                    "targetRange": {
                                        "start": { "line": 0, "character": 0 },
                                        "end": { "line": 0, "character": 45 }
                                    },
                                    "targetSelectionRange": {
                                        "start": { "line": 0, "character": 7 },
                                        "end": { "line": 0, "character": 10 }
                                    }
                                }]
                            }),
                        )
                        .await;
                    }
                    "textDocument/references" => {
                        write_frame(
                            &mut server_write,
                            &json!({
                                "jsonrpc": "2.0",
                                "id": id,
                                "result": [{
                                    "uri": uri_for_server,
                                    "range": {
                                        "start": { "line": 0, "character": 7 },
                                        "end": { "line": 0, "character": 10 }
                                    }
                                }]
                            }),
                        )
                        .await;
                    }
                    "textDocument/hover" => {
                        write_frame(
                            &mut server_write,
                            &json!({
                                "jsonrpc": "2.0",
                                "id": id,
                                "result": {
                                    "contents": {
                                        "kind": "markdown",
                                        "value": "```rust\npub fn add(a: i32, b: i32) -> i32\n```"
                                    }
                                }
                            }),
                        )
                        .await;
                        saw_hover = true;
                        if saw_cfg_reply {
                            break;
                        }
                    }
                    _ => {}
                }
            }
            assert!(saw_cfg_reply, "expected workspace/configuration reply");
            assert!(saw_hover, "expected hover request");
        });

        client.initialize(Duration::from_secs(5)).await.unwrap();
        let diags = client
            .sync_and_wait_diagnostics(
                &file_path,
                "pub fn add(a: i32, b: i32) -> i32 { a + b }\n",
                Duration::from_secs(3),
                &CancellationToken::new(),
            )
            .await
            .unwrap();
        assert_eq!(diags.len(), 2);
        // Errors must sort before warnings.
        assert_eq!(diags[0].severity, LspSeverity::Error);
        assert_eq!(diags[0].code.as_deref(), Some("E0308"));
        assert_eq!(diags[0].line, 1);
        assert_eq!(diags[0].character, 39);
        assert_eq!(diags[1].severity, LspSeverity::Warning);

        let block = format_diagnostics_block(
            "lib.rs",
            client.server_name(),
            &diags,
            MAX_DIAGNOSTICS_PER_FILE,
        )
        .expect("formatted diagnostics block");
        assert!(block.contains("<lsp_diagnostics file=\"lib.rs\" server=\"rust-analyzer-mock\">"));
        assert!(block.contains("[error] line 1:39 (E0308): mismatched types"));

        let defs = client
            .definition(&file_path, 1, 8, Duration::from_secs(5))
            .await
            .unwrap();
        assert_eq!(defs.len(), 1);
        assert_eq!(defs[0].line, 1);
        assert_eq!(defs[0].character, 8);

        let refs = client
            .references(&file_path, 1, 8, true, Duration::from_secs(5))
            .await
            .unwrap();
        assert_eq!(refs.len(), 1);

        let hover = client
            .hover(&file_path, 1, 8, Duration::from_secs(5))
            .await
            .unwrap();
        assert!(hover.unwrap().contains("pub fn add"));

        server.await.unwrap();
        client.shutdown();
    }

    #[tokio::test]
    async fn lsp_manager_stays_lazy_with_zero_boot_processes_and_respects_disabled_config() {
        let dir = tempdir().unwrap();
        let file_path = dir.path().join("sample.ts");
        std::fs::write(&file_path, "export const x: number = 1;\n").unwrap();

        let manager = LspManager::new(LspConfig {
            enabled: false,
            auto_diagnostics: true,
            binary_overrides: Default::default(),
        });
        assert_eq!(manager.active_server_count().await, 0);

        let post = manager
            .post_edit_diagnostics(
                dir.path(),
                &file_path,
                Some(Duration::from_millis(50)),
                &CancellationToken::new(),
            )
            .await;
        assert!(post.is_none());
        assert_eq!(manager.active_server_count().await, 0);

        let err = manager
            .diagnostics_for_file(
                dir.path(),
                &file_path,
                Duration::from_millis(50),
                &CancellationToken::new(),
            )
            .await
            .unwrap_err();
        assert!(err.to_string().contains("disabled"));
    }

    #[test]
    fn path_uri_roundtrip_and_language_mapping_work_cross_platform() {
        let dir = tempdir().unwrap();
        let rs = dir.path().join("main.rs");
        let tsx = dir.path().join("App.tsx");
        let py = dir.path().join("script.py");
        let go = dir.path().join("main.go");
        let cpp = dir.path().join("engine.cpp");
        let txt = dir.path().join("notes.txt");

        assert_eq!(LspLanguage::from_path(&rs), Some(LspLanguage::Rust));
        assert_eq!(LspLanguage::from_path(&tsx), Some(LspLanguage::TypeScript));
        assert_eq!(
            LspLanguage::TypeScript.lsp_language_id(&tsx),
            "typescriptreact"
        );
        assert_eq!(LspLanguage::from_path(&py), Some(LspLanguage::Python));
        assert_eq!(LspLanguage::from_path(&go), Some(LspLanguage::Go));
        assert_eq!(LspLanguage::from_path(&cpp), Some(LspLanguage::Cpp));
        assert_eq!(LspLanguage::from_path(&txt), None);

        let uri = path_to_file_uri(&rs).unwrap();
        assert!(uri.starts_with("file:///"));
        let roundtripped = file_uri_to_path(&uri).expect("roundtrip path");
        assert_eq!(
            roundtripped.file_name().and_then(|n| n.to_str()),
            Some("main.rs")
        );
    }
}
