use std::future::Future;
use std::time::Duration;

use futures_util::{SinkExt, StreamExt};
use tokio::sync::mpsc;
use tokio_tungstenite::tungstenite::Message;
use tokio_util::sync::CancellationToken;

use crate::descriptor::ConnectorStatus;
use crate::transport::{detect_wake_jump, now_ms, BackoffState};

const DEFAULT_PING_INTERVAL: Duration = Duration::from_secs(25);

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WsUrlOutcome {
    Url(String),
    Unauthorized(String),
    TransientError(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WsFrameControl {
    Continue,
    Reconnect(Option<String>),
    StopPaused(String),
    StopUnauthorized(String),
}

/// Shared outbound-initiated WebSocket supervisor loop (used by Slack Socket Mode and Discord
/// Gateway). Supports dynamic per-connection URL minting (e.g. `apps.connections.open`),
/// immediate frame replies via `out_tx`, ping heartbeats, OS sleep/wake jump detection, and
/// bounded exponential backoff.
pub async fn run_websocket_loop<U, UFut, H, HFut, S>(
    cancel: CancellationToken,
    ping_interval: Duration,
    mut resolve_url: U,
    mut on_text_frame: H,
    mut on_status: S,
) where
    U: FnMut(CancellationToken) -> UFut,
    UFut: Future<Output = WsUrlOutcome>,
    H: FnMut(String, mpsc::UnboundedSender<String>) -> HFut,
    HFut: Future<Output = WsFrameControl>,
    S: FnMut(ConnectorStatus, Option<String>),
{
    let ping_every = if ping_interval.is_zero() {
        DEFAULT_PING_INTERVAL
    } else {
        ping_interval
    };
    let mut backoff = BackoffState::default();
    let mut last_tick = now_ms();

    while !cancel.is_cancelled() {
        let now = now_ms();
        if detect_wake_jump(last_tick, now) {
            backoff.reset();
        }
        last_tick = now;

        let ws_url = match resolve_url(cancel.clone()).await {
            WsUrlOutcome::Url(u) => u,
            WsUrlOutcome::Unauthorized(msg) => {
                on_status(ConnectorStatus::ReauthRequired, Some(msg));
                return;
            }
            WsUrlOutcome::TransientError(msg) => {
                if cancel.is_cancelled() {
                    return;
                }
                on_status(ConnectorStatus::Reconnecting, Some(msg));
                let delay = backoff.next_delay();
                tokio::select! {
                    biased;
                    () = cancel.cancelled() => return,
                    () = tokio::time::sleep(delay) => continue,
                }
            }
        };

        let ws_stream = tokio::select! {
            biased;
            () = cancel.cancelled() => return,
            res = tokio_tungstenite::connect_async(&ws_url) => match res {
                Ok((stream, _resp)) => stream,
                Err(err) => {
                    on_status(ConnectorStatus::Reconnecting, Some(format!("WebSocket connect failed: {err}")));
                    let delay = backoff.next_delay();
                    tokio::select! {
                        biased;
                        () = cancel.cancelled() => return,
                        () = tokio::time::sleep(delay) => continue,
                    }
                }
            }
        };

        backoff.reset();
        on_status(ConnectorStatus::Connected, None);

        let (mut write_half, mut read_half) = ws_stream.split();
        let (out_tx, mut out_rx) = mpsc::unbounded_channel::<String>();
        let mut ping_ticker = tokio::time::interval(ping_every);
        ping_ticker.tick().await; // consume immediate first tick
        let mut last_frame_tick = now_ms();

        let reconnect_reason: Option<String> = loop {
            tokio::select! {
                biased;
                () = cancel.cancelled() => {
                    let _ = write_half.send(Message::Close(None)).await;
                    return;
                }
                Some(outbound_text) = out_rx.recv() => {
                    if write_half.send(Message::Text(outbound_text.into())).await.is_err() {
                        break Some("WebSocket send failed".to_string());
                    }
                }
                _ = ping_ticker.tick() => {
                    let tick_now = now_ms();
                    if detect_wake_jump(last_frame_tick, tick_now) {
                        let _ = write_half.send(Message::Close(None)).await;
                        break Some("System wake detected; rotating socket".to_string());
                    }
                    last_frame_tick = tick_now;
                    if write_half.send(Message::Ping(Vec::new().into())).await.is_err() {
                        break Some("WebSocket ping failed".to_string());
                    }
                }
                frame = read_half.next() => {
                    last_frame_tick = now_ms();
                    match frame {
                        Some(Ok(Message::Text(txt))) => {
                            match on_text_frame(txt.to_string(), out_tx.clone()).await {
                                WsFrameControl::Continue => {}
                                WsFrameControl::Reconnect(reason) => {
                                    let _ = write_half.send(Message::Close(None)).await;
                                    break reason;
                                }
                                WsFrameControl::StopPaused(msg) => {
                                    on_status(ConnectorStatus::Paused, Some(msg));
                                    let _ = write_half.send(Message::Close(None)).await;
                                    return;
                                }
                                WsFrameControl::StopUnauthorized(msg) => {
                                    on_status(ConnectorStatus::ReauthRequired, Some(msg));
                                    let _ = write_half.send(Message::Close(None)).await;
                                    return;
                                }
                            }
                        }
                        Some(Ok(Message::Ping(payload))) => {
                            let _ = write_half.send(Message::Pong(payload)).await;
                        }
                        Some(Ok(Message::Pong(_))) => {}
                        Some(Ok(Message::Close(_))) | None => {
                            break Some("Remote peer closed WebSocket".to_string());
                        }
                        Some(Err(err)) => {
                            break Some(format!("WebSocket read error: {err}"));
                        }
                        _ => {}
                    }
                }
            }
        };

        if cancel.is_cancelled() {
            return;
        }
        on_status(ConnectorStatus::Reconnecting, reconnect_reason);
        let delay = backoff.next_delay();
        tokio::select! {
            biased;
            () = cancel.cancelled() => return,
            () = tokio::time::sleep(delay) => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Arc;

    use tokio::net::TcpListener;

    use super::*;

    #[tokio::test]
    async fn websocket_loop_acks_immediately_and_rotates_on_disconnect() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let connections = Arc::new(AtomicUsize::new(0));
        let ack_received = Arc::new(AtomicUsize::new(0));

        let conn_srv = Arc::clone(&connections);
        let ack_srv = Arc::clone(&ack_received);
        let server = tokio::spawn(async move {
            for _ in 0..2 {
                let Ok((stream, _)) = listener.accept().await else {
                    break;
                };
                let c = conn_srv.fetch_add(1, Ordering::SeqCst);
                let mut ws = tokio_tungstenite::accept_async(stream).await.unwrap();
                if c == 0 {
                    ws.send(Message::Text(
                        r#"{"envelope_id":"env-1","type":"events_api"}"#.into(),
                    ))
                    .await
                    .unwrap();
                    if let Some(Ok(Message::Text(reply))) = ws.next().await {
                        if reply.contains("env-1") {
                            ack_srv.fetch_add(1, Ordering::SeqCst);
                        }
                    }
                    ws.send(Message::Text(
                        r#"{"type":"disconnect","reason":"refresh_requested"}"#.into(),
                    ))
                    .await
                    .unwrap();
                } else {
                    ws.send(Message::Text(r#"{"type":"hello"}"#.into()))
                        .await
                        .unwrap();
                    tokio::time::sleep(Duration::from_millis(200)).await;
                }
            }
        });

        let cancel = CancellationToken::new();
        let cancel_frame = cancel.clone();
        let ws_url = format!("ws://{addr}");
        let mut saw_hello_after_rotate = false;

        run_websocket_loop(
            cancel.clone(),
            Duration::from_secs(30),
            move |_| {
                let u = ws_url.clone();
                async move { WsUrlOutcome::Url(u) }
            },
            |frame, out_tx| {
                let cancel_f = cancel_frame.clone();
                let is_disconnect = frame.contains("disconnect");
                let is_hello = frame.contains("hello");
                let is_env = frame.contains("env-1");
                if is_hello {
                    saw_hello_after_rotate = true;
                }
                async move {
                    if is_env {
                        let _ = out_tx.send(r#"{"envelope_id":"env-1"}"#.to_string());
                        WsFrameControl::Continue
                    } else if is_disconnect {
                        WsFrameControl::Reconnect(Some("refresh".to_string()))
                    } else if is_hello {
                        cancel_f.cancel();
                        WsFrameControl::Continue
                    } else {
                        WsFrameControl::Continue
                    }
                }
            },
            |_status, _msg| {},
        )
        .await;

        assert_eq!(ack_received.load(Ordering::SeqCst), 1);
        assert!(saw_hello_after_rotate);
        assert!(connections.load(Ordering::SeqCst) >= 2);
        server.abort();
    }

    #[tokio::test]
    async fn wss_connect_initiates_tls_handshake_instead_of_missing_tls_error() {
        use tokio::io::AsyncReadExt;

        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();

        let peer = tokio::spawn(async move {
            let (mut stream, _) = listener.accept().await.unwrap();
            let mut header = [0u8; 3];
            let read_res =
                tokio::time::timeout(Duration::from_secs(3), stream.read_exact(&mut header)).await;
            (read_res.is_ok() && read_res.unwrap().is_ok(), header)
        });

        let err = tokio_tungstenite::connect_async(format!("wss://{addr}"))
            .await
            .expect_err("mock TCP peer closes after reading ClientHello");
        let err_msg = err.to_string();
        assert!(
            !err_msg.contains("TLS support not compiled in"),
            "tokio-tungstenite must be built with rustls TLS support, got: {err_msg}"
        );

        let (read_ok, header) = peer.await.unwrap();
        assert!(
            read_ok,
            "expected wss:// client to transmit TLS ClientHello"
        );
        assert_eq!(
            header[0], 0x16,
            "first byte must be TLS Handshake record (0x16), got {header:?}"
        );
        assert_eq!(
            header[1], 0x03,
            "second byte must be TLS major version 0x03, got {header:?}"
        );
    }
}
