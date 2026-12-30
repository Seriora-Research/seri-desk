use std::ffi::{c_void, OsStr};
use std::mem::size_of;
use std::os::windows::ffi::OsStrExt;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use seri_core::{build_sanitized_child_env, ProcessJobOptions, ProcessTreeGuard};
use windows_sys::Win32::Foundation::{
    CloseHandle, ERROR_BROKEN_PIPE, FILETIME, HANDLE, INVALID_HANDLE_VALUE, STATUS_PENDING, S_OK,
};
use windows_sys::Win32::Security::SECURITY_ATTRIBUTES;
use windows_sys::Win32::Storage::FileSystem::{ReadFile, WriteFile};
use windows_sys::Win32::System::Console::{
    ClosePseudoConsole, CreatePseudoConsole, ResizePseudoConsole, COORD, HPCON,
};
use windows_sys::Win32::System::Pipes::CreatePipe;
use windows_sys::Win32::System::Threading::{
    CreateProcessW, DeleteProcThreadAttributeList, GetExitCodeProcess, GetProcessTimes,
    InitializeProcThreadAttributeList, OpenProcess, QueryFullProcessImageNameW, ResumeThread,
    UpdateProcThreadAttribute, WaitForSingleObject, CREATE_SUSPENDED, CREATE_UNICODE_ENVIRONMENT,
    EXTENDED_STARTUPINFO_PRESENT, LPPROC_THREAD_ATTRIBUTE_LIST, PROCESS_INFORMATION,
    PROCESS_QUERY_LIMITED_INFORMATION, PROC_THREAD_ATTRIBUTE_PSEUDOCONSOLE, STARTF_USESTDHANDLES,
    STARTUPINFOEXW,
};

use crate::error::TerminalError;
use crate::pty::{OsForegroundInfo, PtyController, PtyReader, PtySpawnSpec, SpawnedPty};
use crate::types::{TerminalSignal, TerminalSize};

struct OwnedHandle(HANDLE);

// SAFETY: Win32 kernel handles are process-wide and safe to move between threads.
unsafe impl Send for OwnedHandle {}
unsafe impl Sync for OwnedHandle {}

impl OwnedHandle {
    fn new(handle: HANDLE) -> Option<Self> {
        if handle.is_null() || handle == INVALID_HANDLE_VALUE {
            None
        } else {
            Some(Self(handle))
        }
    }

    fn raw(&self) -> HANDLE {
        self.0
    }
}

impl Drop for OwnedHandle {
    fn drop(&mut self) {
        if !self.0.is_null() && self.0 != INVALID_HANDLE_VALUE {
            unsafe {
                CloseHandle(self.0);
            }
            self.0 = std::ptr::null_mut();
        }
    }
}

struct ConPtyReader {
    out_read: OwnedHandle,
}

impl PtyReader for ConPtyReader {
    fn read_chunk(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        let mut bytes_read: u32 = 0;
        let ok = unsafe {
            ReadFile(
                self.out_read.raw(),
                buf.as_mut_ptr(),
                u32::try_from(buf.len()).unwrap_or(u32::MAX),
                &mut bytes_read,
                std::ptr::null_mut(),
            )
        };
        if ok == 0 {
            let err = std::io::Error::last_os_error();
            if err.raw_os_error() == Some(ERROR_BROKEN_PIPE as i32) {
                return Ok(0);
            }
            return Err(err);
        }
        Ok(bytes_read as usize)
    }
}

struct ConPtyMutable {
    hpcon: Option<HPCON>,
    in_write: Option<OwnedHandle>,
    current_size: TerminalSize,
    tree_guard: Option<ProcessTreeGuard>,
    closed: bool,
}

// SAFETY: HPCON and kernel handles are accessed strictly under `Mutex<ConPtyMutable>`.
unsafe impl Send for ConPtyMutable {}

struct ConPtyController {
    shell_pid: u32,
    process: OwnedHandle,
    inner: Mutex<ConPtyMutable>,
}

impl Drop for ConPtyController {
    fn drop(&mut self) {
        let flag = AtomicBool::new(true);
        self.terminate_and_close(&flag);
    }
}

