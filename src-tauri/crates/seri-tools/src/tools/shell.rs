use std::path::PathBuf;
use std::process::Stdio;
use std::time::{Duration, Instant};

use tokio::io::{AsyncRead, AsyncReadExt};
use tokio::process::Command;
use tokio_util::sync::CancellationToken;

use crate::eol::EolCache;
use crate::error::ToolError;
use crate::truncate::{BoundedHeadTailSink, DEFAULT_MAX_TOOL_RESULT_UTF16};

pub const DEFAULT_SHELL_TIMEOUT_SECS: u64 = 120;
pub const MAX_SHELL_TIMEOUT_SECS: u64 = 600;
const PIPE_DRAIN_GRACE: Duration = Duration::from_secs(2);

#[derive(Debug, Clone)]
pub struct ShellOptions {
    pub command: String,
    pub working_dir: PathBuf,
    pub timeout_secs: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShellOutput {
    pub exit_code: i32,
    pub stdout: String,
    pub stderr: String,
    pub duration_ms: u64,
}

struct EolClearGuard<'a>(&'a EolCache);

impl Drop for EolClearGuard<'_> {
    fn drop(&mut self) {
        self.0.clear();
    }
}

#[cfg(windows)]
mod process_tree {
    use std::ffi::c_void;
    use std::mem::size_of;

    use windows_sys::Win32::Foundation::{CloseHandle, HANDLE};
    use windows_sys::Win32::System::JobObjects::{
        AssignProcessToJobObject, CreateJobObjectW, JobObjectExtendedLimitInformation,
        SetInformationJobObject, TerminateJobObject, JOBOBJECT_EXTENDED_LIMIT_INFORMATION,
        JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
    };

    pub const CREATE_NO_WINDOW: u32 = 0x0800_0000;

    pub struct ProcessTreeGuard {
        job: HANDLE,
    }

    // SAFETY: Win32 job object handles are process-wide kernel handles safe to send across threads.
    unsafe impl Send for ProcessTreeGuard {}

    impl ProcessTreeGuard {
        pub fn attach(child: &tokio::process::Child) -> Option<Self> {
            let raw_proc = child.raw_handle()?;
            let job = unsafe { CreateJobObjectW(std::ptr::null(), std::ptr::null()) };
            if job.is_null() {
                return None;
            }

            let mut info: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = unsafe { std::mem::zeroed() };
            info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;

            let configured = unsafe {
                SetInformationJobObject(
                    job,
                    JobObjectExtendedLimitInformation,
                    (&info as *const JOBOBJECT_EXTENDED_LIMIT_INFORMATION).cast::<c_void>(),
                    size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
                )
            };
            if configured == 0 {
                unsafe {
                    CloseHandle(job);
                }
                return None;
            }

            let assigned = unsafe { AssignProcessToJobObject(job, raw_proc as HANDLE) };
            if assigned == 0 {
                unsafe {
                    CloseHandle(job);
                }
                return None;
            }

            Some(Self { job })
        }

        pub fn kill_tree(&self) {
            if !self.job.is_null() {
                unsafe {
                    TerminateJobObject(self.job, 1);
                }
            }
        }
    }

    impl Drop for ProcessTreeGuard {
        fn drop(&mut self) {
            if !self.job.is_null() {
                unsafe {
                    CloseHandle(self.job);
                }
                self.job = std::ptr::null_mut();
            }
        }
    }
}

#[cfg(unix)]
mod process_tree {
    pub struct ProcessTreeGuard {
        pgid: Option<libc::pid_t>,
    }

    impl ProcessTreeGuard {
        pub fn attach(child: &tokio::process::Child) -> Option<Self> {
            let pgid = child.id().and_then(|pid| libc::pid_t::try_from(pid).ok());
            Some(Self { pgid })
        }

        pub fn kill_tree(&self) {
            if let Some(pgid) = self.pgid {
                if pgid > 0 {
                    unsafe {
                        libc::kill(-pgid, libc::SIGKILL);
                    }
                }
            }
        }
    }

    impl Drop for ProcessTreeGuard {
        fn drop(&mut self) {
            self.kill_tree();
        }
    }
}

async fn drain_bounded<R>(mut reader: R, max_utf16: usize) -> String
where
    R: AsyncRead + Unpin,
{
    let mut sink = BoundedHeadTailSink::new(max_utf16);
    let mut buf = [0u8; 8192];
    loop {
        match reader.read(&mut buf).await {
            Ok(0) | Err(_) => break,
            Ok(n) => sink.push_bytes(&buf[..n]),
        }
    }
    sink.finish()
}

