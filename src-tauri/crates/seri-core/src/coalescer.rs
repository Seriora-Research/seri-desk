use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use tokio::sync::Notify;
use tokio::task::JoinHandle;

use crate::events::TurnEvent;

/// Default coalescing window (24ms ~= 41 frames/sec max) for streaming text/reasoning deltas.
pub const DEFAULT_DELTA_COALESCE_WINDOW: Duration = Duration::from_millis(24);

/// Flush buffered deltas early if accumulated bytes reach this threshold.
const MAX_COALESCED_DELTA_BYTES: usize = 16 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum DeltaKind {
    Text,
    Reasoning,
}

struct PendingDelta {
    kind: DeltaKind,
    text: String,
}

impl PendingDelta {
    fn into_event(self) -> TurnEvent {
        match self.kind {
            DeltaKind::Text => TurnEvent::TextDelta { text: self.text },
            DeltaKind::Reasoning => TurnEvent::ReasoningDelta { text: self.text },
        }
    }
}

struct CoalescerState<F> {
    sink: F,
    pending: Option<PendingDelta>,
    flush_at: Option<Instant>,
}

struct DeltaCoalescerInner<F> {
    state: Mutex<CoalescerState<F>>,
    window: Duration,
    notify: Notify,
    closed: AtomicBool,
}

impl<F> DeltaCoalescerInner<F>
where
    F: FnMut(TurnEvent) + Send + 'static,
{
    fn push(&self, event: TurnEvent) {
        let mut guard = match self.state.lock() {
            Ok(g) => g,
            Err(poisoned) => poisoned.into_inner(),
        };

        let incoming = match event {
            TurnEvent::TextDelta { text } => {
                if text.is_empty() {
                    return;
                }
                Some((DeltaKind::Text, text))
            }
            TurnEvent::ReasoningDelta { text } => {
                if text.is_empty() {
                    return;
                }
                Some((DeltaKind::Reasoning, text))
            }
            other => {
                // Flush any buffered delta immediately (0ms delay) before any control/non-delta event.
                if let Some(pending) = guard.pending.take() {
                    guard.flush_at = None;
                    (guard.sink)(pending.into_event());
                }
                (guard.sink)(other);
                return;
            }
        };

        let Some((kind, text)) = incoming else {
            return;
        };

        if self.window.is_zero() || self.closed.load(Ordering::Acquire) {
            if let Some(pending) = guard.pending.take() {
                guard.flush_at = None;
                (guard.sink)(pending.into_event());
            }
            (guard.sink)(PendingDelta { kind, text }.into_event());
            return;
        }

        let now = Instant::now();
        let overdue = guard.flush_at.is_some_and(|deadline| now >= deadline);
        let mut should_notify = false;

        match guard.pending.as_mut() {
            Some(pending) if pending.kind == kind => {
                pending.text.push_str(&text);
                if overdue || pending.text.len() >= MAX_COALESCED_DELTA_BYTES {
                    if let Some(flushed) = guard.pending.take() {
                        guard.flush_at = None;
                        (guard.sink)(flushed.into_event());
                    }
                }
            }
            Some(_) => {
                // Flush immediately (0ms delay) when switching between TextDelta and ReasoningDelta.
                if let Some(flushed) = guard.pending.take() {
                    guard.flush_at = None;
                    (guard.sink)(flushed.into_event());
                }
                if text.len() >= MAX_COALESCED_DELTA_BYTES {
                    (guard.sink)(PendingDelta { kind, text }.into_event());
                } else {
                    guard.pending = Some(PendingDelta { kind, text });
                    guard.flush_at = Some(now + self.window);
                    should_notify = true;
                }
            }
            None => {
                if text.len() >= MAX_COALESCED_DELTA_BYTES {
                    (guard.sink)(PendingDelta { kind, text }.into_event());
                } else {
                    guard.pending = Some(PendingDelta { kind, text });
                    guard.flush_at = Some(now + self.window);
                    should_notify = true;
                }
            }
        }

        drop(guard);
        if should_notify {
            self.notify.notify_one();
        }
    }

    fn flush(&self) {
        let mut guard = match self.state.lock() {
            Ok(g) => g,
            Err(poisoned) => poisoned.into_inner(),
        };
        if let Some(pending) = guard.pending.take() {
            guard.flush_at = None;
            (guard.sink)(pending.into_event());
        } else {
            guard.flush_at = None;
        }
    }

    fn finish(&self) {
        self.closed.store(true, Ordering::Release);
        self.flush();
        self.notify.notify_one();
    }
}

/// Cloneable sender handle for a [`DeltaCoalescer`].
pub struct DeltaCoalescerHandle<F> {
    inner: Arc<DeltaCoalescerInner<F>>,
}

impl<F> Clone for DeltaCoalescerHandle<F> {
    fn clone(&self) -> Self {
        Self {
            inner: Arc::clone(&self.inner),
        }
    }
}

