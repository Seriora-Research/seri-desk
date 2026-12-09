use std::collections::VecDeque;
use std::future::Future;
use std::pin::Pin;
use std::time::Duration;

use futures_core::Stream;
use futures_util::stream::{self, BoxStream, StreamExt};
use tokio::time::Instant;
use tokio_util::sync::CancellationToken;

use crate::error::{ProviderError, StallPhase};
use crate::stream::{StreamChunk, StreamPulse};

pub const DEFAULT_FIRST_BYTE_TIMEOUT: Duration = Duration::from_secs(300);
pub const DEFAULT_IDLE_TIMEOUT: Duration = Duration::from_secs(300);
pub const DEFAULT_MAX_FIRST_BYTE_RETRIES: usize = 1;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StallConfig {
    pub first_byte_timeout: Duration,
    pub idle_timeout: Duration,
    pub max_first_byte_retries: usize,
}

impl Default for StallConfig {
    fn default() -> Self {
        Self {
            first_byte_timeout: DEFAULT_FIRST_BYTE_TIMEOUT,
            idle_timeout: DEFAULT_IDLE_TIMEOUT,
            max_first_byte_retries: DEFAULT_MAX_FIRST_BYTE_RETRIES,
        }
    }
}

impl StallConfig {
    pub fn validate(&self) -> Result<(), ProviderError> {
        if self.first_byte_timeout.is_zero() {
            return Err(ProviderError::InvalidRoute(
                "stall first_byte_timeout must be greater than zero".to_string(),
            ));
        }
        if self.idle_timeout.is_zero() {
            return Err(ProviderError::InvalidRoute(
                "stall idle_timeout must be greater than zero".to_string(),
            ));
        }
        Ok(())
    }
}

pub fn apply_stall_deadlines<S>(
    stream: S,
    config: StallConfig,
    cancel_token: CancellationToken,
) -> BoxStream<'static, Result<StreamChunk, ProviderError>>
where
    S: Stream<Item = Result<StreamChunk, ProviderError>> + Send + 'static,
{
    if let Err(err) = config.validate() {
        return stream::once(async move { Err(err) }).boxed();
    }

    let attempt_cancel = cancel_token.child_token();
    let state = StallStreamState {
        inner: Box::pin(stream),
        config,
        caller_cancel: cancel_token,
        attempt_cancel,
        phase: GuardPhase::FirstByte {
            started: Instant::now(),
        },
        terminated: false,
    };

    stream::unfold(state, poll_stall_guarded).boxed()
}

pub async fn open_stream_with_first_byte_retry<F, Fut>(
    mut open: F,
    config: StallConfig,
    caller_cancel: CancellationToken,
) -> Result<BoxStream<'static, Result<StreamChunk, ProviderError>>, ProviderError>
where
    F: FnMut(CancellationToken) -> Fut,
    Fut: Future<
        Output = Result<BoxStream<'static, Result<StreamChunk, ProviderError>>, ProviderError>,
    >,
{
    config.validate()?;

    for attempt in 0..=config.max_first_byte_retries {
        if caller_cancel.is_cancelled() {
            return Err(ProviderError::Cancelled);
        }

        let attempt_cancel = caller_cancel.child_token();
        let attempt_started = Instant::now();
        let deadline = attempt_started + config.first_byte_timeout;

        let opened =
            race_with_deadline(open(attempt_cancel.clone()), deadline, &caller_cancel).await;

        let mut inner = match opened {
            RaceOutcome::Ready(Ok(stream)) => stream,
            RaceOutcome::Ready(Err(err)) => {
                if caller_cancel.is_cancelled() {
                    return Err(ProviderError::Cancelled);
                }
                return Err(err);
            }
            RaceOutcome::Cancelled => {
                attempt_cancel.cancel();
                return Err(ProviderError::Cancelled);
            }
            RaceOutcome::Expired => {
                attempt_cancel.cancel();
                if attempt < config.max_first_byte_retries {
                    continue;
                }
                return Err(ProviderError::Stalled {
                    phase: StallPhase::FirstByte,
                    elapsed_ms: elapsed_ms(attempt_started),
                });
            }
        };

        let mut held = VecDeque::new();
        let mut finished = false;
        let mut stalled_first_byte = false;

        loop {
            match race_with_deadline(inner.next(), deadline, &caller_cancel).await {
                RaceOutcome::Ready(Some(Ok(chunk))) => {
                    let pulse = chunk.pulse();
                    held.push_back(chunk);
                    match pulse {
                        StreamPulse::Hold => continue,
                        StreamPulse::Output => break,
                        StreamPulse::Complete => {
                            finished = true;
                            break;
                        }
                    }
                }
                RaceOutcome::Ready(Some(Err(err))) => {
                    if caller_cancel.is_cancelled() {
                        return Err(ProviderError::Cancelled);
                    }
                    return Err(err);
                }
                RaceOutcome::Ready(None) => {
                    finished = true;
                    break;
                }
                RaceOutcome::Cancelled => {
                    attempt_cancel.cancel();
                    return Err(ProviderError::Cancelled);
                }
                RaceOutcome::Expired => {
                    attempt_cancel.cancel();
                    stalled_first_byte = true;
                    break;
                }
            }
        }

        if stalled_first_byte {
            if attempt < config.max_first_byte_retries {
                continue;
            }
            return Err(ProviderError::Stalled {
                phase: StallPhase::FirstByte,
                elapsed_ms: elapsed_ms(attempt_started),
            });
        }

        let phase = if finished {
            GuardPhase::Finished
        } else {
            GuardPhase::Idle {
                remaining: config.idle_timeout,
                wait_accumulated: Duration::ZERO,
            }
        };

        let tail = stream::unfold(
            StallStreamState {
                inner,
                config,
                caller_cancel,
                attempt_cancel,
                phase,
                terminated: false,
            },
            poll_stall_guarded,
        );

        let prefix = stream::iter(held.into_iter().map(Ok));
        return Ok(prefix.chain(tail).boxed());
    }

    Err(ProviderError::Stalled {
        phase: StallPhase::FirstByte,
        elapsed_ms: duration_ms(config.first_byte_timeout),
    })
}

