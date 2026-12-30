use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use seri_terminal::manager::validate_structured_command;
use seri_terminal::{
    CreateTerminalRequest, TerminalError, TerminalHandoffReason, TerminalKind, TerminalLeaseState,
    TerminalManager, TerminalReadRequest, TerminalReadView, TerminalScope, TerminalSignal,
    TerminalSize, TerminalStreamEvent, TerminalStreamSink, TerminalWaitRequest,
    TerminalWaitTrigger,
};
use tempfile::TempDir;
use tokio::net::TcpListener;
use tokio_util::sync::CancellationToken;

struct RecordingSink {
    events: Mutex<Vec<TerminalStreamEvent>>,
}

impl RecordingSink {
    fn new() -> Arc<Self> {
        Arc::new(Self {
            events: Mutex::new(Vec::new()),
        })
    }

    fn snapshot_events(&self) -> Vec<TerminalStreamEvent> {
        self.events.lock().expect("sink lock").clone()
    }
}

impl TerminalStreamSink for RecordingSink {
    fn send(&self, event: TerminalStreamEvent) -> Result<(), TerminalError> {
        self.events.lock().expect("sink lock").push(event);
        Ok(())
    }
}

#[cfg(windows)]
fn is_pid_alive(pid: u32) -> bool {
    use windows_sys::Win32::Foundation::{CloseHandle, STATUS_PENDING};
    use windows_sys::Win32::System::Threading::{
        GetExitCodeProcess, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION,
    };

    let handle = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) };
    if handle.is_null() {
        return false;
    }
    let mut exit_code: u32 = 0;
    let ok = unsafe { GetExitCodeProcess(handle, &mut exit_code) };
    unsafe {
        CloseHandle(handle);
    }
    ok != 0 && exit_code == STATUS_PENDING as u32
}

#[cfg(unix)]
fn is_pid_alive(pid: u32) -> bool {
    let Ok(pid_t) = libc::pid_t::try_from(pid) else {
        return false;
    };
    let rc = unsafe { libc::kill(pid_t, 0) };
    if rc == 0 {
        return true;
    }
    !matches!(
        std::io::Error::last_os_error().raw_os_error(),
        Some(libc::ESRCH)
    )
}

fn base_request(work_dir: &std::path::Path, kind: TerminalKind) -> CreateTerminalRequest {
    CreateTerminalRequest {
        project_id: "proj-test".to_string(),
        session_id: Some("sess-1".to_string()),
        subagent_run_id: None,
        scope: TerminalScope::Session,
        kind,
        label: None,
        working_dir: work_dir.to_path_buf(),
        shell_id: None,
        command: None,
        size: TerminalSize::default(),
        user_owned: false,
        load_user_profile: false,
        allow_wsl_for_agent: false,
        os_containment_enabled: true,
        workspace_roots: vec![work_dir.to_path_buf()],
        protected_system_roots: Vec::new(),
        worker_label: None,
        worktree_branch: None,
        extra_env: BTreeMap::new(),
        custom_shell: None,
    }
}

#[tokio::test]
async fn real_pty_shell_runs_utf8_command_redacts_secrets_resizes_and_closes_cleanly() {
    let runtime_dir = TempDir::new().unwrap();
    let work_dir = TempDir::new().unwrap();
    let manager = Arc::new(TerminalManager::new(runtime_dir.path().to_path_buf()));

    // Zero terminals at idle startup
    assert!(manager.list(None).is_empty());

    let meta = manager
        .open(base_request(work_dir.path(), TerminalKind::Shell))
        .expect("open interactive shell PTY");

    // Wait for initial shell prompt to settle
    let ready = manager
        .wait_for(
            &meta.id,
            Some("sess-1"),
            TerminalWaitRequest {
                until_prompt: true,
                timeout_secs: Some(15),
                ..Default::default()
            },
            CancellationToken::new(),
            None,
            &[],
        )
        .await
        .expect("wait for prompt");
    assert_eq!(ready.trigger, TerminalWaitTrigger::PromptReady);

    // Resize PTY and verify updated grid dimensions
    manager
        .resize(
            &meta.id,
            TerminalSize {
                cols: 100,
                rows: 30,
            },
        )
        .expect("resize PTY");
    assert_eq!(
        manager.get_meta(&meta.id).unwrap().size,
        TerminalSize {
            cols: 100,
            rows: 30
        }
    );

    // Dispatch structured command emitting UTF-8 + a synthetic secret token
    #[cfg(windows)]
    let cmd = "Write-Output 'SERI_PTY_OK_αβγ_42 ghp_1234567890abcdefghij1234567890abcdef'";
    #[cfg(unix)]
    let cmd = "printf 'SERI_PTY_OK_αβγ_42 ghp_1234567890abcdefghij1234567890abcdef\\n'";

    manager
        .dispatch_agent_command(&meta.id, "sess-1", cmd, None, None)
        .expect("dispatch command");

    let outcome = manager
        .wait_for(
            &meta.id,
            Some("sess-1"),
            TerminalWaitRequest {
                until_pattern: Some("SERI_PTY_OK_".to_string()),
                timeout_secs: Some(15),
                ..Default::default()
            },
            CancellationToken::new(),
            None,
            &[],
        )
        .await
        .expect("wait for output pattern");

    assert_eq!(outcome.trigger, TerminalWaitTrigger::PatternMatched);
    assert!(
        outcome.snapshot.content.contains("SERI_PTY_OK_"),
        "expected marker in snapshot: {:?}",
        outcome.snapshot.content
    );
    assert!(
        !outcome
            .snapshot
            .content
            .contains("ghp_1234567890abcdefghij1234567890abcdef"),
        "secret token must be redacted in terminal snapshot: {:?}",
        outcome.snapshot.content
    );

    manager.shutdown_all().await;
    assert!(manager.list(None).is_empty());
}

