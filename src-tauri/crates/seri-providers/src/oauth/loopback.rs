use std::net::{Ipv4Addr, SocketAddr};
use std::time::Duration;

use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio_util::sync::CancellationToken;
use url::Url;

use crate::error::ProviderError;
use crate::oauth::constant_time_eq;

pub const DEFAULT_LOOPBACK_TIMEOUT: Duration = Duration::from_secs(5 * 60);
const CONNECTION_READ_TIMEOUT: Duration = Duration::from_secs(5);
const MAX_REQUEST_HEAD_BYTES: usize = 8 * 1024;

#[derive(Debug, Clone)]
pub struct LoopbackServerConfig {
    pub preferred_ports: Vec<u16>,
    pub callback_path: String,
    pub redirect_host: String,
    pub fallback_ephemeral: bool,
}

impl Default for LoopbackServerConfig {
    fn default() -> Self {
        Self {
            preferred_ports: vec![1455, 1457],
            callback_path: "/auth/callback".to_string(),
            redirect_host: "localhost".to_string(),
            fallback_ephemeral: true,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LoopbackCallbackOutcome {
    Code {
        code: String,
        state: Option<String>,
        iss: Option<String>,
    },
    Denied {
        error: String,
        description: Option<String>,
    },
    Timeout,
    Cancelled,
}

pub struct LoopbackServer {
    listener: TcpListener,
    port: u16,
    callback_path: String,
    redirect_uri: String,
}

impl LoopbackServer {
    pub async fn bind(config: LoopbackServerConfig) -> Result<Self, ProviderError> {
        let redirect_host = validate_loopback_host(&config.redirect_host)?;
        let callback_path = normalize_callback_path(&config.callback_path)?;

        let mut listener = None;
        for &port in &config.preferred_ports {
            let addr = SocketAddr::from((Ipv4Addr::LOCALHOST, port));
            if let Ok(bound) = TcpListener::bind(addr).await {
                listener = Some(bound);
                break;
            }
        }

        if listener.is_none() && config.fallback_ephemeral {
            let addr = SocketAddr::from((Ipv4Addr::LOCALHOST, 0));
            listener = Some(TcpListener::bind(addr).await.map_err(|err| {
                ProviderError::Http(format!(
                    "failed to bind ephemeral loopback OAuth listener on 127.0.0.1: {err}"
                ))
            })?);
        }

        let listener = listener.ok_or_else(|| {
            ProviderError::Http(format!(
                "failed to bind loopback OAuth listener on 127.0.0.1 ports {:?}",
                config.preferred_ports
            ))
        })?;

        let local_addr = listener.local_addr().map_err(|err| {
            ProviderError::Http(format!("failed to read loopback listener address: {err}"))
        })?;
        let port = local_addr.port();
        let redirect_uri = format!("http://{redirect_host}:{port}{callback_path}");

        Ok(Self {
            listener,
            port,
            callback_path,
            redirect_uri,
        })
    }

    pub fn port(&self) -> u16 {
        self.port
    }

    pub fn local_addr(&self) -> Result<SocketAddr, ProviderError> {
        self.listener.local_addr().map_err(|err| {
            ProviderError::Http(format!("failed to read loopback listener address: {err}"))
        })
    }

    pub fn redirect_uri(&self) -> &str {
        &self.redirect_uri
    }

    pub async fn wait_for_callback(
        self,
        expected_state: &str,
        timeout: Duration,
        cancel: CancellationToken,
    ) -> Result<LoopbackCallbackOutcome, ProviderError> {
        if expected_state.is_empty() {
            return Err(ProviderError::Protocol(
                "OAuth loopback expected_state must not be empty".to_string(),
            ));
        }
        if cancel.is_cancelled() {
            return Ok(LoopbackCallbackOutcome::Cancelled);
        }

        let deadline = tokio::time::sleep(timeout);
        tokio::pin!(deadline);

        loop {
            tokio::select! {
                biased;
                () = cancel.cancelled() => {
                    return Ok(LoopbackCallbackOutcome::Cancelled);
                }
                () = &mut deadline => {
                    return Ok(LoopbackCallbackOutcome::Timeout);
                }
                accept_result = self.listener.accept() => {
                    let (stream, _) = match accept_result {
                        Ok(pair) => pair,
                        Err(err) => {
                            return Err(ProviderError::Http(format!(
                                "loopback OAuth listener accept failed: {err}"
                            )));
                        }
                    };
                    if let Some(outcome) = handle_connection(
                        stream,
                        &self.callback_path,
                        expected_state,
                    )
                    .await
                    {
                        return Ok(outcome);
                    }
                }
            }
        }
    }
}

fn validate_loopback_host(host: &str) -> Result<&str, ProviderError> {
    let trimmed = host.trim();
    match trimmed {
        "127.0.0.1" | "localhost" => Ok(trimmed),
        _ => Err(ProviderError::Protocol(format!(
            "RFC 8252 loopback redirect host must be '127.0.0.1' or 'localhost', got '{host}'"
        ))),
    }
}

fn normalize_callback_path(path: &str) -> Result<String, ProviderError> {
    let trimmed = path.trim();
    if trimmed.is_empty() || !trimmed.starts_with('/') {
        return Err(ProviderError::Protocol(format!(
            "OAuth callback path must start with '/', got '{path}'"
        )));
    }
    Ok(trimmed.to_string())
}

async fn handle_connection(
    mut stream: TcpStream,
    callback_path: &str,
    expected_state: &str,
) -> Option<LoopbackCallbackOutcome> {
    let raw_request = read_http_head(&mut stream).await?;
    let request_line = raw_request.lines().next()?;
    let mut parts = request_line.split_whitespace();
    let method = parts.next()?;
    let target = parts.next()?;

    if method != "GET" {
        let _ = write_http_response(
            &mut stream,
            "404 Not Found",
            "text/plain; charset=utf-8",
            "Not found",
        )
        .await;
        return None;
    }

    let parsed = match Url::parse(&format!("http://127.0.0.1{target}")) {
        Ok(url) => url,
        Err(_) => {
            let _ = write_http_response(
                &mut stream,
                "400 Bad Request",
                "text/plain; charset=utf-8",
                "Malformed request target.",
            )
            .await;
            return None;
        }
    };

    if parsed.path() != callback_path {
        let _ = write_http_response(
            &mut stream,
            "404 Not Found",
            "text/plain; charset=utf-8",
            "Not found",
        )
        .await;
        return None;
    }

    let mut state: Option<String> = None;
    let mut code: Option<String> = None;
    let mut error: Option<String> = None;
    let mut error_description: Option<String> = None;
    let mut iss: Option<String> = None;

    for (k, v) in parsed.query_pairs() {
        match k.as_ref() {
            "state" => state = Some(v.into_owned()),
            "code" => code = Some(v.into_owned()),
            "error" => error = Some(v.into_owned()),
            "error_description" => error_description = Some(v.into_owned()),
            "iss" => iss = Some(v.into_owned()),
            _ => {}
        }
    }

    let state_valid = state
        .as_deref()
        .is_some_and(|received| constant_time_eq(received.as_bytes(), expected_state.as_bytes()));
    if !state_valid {
        let _ = write_http_response(
            &mut stream,
            "400 Bad Request",
            "text/plain; charset=utf-8",
            "Unexpected OAuth state.",
        )
        .await;
        return None;
    }

    if let Some(error) = error {
        let _ = write_http_response(
            &mut stream,
            "200 OK",
            "text/html; charset=utf-8",
            DENIED_HTML,
        )
        .await;
        return Some(LoopbackCallbackOutcome::Denied {
            error,
            description: error_description,
        });
    }

    let Some(code) = code.filter(|c| !c.is_empty()) else {
        let _ = write_http_response(
            &mut stream,
            "400 Bad Request",
            "text/plain; charset=utf-8",
            "Missing OAuth authorization code.",
        )
        .await;
        return None;
    };

    let _ = write_http_response(
        &mut stream,
        "200 OK",
        "text/html; charset=utf-8",
        SUCCESS_HTML,
    )
    .await;

    Some(LoopbackCallbackOutcome::Code { code, state, iss })
}

async fn read_http_head(stream: &mut TcpStream) -> Option<String> {
    let mut buffer = Vec::with_capacity(1024);
    let mut chunk = [0u8; 1024];

    let read_result = tokio::time::timeout(CONNECTION_READ_TIMEOUT, async {
        loop {
            let n = stream.read(&mut chunk).await.ok()?;
            if n == 0 {
                break;
            }
            buffer.extend_from_slice(&chunk[..n]);
            if buffer.windows(4).any(|w| w == b"\r\n\r\n") || buffer.len() >= MAX_REQUEST_HEAD_BYTES
            {
                break;
            }
        }
        Some(())
    })
    .await;

    match read_result {
        Ok(Some(())) if !buffer.is_empty() => Some(String::from_utf8_lossy(&buffer).into_owned()),
        _ => None,
    }
}

async fn write_http_response(
    stream: &mut TcpStream,
    status: &str,
    content_type: &str,
    body: &str,
) -> std::io::Result<()> {
    let response = format!(
        "HTTP/1.1 {status}\r\n\
         Content-Type: {content_type}\r\n\
         Content-Length: {}\r\n\
         Cache-Control: no-store\r\n\
         X-Content-Type-Options: nosniff\r\n\
         Connection: close\r\n\
         \r\n\
         {body}",
        body.len()
    );
    stream.write_all(response.as_bytes()).await?;
    stream.flush().await?;
    stream.shutdown().await
}

const SUCCESS_HTML: &str = r#"<!doctype html><html lang="en"><meta charset="utf-8">
<meta name="viewport" content="width=device-width,initial-scale=1">
<title>Seri</title>
<style>
:root{color-scheme:dark;--canvas:#0a0a0a;--ink:#ededed;--muted:#888888;--border:#222222}
body{margin:0;min-height:100vh;display:flex;align-items:center;justify-content:center;background:var(--canvas);color:var(--ink);font:15px/1.6 ui-sans-serif,-apple-system,BlinkMacSystemFont,"Segoe UI",Roboto,sans-serif;-webkit-font-smoothing:antialiased}
main{text-align:center;padding:2rem 2.5rem;max-width:26rem;border:1px solid var(--border);border-radius:10px}
h1{margin:0 0 .5rem;font-size:1.05rem;font-weight:600;letter-spacing:-.01em}
p{margin:0;font-size:.875rem;color:var(--muted)}
</style>
<main><h1>Authorization complete</h1><p>Returning you to Seri. You can close this tab.</p></main>
</html>"#;

const DENIED_HTML: &str = r#"<!doctype html><html lang="en"><meta charset="utf-8">
<meta name="viewport" content="width=device-width,initial-scale=1">
<title>Seri</title>
<style>
:root{color-scheme:dark;--canvas:#0a0a0a;--ink:#ededed;--muted:#888888;--border:#222222}
body{margin:0;min-height:100vh;display:flex;align-items:center;justify-content:center;background:var(--canvas);color:var(--ink);font:15px/1.6 ui-sans-serif,-apple-system,BlinkMacSystemFont,"Segoe UI",Roboto,sans-serif;-webkit-font-smoothing:antialiased}
main{text-align:center;padding:2rem 2.5rem;max-width:26rem;border:1px solid var(--border);border-radius:10px}
h1{margin:0 0 .5rem;font-size:1.05rem;font-weight:600;letter-spacing:-.01em}
p{margin:0;font-size:.875rem;color:var(--muted)}
</style>
<main><h1>Authorization failed</h1><p>Return to Seri for details.</p></main>
</html>"#;

#[cfg(test)]
mod tests {
    use reqwest::Client;

    use super::*;

    #[tokio::test]
    async fn binds_strictly_to_127_0_0_1_and_falls_back_to_ephemeral_port() {
        let blocker = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
        let busy_port = blocker.local_addr().unwrap().port();

        let server = LoopbackServer::bind(LoopbackServerConfig {
            preferred_ports: vec![busy_port],
            callback_path: "/auth/callback".to_string(),
            redirect_host: "localhost".to_string(),
            fallback_ephemeral: true,
        })
        .await
        .unwrap();

        let addr = server.local_addr().unwrap();
        assert_eq!(addr.ip(), Ipv4Addr::LOCALHOST);
        assert_ne!(server.port(), busy_port);
        assert_eq!(
            server.redirect_uri(),
            format!("http://localhost:{}/auth/callback", server.port())
        );
    }

    #[tokio::test]
    async fn rejects_state_mismatch_then_accepts_valid_callback_and_closes_listener() {
        let server = LoopbackServer::bind(LoopbackServerConfig {
            preferred_ports: vec![],
            callback_path: "/auth/callback".to_string(),
            redirect_host: "127.0.0.1".to_string(),
            fallback_ephemeral: true,
        })
        .await
        .unwrap();
        let port = server.port();

        let wait_task = tokio::spawn(server.wait_for_callback(
            "expected-secret-state",
            Duration::from_secs(5),
            CancellationToken::new(),
        ));

        let http = Client::new();

        let wrong_path = http
            .get(format!("http://127.0.0.1:{port}/other"))
            .send()
            .await
            .unwrap();
        assert_eq!(wrong_path.status().as_u16(), 404);

        let bad_state = http
            .get(format!(
                "http://127.0.0.1:{port}/auth/callback?code=evil&state=wrong-state"
            ))
            .send()
            .await
            .unwrap();
        assert_eq!(bad_state.status().as_u16(), 400);

        let ok_resp = http
            .get(format!(
                "http://127.0.0.1:{port}/auth/callback?code=auth-code-42&state=expected-secret-state&iss=https%3A%2F%2Fauth.openai.com"
            ))
            .send()
            .await
            .unwrap();
        assert_eq!(ok_resp.status().as_u16(), 200);
        let html = ok_resp.text().await.unwrap();
        assert!(html.contains("Authorization complete"));

        let outcome = wait_task.await.unwrap().unwrap();
        assert_eq!(
            outcome,
            LoopbackCallbackOutcome::Code {
                code: "auth-code-42".to_string(),
                state: Some("expected-secret-state".to_string()),
                iss: Some("https://auth.openai.com".to_string()),
            }
        );

        let after_close = http
            .get(format!("http://127.0.0.1:{port}/auth/callback"))
            .send()
            .await;
        assert!(after_close.is_err());
    }

    #[tokio::test]
    async fn handles_cancellation_and_timeout_cleanly() {
        let server_cancel = LoopbackServer::bind(LoopbackServerConfig {
            preferred_ports: vec![],
            callback_path: "/cb".to_string(),
            redirect_host: "127.0.0.1".to_string(),
            fallback_ephemeral: true,
        })
        .await
        .unwrap();
        let cancel = CancellationToken::new();
        let cancel_trigger = cancel.clone();
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(25)).await;
            cancel_trigger.cancel();
        });
        let outcome = server_cancel
            .wait_for_callback("state-1", Duration::from_secs(5), cancel)
            .await
            .unwrap();
        assert_eq!(outcome, LoopbackCallbackOutcome::Cancelled);

        let server_timeout = LoopbackServer::bind(LoopbackServerConfig {
            preferred_ports: vec![],
            callback_path: "/cb".to_string(),
            redirect_host: "127.0.0.1".to_string(),
            fallback_ephemeral: true,
        })
        .await
        .unwrap();
        let outcome = server_timeout
            .wait_for_callback(
                "state-2",
                Duration::from_millis(30),
                CancellationToken::new(),
            )
            .await
            .unwrap();
        assert_eq!(outcome, LoopbackCallbackOutcome::Timeout);
    }

    #[tokio::test]
    async fn rejects_non_loopback_redirect_host() {
        let err = LoopbackServer::bind(LoopbackServerConfig {
            preferred_ports: vec![],
            callback_path: "/auth/callback".to_string(),
            redirect_host: "0.0.0.0".to_string(),
            fallback_ephemeral: true,
        })
        .await
        .err()
        .unwrap();
        assert!(matches!(err, ProviderError::Protocol(_)));
    }
}