enum GuardPhase {
    FirstByte {
        started: Instant,
    },
    Idle {
        remaining: Duration,
        wait_accumulated: Duration,
    },
    Finished,
}

struct StallStreamState {
    inner: Pin<Box<dyn Stream<Item = Result<StreamChunk, ProviderError>> + Send>>,
    config: StallConfig,
    caller_cancel: CancellationToken,
    attempt_cancel: CancellationToken,
    phase: GuardPhase,
    terminated: bool,
}

async fn poll_stall_guarded(
    mut state: StallStreamState,
) -> Option<(Result<StreamChunk, ProviderError>, StallStreamState)> {
    if state.terminated {
        return None;
    }

    if state.caller_cancel.is_cancelled() {
        state.attempt_cancel.cancel();
        state.terminated = true;
        return Some((Err(ProviderError::Cancelled), state));
    }

    let (phase_kind, deadline, poll_started) = match state.phase {
        GuardPhase::FirstByte { started } => {
            let deadline = started + state.config.first_byte_timeout;
            (Some(StallPhase::FirstByte), deadline, Instant::now())
        }
        GuardPhase::Idle { remaining, .. } => {
            let now = Instant::now();
            (Some(StallPhase::Idle), now + remaining, now)
        }
        GuardPhase::Finished => {
            let now = Instant::now();
            (None, now + state.config.idle_timeout, now)
        }
    };

    match race_with_deadline(state.inner.next(), deadline, &state.caller_cancel).await {
        RaceOutcome::Cancelled => {
            state.attempt_cancel.cancel();
            state.terminated = true;
            Some((Err(ProviderError::Cancelled), state))
        }
        RaceOutcome::Ready(None) => {
            state.terminated = true;
            None
        }
        RaceOutcome::Ready(Some(Err(err))) => {
            state.terminated = true;
            if state.caller_cancel.is_cancelled() {
                Some((Err(ProviderError::Cancelled), state))
            } else {
                Some((Err(err), state))
            }
        }
        RaceOutcome::Ready(Some(Ok(chunk))) => {
            let waited = poll_started.elapsed();
            let pulse = chunk.pulse();
            match (&mut state.phase, pulse) {
                (GuardPhase::FirstByte { .. }, StreamPulse::Hold) => {}
                (GuardPhase::FirstByte { .. }, StreamPulse::Output) => {
                    state.phase = GuardPhase::Idle {
                        remaining: state.config.idle_timeout,
                        wait_accumulated: Duration::ZERO,
                    };
                }
                (GuardPhase::FirstByte { .. }, StreamPulse::Complete) => {
                    state.phase = GuardPhase::Finished;
                }
                (
                    GuardPhase::Idle {
                        remaining,
                        wait_accumulated,
                    },
                    StreamPulse::Hold,
                ) => {
                    *remaining = remaining.saturating_sub(waited);
                    *wait_accumulated = wait_accumulated.saturating_add(waited);
                }
                (
                    GuardPhase::Idle {
                        remaining,
                        wait_accumulated,
                    },
                    StreamPulse::Output,
                ) => {
                    *remaining = state.config.idle_timeout;
                    *wait_accumulated = Duration::ZERO;
                }
                (GuardPhase::Idle { .. }, StreamPulse::Complete) => {
                    state.phase = GuardPhase::Finished;
                }
                (GuardPhase::Finished, _) => {}
            }
            Some((Ok(chunk), state))
        }
        RaceOutcome::Expired => {
            state.attempt_cancel.cancel();
            state.terminated = true;
            match phase_kind {
                None => None,
                Some(StallPhase::FirstByte) => {
                    let elapsed = match state.phase {
                        GuardPhase::FirstByte { started } => elapsed_ms(started),
                        _ => duration_ms(state.config.first_byte_timeout),
                    };
                    Some((
                        Err(ProviderError::Stalled {
                            phase: StallPhase::FirstByte,
                            elapsed_ms: elapsed,
                        }),
                        state,
                    ))
                }
                Some(StallPhase::Idle) => {
                    let elapsed = match state.phase {
                        GuardPhase::Idle {
                            wait_accumulated, ..
                        } => duration_ms(wait_accumulated.saturating_add(poll_started.elapsed())),
                        _ => duration_ms(state.config.idle_timeout),
                    };
                    Some((
                        Err(ProviderError::Stalled {
                            phase: StallPhase::Idle,
                            elapsed_ms: elapsed,
                        }),
                        state,
                    ))
                }
            }
        }
    }
}