#[tokio::test]
async fn real_pty_flood_applies_watermark_backpressure_and_resyncs_via_snapshot() {
    let runtime_dir = TempDir::new().unwrap();
    let work_dir = TempDir::new().unwrap();
    let manager = Arc::new(TerminalManager::new(runtime_dir.path().to_path_buf()));

    let mut req = base_request(work_dir.path(), TerminalKind::Task);
    #[cfg(windows)]
    {
        req.command = Some(
            "Start-Sleep -Milliseconds 150; 1..6000 | ForEach-Object { Write-Output ('FLOOD_LINE_' + $_ + '_PADDING_0123456789012345678901234567890123456789') }"
                .to_string(),
        );
    }
    #[cfg(unix)]
    {
        req.command = Some(
            "(sleep 0.2 2>/dev/null || sleep 1); i=1; while [ $i -le 7500 ]; do echo \"FLOOD_LINE_${i}_PADDING_0123456789012345678901234567890123456789\"; i=$((i+1)); done"
                .to_string(),
        );
    }

    let meta = manager.open(req).expect("open flood task PTY");
    let sink = RecordingSink::new();
    manager
        .attach_stream(
            &meta.id,
            TerminalSize::default(),
            Arc::clone(&sink) as Arc<dyn TerminalStreamSink>,
        )
        .expect("attach sink");

    // Wait for process to finish WITHOUT acknowledging bytes so high-watermark trips
    // while proving the running process STILL completes with zero deadlock.
    let wait_res = manager
        .wait_for(
            &meta.id,
            Some("sess-1"),
            TerminalWaitRequest {
                until_exit: true,
                timeout_secs: Some(30),
                ..Default::default()
            },
            CancellationToken::new(),
            None,
            &[],
        )
        .await
        .expect("flood process should exit cleanly without deadlocking");

    assert_eq!(wait_res.trigger, TerminalWaitTrigger::Exited);
    assert_eq!(wait_res.exit_code, Some(0));

    // Now ACK all in-flight bytes and confirm a lossless Snapshot resync event is emitted.
    let events_before = sink.snapshot_events();
    let total_sent: u32 = events_before
        .iter()
        .filter_map(|e| match e {
            TerminalStreamEvent::DeltaUtf8 { byte_len, .. }
            | TerminalStreamEvent::DeltaB64 { byte_len, .. } => Some(*byte_len),
            _ => None,
        })
        .sum();
    manager
        .ack_stream(&meta.id, 999, total_sent.max(512 * 1024))
        .expect("ack stream");

    let events_after = sink.snapshot_events();
    let resync_snapshot = events_after.iter().find(|e| {
        matches!(
            e,
            TerminalStreamEvent::Snapshot { dropped_bytes, .. } if *dropped_bytes > 0
        )
    });
    assert!(
        resync_snapshot.is_some(),
        "expected backpressure resync Snapshot with dropped_bytes > 0 after ACK; events count = {}",
        events_after.len()
    );

    manager.shutdown_all().await;
}

