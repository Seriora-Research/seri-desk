use std::borrow::Cow;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::RwLock;

use crate::safety::fs_boundary::to_posix_string;
use crate::safety::{folds_case, normalize_lexical};

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum EolKind {
    #[default]
    Lf,
    CrLf,
}

impl EolKind {
    pub fn detect(text: &str) -> Self {
        if text.contains("\r\n") {
            Self::CrLf
        } else {
            Self::Lf
        }
    }

    pub fn detect_if_present(text: &str) -> Option<Self> {
        if text.contains("\r\n") {
            Some(Self::CrLf)
        } else if text.contains('\n') {
            Some(Self::Lf)
        } else {
            None
        }
    }

    pub fn normalize_to_lf(text: &str) -> Cow<'_, str> {
        if text.contains("\r\n") {
            Cow::Owned(text.replace("\r\n", "\n"))
        } else {
            Cow::Borrowed(text)
        }
    }

    pub fn apply(self, text: &str) -> Cow<'_, str> {
        let normalized = Self::normalize_to_lf(text);
        match self {
            Self::Lf => normalized,
            Self::CrLf => {
                if normalized.contains('\n') {
                    Cow::Owned(normalized.replace('\n', "\r\n"))
                } else {
                    normalized
                }
            }
        }
    }
}

fn cache_key(path: &Path) -> PathBuf {
    let normalized = normalize_lexical(path);
    let posix = to_posix_string(&normalized);
    if folds_case() {
        PathBuf::from(posix.to_lowercase())
    } else {
        PathBuf::from(posix)
    }
}

#[derive(Debug, Default)]
pub struct EolCache {
    entries: RwLock<HashMap<PathBuf, EolKind>>,
    epoch: AtomicU64,
}

impl EolCache {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn epoch(&self) -> u64 {
        self.epoch.load(Ordering::Acquire)
    }

    pub fn advance_epoch(&self) -> u64 {
        let _guard = self.entries.write().unwrap_or_else(|e| e.into_inner());
        self.epoch.fetch_add(1, Ordering::AcqRel) + 1
    }

    pub fn get(&self, path: &Path) -> Option<EolKind> {
        let key = cache_key(path);
        let guard = self.entries.read().unwrap_or_else(|e| e.into_inner());
        guard.get(&key).copied()
    }

    pub fn set(&self, path: &Path, eol: EolKind, observed_epoch: Option<u64>) -> bool {
        let key = cache_key(path);
        let mut guard = self.entries.write().unwrap_or_else(|e| e.into_inner());
        if let Some(observed) = observed_epoch {
            if observed != self.epoch.load(Ordering::Acquire) {
                return false;
            }
        }
        guard.insert(key, eol);
        true
    }

    pub fn clear(&self) {
        let mut guard = self.entries.write().unwrap_or_else(|e| e.into_inner());
        self.epoch.fetch_add(1, Ordering::AcqRel);
        guard.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn eol_kind_detects_normalizes_and_applies_idempotently() {
        assert_eq!(EolKind::detect("a\r\nb\r\n"), EolKind::CrLf);
        assert_eq!(EolKind::detect("a\nb\n"), EolKind::Lf);
        assert_eq!(EolKind::detect("single line"), EolKind::Lf);
        assert_eq!(EolKind::detect_if_present("single line"), None);

        assert_eq!(EolKind::normalize_to_lf("a\r\nb\r\n"), "a\nb\n");
        assert_eq!(EolKind::CrLf.apply("a\nb\n"), "a\r\nb\r\n");
        assert_eq!(EolKind::CrLf.apply("a\r\nb\r\n"), "a\r\nb\r\n");
        assert_eq!(EolKind::Lf.apply("a\r\nb\r\n"), "a\nb\n");
    }

    #[test]
    fn epoch_invalidation_prevents_stale_async_reads_from_poisoning_cache() {
        let cache = EolCache::new();
        let path = Path::new("src/main.rs");

        let read_epoch = cache.epoch();
        // A write or shell command advances the epoch before the async read finishes.
        let next_epoch = cache.advance_epoch();
        assert_eq!(next_epoch, read_epoch + 1);

        assert!(!cache.set(path, EolKind::CrLf, Some(read_epoch)));
        assert_eq!(cache.get(path), None);

        // Fresh read at the current epoch succeeds.
        assert!(cache.set(path, EolKind::CrLf, Some(next_epoch)));
        assert_eq!(cache.get(path), Some(EolKind::CrLf));

        // clear() wipes entries and advances epoch so in-flight reads still cannot poison.
        let before_clear = cache.epoch();
        cache.clear();
        assert_eq!(cache.get(path), None);
        assert!(cache.epoch() > before_clear);
        assert!(!cache.set(path, EolKind::Lf, Some(before_clear)));
    }
}
