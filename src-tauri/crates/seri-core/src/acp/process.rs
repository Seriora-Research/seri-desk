use std::collections::VecDeque;
use std::process::Stdio;
use std::sync::{Arc, Mutex};

use seri_storage::redact::redact_text;
use tokio::io::{AsyncRead, AsyncReadExt};
use tokio::process::{Child, Command};

use crate::acp::types::{AcpError, AcpSpawnSpec};

const MAX_STDERR_BYTES: usize = 16 * 1024;

#[derive(Debug, Default, Clone)]
pub struct StderrRingBuffer {
    inner: Arc<Mutex<VecDeque<u8>>>,
}

impl StderrRingBuffer {
    pub fn push_bytes(&self, bytes: &[u8]) {
        if bytes.is_empty() {
            return;
        }
        let mut guard = self.inner.lock().expect("stderr ring lock");
        if bytes.len() >= MAX_STDERR_BYTES {
            guard.clear();
            let start = bytes.len() - MAX_STDERR_BYTES;
            guard.extend(&bytes[start..]);
            return;
        }
        let overflow = (guard.len() + bytes.len()).saturating_sub(MAX_STDERR_BYTES);
        if overflow > 0 {
            guard.drain(..overflow);
        }
        guard.extend(bytes);
    }

    pub fn redacted_tail(&self) -> String {
        let raw = {
            let guard = self.inner.lock().expect("stderr ring lock");
            let bytes: Vec<u8> = guard.iter().copied().collect();
            String::from_utf8_lossy(&bytes).into_owned()
        };
        redact_text(raw.trim()).text
    }
}

pub fn spawn_stderr_drain<R>(mut reader: R, buffer: StderrRingBuffer)
where
    R: AsyncRead + Unpin + Send + 'static,
{
    tokio::spawn(async move {
        let mut chunk = [0u8; 4096];
        loop {
            match reader.read(&mut chunk).await {
                Ok(0) | Err(_) => break,
                Ok(n) => buffer.push_bytes(&chunk[..n]),
            }
        }
    });
}

#[cfg(windows)]
mod os_tree {
    use std::ffi::c_void;
    use std::mem::size_of;

    use windows_sys::Win32::Foundation::{CloseHandle, HANDLE};
    use windows_sys::Win32::System::JobObjects::{
        AssignProcessToJobObject, CreateJobObjectW, JobObjectExtendedLimitInformation,
        SetInformationJobObject, TerminateJobObject, JOBOBJECT_EXTENDED_LIMIT_INFORMATION,
        JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
    };

    pub const CREATE_NO_WINDOW: u32 = 0x0800_0000;

    pub struct AcpProcessTreeGuard {
        job: HANDLE,
    }

    // SAFETY: Win32 job object handles are process-wide kernel handles safe to send/sync behind Mutex.
    unsafe impl Send for AcpProcessTreeGuard {}
    unsafe impl Sync for AcpProcessTreeGuard {}

    impl AcpProcessTreeGuard {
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

    impl Drop for AcpProcessTreeGuard {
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
mod os_tree {
    pub struct AcpProcessTreeGuard {
        pgid: Option<libc::pid_t>,
    }

    impl AcpProcessTreeGuard {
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
}

pub use os_tree::AcpProcessTreeGuard;

pub struct SpawnedAcpChild {
    pub child: Child,
    pub tree_guard: Option<AcpProcessTreeGuard>,
}

pub fn spawn_acp_process(spec: &AcpSpawnSpec) -> Result<SpawnedAcpChild, AcpError> {
    if spec.program.as_os_str().is_empty() {
        return Err(AcpError::InvalidInput(
            "ACP binary path must not be empty".to_string(),
        ));
    }

    let mut cmd = Command::new(&spec.program);
    cmd.args(&spec.args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);

    if let Some(cwd) = &spec.cwd {
        cmd.current_dir(cwd);
    }
    for (k, v) in &spec.env {
        cmd.env(k, v);
    }

    #[cfg(windows)]
    {
        cmd.creation_flags(os_tree::CREATE_NO_WINDOW);
    }

    #[cfg(unix)]
    {
        // Place the ACP child in its own process group so shutdown kills all descendants cleanly.
        unsafe {
            cmd.pre_exec(|| {
                libc::setpgid(0, 0);
                Ok(())
            });
        }
    }

    let child = cmd.spawn().map_err(|err| {
        AcpError::SpawnFailed(format!(
            "failed to start '{}': {err}",
            spec.program.display()
        ))
    })?;
    let tree_guard = AcpProcessTreeGuard::attach(&child);
    Ok(SpawnedAcpChild { child, tree_guard })
}