#[tokio::test]
async fn close_all_under_root_kills_grandchild_tree_and_releases_directory_locks() {
    let runtime_dir = TempDir::new().unwrap();
    let work_dir = TempDir::new().unwrap();
    let root_path = work_dir.path().to_path_buf();
    let pid_file = root_path.join("grandchild.pid");

    let manager = Arc::new(TerminalManager::new(runtime_dir.path().to_path_buf()));
    let mut req = base_request(&root_path, TerminalKind::Task);
    #[cfg(windows)]
    {
        req.command = Some(format!(
            "$p = Start-Process -NoNewWindow -PassThru powershell.exe -ArgumentList '-NoProfile','-Command','Start-Sleep -Seconds 60'; Set-Content -Path '{}' -Value $p.Id; Start-Sleep -Seconds 60",
            pid_file.display()
        ));
    }
    #[cfg(unix)]
    {
        req.command = Some(format!(
            "sleep 60 & echo $! > '{}'; wait",
            pid_file.display()
        ));
    }

    let _meta = manager.open(req).expect("spawn task with grandchild");

    let mut grandchild_pid: Option<u32> = None;
    for _ in 0..120 {
        if let Ok(raw) = std::fs::read_to_string(&pid_file) {
            if let Ok(pid) = raw.trim().parse::<u32>() {
                grandchild_pid = Some(pid);
                break;
            }
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    let pid = grandchild_pid.expect("grandchild process should have written PID");
    assert!(is_pid_alive(pid), "grandchild PID {pid} should be alive");

    // Close all terminals rooted in `root_path` (worktree teardown barrier)
    manager.close_all_under_root(&root_path).await;
    assert!(manager.list(None).is_empty());

    let mut dead = false;
    for _ in 0..60 {
        if !is_pid_alive(pid) {
            dead = true;
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    assert!(
        dead,
        "grandchild PID {pid} must be reaped cleanly with zero orphans"
    );

    // Dropping TempDir verifies Windows directory handle lock was fully released.
    drop(work_dir);
    assert!(
        !root_path.exists(),
        "working directory should be removable immediately after terminal teardown"
    );
}

#[tokio::test]
async fn lease_fencing_protects_private_tabs_and_blocks_stale_epochs() {
    let runtime_dir = TempDir::new().unwrap();
    let work_dir = TempDir::new().unwrap();
    let manager = Arc::new(TerminalManager::new(runtime_dir.path().to_path_buf()));

    // 1. Structured command input validation rejects control chars / ESC / backspace
    assert!(validate_structured_command("echo hi").is_ok());
    assert!(validate_structured_command("rm -r\x08f /").is_err());
    assert!(validate_structured_command("echo \x1b[31mhi").is_err());
    assert!(validate_structured_command("echo \x7f").is_err());

    // 2. Manual user tab is private by default (allow_agent_observe = false)
    let mut user_req = base_request(work_dir.path(), TerminalKind::Shell);
    user_req.user_owned = true;
    let user_meta = manager.open(user_req).expect("open user terminal");
    assert!(matches!(
        user_meta.lease,
        TerminalLeaseState::UserOwned {
            allow_agent_observe: false,
            ..
        }
    ));
    let screen_req = TerminalReadRequest {
        view: TerminalReadView::Screen,
        limit_lines: 50,
        advance_cursor: false,
        ..Default::default()
    };
    let denied = manager.read_snapshot(&user_meta.id, Some("sess-1"), &screen_req, &[]);
    assert!(matches!(denied, Err(TerminalError::PermissionDenied(_))));

    // Sharing enables agent read-only observation, still blocking agent writes
    manager
        .set_user_share_with_agent(&user_meta.id, true)
        .expect("share user terminal");
    assert!(manager
        .read_snapshot(&user_meta.id, Some("sess-1"), &screen_req, &[])
        .is_ok());

    // 3. Agent terminal takeover bumps lease_epoch and fences stale writes
    let agent_meta = manager
        .open(base_request(work_dir.path(), TerminalKind::Shell))
        .expect("open agent terminal");
    assert!(matches!(
        manager.dispatch_user_input(&agent_meta.id, Some(1), b"x"),
        Err(TerminalError::LeaseConflict(_))
    ));

    let taken = manager.take_control(&agent_meta.id).expect("take control");
    assert!(taken.lease.epoch() > agent_meta.lease.epoch());
    assert!(matches!(
        manager.dispatch_user_input(&agent_meta.id, Some(1), b"x"),
        Err(TerminalError::LeaseConflict(_))
    ));
    assert!(matches!(
        manager.dispatch_agent_command(&agent_meta.id, "sess-1", "echo nope", None, None),
        Err(TerminalError::LeaseConflict(_))
    ));

    // Pause for secret handoff -> secret_blind quarantine -> hand back to agent
    let paused = manager
        .pause_for_human(
            &agent_meta.id,
            "sess-1",
            "int-1".to_string(),
            TerminalHandoffReason::SecretPrompt,
            true,
        )
        .expect("pause for human");
    assert!(paused.lease.is_secret_blind());

    let handed = manager
        .hand_back_to_agent(&agent_meta.id, "sess-1")
        .expect("hand back");
    assert!(!handed.lease.is_secret_blind());
    let snap = manager
        .read_snapshot(&agent_meta.id, Some("sess-1"), &screen_req, &[])
        .unwrap();
    assert!(snap.content.contains("secret entry completed by user"));

    manager.shutdown_all().await;
}

#[tokio::test]
async fn wait_for_port_open_wakes_on_real_loopback_listener() {
    let runtime_dir = TempDir::new().unwrap();
    let work_dir = TempDir::new().unwrap();
    let manager = Arc::new(TerminalManager::new(runtime_dir.path().to_path_buf()));

    let meta = manager
        .open(base_request(work_dir.path(), TerminalKind::Shell))
        .expect("open shell");

    // Pick a guaranteed free ephemeral port, release briefly, then bind asynchronously.
    let probe = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let port = probe.local_addr().unwrap().port();
    drop(probe);

    let server = tokio::spawn(async move {
        tokio::time::sleep(Duration::from_millis(150)).await;
        let _listener = TcpListener::bind(("127.0.0.1", port)).await.unwrap();
        tokio::time::sleep(Duration::from_secs(2)).await;
    });

    let outcome = manager
        .wait_for(
            &meta.id,
            Some("sess-1"),
            TerminalWaitRequest {
                until_port_open: Some(port),
                timeout_secs: Some(5),
                ..Default::default()
            },
            CancellationToken::new(),
            None,
            &[],
        )
        .await
        .expect("wait for loopback port");

    assert_eq!(outcome.trigger, TerminalWaitTrigger::PortOpen);
    server.abort();
    manager.shutdown_all().await;
}

#[tokio::test]
async fn sigint_interrupts_running_command_and_preserves_persistent_shell_and_sanitized_env() {
    let runtime_dir = TempDir::new().unwrap();
    let work_dir = TempDir::new().unwrap();
    let manager = Arc::new(TerminalManager::new(runtime_dir.path().to_path_buf()));

    let meta = manager
        .open(base_request(work_dir.path(), TerminalKind::Shell))
        .expect("open interactive shell");

    let ready = manager
        .wait_for(
            &meta.id,
            Some("sess-1"),
            TerminalWaitRequest {
                until_prompt: true,
                timeout_secs: Some(15),
                ..Default::default()
            },
            CancellationToken::new(),
            None,
            &[],
        )
        .await
        .expect("wait for initial prompt");
    assert_eq!(ready.trigger, TerminalWaitTrigger::PromptReady);

    // Start a long sleep inside the persistent shell
    #[cfg(windows)]
    let sleep_cmd = "Start-Sleep -Seconds 30";
    #[cfg(unix)]
    let sleep_cmd = "sleep 30";

    manager
        .dispatch_agent_command(&meta.id, "sess-1", sleep_cmd, None, None)
        .expect("dispatch sleep");
    tokio::time::sleep(Duration::from_millis(350)).await;

    // Send Ctrl+C (SIGINT) — should interrupt the sleep while keeping the shell alive
    manager
        .send_signal(&meta.id, TerminalSignal::Sigint)
        .expect("send sigint");

    let back_to_prompt = manager
        .wait_for(
            &meta.id,
            Some("sess-1"),
            TerminalWaitRequest {
                until_prompt: true,
                timeout_secs: Some(10),
                ..Default::default()
            },
            CancellationToken::new(),
            None,
            &[],
        )
        .await
        .expect("shell should return to prompt after SIGINT");
    assert_eq!(back_to_prompt.trigger, TerminalWaitTrigger::PromptReady);

    // Prove shell is still alive and check sanitized agent PTY environment vars
    #[cfg(windows)]
    let env_cmd = "Write-Output \"ALIVE TERM_PROG=$($env:TERM_PROGRAM) PAGER=$($env:PAGER)\"";
    #[cfg(unix)]
    let env_cmd = "printf 'ALIVE TERM_PROG=%s PAGER=%s\\n' \"$TERM_PROGRAM\" \"$PAGER\"";

    manager
        .dispatch_agent_command(&meta.id, "sess-1", env_cmd, None, None)
        .expect("dispatch follow-up command");

    let env_res = manager
        .wait_for(
            &meta.id,
            Some("sess-1"),
            TerminalWaitRequest {
                until_pattern: Some("ALIVE TERM_PROG=SeriDesktop PAGER=cat".to_string()),
                timeout_secs: Some(10),
                ..Default::default()
            },
            CancellationToken::new(),
            None,
            &[],
        )
        .await
        .expect("shell should execute follow-up command with sanitized agent env");
    assert_eq!(env_res.trigger, TerminalWaitTrigger::PatternMatched);

    manager.shutdown_all().await;
}
