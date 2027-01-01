use std::collections::VecDeque;
use std::process::Stdio;
use std::sync::{Arc, Mutex};

use seri_storage::redact::redact_text;
use tokio::io::{AsyncRead, AsyncReadExt};
use tokio::process::{Child, Command};

use crate::acp::types::{AcpError, AcpSpawnSpec};
use crate::process::ProcessTreeGuard;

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

pub struct SpawnedAcpChild {
    pub child: Child,
    pub tree_guard: Option<ProcessTreeGuard>,
}

pub fn spawn_acp_process(spec: &AcpSpawnSpec) -> Result<SpawnedAcpChild, AcpError> {
    if spec.program.as_os_str().is_empty() {
        return Err(AcpError::InvalidInput(
            "ACP binary path must not be empty".to_string(),
        ));
    }

    #[cfg(windows)]
    let mut cmd = {
        let is_batch_shim = spec
            .program
            .extension()
            .and_then(|ext| ext.to_str())
            .is_some_and(|ext| ext.eq_ignore_ascii_case("cmd") || ext.eq_ignore_ascii_case("bat"));
        if is_batch_shim {
            let mut c = Command::new("cmd.exe");
            c.arg("/C").arg(&spec.program).args(&spec.args);
            c
        } else {
            let mut c = Command::new(&spec.program);
            c.args(&spec.args);
            c
        }
    };

    #[cfg(not(windows))]
    let mut cmd = {
        let mut c = Command::new(&spec.program);
        c.args(&spec.args);
        c
    };

    cmd.stdin(Stdio::piped())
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
        cmd.creation_flags(crate::process::CREATE_NO_WINDOW);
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
    let tree_guard = ProcessTreeGuard::attach(&child);
    Ok(SpawnedAcpChild { child, tree_guard })
}
