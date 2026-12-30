use std::ffi::CStr;
use std::fs::File;
use std::io::{Read, Write};
use std::os::fd::{AsRawFd, FromRawFd, RawFd};
use std::os::unix::process::CommandExt;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use seri_core::{apply_sanitized_env_to_std_command, ProcessTreeGuard};

use crate::error::TerminalError;
use crate::pty::{OsForegroundInfo, PtyController, PtyReader, PtySpawnSpec, SpawnedPty};
use crate::types::{TerminalSignal, TerminalSize};

static PTSNAME_LOCK: Mutex<()> = Mutex::new(());

struct UnixPtyReader {
    master_read: File,
}

impl PtyReader for UnixPtyReader {
    fn read_chunk(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        loop {
            match self.master_read.read(buf) {
                Ok(n) => return Ok(n),
                Err(err) if err.kind() == std::io::ErrorKind::Interrupted => continue,
                // Linux PTY master returns EIO once all slave fds are closed.
                Err(err) if err.raw_os_error() == Some(libc::EIO) => return Ok(0),
                Err(err) => return Err(err),
            }
        }
    }
}

struct UnixPtyMutable {
    master_write: Option<File>,
    child: Child,
    current_size: TerminalSize,
    tree_guard: Option<ProcessTreeGuard>,
    closed: bool,
}

struct UnixPtyController {
    shell_pid: u32,
    inner: Mutex<UnixPtyMutable>,
}

impl Drop for UnixPtyController {
    fn drop(&mut self) {
        let flag = AtomicBool::new(true);
        self.terminate_and_close(&flag);
    }
}

impl PtyController for UnixPtyController {
    fn root_pid(&self) -> u32 {
        self.shell_pid
    }

    fn write_bytes(&self, bytes: &[u8]) -> Result<(), TerminalError> {
        if bytes.is_empty() {
            return Ok(());
        }
        let mut guard = self.inner.lock().expect("unix pty controller lock");
        if guard.closed {
            return Err(TerminalError::Closed("Unix PTY is closed".to_string()));
        }
        let Some(writer) = guard.master_write.as_mut() else {
            return Err(TerminalError::Closed(
                "Unix PTY write handle unavailable".to_string(),
            ));
        };
        writer.write_all(bytes)?;
        writer.flush()?;
        Ok(())
    }

    fn resize(&self, size: TerminalSize) -> Result<(), TerminalError> {
        let clamped = size.clamped();
        let mut guard = self.inner.lock().expect("unix pty controller lock");
        if guard.closed || guard.current_size == clamped {
            return Ok(());
        }
        let Some(master) = guard.master_write.as_ref() else {
            return Err(TerminalError::Closed("Unix PTY is closed".to_string()));
        };
        set_winsize(master.as_raw_fd(), clamped)?;
        guard.current_size = clamped;
        Ok(())
    }

    fn send_signal(&self, signal: TerminalSignal) -> Result<(), TerminalError> {
        match signal {
            TerminalSignal::Sigint => {
                let guard = self.inner.lock().expect("unix pty controller lock");
                if guard.closed {
                    return Err(TerminalError::Closed("Unix PTY is closed".to_string()));
                }
                if let Some(master) = guard.master_write.as_ref() {
                    let fg_pgid = unsafe { libc::tcgetpgrp(master.as_raw_fd()) };
                    let shell_pid = libc::pid_t::try_from(self.shell_pid).unwrap_or(-1);
                    if fg_pgid > 0 && fg_pgid != shell_pid {
                        unsafe {
                            libc::kill(-fg_pgid, libc::SIGINT);
                        }
                        return Ok(());
                    }
                }
                drop(guard);
                self.write_bytes(&[0x03])
            }
            TerminalSignal::Eof => self.write_bytes(&[0x04]),
            TerminalSignal::Suspend => self.write_bytes(&[0x1a]),
            TerminalSignal::Terminate => {
                let flag = AtomicBool::new(true);
                self.terminate_and_close(&flag);
                Ok(())
            }
        }
    }

