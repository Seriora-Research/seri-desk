use std::fmt;
use std::path::Path;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{SystemTime, UNIX_EPOCH};

use rusqlite::Connection;

use crate::error::StorageError;

mod checkpoints;
mod extensions;
mod migrations;
mod projects;
mod providers;
mod schedules;
mod trajectories;

#[cfg(test)]
mod tests;

pub use projects::{build_fts5_query, render_session_markdown};

pub const DEFAULT_KEEP_CHECKPOINT_SESSIONS: usize = 30;
const BUSY_TIMEOUT_MS: i64 = 5_000;
pub const MAX_CREDENTIAL_LABEL_CHARS: usize = 80;

#[derive(Clone)]
pub struct Database {
    pub(super) conn: Arc<Mutex<Connection>>,
    is_file_backed: bool,
}

impl fmt::Debug for Database {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Database")
            .field("is_file_backed", &self.is_file_backed)
            .finish_non_exhaustive()
    }
}

impl Database {
    pub fn open(path: &Path) -> Result<Self, StorageError> {
        if let Some(parent) = path.parent() {
            if !parent.as_os_str().is_empty() {
                std::fs::create_dir_all(parent)?;
            }
        }
        let conn = Connection::open(path)?;
        Self::initialize(conn, true)
    }

    pub fn open_in_memory() -> Result<Self, StorageError> {
        let conn = Connection::open_in_memory()?;
        Self::initialize(conn, false)
    }

    fn initialize(mut conn: Connection, is_file_backed: bool) -> Result<Self, StorageError> {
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

        conn.pragma_update(None, "busy_timeout", BUSY_TIMEOUT_MS)?;
        conn.pragma_update(None, "foreign_keys", "ON")?;

        migrations::verify_fts5_available(&conn)?;
        migrations::run_migrations(&mut conn)?;
        migrations::verify_foreign_keys(&conn)?;
        migrations::ensure_general_project(&conn)?;

        Ok(Self {
            conn: Arc::new(Mutex::new(conn)),
            is_file_backed,
        })
    }

    pub(super) fn lock(&self) -> Result<MutexGuard<'_, Connection>, StorageError> {
        self.conn
            .lock()
            .map_err(|_| StorageError::Io(std::io::Error::other("database mutex poisoned")))
    }
}

pub(crate) fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| i64::try_from(duration.as_millis()).unwrap_or(i64::MAX))
        .unwrap_or(0)
}