impl PtyController for ConPtyController {
    fn root_pid(&self) -> u32 {
        self.shell_pid
    }

    fn write_bytes(&self, bytes: &[u8]) -> Result<(), TerminalError> {
        if bytes.is_empty() {
            return Ok(());
        }
        let guard = self.inner.lock().expect("conpty controller lock");
        if guard.closed {
            return Err(TerminalError::Closed(
                "ConPTY input pipe is closed".to_string(),
            ));
        }
        let Some(handle) = guard.in_write.as_ref() else {
            return Err(TerminalError::Closed(
                "ConPTY input handle unavailable".to_string(),
            ));
        };
        let mut offset = 0usize;
        while offset < bytes.len() {
            let remaining = &bytes[offset..];
            let mut written: u32 = 0;
            let ok = unsafe {
                WriteFile(
                    handle.raw(),
                    remaining.as_ptr(),
                    u32::try_from(remaining.len()).unwrap_or(u32::MAX),
                    &mut written,
                    std::ptr::null_mut(),
                )
            };
            if ok == 0 {
                return Err(TerminalError::Io(std::io::Error::last_os_error()));
            }
            if written == 0 {
                break;
            }
            offset += written as usize;
        }
        Ok(())
    }

    fn resize(&self, size: TerminalSize) -> Result<(), TerminalError> {
        let clamped = size.clamped();
        let mut guard = self.inner.lock().expect("conpty controller lock");
        if guard.closed || guard.current_size == clamped {
            return Ok(());
        }
        let Some(hpcon) = guard.hpcon else {
            return Err(TerminalError::Closed("ConPTY is closed".to_string()));
        };
        let coord = COORD {
            X: i16::try_from(clamped.cols).unwrap_or(120),
            Y: i16::try_from(clamped.rows).unwrap_or(36),
        };
        let hr = unsafe { ResizePseudoConsole(hpcon, coord) };
        if hr != S_OK {
            return Err(TerminalError::Io(std::io::Error::other(format!(
                "ResizePseudoConsole failed with HRESULT 0x{hr:08x}"
            ))));
        }
        guard.current_size = clamped;
        Ok(())
    }

    fn send_signal(&self, signal: TerminalSignal) -> Result<(), TerminalError> {
        match signal {
            TerminalSignal::Sigint => self.write_bytes(&[0x03]),
            TerminalSignal::Eof => self.write_bytes(b"\x1a\r"),
            TerminalSignal::Suspend => self.write_bytes(&[0x1a]),
            TerminalSignal::Terminate => {
                let flag = AtomicBool::new(true);
                self.terminate_and_close(&flag);
                Ok(())
            }
        }
    }

    fn inspect_foreground(&self) -> OsForegroundInfo {
        let pids = {
            let guard = self.inner.lock().expect("conpty controller lock");
            guard
                .tree_guard
                .as_ref()
                .map(ProcessTreeGuard::process_ids)
                .unwrap_or_default()
        };

        let mut foreground_pid = None;
        let mut foreground_process = None;
        let mut foreground_cpu_us = None;

        for pid in pids.into_iter().rev() {
            if pid == self.shell_pid || pid == 0 {
                continue;
            }
            let Some(name) = query_process_image_basename(pid) else {
                continue;
            };
            let lower = name.to_ascii_lowercase();
            if lower == "conhost.exe" || lower == "openconsole.exe" {
                continue;
            }
            foreground_pid = Some(pid);
            foreground_process = Some(name);
            foreground_cpu_us = query_process_cpu_time_us(pid);
            break;
        }

        OsForegroundInfo {
            shell_pid: self.shell_pid,
            foreground_pid,
            foreground_process,
            foreground_cpu_us,
            echo_disabled: None,
            live_cwd: None,
        }
    }

    fn try_exit_code(&self) -> Option<i32> {
        let mut code: u32 = 0;
        let ok = unsafe { GetExitCodeProcess(self.process.raw(), &mut code) };
        if ok == 0 || code == STATUS_PENDING as u32 {
            return None;
        }
        Some(code as i32)
    }