impl<F> DeltaCoalescerHandle<F>
where
    F: FnMut(TurnEvent) + Send + 'static,
{
    pub fn push(&self, event: TurnEvent) {
        self.inner.push(event);
    }

    pub fn flush(&self) {
        self.inner.flush();
    }
}

/// Coalesces consecutive `TurnEvent::TextDelta` and `TurnEvent::ReasoningDelta`
/// emissions within a short time window (default 24ms) before forwarding to an
/// IPC sink, while flushing buffered deltas immediately (0ms delay) on kind
/// switches, any non-delta event, or turn completion.
pub struct DeltaCoalescer<F>
where
    F: FnMut(TurnEvent) + Send + 'static,
{
    inner: Arc<DeltaCoalescerInner<F>>,
    _flusher: Option<JoinHandle<()>>,
}

impl<F> DeltaCoalescer<F>
where
    F: FnMut(TurnEvent) + Send + 'static,
{
    pub fn new(sink: F, window: Duration) -> Self {
        let inner = Arc::new(DeltaCoalescerInner {
            state: Mutex::new(CoalescerState {
                sink,
                pending: None,
                flush_at: None,
            }),
            window,
            notify: Notify::new(),
            closed: AtomicBool::new(false),
        });

        let flusher = if !window.is_zero() {
            tokio::runtime::Handle::try_current().ok().map(|handle| {
                let inner_for_task = Arc::clone(&inner);
                handle.spawn(async move {
                    run_flusher(inner_for_task).await;
                })
            })
        } else {
            None
        };

        Self {
            inner,
            _flusher: flusher,
        }
    }

    pub fn with_default_window(sink: F) -> Self {
        Self::new(sink, DEFAULT_DELTA_COALESCE_WINDOW)
    }

    pub fn handle(&self) -> DeltaCoalescerHandle<F> {
        DeltaCoalescerHandle {
            inner: Arc::clone(&self.inner),
        }
    }

    pub fn push(&self, event: TurnEvent) {
        self.inner.push(event);
    }

    pub fn flush(&self) {
        self.inner.flush();
    }

    pub fn finish(&self) {
        self.inner.finish();
    }
}

impl<F> Drop for DeltaCoalescer<F>
where
    F: FnMut(TurnEvent) + Send + 'static,
{
    fn drop(&mut self) {
        self.inner.finish();
    }
}