pub(crate) use process_tree::ProcessTreeGuard;

pub(crate) fn build_shell_command(command: &str, working_dir: &std::path::Path) -> Command {
    #[cfg(windows)]
    {
        let mut cmd = Command::new("powershell.exe");
        cmd.args(["-NonInteractive", "-NoProfile", "-Command", command]);
        cmd.creation_flags(process_tree::CREATE_NO_WINDOW);
        cmd.current_dir(working_dir);
        cmd.stdin(Stdio::null());
        cmd.stdout(Stdio::piped());
        cmd.stderr(Stdio::piped());
        cmd
    }

    #[cfg(unix)]
    {
        let shell_bin = if std::path::Path::new("/bin/bash").exists() {
            "/bin/bash"
        } else {
            "/bin/sh"
        };
        let mut cmd = Command::new(shell_bin);
        cmd.args(["-c", command]);
        cmd.current_dir(working_dir);
        cmd.stdin(Stdio::null());
        cmd.stdout(Stdio::piped());
        cmd.stderr(Stdio::piped());
        unsafe {
            cmd.pre_exec(|| {
                if libc::setsid() == -1 {
                    return Err(std::io::Error::last_os_error());
                }
                Ok(())
            });
        }
        cmd
    }
}

pub async fn run_shell(
    options: ShellOptions,
    eol_cache: &EolCache,
    cancel: CancellationToken,
) -> Result<ShellOutput, ToolError> {
    if cancel.is_cancelled() {
        return Err(ToolError::Cancelled);
    }
    if options.command.trim().is_empty() {
        return Err(ToolError::InvalidInput(
            "shell command must not be empty".to_string(),
        ));
    }
    if !options.working_dir.is_dir() {
        return Err(ToolError::InvalidInput(format!(
            "shell working directory does not exist: \"{}\"",
            options.working_dir.display()
        )));
    }

    let _eol_clear = EolClearGuard(eol_cache);
    let timeout_secs = options
        .timeout_secs
        .unwrap_or(DEFAULT_SHELL_TIMEOUT_SECS)
        .clamp(1, MAX_SHELL_TIMEOUT_SECS);
    let started = Instant::now();

    let mut cmd = build_shell_command(&options.command, &options.working_dir);
    let mut child = cmd.spawn()?;
    let tree_guard = process_tree::ProcessTreeGuard::attach(&child);

    let stdout_task = child
        .stdout
        .take()
        .map(|out| tokio::spawn(drain_bounded(out, DEFAULT_MAX_TOOL_RESULT_UTF16)));
    let stderr_task = child
        .stderr
        .take()
        .map(|err| tokio::spawn(drain_bounded(err, DEFAULT_MAX_TOOL_RESULT_UTF16)));

    let timeout = tokio::time::sleep(Duration::from_secs(timeout_secs));
    tokio::pin!(timeout);

    enum WaitOutcome {
        Exited(std::io::Result<std::process::ExitStatus>),
        TimedOut,
        Cancelled,
    }

    let wait_outcome = tokio::select! {
        biased;
        () = cancel.cancelled() => WaitOutcome::Cancelled,
        () = &mut timeout => WaitOutcome::TimedOut,
        status = child.wait() => WaitOutcome::Exited(status),
    };

    match wait_outcome {
        WaitOutcome::Cancelled => {
            if let Some(guard) = &tree_guard {
                guard.kill_tree();
            }
            let _ = child.start_kill();
            drop(tree_guard);
            let _ = child.wait().await;
            if let Some(task) = stdout_task {
                task.abort();
            }
            if let Some(task) = stderr_task {
                task.abort();
            }
            Err(ToolError::Cancelled)
        }
        WaitOutcome::TimedOut => {
            if let Some(guard) = &tree_guard {
                guard.kill_tree();
            }
            let _ = child.start_kill();
            drop(tree_guard);
            let _ = child.wait().await;
            if let Some(task) = stdout_task {
                task.abort();
            }
            if let Some(task) = stderr_task {
                task.abort();
            }
            Err(ToolError::TimedOut {
                limit_secs: timeout_secs,
            })
        }
        WaitOutcome::Exited(status_res) => {
            let status = status_res?;
            let stdout = match stdout_task {
                Some(task) => match tokio::time::timeout(PIPE_DRAIN_GRACE, task).await {
                    Ok(Ok(s)) => s,
                    _ => String::new(),
                },
                None => String::new(),
            };
            let stderr = match stderr_task {
                Some(task) => match tokio::time::timeout(PIPE_DRAIN_GRACE, task).await {
                    Ok(Ok(s)) => s,
                    _ => String::new(),
                },
                None => String::new(),
            };
            drop(tree_guard);

            Ok(ShellOutput {
                exit_code: status.code().unwrap_or(-1),
                stdout,
                stderr,
                duration_ms: u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX),
            })
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::*;
    use crate::eol::EolKind;
    use tempfile::TempDir;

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

    #[tokio::test]
    async fn captures_stdout_stderr_and_clears_eol_cache_on_finish() {
        let dir = TempDir::new().unwrap();
        let cache = EolCache::new();
        let tracked = dir.path().join("sample.txt");
        cache.set(&tracked, EolKind::CrLf, None);
        let before_epoch = cache.epoch();

        #[cfg(windows)]
        let command = "Write-Output 'hello-out'; [Console]::Error.WriteLine('hello-err')";
        #[cfg(unix)]
        let command = "echo hello-out; echo hello-err >&2";

        let out = run_shell(
            ShellOptions {
                command: command.to_string(),
                working_dir: dir.path().to_path_buf(),
                timeout_secs: Some(30),
            },
            &cache,
            CancellationToken::new(),
        )
        .await
        .unwrap();

        assert_eq!(out.exit_code, 0);
        assert!(out.stdout.contains("hello-out"), "stdout: {:?}", out.stdout);
        assert!(out.stderr.contains("hello-err"), "stderr: {:?}", out.stderr);
        assert_eq!(cache.get(&tracked), None);
        assert!(cache.epoch() > before_epoch);
    }

    #[tokio::test]
    async fn enforces_timeout_and_clears_eol_cache() {
        let dir = TempDir::new().unwrap();
        let cache = EolCache::new();
        cache.set(&dir.path().join("a.rs"), EolKind::Lf, None);

        #[cfg(windows)]
        let command = "Start-Sleep -Seconds 30";
        #[cfg(unix)]
        let command = "sleep 30";

        let err = run_shell(
            ShellOptions {
                command: command.to_string(),
                working_dir: dir.path().to_path_buf(),
                timeout_secs: Some(1),
            },
            &cache,
            CancellationToken::new(),
        )
        .await
        .unwrap_err();

        assert!(matches!(err, ToolError::TimedOut { limit_secs: 1 }));
        assert_eq!(cache.get(&dir.path().join("a.rs")), None);
    }

    #[tokio::test]
    async fn kills_entire_process_tree_including_grandchild_on_cancel() {
        let dir = TempDir::new().unwrap();
        let pid_file = dir.path().join("grandchild.pid");
        let cache = Arc::new(EolCache::new());
        let cancel = CancellationToken::new();

        #[cfg(windows)]
        let command = format!(
            "$p = Start-Process -NoNewWindow -PassThru powershell.exe -ArgumentList '-NoProfile','-Command','Start-Sleep -Seconds 60'; Set-Content -Path '{}' -Value $p.Id; Start-Sleep -Seconds 60",
            pid_file.display()
        );
        #[cfg(unix)]
        let command = format!("sleep 60 & echo $! > '{}'; wait", pid_file.display());

        let cancel_clone = cancel.clone();
        let cache_clone = Arc::clone(&cache);
        let work_dir = dir.path().to_path_buf();
        let handle = tokio::spawn(async move {
            run_shell(
                ShellOptions {
                    command,
                    working_dir: work_dir,
                    timeout_secs: Some(60),
                },
                &cache_clone,
                cancel_clone,
            )
            .await
        });

        let mut grandchild_pid: Option<u32> = None;
        for _ in 0..100 {
            if let Ok(raw) = std::fs::read_to_string(&pid_file) {
                if let Ok(pid) = raw.trim().parse::<u32>() {
                    grandchild_pid = Some(pid);
                    break;
                }
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }

        let pid = grandchild_pid.expect("grandchild process should have written its PID");
        assert!(
            is_pid_alive(pid),
            "grandchild PID {pid} should be alive before cancel"
        );

        cancel.cancel();
        let result = handle.await.unwrap();
        assert!(matches!(result, Err(ToolError::Cancelled)));

        let mut dead = false;
        for _ in 0..40 {
            if !is_pid_alive(pid) {
                dead = true;
                break;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        assert!(
            dead,
            "grandchild PID {pid} should be terminated by process-tree kill"
        );
    }
}
