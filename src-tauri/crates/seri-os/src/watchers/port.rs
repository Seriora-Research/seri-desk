use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use tokio::net::TcpStream;
use tokio::task::JoinHandle;
use tokio_util::sync::CancellationToken;

use crate::types::{
    OsEventCallback, OsEventPayload, OsEventTriggerConfig, OsTriggerKind, OsWatcherSpec,
    PortTriggerCondition,
};
use crate::watchers::{now_ms, FireRateLimiter};

const PORT_PROBE_INTERVAL: Duration = Duration::from_secs(2);
const PORT_PROBE_TIMEOUT: Duration = Duration::from_millis(350);

async fn is_loopback_port_open(port: u16) -> bool {
    let addr = SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), port);
    matches!(
        tokio::time::timeout(PORT_PROBE_TIMEOUT, TcpStream::connect(addr)).await,
        Ok(Ok(_))
    )
}

pub(crate) fn spawn_port_watcher(
    spec: OsWatcherSpec,
    limiter: Arc<Mutex<FireRateLimiter>>,
    cancel: CancellationToken,
    on_event: OsEventCallback,
) -> JoinHandle<()> {
    tokio::spawn(async move {
        let OsEventTriggerConfig::PortWatch {
            port, trigger_on, ..
        } = spec.config
        else {
            return;
        };
        if port == 0 {
            return;
        }

        let mut prev_open: Option<bool> = None;
        let mut interval = tokio::time::interval(PORT_PROBE_INTERVAL);
        interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);

        loop {
            tokio::select! {
                _ = cancel.cancelled() => break,
                _ = interval.tick() => {
                    let is_open = is_loopback_port_open(port).await;
                    let should_fire = match (prev_open, trigger_on) {
                        (Some(false), PortTriggerCondition::Opened) if is_open => true,
                        (Some(true), PortTriggerCondition::Closed) if !is_open => true,
                        _ => false,
                    };
                    prev_open = Some(is_open);
                    if !should_fire {
                        continue;
                    }
                    let ts = now_ms();
                    let accepted = limiter
                        .lock()
                        .map(|mut l| l.try_accept(ts, None))
                        .unwrap_or(false);
                    if accepted {
                        let verb = match trigger_on {
                            PortTriggerCondition::Opened => "opened",
                            PortTriggerCondition::Closed => "closed",
                        };
                        on_event(OsEventPayload {
                            schedule_id: spec.schedule_id.clone(),
                            trigger_kind: OsTriggerKind::PortWatch,
                            summary: format!("Loopback port 127.0.0.1:{port} {verb}."),
                            dedupe_key: format!("port:{port}:{verb}:{ts}"),
                            occurred_at_ms: ts,
                        });
                    }
                }
            }
        }
    })
}

#[cfg(test)]
mod tests {
    use tokio::net::TcpListener;
    use tokio::sync::mpsc;

    use crate::watchers::OsWatcherRuntime;

    use super::*;

    #[tokio::test]
    async fn port_watcher_detects_loopback_port_closing() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();

        let runtime = OsWatcherRuntime::new();
        let (tx, mut rx) = mpsc::unbounded_channel::<OsEventPayload>();
        runtime
            .reconcile(
                vec![OsWatcherSpec {
                    schedule_id: "sched-port-1".to_string(),
                    name: "Dev Server Down".to_string(),
                    config: OsEventTriggerConfig::PortWatch {
                        port,
                        trigger_on: PortTriggerCondition::Closed,
                        cooldown_secs: 0,
                        max_fires_per_hour: 5,
                    },
                }],
                Vec::new(),
                Arc::new(move |payload| {
                    let _ = tx.send(payload);
                }),
            )
            .await;

        // Wait for baseline probe (open), then drop listener to trigger Closed.
        tokio::time::sleep(Duration::from_millis(500)).await;
        drop(listener);

        let payload = tokio::time::timeout(Duration::from_secs(6), rx.recv())
            .await
            .expect("expected port closed event")
            .expect("channel closed");
        assert_eq!(payload.trigger_kind, OsTriggerKind::PortWatch);
        assert!(payload.summary.contains(&port.to_string()));
        runtime.shutdown_all().await;
    }
}