    fn inspect_foreground(&self) -> OsForegroundInfo {
        let (fg_pgid, echo_disabled) = {
            let guard = self.inner.lock().expect("unix pty controller lock");
            if let Some(master) = guard.master_write.as_ref() {
                let fd = master.as_raw_fd();
                let fg = unsafe { libc::tcgetpgrp(fd) };
                let echo_off = query_echo_disabled(fd);
                (fg, echo_off)
            } else {
                (-1, None)
            }
        };

        let shell_pid_t = libc::pid_t::try_from(self.shell_pid).unwrap_or(-1);
        let (foreground_pid, foreground_process, foreground_cpu_us) =
            if fg_pgid > 0 && fg_pgid != shell_pid_t {
                let pid = u32::try_from(fg_pgid).ok();
                let proc_name = pid.and_then(query_process_name);
                let cpu_us = pid.and_then(query_process_cpu_us);
                (pid, proc_name, cpu_us)
            } else {
                (None, None, None)
            };

        let live_cwd = query_process_cwd(self.shell_pid);

        OsForegroundInfo {
            shell_pid: self.shell_pid,
            foreground_pid,
            foreground_process,
            foreground_cpu_us,
            echo_disabled,
            live_cwd,
        }
    }

    fn try_exit_code(&self) -> Option<i32> {
        let mut guard = self.inner.lock().expect("unix pty controller lock");
        match guard.child.try_wait() {
            Ok(Some(status)) => {
                use std::os::unix::process::ExitStatusExt;
                Some(
                    status
                        .code()
                        .or_else(|| status.signal().map(|s| 128 + s))
                        .unwrap_or(-1),
                )
            }
            _ => None,
        }
    }

    fn terminate_and_close(&self, closing_flag: &AtomicBool) {
        closing_flag.store(true, Ordering::Release);
        let tree_guard = {
            let mut guard = self.inner.lock().expect("unix pty controller lock");
            if guard.closed {
                return;
            }
            guard.closed = true;
            // Closing master sends SIGHUP to the controlling foreground process group.
            let _ = guard.master_write.take();
            guard.tree_guard.take()
        };

        if let Some(guard) = tree_guard {
            guard.kill_tree_graceful(Duration::from_millis(500));
            drop(guard);
        }

        if let Ok(mut guard) = self.inner.lock() {
            let _ = guard.child.try_wait();
        }
    }
}

pub fn spawn_unix_pty(spec: &PtySpawnSpec) -> Result<SpawnedPty, TerminalError> {
    let size = spec.size.clamped();
    let (master_fd, slave_fd) = open_posix_pty(size)?;

    let master_read_fd = unsafe { libc::dup(master_fd) };
    if master_read_fd < 0 {
        let err = std::io::Error::last_os_error();
        unsafe {
            libc::close(master_fd);
            libc::close(slave_fd);
        }
        return Err(TerminalError::SpawnFailed(format!(
            "dup(master_fd) failed: {err}"
        )));
    }
    set_cloexec(master_read_fd);

    let slave_in = unsafe { libc::dup(slave_fd) };
    let slave_out = unsafe { libc::dup(slave_fd) };
    let slave_err = unsafe { libc::dup(slave_fd) };
    if slave_in < 0 || slave_out < 0 || slave_err < 0 {
        let err = std::io::Error::last_os_error();
        for fd in [
            master_fd,
            master_read_fd,
            slave_fd,
            slave_in,
            slave_out,
            slave_err,
        ] {
            if fd >= 0 {
                unsafe {
                    libc::close(fd);
                }
            }
        }
        return Err(TerminalError::SpawnFailed(format!(
            "dup(slave_fd) failed: {err}"
        )));
    }

    let mut cmd = Command::new(&spec.program);
    cmd.args(&spec.args);
    cmd.current_dir(&spec.working_dir);
    apply_sanitized_env_to_std_command(&mut cmd, spec.env_mode, &spec.extra_env);
    unsafe {
        cmd.stdin(Stdio::from_raw_fd(slave_in));
        cmd.stdout(Stdio::from_raw_fd(slave_out));
        cmd.stderr(Stdio::from_raw_fd(slave_err));
    }

    #[cfg(target_os = "linux")]
    let prepared_linux_sandbox = spec
        .sandbox
        .as_ref()
        .and_then(crate::sandbox::linux::PreparedLinuxSandbox::prepare);

    let parent_pid = unsafe { libc::getpid() };
    unsafe {
        cmd.pre_exec(move || {
            if libc::setsid() == -1 {
                return Err(std::io::Error::last_os_error());
            }
            #[cfg(target_os = "linux")]
            {
                libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGHUP);
                if libc::getppid() != parent_pid {
                    libc::_exit(1);
                }
                if let Some(ref sb) = prepared_linux_sandbox {
                    sb.apply_in_child();
                }
            }
            #[cfg(not(target_os = "linux"))]
            let _ = parent_pid;

            if libc::ioctl(0, libc::TIOCSCTTY as _, 0) == -1 {
                return Err(std::io::Error::last_os_error());
            }
            Ok(())
        });
    }

    let spawn_res = cmd.spawn();
    // Close parent copy of slave_fd regardless of spawn outcome so master EOF works.
    unsafe {
        libc::close(slave_fd);
    }

    let child = match spawn_res {
        Ok(c) => c,
        Err(err) => {
            unsafe {
                libc::close(master_fd);
                libc::close(master_read_fd);
            }
            return Err(TerminalError::SpawnFailed(format!(
                "failed spawning '{}': {err}",
                spec.program.display()
            )));
        }
    };

    let shell_pid = child.id();
    let tree_guard = ProcessTreeGuard::for_pty_session(shell_pid);
    let master_write = unsafe { File::from_raw_fd(master_fd) };
    let master_read = unsafe { File::from_raw_fd(master_read_fd) };

    let controller = Arc::new(UnixPtyController {
        shell_pid,
        inner: Mutex::new(UnixPtyMutable {
            master_write: Some(master_write),
            child,
            current_size: size,
            tree_guard: Some(tree_guard),
            closed: false,
        }),
    });

    Ok(SpawnedPty {
        reader: Box::new(UnixPtyReader { master_read }),
        controller,
    })
}