    fn terminate_and_close(&self, closing_flag: &AtomicBool) {
        closing_flag.store(true, Ordering::Release);
        let (hpcon, tree_guard) = {
            let mut guard = self.inner.lock().expect("conpty controller lock");
            if guard.closed {
                return;
            }
            guard.closed = true;
            // Drop input pipe first to deliver EOF.
            let _ = guard.in_write.take();
            (guard.hpcon.take(), guard.tree_guard.take())
        };

        // Kill all child processes in the Job Object first while the reader thread is STILL
        // draining `output_read`, then close the PseudoConsole so `conhost.exe` flushes and
        // closes `output_read` cleanly with zero deadlock.
        if let Some(guard) = tree_guard {
            guard.kill_tree();
            drop(guard);
        }
        if let Some(hpc) = hpcon {
            unsafe {
                ClosePseudoConsole(hpc);
            }
        }
        let _ = unsafe { WaitForSingleObject(self.process.raw(), 2_000) };
    }
}

pub fn spawn_conpty(spec: &PtySpawnSpec) -> Result<SpawnedPty, TerminalError> {
    let size = spec.size.clamped();
    let sa = SECURITY_ATTRIBUTES {
        nLength: size_of::<SECURITY_ATTRIBUTES>() as u32,
        lpSecurityDescriptor: std::ptr::null_mut(),
        bInheritHandle: 0,
    };

    let mut h_in_read: HANDLE = std::ptr::null_mut();
    let mut h_in_write: HANDLE = std::ptr::null_mut();
    if unsafe { CreatePipe(&mut h_in_read, &mut h_in_write, &sa, 0) } == 0 {
        return Err(TerminalError::SpawnFailed(format!(
            "CreatePipe(in) failed: {}",
            std::io::Error::last_os_error()
        )));
    }
    let in_read = OwnedHandle::new(h_in_read)
        .ok_or_else(|| TerminalError::SpawnFailed("invalid input read pipe".to_string()))?;
    let in_write = OwnedHandle::new(h_in_write)
        .ok_or_else(|| TerminalError::SpawnFailed("invalid input write pipe".to_string()))?;

    let mut h_out_read: HANDLE = std::ptr::null_mut();
    let mut h_out_write: HANDLE = std::ptr::null_mut();
    if unsafe { CreatePipe(&mut h_out_read, &mut h_out_write, &sa, 0) } == 0 {
        return Err(TerminalError::SpawnFailed(format!(
            "CreatePipe(out) failed: {}",
            std::io::Error::last_os_error()
        )));
    }
    let out_read = OwnedHandle::new(h_out_read)
        .ok_or_else(|| TerminalError::SpawnFailed("invalid output read pipe".to_string()))?;
    let out_write = OwnedHandle::new(h_out_write)
        .ok_or_else(|| TerminalError::SpawnFailed("invalid output write pipe".to_string()))?;

    let coord = COORD {
        X: i16::try_from(size.cols).unwrap_or(120),
        Y: i16::try_from(size.rows).unwrap_or(36),
    };
    let mut hpcon: HPCON = 0;
    // IMPORTANT: dwFlags MUST be 0 (never PSEUDOCONSOLE_INHERIT_CURSOR) so ConPTY never stalls
    // stdin waiting for a startup Cursor Position Report.
    let hr = unsafe { CreatePseudoConsole(coord, in_read.raw(), out_write.raw(), 0, &mut hpcon) };
    if hr != S_OK {
        return Err(TerminalError::SpawnFailed(format!(
            "CreatePseudoConsole failed with HRESULT 0x{hr:08x}"
        )));
    }

    // Immediately close ConPTY-side pipe ends in parent so EOF propagates cleanly on close.
    drop(in_read);
    drop(out_write);

    let spawn_res = spawn_process_in_conpty(hpcon, spec);
    let (process, shell_pid, tree_guard) = match spawn_res {
        Ok(val) => val,
        Err(err) => {
            drop(in_write);
            drop(out_read);
            unsafe {
                ClosePseudoConsole(hpcon);
            }
            return Err(err);
        }
    };

    let controller = Arc::new(ConPtyController {
        shell_pid,
        process,
        inner: Mutex::new(ConPtyMutable {
            hpcon: Some(hpcon),
            in_write: Some(in_write),
            current_size: size,
            tree_guard,
            closed: false,
        }),
    });

    Ok(SpawnedPty {
        reader: Box::new(ConPtyReader { out_read }),
        controller,
    })
}

