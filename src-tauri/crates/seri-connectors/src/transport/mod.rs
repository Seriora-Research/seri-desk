pub mod websocket;

pub use websocket::{run_websocket_loop, WsFrameControl, WsUrlOutcome};

use std::future::Future;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use seri_storage::Database;
use tokio_util::sync::CancellationToken;

use crate::descriptor::ConnectorStatus;

const INITIAL_BACKOFF_MS: u64 = 1_000;
const MAX_BACKOFF_MS: u64 = 60_000;
const WAKE_JUMP_THRESHOLD_MS: i64 = 60_000;

pub fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

/// Returns true when the system wall clock jumped forward significantly (OS sleep/wake).
pub fn detect_wake_jump(last_tick_ms: i64, current_ms: i64) -> bool {
    current_ms.saturating_sub(last_tick_ms) > WAKE_JUMP_THRESHOLD_MS
}

#[derive(Debug, Clone)]
pub struct BackoffState {
    current_ms: u64,
    attempts: u32,
}

impl Default for BackoffState {
    fn default() -> Self {
        Self {
            current_ms: INITIAL_BACKOFF_MS,
            attempts: 0,
        }
    }
}

impl BackoffState {
    pub fn reset(&mut self) {
        self.current_ms = INITIAL_BACKOFF_MS;
        self.attempts = 0;
    }

    pub fn next_delay(&mut self) -> Duration {
        self.attempts = self.attempts.saturating_add(1);
        let base = self.current_ms;
        // Deterministic low-overhead jitter in [0, base/4] to avoid thundering herds.
        let jitter_seed = (now_ms().unsigned_abs()
            ^ u64::from(self.attempts).wrapping_mul(2654435761))
            % (base / 4).max(1);
        self.current_ms = self.current_ms.saturating_mul(2).min(MAX_BACKOFF_MS);
        Duration::from_millis(base.saturating_add(jitter_seed))
    }
}

pub enum LongPollOutcome<T> {
    /// Poll succeeded; delivers zero or more events and an optional new cursor to commit.
    Batch {
        items: Vec<T>,
        next_cursor: Option<String>,
    },
    /// Another consumer is polling the same token/bot (HTTP 409 Conflict). Pause cleanly.
    Conflict(String),
    /// Credentials revoked / unauthorized (HTTP 401/403). Stop polling and mark ReauthRequired.
    Unauthorized(String),
    /// Transient error; apply exponential backoff and retry.
    TransientError(String),
}

/// Shared outbound-initiated HTTPS long-polling loop (used by Telegram Bot API and WhatsApp Agent Platform).
/// Persists cursor monotonically in SQLite, handles OS sleep/wake jumps, and stops cleanly on 409/401/cancel.
pub async fn run_long_poll_loop<T, F, Fut, H, HFut, S>(
    db: Database,
    account_id: String,
    cursor_key: String,
    cancel: CancellationToken,
    mut poll_once: F,
    mut on_item: H,
    mut on_status: S,
) where
    F: FnMut(Option<String>, CancellationToken) -> Fut,
    Fut: Future<Output = LongPollOutcome<T>>,
    H: FnMut(T) -> HFut,
    HFut: Future<Output = ()>,
    S: FnMut(ConnectorStatus, Option<String>),
{
    let mut cursor = db
        .get_connector_cursor(&account_id, &cursor_key)
        .ok()
        .flatten();
    let mut backoff = BackoffState::default();
    let mut connected_announced = false;
    let mut last_tick = now_ms();

    while !cancel.is_cancelled() {
        let now = now_ms();
        if detect_wake_jump(last_tick, now) {
            backoff.reset();
        }
        last_tick = now;

        match poll_once(cursor.clone(), cancel.clone()).await {
            LongPollOutcome::Batch { items, next_cursor } => {
                backoff.reset();
                if !connected_announced {
                    connected_announced = true;
                    on_status(ConnectorStatus::Connected, None);
                }
                for item in items {
                    if cancel.is_cancelled() {
                        break;
                    }
                    on_item(item).await;
                }
                if let Some(new_cursor) = next_cursor {
                    if cursor.as_deref() != Some(new_cursor.as_str()) {
                        let _ = db.set_connector_cursor(&account_id, &cursor_key, &new_cursor);
                        cursor = Some(new_cursor);
                    }
                }
            }
            LongPollOutcome::Conflict(msg) => {
                on_status(ConnectorStatus::Paused, Some(msg));
                return;
            }
            LongPollOutcome::Unauthorized(msg) => {
                on_status(ConnectorStatus::ReauthRequired, Some(msg));
                return;
            }
            LongPollOutcome::TransientError(msg) => {
                if cancel.is_cancelled() {
                    return;
                }
                connected_announced = false;
                on_status(ConnectorStatus::Reconnecting, Some(msg));
                let delay = backoff.next_delay();
                tokio::select! {
                    biased;
                    () = cancel.cancelled() => return,
                    () = tokio::time::sleep(delay) => {}
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn backoff_grows_bounded_and_resets() {
        let mut b = BackoffState::default();
        let d1 = b.next_delay();
        let d2 = b.next_delay();
        let d3 = b.next_delay();
        assert!(d1.as_millis() >= 1_000);
        assert!(d2.as_millis() >= 2_000);
        assert!(d3.as_millis() >= 4_000);
        for _ in 0..10 {
            let d = b.next_delay();
            assert!(d.as_millis() <= 75_000);
        }
        b.reset();
        assert!(b.next_delay().as_millis() < 1_500);
    }

    #[tokio::test]
    async fn long_poll_commits_cursors_and_pauses_on_409_conflict() {
        let db = Database::open_in_memory().unwrap();
        let acc = db
            .create_connector_account(seri_storage::models::CreateConnectorAccountInput {
                id: None,
                connector_id: "telegram".to_string(),
                label: "Bot".to_string(),
                auth_kind: "bot-token".to_string(),
                secret_id: "tg-test-1".to_string(),
                masked_hint: None,
                external_identity_json: "{}".to_string(),
                config_json: "{}".to_string(),
                enabled: true,
                status: "connecting".to_string(),
            })
            .unwrap();

        let mut step = 0usize;
        let mut received = Vec::new();
        let mut statuses = Vec::new();

        run_long_poll_loop(
            db.clone(),
            acc.id.clone(),
            "update_id".to_string(),
            CancellationToken::new(),
            move |cur, _cancel| {
                step += 1;
                async move {
                    if step == 1 {
                        assert_eq!(cur, None);
                        LongPollOutcome::Batch {
                            items: vec!["msg-1".to_string()],
                            next_cursor: Some("101".to_string()),
                        }
                    } else {
                        assert_eq!(cur.as_deref(), Some("101"));
                        LongPollOutcome::Conflict("409 Conflict: active elsewhere".to_string())
                    }
                }
            },
            |item| {
                received.push(item);
                async {}
            },
            |status, msg| {
                statuses.push((status, msg));
            },
        )
        .await;

        assert_eq!(received, vec!["msg-1"]);
        assert_eq!(
            db.get_connector_cursor(&acc.id, "update_id")
                .unwrap()
                .as_deref(),
            Some("101")
        );
        assert_eq!(
            statuses.last().map(|(s, _)| *s),
            Some(ConnectorStatus::Paused)
        );
    }
}
