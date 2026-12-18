use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, RwLock};

pub const SERI_DISABLE_WAKELOCK_ENV: &str = "SERI_DISABLE_WAKELOCK";

type WakeLockChangeCallback = Arc<dyn Fn(bool, u32) + Send + Sync>;

struct WakeLockInner {
    active_count: AtomicUsize,
    os_disabled: bool,
    platform: Mutex<PlatformWakeLock>,
    on_change: RwLock<Option<WakeLockChangeCallback>>,
}

#[derive(Clone)]
pub struct WakeLockManager {
    inner: Arc<WakeLockInner>,
}

pub struct WakeLockGuard {
    inner: Arc<WakeLockInner>,
}

impl WakeLockManager {
    pub fn new() -> Self {
        let os_disabled = cfg!(test) || std::env::var_os(SERI_DISABLE_WAKELOCK_ENV).is_some();
        Self {
            inner: Arc::new(WakeLockInner {
                active_count: AtomicUsize::new(0),
                os_disabled,
                platform: Mutex::new(PlatformWakeLock::default()),
                on_change: RwLock::new(None),
            }),
        }
    }

    pub fn set_on_change(&self, callback: WakeLockChangeCallback) {
        if let Ok(mut slot) = self.inner.on_change.write() {
            *slot = Some(callback);
        }
    }

    pub fn is_active(&self) -> bool {
        self.inner.active_count.load(Ordering::Acquire) > 0
    }

    pub fn active_count(&self) -> u32 {
        u32::try_from(self.inner.active_count.load(Ordering::Acquire)).unwrap_or(u32::MAX)
    }

    pub fn acquire(&self) -> WakeLockGuard {
        let prev = self.inner.active_count.fetch_add(1, Ordering::AcqRel);
        let next = prev + 1;
        if prev == 0 && !self.inner.os_disabled {
            if let Ok(mut platform) = self.inner.platform.lock() {
                platform.engage();
            }
        }
        if prev == 0 {
            self.inner
                .notify(true, u32::try_from(next).unwrap_or(u32::MAX));
        }
        WakeLockGuard {
            inner: Arc::clone(&self.inner),
        }
    }
}

impl Default for WakeLockManager {
    fn default() -> Self {
        Self::new()
    }
}

impl WakeLockInner {
    fn notify(&self, active: bool, count: u32) {
        let cb = self.on_change.read().ok().and_then(|slot| slot.clone());
        if let Some(cb) = cb {
            cb(active, count);
        }
    }
}

impl Drop for WakeLockGuard {
    fn drop(&mut self) {
        let prev = self.inner.active_count.fetch_sub(1, Ordering::AcqRel);
        if prev == 1 {
            if !self.inner.os_disabled {
                if let Ok(mut platform) = self.inner.platform.lock() {
                    platform.release();
                }
            }
            self.inner.notify(false, 0);
        }
    }
}

#[cfg(windows)]
mod platform {
    use std::sync::mpsc::{self, Sender};
    use std::thread;

    use windows_sys::Win32::System::Power::{
        SetThreadExecutionState, ES_CONTINUOUS, ES_SYSTEM_REQUIRED,
    };

    #[derive(Default)]
    pub(super) struct PlatformWakeLock {
        tx: Option<Sender<bool>>,
    }

    impl PlatformWakeLock {
        pub(super) fn engage(&mut self) {
            if self.tx.is_none() {
                let (tx, rx) = mpsc::channel::<bool>();
                let spawned = thread::Builder::new()
                    .name("seri-wakelock".to_string())
                    .spawn(move || {
                        while let Ok(keep_awake) = rx.recv() {
                            let flags = if keep_awake {
                                ES_CONTINUOUS | ES_SYSTEM_REQUIRED
                            } else {
                                ES_CONTINUOUS
                            };
                            unsafe {
                                let _ = SetThreadExecutionState(flags);
                            }
                        }
                        unsafe {
                            let _ = SetThreadExecutionState(ES_CONTINUOUS);
                        }
                    });
                if spawned.is_ok() {
                    self.tx = Some(tx);
                }
            }
            if let Some(tx) = &self.tx {
                let _ = tx.send(true);
            }
        }

        pub(super) fn release(&mut self) {
            if let Some(tx) = &self.tx {
                let _ = tx.send(false);
            }
        }
    }
}

#[cfg(target_os = "macos")]
mod platform {
    use std::process::{Child, Command, Stdio};

    #[derive(Default)]
    pub(super) struct PlatformWakeLock {
        child: Option<Child>,
    }

    impl PlatformWakeLock {
        pub(super) fn engage(&mut self) {
            if self.child.is_some() {
                return;
            }
            let pid = std::process::id().to_string();
            if let Ok(child) = Command::new("caffeinate")
                .args(["-i", "-w", &pid])
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
            {
                self.child = Some(child);
            }
        }

        pub(super) fn release(&mut self) {
            if let Some(mut child) = self.child.take() {
                let _ = child.kill();
                let _ = child.wait();
            }
        }
    }

    impl Drop for PlatformWakeLock {
        fn drop(&mut self) {
            self.release();
        }
    }
}

#[cfg(all(unix, not(target_os = "macos")))]
mod platform {
    use std::process::{Child, Command, Stdio};

    #[derive(Default)]
    pub(super) struct PlatformWakeLock {
        child: Option<Child>,
    }

    impl PlatformWakeLock {
        pub(super) fn engage(&mut self) {
            if self.child.is_some() {
                return;
            }
            if let Ok(child) = Command::new("systemd-inhibit")
                .args([
                    "--what=idle:sleep",
                    "--who=Seri",
                    "--why=Active autonomous task",
                    "--mode=block",
                    "cat",
                ])
                .stdin(Stdio::piped())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
            {
                self.child = Some(child);
            }
        }

        pub(super) fn release(&mut self) {
            if let Some(mut child) = self.child.take() {
                drop(child.stdin.take());
                let _ = child.kill();
                let _ = child.wait();
            }
        }
    }

    impl Drop for PlatformWakeLock {
        fn drop(&mut self) {
            self.release();
        }
    }
}

use platform::PlatformWakeLock;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wake_lock_refcount_tracks_nested_guards_and_transitions() {
        let manager = WakeLockManager::new();
        let transitions: Arc<Mutex<Vec<(bool, u32)>>> = Arc::new(Mutex::new(Vec::new()));
        let sink = Arc::clone(&transitions);
        manager.set_on_change(Arc::new(move |active, count| {
            sink.lock().unwrap().push((active, count));
        }));

        assert!(!manager.is_active());
        assert_eq!(manager.active_count(), 0);

        let g1 = manager.acquire();
        assert!(manager.is_active());
        assert_eq!(manager.active_count(), 1);

        let g2 = manager.acquire();
        assert!(manager.is_active());
        assert_eq!(manager.active_count(), 2);

        drop(g1);
        assert!(manager.is_active());
        assert_eq!(manager.active_count(), 1);

        drop(g2);
        assert!(!manager.is_active());
        assert_eq!(manager.active_count(), 0);

        assert_eq!(*transitions.lock().unwrap(), vec![(true, 1), (false, 0)]);
    }
}
