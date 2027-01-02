use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use notify::{Config, Event, EventKind, RecommendedWatcher, RecursiveMode, Watcher};
use tokio::sync::mpsc;
use tokio::task::JoinHandle;
use tokio_util::sync::CancellationToken;

use crate::types::{
    OsEventCallback, OsEventPayload, OsEventTriggerConfig, OsTriggerKind, OsWatcherSpec,
};
use crate::watchers::{is_excluded_watch_path, now_ms, FireRateLimiter};

fn matches_extension(path: &Path, extensions: &[String]) -> bool {
    if extensions.is_empty() {
        return true;
    }
    let Some(ext) = path.extension().and_then(|e| e.to_str()) else {
        return false;
    };
    let clean_ext = ext.trim_start_matches('.').to_ascii_lowercase();
    extensions.iter().any(|allowed| {
        let norm = allowed.trim().trim_start_matches('.').to_ascii_lowercase();
        !norm.is_empty() && norm == clean_ext
    })
}

async fn wait_for_file_stability_and_hash(path: &Path, stability_ms: u32) -> Option<String> {
    let meta1 = tokio::fs::metadata(path).await.ok()?;
    if !meta1.is_file() {
        return None;
    }
    let size1 = meta1.len();
    let delay = Duration::from_millis(u64::from(stability_ms.clamp(25, 10_000)));
    tokio::time::sleep(delay).await;

    let meta2 = tokio::fs::metadata(path).await.ok()?;
    if !meta2.is_file() || meta2.len() != size1 {
        return None;
    }

    // Hash up to the first 1 MiB + length for fast deterministic BLAKE3 dedupe.
    let path_owned = path.to_path_buf();
    tokio::task::spawn_blocking(move || {
        use std::io::Read;
        let mut file = std::fs::File::open(&path_owned).ok()?;
        let mut buf = vec![0u8; 1024 * 1024];
        let n = file.read(&mut buf).ok()?;
        let mut hasher = blake3::Hasher::new();
        hasher.update(path_owned.to_string_lossy().as_bytes());
        hasher.update(&size1.to_le_bytes());
        hasher.update(&buf[..n]);
        Some(hasher.finalize().to_hex().to_string())
    })
    .await
    .ok()
    .flatten()
}

pub(crate) fn spawn_fs_watcher(
    spec: OsWatcherSpec,
    extra_excluded: Vec<PathBuf>,
    limiter: Arc<Mutex<FireRateLimiter>>,
    cancel: CancellationToken,
    on_event: OsEventCallback,
) -> JoinHandle<()> {
    tokio::spawn(async move {
        let OsEventTriggerConfig::FsWatch {
            path,
            recursive,
            extensions,
            stability_ms,
            ..
        } = spec.config
        else {
            return;
        };

        let watch_root = PathBuf::from(path.trim());
        if watch_root.as_os_str().is_empty()
            || !watch_root.exists()
            || is_excluded_watch_path(&watch_root, &extra_excluded)
        {
            return;
        }

        let (tx, mut rx) = mpsc::unbounded_channel::<PathBuf>();
        let watcher_res = RecommendedWatcher::new(
            move |res: Result<Event, notify::Error>| {
                if let Ok(event) = res {
                    if matches!(
                        event.kind,
                        EventKind::Create(_) | EventKind::Modify(_) | EventKind::Any
                    ) {
                        for p in event.paths {
                            let _ = tx.send(p);
                        }
                    }
                }
            },
            Config::default(),
        );

        let Ok(mut watcher) = watcher_res else {
            return;
        };

        let mode = if recursive {
            RecursiveMode::Recursive
        } else {
            RecursiveMode::NonRecursive
        };
        if watcher.watch(&watch_root, mode).is_err() {
            return;
        }

        loop {
            tokio::select! {
                _ = cancel.cancelled() => {
                    drop(watcher);
                    break;
                }
                maybe_path = rx.recv() => {
                    let Some(candidate) = maybe_path else {
                        break;
                    };
                    if is_excluded_watch_path(&candidate, &extra_excluded)
                        || !matches_extension(&candidate, &extensions)
                    {
                        continue;
                    }
                    let Some(hash) = wait_for_file_stability_and_hash(&candidate, stability_ms).await else {
                        continue;
                    };
                    let ts = now_ms();
                    let accepted = limiter
                        .lock()
                        .map(|mut l| l.try_accept(ts, Some(&hash)))
                        .unwrap_or(false);
                    if !accepted {
                        continue;
                    }
                    let file_name = candidate
                        .file_name()
                        .map(|f| f.to_string_lossy().to_string())
                        .unwrap_or_else(|| candidate.to_string_lossy().to_string());
                    on_event(OsEventPayload {
                        schedule_id: spec.schedule_id.clone(),
                        trigger_kind: OsTriggerKind::FsWatch,
                        summary: format!(
                            "File detected in '{}': {} (blake3:{})",
                            watch_root.display(),
                            file_name,
                            &hash[..12]
                        ),
                        dedupe_key: hash,
                        occurred_at_ms: ts,
                    });
                }
            }
        }
    })
}

#[cfg(test)]
mod tests {
    use tempfile::tempdir;

    use crate::watchers::OsWatcherRuntime;

    use super::*;

    #[tokio::test]
    async fn fs_watcher_fires_on_real_file_drop_and_skips_excluded_git_dir() {
        let dir = tempdir().unwrap();
        let git_dir = dir.path().join(".git");
        std::fs::create_dir_all(&git_dir).unwrap();

        let runtime = OsWatcherRuntime::new();
        let (tx, mut rx) = mpsc::unbounded_channel::<OsEventPayload>();

        runtime
            .reconcile(
                vec![OsWatcherSpec {
                    schedule_id: "sched-fs-1".to_string(),
                    name: "Inbox PDF Watcher".to_string(),
                    config: OsEventTriggerConfig::FsWatch {
                        path: dir.path().to_string_lossy().to_string(),
                        recursive: true,
                        extensions: vec!["txt".to_string()],
                        stability_ms: 40,
                        cooldown_secs: 0,
                        max_fires_per_hour: 10,
                    },
                }],
                Vec::new(),
                Arc::new(move |payload| {
                    let _ = tx.send(payload);
                }),
            )
            .await;

        // Give OS watcher a brief moment to register.
        tokio::time::sleep(Duration::from_millis(120)).await;

        // Excluded `.git` file must NOT trigger.
        std::fs::write(git_dir.join("ignored.txt"), "inside git").unwrap();
        // Matching file MUST trigger.
        std::fs::write(dir.path().join("report.txt"), "hello zero-token watcher").unwrap();

        let payload = tokio::time::timeout(Duration::from_secs(5), rx.recv())
            .await
            .expect("expected fs watcher event within 5s")
            .expect("event channel closed");

        assert_eq!(payload.schedule_id, "sched-fs-1");
        assert_eq!(payload.trigger_kind, OsTriggerKind::FsWatch);
        assert!(payload.summary.contains("report.txt"));

        let status = runtime.status().await;
        assert_eq!(status.active_watcher_count, 1);
        assert_eq!(status.total_fired_events, 1);

        runtime.shutdown_all().await;
        assert_eq!(runtime.status().await.active_watcher_count, 0);
    }
}