fn spawn_process_in_conpty(
    hpcon: HPCON,
    spec: &PtySpawnSpec,
) -> Result<(OwnedHandle, u32, Option<ProcessTreeGuard>), TerminalError> {
    let mut attr_size: usize = 0;
    unsafe {
        InitializeProcThreadAttributeList(std::ptr::null_mut(), 1, 0, &mut attr_size);
    }
    if attr_size == 0 {
        return Err(TerminalError::SpawnFailed(
            "InitializeProcThreadAttributeList returned zero size".to_string(),
        ));
    }
    let mut attr_buf = vec![0u64; attr_size.div_ceil(size_of::<u64>())];
    let attr_list = attr_buf.as_mut_ptr().cast::<c_void>() as LPPROC_THREAD_ATTRIBUTE_LIST;

    if unsafe { InitializeProcThreadAttributeList(attr_list, 1, 0, &mut attr_size) } == 0 {
        return Err(TerminalError::SpawnFailed(format!(
            "InitializeProcThreadAttributeList failed: {}",
            std::io::Error::last_os_error()
        )));
    }

    struct AttrListGuard(LPPROC_THREAD_ATTRIBUTE_LIST);
    impl Drop for AttrListGuard {
        fn drop(&mut self) {
            unsafe {
                DeleteProcThreadAttributeList(self.0);
            }
        }
    }
    let _attr_guard = AttrListGuard(attr_list);

    let updated = unsafe {
        UpdateProcThreadAttribute(
            attr_list,
            0,
            PROC_THREAD_ATTRIBUTE_PSEUDOCONSOLE as usize,
            hpcon as *const c_void,
            size_of::<HPCON>(),
            std::ptr::null_mut(),
            std::ptr::null_mut(),
        )
    };
    if updated == 0 {
        return Err(TerminalError::SpawnFailed(format!(
            "UpdateProcThreadAttribute(PSEUDOCONSOLE) failed: {}",
            std::io::Error::last_os_error()
        )));
    }

    let mut si: STARTUPINFOEXW = unsafe { std::mem::zeroed() };
    si.StartupInfo.cb = size_of::<STARTUPINFOEXW>() as u32;
    // Set STARTF_USESTDHANDLES with null handles so CreateProcessW does NOT inherit redirected
    // parent stdout/stderr pipes and lets ConPTY bind stdin/stdout/stderr to the PseudoConsole.
    si.StartupInfo.dwFlags = STARTF_USESTDHANDLES;
    si.StartupInfo.hStdInput = std::ptr::null_mut();
    si.StartupInfo.hStdOutput = std::ptr::null_mut();
    si.StartupInfo.hStdError = std::ptr::null_mut();
    si.lpAttributeList = attr_list;

    let cmdline = build_windows_command_line(&spec.program, &spec.args);
    let mut cmdline_w = to_wide_null(OsStr::new(&cmdline));
    let cwd_w = to_wide_null(spec.working_dir.as_os_str());
    let env_entries = build_sanitized_child_env(spec.env_mode, &spec.extra_env);
    let mut env_block = build_utf16_env_block(&env_entries);

    let mut pi: PROCESS_INFORMATION = unsafe { std::mem::zeroed() };
    let flags = EXTENDED_STARTUPINFO_PRESENT | CREATE_SUSPENDED | CREATE_UNICODE_ENVIRONMENT;

    let created = unsafe {
        CreateProcessW(
            std::ptr::null(),
            cmdline_w.as_mut_ptr(),
            std::ptr::null(),
            std::ptr::null(),
            0, // bInheritHandles = FALSE
            flags,
            env_block.as_mut_ptr().cast::<c_void>(),
            cwd_w.as_ptr(),
            &si.StartupInfo,
            &mut pi,
        )
    };
    if created == 0 {
        return Err(TerminalError::SpawnFailed(format!(
            "CreateProcessW('{}') failed: {}",
            spec.program.display(),
            std::io::Error::last_os_error()
        )));
    }

    let process = OwnedHandle::new(pi.hProcess)
        .ok_or_else(|| TerminalError::SpawnFailed("invalid child process handle".to_string()))?;
    let thread = OwnedHandle::new(pi.hThread)
        .ok_or_else(|| TerminalError::SpawnFailed("invalid child thread handle".to_string()))?;

    // Assign Job Object BEFORE resuming the suspended main thread so no child can escape.
    let tree_guard = ProcessTreeGuard::attach_raw_handle(
        process.raw(),
        ProcessJobOptions {
            restrict_ui: spec.restrict_ui,
        },
    );

    if unsafe { ResumeThread(thread.raw()) } == u32::MAX {
        if let Some(guard) = &tree_guard {
            guard.kill_tree();
        }
        return Err(TerminalError::SpawnFailed(format!(
            "ResumeThread failed: {}",
            std::io::Error::last_os_error()
        )));
    }
    drop(thread);

    Ok((process, pi.dwProcessId, tree_guard))
}