fn open_posix_pty(size: TerminalSize) -> Result<(RawFd, RawFd), TerminalError> {
    let master_fd = unsafe { libc::posix_openpt(libc::O_RDWR | libc::O_NOCTTY) };
    if master_fd < 0 {
        return Err(TerminalError::SpawnFailed(format!(
            "posix_openpt failed: {}",
            std::io::Error::last_os_error()
        )));
    }
    set_cloexec(master_fd);

    if unsafe { libc::grantpt(master_fd) } != 0 || unsafe { libc::unlockpt(master_fd) } != 0 {
        let err = std::io::Error::last_os_error();
        unsafe {
            libc::close(master_fd);
        }
        return Err(TerminalError::SpawnFailed(format!(
            "grantpt/unlockpt failed: {err}"
        )));
    }

    let slave_path = {
        let _lock = PTSNAME_LOCK.lock().expect("ptsname lock");
        let ptr = unsafe { libc::ptsname(master_fd) };
        if ptr.is_null() {
            let err = std::io::Error::last_os_error();
            unsafe {
                libc::close(master_fd);
            }
            return Err(TerminalError::SpawnFailed(format!("ptsname failed: {err}")));
        }
        unsafe { CStr::from_ptr(ptr) }.to_owned()
    };

    let slave_fd = unsafe { libc::open(slave_path.as_ptr(), libc::O_RDWR | libc::O_NOCTTY) };
    if slave_fd < 0 {
        let err = std::io::Error::last_os_error();
        unsafe {
            libc::close(master_fd);
        }
        return Err(TerminalError::SpawnFailed(format!(
            "open(pts slave) failed: {err}"
        )));
    }
    set_cloexec(slave_fd);

    if let Err(err) = set_winsize(master_fd, size) {
        unsafe {
            libc::close(master_fd);
            libc::close(slave_fd);
        }
        return Err(err);
    }

    Ok((master_fd, slave_fd))
}

fn set_cloexec(fd: RawFd) {
    unsafe {
        let flags = libc::fcntl(fd, libc::F_GETFD);
        if flags >= 0 {
            let _ = libc::fcntl(fd, libc::F_SETFD, flags | libc::FD_CLOEXEC);
        }
    }
}

fn set_winsize(fd: RawFd, size: TerminalSize) -> Result<(), TerminalError> {
    let ws = libc::winsize {
        ws_row: size.rows,
        ws_col: size.cols,
        ws_xpixel: 0,
        ws_ypixel: 0,
    };
    if unsafe { libc::ioctl(fd, libc::TIOCSWINSZ as _, &ws) } == -1 {
        return Err(TerminalError::Io(std::io::Error::last_os_error()));
    }
    Ok(())
}