async fn run_flusher<F>(inner: Arc<DeltaCoalescerInner<F>>)
where
    F: FnMut(TurnEvent) + Send + 'static,
{
    loop {
        let next_deadline = {
            let mut guard = match inner.state.lock() {
                Ok(g) => g,
                Err(poisoned) => poisoned.into_inner(),
            };
            if inner.closed.load(Ordering::Acquire) {
                if let Some(pending) = guard.pending.take() {
                    guard.flush_at = None;
                    (guard.sink)(pending.into_event());
                }
                break;
            }
            match guard.flush_at {
                Some(deadline) if Instant::now() >= deadline => {
                    if let Some(pending) = guard.pending.take() {
                        guard.flush_at = None;
                        (guard.sink)(pending.into_event());
                    } else {
                        guard.flush_at = None;
                    }
                    None
                }
                other => other,
            }
        };

        if inner.closed.load(Ordering::Acquire) {
            break;
        }

        match next_deadline {
            Some(deadline) => {
                tokio::select! {
                    () = tokio::time::sleep_until(tokio::time::Instant::from_std(deadline)) => {}
                    () = inner.notify.notified() => {}
                }
            }
            None => {
                inner.notify.notified().await;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::events::DoneReason;
    use crate::subagents::SubagentStatus;
    use crate::todo::{TodoItem, TodoStatus};
    use seri_providers::{CostReport, CostStatus, TokenUsage};

    #[test]
    fn coalesces_consecutive_deltas_and_flushes_immediately_on_kind_switch_and_control_events() {
        let out: Arc<Mutex<Vec<TurnEvent>>> = Arc::new(Mutex::new(Vec::new()));
        let sink_out = Arc::clone(&out);
        let coalescer = DeltaCoalescer::new(
            move |ev| {
                sink_out.lock().unwrap().push(ev);
            },
            Duration::from_secs(10),
        );

        coalescer.push(TurnEvent::ReasoningDelta {
            text: "think ".to_string(),
        });
        coalescer.push(TurnEvent::ReasoningDelta {
            text: "step 1".to_string(),
        });
        // Still buffered before kind switch.
        assert!(out.lock().unwrap().is_empty());

        // Switching to TextDelta flushes ReasoningDelta immediately.
        coalescer.push(TurnEvent::TextDelta {
            text: "Hello".to_string(),
        });
        assert_eq!(
            out.lock().unwrap().as_slice(),
            &[TurnEvent::ReasoningDelta {
                text: "think step 1".to_string(),
            }]
        );

        coalescer.push(TurnEvent::TextDelta {
            text: ", ".to_string(),
        });
        coalescer.push(TurnEvent::TextDelta {
            text: "world!".to_string(),
        });
        // Still only 1 emitted event so far.
        assert_eq!(out.lock().unwrap().len(), 1);

        // Control event ToolCall flushes pending TextDelta immediately before ToolCall.
        let tool_call = TurnEvent::ToolCall {
            call_id: "c1".to_string(),
            name: "read_file".to_string(),
            arguments_json: r#"{"path":"a.rs"}"#.to_string(),
        };
        coalescer.push(tool_call.clone());

        let events = out.lock().unwrap().clone();
        assert_eq!(
            events,
            vec![
                TurnEvent::ReasoningDelta {
                    text: "think step 1".to_string(),
                },
                TurnEvent::TextDelta {
                    text: "Hello, world!".to_string(),
                },
                tool_call,
            ]
        );
    }

    #[test]
    fn flushes_immediately_before_every_non_delta_control_variant_and_on_drop() {
        let out: Arc<Mutex<Vec<TurnEvent>>> = Arc::new(Mutex::new(Vec::new()));
        let sink_out = Arc::clone(&out);

        let control_events = [
            TurnEvent::ToolResult {
                call_id: "c1".to_string(),
                name: "edit".to_string(),
                output_preview: "ok".to_string(),
                is_error: false,
            },
            TurnEvent::TodoUpdated {
                items: vec![TodoItem {
                    id: "1".to_string(),
                    content: "ship".to_string(),
                    status: TodoStatus::InProgress,
                }],
            },
            TurnEvent::SubagentEvent {
                subagent_id: "sub-1".to_string(),
                role: "explore".to_string(),
                status: SubagentStatus::Succeeded,
                summary: "done".to_string(),
                usage: TokenUsage::default(),
                cost: CostReport {
                    amount_usd: None,
                    status: CostStatus::Unknown,
                    source: "test".to_string(),
                },
            },
            TurnEvent::Usage {
                usage: TokenUsage {
                    input_tokens: 10,
                    output_tokens: 5,
                    cache_read_tokens: 0,
                    cache_write_tokens: 0,
                },
                cost: CostReport {
                    amount_usd: Some(0.001),
                    status: CostStatus::Actual,
                    source: "test".to_string(),
                },
                served_provider: "test".to_string(),
                latency_ms: 42,
            },
            TurnEvent::Done {
                reason: DoneReason::NoToolCall,
                total_usage: TokenUsage::default(),
                total_cost: CostReport {
                    amount_usd: None,
                    status: CostStatus::Local,
                    source: "test".to_string(),
                },
            },
        ];

        {
            let coalescer = DeltaCoalescer::new(
                move |ev| {
                    sink_out.lock().unwrap().push(ev);
                },
                Duration::from_secs(10),
            );

            for (idx, ctrl) in control_events.iter().enumerate() {
                coalescer.push(TurnEvent::TextDelta {
                    text: format!("seg-{idx}"),
                });
                coalescer.push(ctrl.clone());
            }

            // Trailing delta flushed automatically by Drop.
            coalescer.push(TurnEvent::TextDelta {
                text: "trailing".to_string(),
            });
        }

        let emitted = out.lock().unwrap().clone();
        assert_eq!(emitted.len(), control_events.len() * 2 + 1);
        for (idx, ctrl) in control_events.iter().enumerate() {
            assert_eq!(
                emitted[idx * 2],
                TurnEvent::TextDelta {
                    text: format!("seg-{idx}"),
                }
            );
            assert_eq!(emitted[idx * 2 + 1], *ctrl);
        }
        assert_eq!(
            emitted.last().unwrap(),
            &TurnEvent::TextDelta {
                text: "trailing".to_string(),
            }
        );
    }

    #[tokio::test]
    async fn async_timer_flushes_buffered_deltas_and_reduces_frame_count_losslessly() {
        let out: Arc<Mutex<Vec<TurnEvent>>> = Arc::new(Mutex::new(Vec::new()));
        let sink_out = Arc::clone(&out);
        let coalescer = DeltaCoalescer::new(
            move |ev| {
                sink_out.lock().unwrap().push(ev);
            },
            Duration::from_millis(24),
        );

        let mut expected = String::new();
        for i in 0..200 {
            let chunk = format!("tok{i} ");
            expected.push_str(&chunk);
            coalescer.push(TurnEvent::TextDelta { text: chunk });
        }

        // Wait for the 24ms timer to fire without sending any control event.
        tokio::time::sleep(Duration::from_millis(80)).await;

        let emitted = out.lock().unwrap().clone();
        assert!(
            !emitted.is_empty() && emitted.len() <= 5,
            "expected 200 rapid deltas to coalesce into <= 5 frames, got {}",
            emitted.len()
        );
        let actual: String = emitted
            .into_iter()
            .filter_map(|ev| match ev {
                TurnEvent::TextDelta { text } => Some(text),
                _ => None,
            })
            .collect();
        assert_eq!(actual, expected);
    }
}