fn to_wide_null(s: &OsStr) -> Vec<u16> {
    s.encode_wide().chain(std::iter::once(0)).collect()
}

fn build_utf16_env_block(entries: &[(std::ffi::OsString, std::ffi::OsString)]) -> Vec<u16> {
    let mut out = Vec::with_capacity(entries.len() * 32 + 2);
    for (k, v) in entries {
        out.extend(k.encode_wide());
        out.push(b'=' as u16);
        out.extend(v.encode_wide());
        out.push(0);
    }
    if out.is_empty() {
        out.push(0);
    }
    out.push(0);
    out
}

pub fn build_windows_command_line(program: &Path, args: &[String]) -> String {
    let mut out = quote_windows_arg(&program.to_string_lossy());
    for arg in args {
        out.push(' ');
        out.push_str(&quote_windows_arg(arg));
    }
    out
}

fn quote_windows_arg(arg: &str) -> String {
    if !arg.is_empty()
        && !arg
            .chars()
            .any(|c| matches!(c, ' ' | '\t' | '\n' | '\x0b' | '"'))
    {
        return arg.to_string();
    }
    let mut out = String::with_capacity(arg.len() + 2);
    out.push('"');
    let mut backslashes = 0usize;
    for ch in arg.chars() {
        match ch {
            '\\' => backslashes += 1,
            '"' => {
                for _ in 0..(backslashes * 2 + 1) {
                    out.push('\\');
                }
                out.push('"');
                backslashes = 0;
            }
            _ => {
                for _ in 0..backslashes {
                    out.push('\\');
                }
                out.push(ch);
                backslashes = 0;
            }
        }
    }
    for _ in 0..(backslashes * 2) {
        out.push('\\');
    }
    out.push('"');
    out
}

fn query_process_image_basename(pid: u32) -> Option<String> {
    let handle = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) };
    let owned = OwnedHandle::new(handle)?;
    let mut buf = vec![0u16; 1024];
    let mut len = u32::try_from(buf.len()).unwrap_or(1024);
    let ok = unsafe { QueryFullProcessImageNameW(owned.raw(), 0, buf.as_mut_ptr(), &mut len) };
    if ok == 0 || len == 0 {
        return None;
    }
    let full = String::from_utf16_lossy(&buf[..len as usize]);
    Path::new(&full)
        .file_name()
        .and_then(|n| n.to_str())
        .map(ToString::to_string)
}

fn query_process_cpu_time_us(pid: u32) -> Option<u64> {
    let handle = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) };
    let owned = OwnedHandle::new(handle)?;
    let mut creation = FILETIME {
        dwLowDateTime: 0,
        dwHighDateTime: 0,
    };
    let mut exit = creation;
    let mut kernel = creation;
    let mut user = creation;
    let ok = unsafe {
        GetProcessTimes(
            owned.raw(),
            &mut creation,
            &mut exit,
            &mut kernel,
            &mut user,
        )
    };
    if ok == 0 {
        return None;
    }
    let to_100ns = |ft: FILETIME| ((ft.dwHighDateTime as u64) << 32) | (ft.dwLowDateTime as u64);
    let total_100ns = to_100ns(kernel).saturating_add(to_100ns(user));
    Some(total_100ns / 10)
}