enum RaceOutcome<T> {
    Ready(T),
    Expired,
    Cancelled,
}

async fn race_with_deadline<F, T>(
    fut: F,
    deadline: Instant,
    caller_cancel: &CancellationToken,
) -> RaceOutcome<T>
where
    F: Future<Output = T>,
{
    if caller_cancel.is_cancelled() {
        return RaceOutcome::Cancelled;
    }

    tokio::select! {
        biased;
        () = caller_cancel.cancelled() => RaceOutcome::Cancelled,
        value = fut => RaceOutcome::Ready(value),
        () = tokio::time::sleep_until(deadline) => {
            if caller_cancel.is_cancelled() {
                RaceOutcome::Cancelled
            } else {
                RaceOutcome::Expired
            }
        }
    }
}

fn elapsed_ms(started: Instant) -> u64 {
    duration_ms(started.elapsed())
}

fn duration_ms(duration: Duration) -> u64 {
    u64::try_from(duration.as_millis()).unwrap_or(u64::MAX)
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Arc;

    use tokio::sync::mpsc;

    use super::*;
    use crate::stream::FinishReason;

    fn channel_stream(
        rx: mpsc::UnboundedReceiver<Result<StreamChunk, ProviderError>>,
    ) -> BoxStream<'static, Result<StreamChunk, ProviderError>> {
        stream::unfold(rx, |mut rx| async move {
            rx.recv().await.map(|item| (item, rx))
        })
        .boxed()
    }

    #[tokio::test]
    async fn first_byte_stall_retries_once_and_recovers_without_cancelling_caller() {
        let attempts = Arc::new(AtomicUsize::new(0));
        let first_attempt_cancelled = Arc::new(AtomicUsize::new(0));
        let caller = CancellationToken::new();

        let attempts_ref = Arc::clone(&attempts);
        let first_cancel_ref = Arc::clone(&first_attempt_cancelled);

        let config = StallConfig {
            first_byte_timeout: Duration::from_millis(60),
            idle_timeout: Duration::from_millis(200),
            max_first_byte_retries: 1,
        };

        let mut guarded = open_stream_with_first_byte_retry(
            move |attempt_cancel| {
                let n = attempts_ref.fetch_add(1, Ordering::SeqCst) + 1;
                let first_cancel_ref = Arc::clone(&first_cancel_ref);
                async move {
                    if n == 1 {
                        tokio::spawn(async move {
                            attempt_cancel.cancelled().await;
                            first_cancel_ref.fetch_add(1, Ordering::SeqCst);
                        });
                        let (_tx, rx) = mpsc::unbounded_channel();
                        // Keep tx alive via pending task so stream stalls instead of closing.
                        tokio::spawn(async move {
                            let _hold = _tx;
                            tokio::time::sleep(Duration::from_secs(5)).await;
                        });
                        Ok(channel_stream(rx))
                    } else {
                        Ok(stream::iter(vec![
                            Ok(StreamChunk::Hold),
                            Ok(StreamChunk::TextDelta("recovered".to_string())),
                            Ok(StreamChunk::Done {
                                finish_reason: FinishReason::Stop,
                            }),
                        ])
                        .boxed())
                    }
                }
            },
            config,
            caller.clone(),
        )
        .await
        .expect("second attempt should recover");

        assert_eq!(attempts.load(Ordering::SeqCst), 2);
        assert!(!caller.is_cancelled());

        tokio::task::yield_now().await;
        assert_eq!(first_attempt_cancelled.load(Ordering::SeqCst), 1);

        let mut chunks = Vec::new();
        while let Some(item) = guarded.next().await {
            chunks.push(item.unwrap());
        }
        assert_eq!(
            chunks,
            vec![
                StreamChunk::Hold,
                StreamChunk::TextDelta("recovered".to_string()),
                StreamChunk::Done {
                    finish_reason: FinishReason::Stop
                },
            ]
        );
    }

    #[tokio::test]
    async fn first_byte_stall_fails_after_exhausting_retries() {
        let attempts = Arc::new(AtomicUsize::new(0));
        let attempts_ref = Arc::clone(&attempts);
        let caller = CancellationToken::new();

        let config = StallConfig {
            first_byte_timeout: Duration::from_millis(45),
            idle_timeout: Duration::from_millis(200),
            max_first_byte_retries: 1,
        };

        let result = open_stream_with_first_byte_retry(
            move |_attempt_cancel| {
                attempts_ref.fetch_add(1, Ordering::SeqCst);
                async move {
                    let (tx, rx) = mpsc::unbounded_channel();
                    tokio::spawn(async move {
                        let _hold = tx;
                        tokio::time::sleep(Duration::from_secs(5)).await;
                    });
                    Ok(channel_stream(rx))
                }
            },
            config,
            caller.clone(),
        )
        .await;

        assert_eq!(attempts.load(Ordering::SeqCst), 2);
        assert!(!caller.is_cancelled());
        assert!(matches!(
            result,
            Err(ProviderError::Stalled {
                phase: StallPhase::FirstByte,
                ..
            })
        ));
    }

    #[tokio::test]
    async fn idle_timeout_ignores_hold_pulses_and_does_not_count_consumer_pause() {
        let (tx, rx) = mpsc::unbounded_channel();
        let caller = CancellationToken::new();
        let config = StallConfig {
            first_byte_timeout: Duration::from_millis(200),
            idle_timeout: Duration::from_millis(80),
            max_first_byte_retries: 0,
        };

        let mut guarded = apply_stall_deadlines(channel_stream(rx), config, caller.clone());

        tx.send(Ok(StreamChunk::TextDelta("hello".to_string())))
            .unwrap();
        assert_eq!(
            guarded.next().await.unwrap().unwrap(),
            StreamChunk::TextDelta("hello".to_string())
        );

        // Consumer pauses LONGER than idle_timeout without polling; must NOT count as stall.
        tokio::time::sleep(Duration::from_millis(120)).await;
        tx.send(Ok(StreamChunk::TextDelta(" world".to_string())))
            .unwrap();
        assert_eq!(
            guarded.next().await.unwrap().unwrap(),
            StreamChunk::TextDelta(" world".to_string())
        );

        // Producer sends Hold pulses every 30ms without substantive output -> idle_timeout (80ms) must fire.
        tokio::spawn(async move {
            loop {
                tokio::time::sleep(Duration::from_millis(30)).await;
                if tx.send(Ok(StreamChunk::Hold)).is_err() {
                    break;
                }
            }
        });

        let mut saw_idle_stall = false;
        while let Some(item) = guarded.next().await {
            match item {
                Ok(StreamChunk::Hold) => continue,
                Err(ProviderError::Stalled {
                    phase: StallPhase::Idle,
                    ..
                }) => {
                    saw_idle_stall = true;
                    break;
                }
                other => panic!("unexpected stream item: {other:?}"),
            }
        }
        assert!(saw_idle_stall);
        assert!(!caller.is_cancelled());
    }

    #[tokio::test]
    async fn caller_cancellation_returns_cancelled_not_stalled() {
        let (tx, rx) = mpsc::unbounded_channel();
        let caller = CancellationToken::new();
        let config = StallConfig {
            first_byte_timeout: Duration::from_secs(5),
            idle_timeout: Duration::from_secs(5),
            max_first_byte_retries: 1,
        };

        let mut guarded = apply_stall_deadlines(channel_stream(rx), config, caller.clone());
        let cancel_trigger = caller.clone();
        tokio::spawn(async move {
            let _hold = tx;
            tokio::time::sleep(Duration::from_millis(25)).await;
            cancel_trigger.cancel();
            tokio::time::sleep(Duration::from_secs(5)).await;
        });

        let err = guarded.next().await.unwrap().unwrap_err();
        assert!(matches!(err, ProviderError::Cancelled));
        assert!(caller.is_cancelled());
    }
}