fn query_echo_disabled(master_fd: RawFd) -> Option<bool> {
    let mut termios: libc::termios = unsafe { std::mem::zeroed() };
    if unsafe { libc::tcgetattr(master_fd, &mut termios) } != 0 {
        return None;
    }
    let canonical = (termios.c_lflag & libc::ICANON) != 0;
    let echo = (termios.c_lflag & libc::ECHO) != 0;
    Some(canonical && !echo)
}

#[cfg(target_os = "linux")]
fn query_process_name(pid: u32) -> Option<String> {
    std::fs::read_to_string(format!("/proc/{pid}/comm"))
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
}

#[cfg(target_os = "linux")]
fn query_process_cwd(pid: u32) -> Option<PathBuf> {
    std::fs::read_link(format!("/proc/{pid}/cwd")).ok()
}

#[cfg(target_os = "linux")]
fn query_process_cpu_us(pid: u32) -> Option<u64> {
    let stat = std::fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
    let after_comm = stat.rfind(')').map(|idx| &stat[idx + 1..])?;
    // Fields after ')': [0]=state ... [11]=utime, [12]=stime (clock ticks)
    let fields: Vec<&str> = after_comm.split_whitespace().collect();
    let utime: u64 = fields.get(11)?.parse().ok()?;
    let stime: u64 = fields.get(12)?.parse().ok()?;
    let ticks_per_sec = unsafe { libc::sysconf(libc::_SC_CLK_TCK) };
    if ticks_per_sec <= 0 {
        return None;
    }
    let total_ticks = utime.saturating_add(stime);
    Some(total_ticks.saturating_mul(1_000_000) / (ticks_per_sec as u64))
}

#[cfg(target_os = "macos")]
fn query_process_name(pid: u32) -> Option<String> {
    let mut buf = [0u8; 256];
    let len = unsafe {
        libc::proc_name(
            pid as libc::c_int,
            buf.as_mut_ptr().cast::<libc::c_void>(),
            buf.len() as u32,
        )
    };
    if len <= 0 {
        return None;
    }
    let slice = &buf[..len as usize];
    let text = String::from_utf8_lossy(slice)
        .trim_end_matches('\0')
        .to_string();
    if text.is_empty() {
        None
    } else {
        Some(text)
    }
}

#[cfg(target_os = "macos")]
fn query_process_cwd(pid: u32) -> Option<PathBuf> {
    let mut info: libc::proc_vnodepathinfo = unsafe { std::mem::zeroed() };
    let ret = unsafe {
        libc::proc_pidinfo(
            pid as libc::c_int,
            libc::PROC_PIDVNODEPATHINFO,
            0,
            (&mut info as *mut libc::proc_vnodepathinfo).cast::<libc::c_void>(),
            std::mem::size_of::<libc::proc_vnodepathinfo>() as libc::c_int,
        )
    };
    if ret <= 0 {
        return None;
    }
    let ptr = info.pvi_cdir.vip_path.as_ptr().cast::<libc::c_char>();
    let cstr = unsafe { CStr::from_ptr(ptr) };
    let bytes = cstr.to_bytes();
    if bytes.is_empty() {
        return None;
    }
    use std::ffi::OsString;
    use std::os::unix::ffi::OsStringExt;
    Some(PathBuf::from(OsString::from_vec(bytes.to_vec())))
}

#[cfg(target_os = "macos")]
fn query_process_cpu_us(pid: u32) -> Option<u64> {
    let mut info: libc::proc_taskinfo = unsafe { std::mem::zeroed() };
    let ret = unsafe {
        libc::proc_pidinfo(
            pid as libc::c_int,
            libc::PROC_PIDTASKINFO,
            0,
            (&mut info as *mut libc::proc_taskinfo).cast::<libc::c_void>(),
            std::mem::size_of::<libc::proc_taskinfo>() as libc::c_int,
        )
    };
    if ret <= 0 {
        return None;
    }
    Some(info.pti_total_user.saturating_add(info.pti_total_system) / 1_000)
}

#[cfg(not(any(target_os = "linux", target_os = "macos")))]
fn query_process_name(_pid: u32) -> Option<String> {
    None
}

#[cfg(not(any(target_os = "linux", target_os = "macos")))]
fn query_process_cwd(_pid: u32) -> Option<PathBuf> {
    None
}

#[cfg(not(any(target_os = "linux", target_os = "macos")))]
fn query_process_cpu_us(_pid: u32) -> Option<u64> {
    None
}
