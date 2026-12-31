use std::fmt;
use std::ops::Deref;
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::{SystemTime, UNIX_EPOCH};

use rusqlite::{Connection, OpenFlags};

use crate::error::StorageError;

mod checkpoints;
mod connectors;
mod devices;
mod extensions;
mod mailbox;
mod mcp_apps;
mod migrations;
mod persistent;
mod projects;
mod providers;
mod recovery;
mod reflexes;
mod schedules;
mod swarm;
mod sync;
mod trajectories;

#[cfg(test)]
mod tests;

pub use mailbox::{
    validate_agent_name, MAX_AGENT_NAME_CHARS, MAX_MAIL_BODY_CHARS, MAX_MAIL_CONTEXT_REFS,
    MAX_SYSTEM_PROMPT_OVERRIDE_CHARS,
};
pub use projects::{build_fts5_query, render_session_markdown};

pub const DEFAULT_KEEP_CHECKPOINT_SESSIONS: usize = 30;
const BUSY_TIMEOUT_MS: i64 = 5_000;
const READER_POOL_SIZE: usize = 4;
const SQLITE_MMAP_SIZE_BYTES: i64 = 64 * 1024 * 1024;
const SQLITE_CACHE_SIZE_KIB: i64 = -16_000;
const PREPARED_STMT_CACHE_CAPACITY: usize = 128;
pub const MAX_CREDENTIAL_LABEL_CHARS: usize = 80;

struct ReadPool {
    conns: Mutex<Vec<Connection>>,
    available: Condvar,
}

impl ReadPool {
    fn open(path: &Path, count: usize) -> Result<Self, StorageError> {
        let mut conns = Vec::with_capacity(count);
        for _ in 0..count {
            let conn = Connection::open_with_flags(
                path,
                OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
            )?;
            configure_common_pragmas(&conn, true)?;
            conn.pragma_update(None, "query_only", "ON")?;
            conns.push(conn);
        }
        Ok(Self {
            conns: Mutex::new(conns),
            available: Condvar::new(),
        })
    }

    fn checkout(&self) -> Result<ReadGuard<'_>, StorageError> {
        let mut guard = self
            .conns
            .lock()
            .map_err(|_| StorageError::Io(std::io::Error::other("read pool mutex poisoned")))?;
        loop {
            if let Some(conn) = guard.pop() {
                return Ok(ReadGuard {
                    pool: self,
                    conn: Some(conn),
                });
            }
            guard = self.available.wait(guard).map_err(|_| {
                StorageError::Io(std::io::Error::other("read pool condvar poisoned"))
            })?;
        }
    }
}

pub(super) struct ReadGuard<'a> {
    pool: &'a ReadPool,
    conn: Option<Connection>,
}

impl Drop for ReadGuard<'_> {
    fn drop(&mut self) {
        if let Some(conn) = self.conn.take() {
            if let Ok(mut guard) = self.pool.conns.lock() {
                guard.push(conn);
                self.pool.available.notify_one();
            }
        }
    }
}

pub(super) enum ConnGuard<'a> {
    Writer(MutexGuard<'a, Connection>),
    Reader(ReadGuard<'a>),
}

impl Deref for ConnGuard<'_> {
    type Target = Connection;

    fn deref(&self) -> &Self::Target {
        match self {
            ConnGuard::Writer(guard) => guard,
            ConnGuard::Reader(guard) => guard
                .conn
                .as_ref()
                .expect("read pool connection present until drop"),
        }
    }
}

#[derive(Clone)]
pub struct Database {
    pub(super) conn: Arc<Mutex<Connection>>,
    readers: Option<Arc<ReadPool>>,
    catalog_generation: Arc<AtomicU64>,
    is_file_backed: bool,
}

impl fmt::Debug for Database {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Database")
            .field("is_file_backed", &self.is_file_backed)
            .field("has_read_pool", &self.readers.is_some())
            .finish_non_exhaustive()
    }
}

fn configure_common_pragmas(conn: &Connection, is_file_backed: bool) -> Result<(), StorageError> {
    conn.set_prepared_statement_cache_capacity(PREPARED_STMT_CACHE_CAPACITY);
    conn.pragma_update(None, "busy_timeout", BUSY_TIMEOUT_MS)?;
    conn.pragma_update(None, "foreign_keys", "ON")?;
    conn.pragma_update(None, "temp_store", "MEMORY")?;
    conn.pragma_update(None, "cache_size", SQLITE_CACHE_SIZE_KIB)?;
    if is_file_backed {
        conn.pragma_update(None, "mmap_size", SQLITE_MMAP_SIZE_BYTES)?;
    }
    Ok(())
}

impl Database {
    pub fn open(path: &Path) -> Result<Self, StorageError> {
        if let Some(parent) = path.parent() {
            if !parent.as_os_str().is_empty() {
                std::fs::create_dir_all(parent)?;
            }
        }
        let conn = Connection::open(path)?;
        Self::initialize(conn, Some(path))
    }

    pub fn open_in_memory() -> Result<Self, StorageError> {
        let conn = Connection::open_in_memory()?;
        Self::initialize(conn, None)
    }

    fn initialize(mut conn: Connection, file_path: Option<&Path>) -> Result<Self, StorageError> {
        let is_file_backed = file_path.is_some();
        if is_file_backed {
            let mode: String =
                conn.pragma_update_and_check(None, "journal_mode", "WAL", |row| row.get(0))?;
            if !mode.eq_ignore_ascii_case("wal") {
                return Err(StorageError::Migration(format!(
                    "expected SQLite WAL journal_mode, got '{mode}'"
                )));
            }
            conn.pragma_update(None, "synchronous", "NORMAL")?;
        }

        configure_common_pragmas(&conn, is_file_backed)?;

        migrations::verify_fts5_available(&conn)?;
        let migrated = migrations::run_migrations(&mut conn)?;
        if migrated {
            migrations::verify_foreign_keys(&conn)?;
        }
        migrations::ensure_general_project(&conn)?;

        let readers = match file_path {
            Some(path) => Some(Arc::new(ReadPool::open(path, READER_POOL_SIZE)?)),
            None => None,
        };

        Ok(Self {
            conn: Arc::new(Mutex::new(conn)),
            readers,
            catalog_generation: Arc::new(AtomicU64::new(0)),
            is_file_backed,
        })
    }

    pub(super) fn lock(&self) -> Result<MutexGuard<'_, Connection>, StorageError> {
        self.conn
            .lock()
            .map_err(|_| StorageError::Io(std::io::Error::other("database mutex poisoned")))
    }

    pub(super) fn read_lock(&self) -> Result<ConnGuard<'_>, StorageError> {
        match &self.readers {
            Some(pool) => Ok(ConnGuard::Reader(pool.checkout()?)),
            None => Ok(ConnGuard::Writer(self.lock()?)),
        }
    }

    pub fn has_read_pool(&self) -> bool {
        self.readers.is_some()
    }

    pub fn catalog_generation(&self) -> u64 {
        self.catalog_generation.load(Ordering::Acquire)
    }

    pub(super) fn bump_catalog_generation(&self) {
        self.catalog_generation.fetch_add(1, Ordering::Release);
    }
}

pub(crate) fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| i64::try_from(duration.as_millis()).unwrap_or(i64::MAX))
        .unwrap_or(0)
}
