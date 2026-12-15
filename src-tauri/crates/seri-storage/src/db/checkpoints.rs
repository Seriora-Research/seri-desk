use std::collections::HashSet;

use rusqlite::{params, Connection, OptionalExtension, Row};
use uuid::Uuid;

use crate::error::StorageError;
use crate::models::{
    CheckpointEntryRecord, CheckpointEntryState, CheckpointKind, CheckpointRecord,
    NewCheckpointInput,
};
use crate::redact::redact_text;

use super::projects::session_exists_tx;
use super::{now_ms, Database};

impl Database {
    pub fn insert_checkpoint(
        &self,
        input: NewCheckpointInput,
    ) -> Result<CheckpointRecord, StorageError> {
        let session_id = input.session_id.trim();
        if session_id.is_empty() {
            return Err(StorageError::InvalidInput(
                "checkpoint session_id must not be empty".to_string(),
            ));
        }
        let project_id = input.project_id.trim();
        if project_id.is_empty() {
            return Err(StorageError::InvalidInput(
                "checkpoint project_id must not be empty".to_string(),
            ));
        }
        let tool_name = input.tool_name.trim();
        if tool_name.is_empty() {
            return Err(StorageError::InvalidInput(
                "checkpoint tool_name must not be empty".to_string(),
            ));
        }
        for entry in &input.entries {
            if entry.path.trim().is_empty() {
                return Err(StorageError::InvalidInput(
                    "checkpoint entry path must not be empty".to_string(),
                ));
            }
            match entry.state {
                CheckpointEntryState::Present => {
                    if entry
                        .blake3_hash
                        .as_deref()
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                        .is_none()
                    {
                        return Err(StorageError::InvalidInput(format!(
                            "present checkpoint entry '{}' requires blake3_hash",
                            entry.path
                        )));
                    }
                    if entry.bytes.is_some_and(|b| b < 0) {
                        return Err(StorageError::InvalidInput(format!(
                            "present checkpoint entry '{}' bytes must be non-negative",
                            entry.path
                        )));
                    }
                }
                CheckpointEntryState::Absent => {
                    if entry.blake3_hash.is_some() || entry.bytes.is_some() {
                        return Err(StorageError::InvalidInput(format!(
                            "absent checkpoint entry '{}' must not carry blake3_hash or bytes",
                            entry.path
                        )));
                    }
                }
            }
        }

        // Redact checkpoint summary off-lock before acquiring the SQLite writer mutex.
        let summary = redact_text(&input.summary).text;

        let mut conn = self.lock()?;
        let tx = conn.transaction()?;

        if !session_exists_tx(&tx, session_id)? {
            return Err(StorageError::NotFound(format!("session '{session_id}'")));
        }

        let seq: i64 = tx
            .prepare_cached(
                "SELECT COALESCE(MAX(seq), 0) + 1 FROM checkpoints WHERE session_id = ?1",
            )?
            .query_row(params![session_id], |row| row.get(0))?;
        let created_at_ms = next_checkpoint_timestamp_ms(&tx, session_id)?;
        let id = Uuid::new_v4().to_string();

        tx.prepare_cached(
            "INSERT INTO checkpoints (id, session_id, project_id, seq, kind, tool_name, summary, created_at_ms)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
        )?
        .execute(params![
            id,
            session_id,
            project_id,
            seq,
            input.kind.as_str(),
            tool_name,
            summary,
            created_at_ms,
        ])?;

        {
            let mut stmt = tx.prepare_cached(
                "INSERT OR REPLACE INTO checkpoint_entries (checkpoint_id, path, state, blake3_hash, bytes)
                 VALUES (?1, ?2, ?3, ?4, ?5)",
            )?;
            for entry in &input.entries {
                stmt.execute(params![
                    id,
                    entry.path,
                    entry.state.as_str(),
                    entry.blake3_hash,
                    entry.bytes,
                ])?;
            }
        }

        tx.commit()?;

        Ok(CheckpointRecord {
            id,
            session_id: session_id.to_string(),
            project_id: project_id.to_string(),
            seq,
            kind: input.kind,
            tool_name: tool_name.to_string(),
            summary,
            created_at_ms,
        })
    }

    pub fn list_checkpoints(
        &self,
        session_id: &str,
    ) -> Result<Vec<CheckpointRecord>, StorageError> {
        let conn = self.read_lock()?;
        let mut stmt = conn.prepare_cached(
            "SELECT id, session_id, project_id, seq, kind, tool_name, summary, created_at_ms
             FROM checkpoints
             WHERE session_id = ?1
             ORDER BY seq ASC",
        )?;
        let rows = stmt.query_map(params![session_id], map_checkpoint_row)?;
        let mut records = Vec::new();
        for row in rows {
            records.push(row?);
        }
        Ok(records)
    }

    pub fn get_checkpoint(&self, id: &str) -> Result<Option<CheckpointRecord>, StorageError> {
        let conn = self.read_lock()?;
        let mut stmt = conn.prepare_cached(
            "SELECT id, session_id, project_id, seq, kind, tool_name, summary, created_at_ms
             FROM checkpoints
             WHERE id = ?1",
        )?;
        let record = stmt.query_row(params![id], map_checkpoint_row).optional()?;
        Ok(record)
    }

    pub fn get_checkpoint_entries(
        &self,
        checkpoint_id: &str,
    ) -> Result<Vec<CheckpointEntryRecord>, StorageError> {
        let conn = self.read_lock()?;
        let mut stmt = conn.prepare_cached(
            "SELECT checkpoint_id, path, state, blake3_hash, bytes
             FROM checkpoint_entries
             WHERE checkpoint_id = ?1
             ORDER BY path ASC",
        )?;
        let rows = stmt.query_map(params![checkpoint_id], map_checkpoint_entry_row)?;
        let mut entries = Vec::new();
        for row in rows {
            entries.push(row?);
        }
        Ok(entries)
    }

    pub fn get_checkpoint_entries_from_seq(
        &self,
        session_id: &str,
        target_seq: i64,
    ) -> Result<Vec<CheckpointEntryRecord>, StorageError> {
        let conn = self.read_lock()?;
        let mut stmt = conn.prepare_cached(
            "SELECT checkpoint_id, path, state, blake3_hash, bytes
             FROM (
                 SELECT ce.checkpoint_id,
                        ce.path,
                        ce.state,
                        ce.blake3_hash,
                        ce.bytes,
                        c.seq,
                        ROW_NUMBER() OVER (PARTITION BY ce.path ORDER BY c.seq ASC) AS rn
                 FROM checkpoints c
                 INNER JOIN checkpoint_entries ce ON ce.checkpoint_id = c.id
                 WHERE c.session_id = ?1
                   AND c.seq >= ?2
                   AND c.kind != 'barrier'
             )
             WHERE rn = 1
             ORDER BY seq ASC, path ASC",
        )?;
        let rows = stmt.query_map(params![session_id, target_seq], map_checkpoint_entry_row)?;
        let mut entries = Vec::new();
        for row in rows {
            entries.push(row?);
        }
        Ok(entries)
    }

    pub fn record_write_ledger(
        &self,
        session_id: &str,
        path: &str,
        blake3_hash: &str,
    ) -> Result<(), StorageError> {
        if session_id.trim().is_empty() || path.trim().is_empty() || blake3_hash.trim().is_empty() {
            return Err(StorageError::InvalidInput(
                "write_ledger session_id, path, and blake3_hash must not be empty".to_string(),
            ));
        }

        let mut conn = self.lock()?;
        let tx = conn.transaction()?;

        if !session_exists_tx(&tx, session_id)? {
            return Err(StorageError::NotFound(format!("session '{session_id}'")));
        }

        let recorded_at_ms = next_checkpoint_timestamp_ms(&tx, session_id)?;
        tx.prepare_cached(
            "INSERT INTO write_ledger (session_id, path, blake3_hash, recorded_at_ms)
             VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT(session_id, path, blake3_hash) DO UPDATE SET
                 recorded_at_ms = excluded.recorded_at_ms",
        )?
        .execute(params![session_id, path, blake3_hash, recorded_at_ms])?;
        tx.commit()?;
        Ok(())
    }

    /// Records multiple Write Ledger entries for a session in one atomic SQLite transaction.
    pub fn record_write_ledger_batch(
        &self,
        session_id: &str,
        entries: &[(String, String)],
    ) -> Result<(), StorageError> {
        let session_id = session_id.trim();
        if session_id.is_empty() {
            return Err(StorageError::InvalidInput(
                "write_ledger session_id must not be empty".to_string(),
            ));
        }
        for (path, blake3_hash) in entries {
            if path.trim().is_empty() || blake3_hash.trim().is_empty() {
                return Err(StorageError::InvalidInput(
                    "write_ledger path and blake3_hash must not be empty".to_string(),
                ));
            }
        }
        if entries.is_empty() {
            return Ok(());
        }

        let mut conn = self.lock()?;
        let tx = conn.transaction()?;

        if !session_exists_tx(&tx, session_id)? {
            return Err(StorageError::NotFound(format!("session '{session_id}'")));
        }

        let recorded_at_ms = next_checkpoint_timestamp_ms(&tx, session_id)?;
        {
            let mut stmt = tx.prepare_cached(
                "INSERT INTO write_ledger (session_id, path, blake3_hash, recorded_at_ms)
                 VALUES (?1, ?2, ?3, ?4)
                 ON CONFLICT(session_id, path, blake3_hash) DO UPDATE SET
                     recorded_at_ms = excluded.recorded_at_ms",
            )?;
            for (path, blake3_hash) in entries {
                stmt.execute(params![session_id, path, blake3_hash, recorded_at_ms])?;
            }
        }
        tx.commit()?;
        Ok(())
    }

    pub fn is_hash_in_write_ledger(
        &self,
        session_id: &str,
        path: &str,
        blake3_hash: &str,
    ) -> Result<bool, StorageError> {
        let conn = self.read_lock()?;
        #[cfg(any(target_os = "windows", target_os = "macos"))]
        let sql = "SELECT 1 FROM write_ledger
                   WHERE session_id = ?1 AND LOWER(path) = LOWER(?2) AND blake3_hash = ?3
                   LIMIT 1";
        #[cfg(not(any(target_os = "windows", target_os = "macos")))]
        let sql = "SELECT 1 FROM write_ledger
                   WHERE session_id = ?1 AND path = ?2 AND blake3_hash = ?3
                   LIMIT 1";

        let found: Option<i64> = conn
            .prepare_cached(sql)?
            .query_row(params![session_id, path, blake3_hash], |row| row.get(0))
            .optional()?;
        Ok(found.is_some())
    }

    pub fn list_write_ledger_hashes_for_session(
        &self,
        session_id: &str,
    ) -> Result<HashSet<(String, String)>, StorageError> {
        let conn = self.read_lock()?;
        let mut stmt = conn.prepare_cached(
            "SELECT path, blake3_hash
             FROM write_ledger
             WHERE session_id = ?1",
        )?;
        let rows = stmt.query_map(params![session_id], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
        })?;
        let mut hashes = HashSet::new();
        for row in rows {
            let (path, hash) = row?;
            #[cfg(any(target_os = "windows", target_os = "macos"))]
            let norm_path = path.to_lowercase();
            #[cfg(not(any(target_os = "windows", target_os = "macos")))]
            let norm_path = path;
            hashes.insert((norm_path, hash));
        }
        Ok(hashes)
    }

    pub fn list_ledger_paths_after(
        &self,
        session_id: &str,
        after_seq: i64,
    ) -> Result<Vec<String>, StorageError> {
        let conn = self.read_lock()?;
        let anchor_ms: Option<i64> = conn
            .prepare_cached(
                "SELECT MAX(created_at_ms)
                 FROM checkpoints
                 WHERE session_id = ?1 AND seq <= ?2",
            )?
            .query_row(params![session_id, after_seq], |row| row.get(0))
            .optional()?
            .flatten();

        let mut paths = Vec::new();
        if let Some(ts) = anchor_ms {
            let mut stmt = conn.prepare_cached(
                "SELECT DISTINCT path
                 FROM write_ledger
                 WHERE session_id = ?1 AND recorded_at_ms > ?2
                 ORDER BY path ASC",
            )?;
            let rows = stmt.query_map(params![session_id, ts], |row| row.get::<_, String>(0))?;
            for row in rows {
                paths.push(row?);
            }
        } else {
            let mut stmt = conn.prepare_cached(
                "SELECT DISTINCT path
                 FROM write_ledger
                 WHERE session_id = ?1
                 ORDER BY path ASC",
            )?;
            let rows = stmt.query_map(params![session_id], |row| row.get::<_, String>(0))?;
            for row in rows {
                paths.push(row?);
            }
        }
        Ok(paths)
    }

    pub fn list_referenced_checkpoint_blobs(&self) -> Result<HashSet<String>, StorageError> {
        let conn = self.read_lock()?;
        let mut stmt = conn.prepare(
            "SELECT DISTINCT blake3_hash
             FROM checkpoint_entries
             WHERE blake3_hash IS NOT NULL AND blake3_hash != ''",
        )?;
        let rows = stmt.query_map([], |row| row.get::<_, String>(0))?;
        let mut hashes = HashSet::new();
        for row in rows {
            hashes.insert(row?);
        }
        Ok(hashes)
    }

    pub fn prune_old_checkpoints(
        &self,
        project_id: &str,
        keep_sessions: usize,
    ) -> Result<usize, StorageError> {
        let mut conn = self.lock()?;
        let tx = conn.transaction()?;

        let session_ids: Vec<String> = {
            let mut stmt = tx.prepare(
                "SELECT session_id
                 FROM checkpoints
                 WHERE project_id = ?1
                 GROUP BY session_id
                 ORDER BY MAX(created_at_ms) DESC, session_id ASC",
            )?;
            let rows = stmt.query_map(params![project_id], |row| row.get::<_, String>(0))?;
            let mut ids = Vec::new();
            for row in rows {
                ids.push(row?);
            }
            ids
        };

        if session_ids.len() <= keep_sessions {
            tx.commit()?;
            return Ok(0);
        }

        let mut deleted_checkpoints = 0usize;
        for stale_session in &session_ids[keep_sessions..] {
            deleted_checkpoints += tx.execute(
                "DELETE FROM checkpoints WHERE project_id = ?1 AND session_id = ?2",
                params![project_id, stale_session],
            )?;
            tx.execute(
                "DELETE FROM write_ledger WHERE session_id = ?1",
                params![stale_session],
            )?;
        }

        tx.commit()?;
        Ok(deleted_checkpoints)
    }
}

fn next_checkpoint_timestamp_ms(conn: &Connection, session_id: &str) -> Result<i64, StorageError> {
    let max_checkpoint: Option<i64> = conn
        .prepare_cached("SELECT MAX(created_at_ms) FROM checkpoints WHERE session_id = ?1")?
        .query_row(params![session_id], |row| row.get(0))
        .optional()?
        .flatten();
    let max_ledger: Option<i64> = conn
        .prepare_cached("SELECT MAX(recorded_at_ms) FROM write_ledger WHERE session_id = ?1")?
        .query_row(params![session_id], |row| row.get(0))
        .optional()?
        .flatten();
    let max_existing = match (max_checkpoint, max_ledger) {
        (Some(a), Some(b)) => Some(a.max(b)),
        (Some(a), None) | (None, Some(a)) => Some(a),
        (None, None) => None,
    };
    let now = now_ms();
    Ok(match max_existing {
        Some(prev) if prev >= now => prev + 1,
        _ => now,
    })
}

fn map_checkpoint_row(row: &Row<'_>) -> rusqlite::Result<CheckpointRecord> {
    let kind_str: String = row.get(4)?;
    let kind = CheckpointKind::from_db_str(&kind_str).ok_or_else(|| {
        rusqlite::Error::FromSqlConversionFailure(
            4,
            rusqlite::types::Type::Text,
            Box::new(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                format!("unknown checkpoint kind '{kind_str}'"),
            )),
        )
    })?;

    Ok(CheckpointRecord {
        id: row.get(0)?,
        session_id: row.get(1)?,
        project_id: row.get(2)?,
        seq: row.get(3)?,
        kind,
        tool_name: row.get(5)?,
        summary: row.get(6)?,
        created_at_ms: row.get(7)?,
    })
}

fn map_checkpoint_entry_row(row: &Row<'_>) -> rusqlite::Result<CheckpointEntryRecord> {
    let state_str: String = row.get(2)?;
    let state = CheckpointEntryState::from_db_str(&state_str).ok_or_else(|| {
        rusqlite::Error::FromSqlConversionFailure(
            2,
            rusqlite::types::Type::Text,
            Box::new(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                format!("unknown checkpoint entry state '{state_str}'"),
            )),
        )
    })?;

    Ok(CheckpointEntryRecord {
        checkpoint_id: row.get(0)?,
        path: row.get(1)?,
        state,
        blake3_hash: row.get(3)?,
        bytes: row.get(4)?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::{CreateProjectInput, CreateSessionInput, NewCheckpointEntry};

    #[test]
    fn record_write_ledger_batch_commits_atomically_and_orders_after_checkpoint() {
        let db = Database::open_in_memory().unwrap();
        let project = db
            .create_project(CreateProjectInput {
                name: "Batch Ledger Test".to_string(),
                roots: vec!["/repo".to_string()],
            })
            .unwrap();
        let session = db
            .create_session(CreateSessionInput {
                project_id: project.id.clone(),
                title: Some("Batch".to_string()),
            })
            .unwrap();

        let cp = db
            .insert_checkpoint(NewCheckpointInput {
                session_id: session.id.clone(),
                project_id: project.id.clone(),
                kind: CheckpointKind::Mutation,
                tool_name: "arena_apply".to_string(),
                summary: "apply 2 files".to_string(),
                entries: vec![
                    NewCheckpointEntry {
                        path: "/repo/a.txt".to_string(),
                        state: CheckpointEntryState::Absent,
                        blake3_hash: None,
                        bytes: None,
                    },
                    NewCheckpointEntry {
                        path: "/repo/b.txt".to_string(),
                        state: CheckpointEntryState::Absent,
                        blake3_hash: None,
                        bytes: None,
                    },
                ],
            })
            .unwrap();

        let h1 = "1".repeat(64);
        let h2 = "2".repeat(64);
        db.record_write_ledger_batch(
            &session.id,
            &[
                ("/repo/a.txt".to_string(), h1.clone()),
                ("/repo/b.txt".to_string(), h2.clone()),
            ],
        )
        .unwrap();

        assert!(db
            .is_hash_in_write_ledger(&session.id, "/repo/a.txt", &h1)
            .unwrap());
        assert!(db
            .is_hash_in_write_ledger(&session.id, "/repo/b.txt", &h2)
            .unwrap());
        assert_eq!(
            db.list_ledger_paths_after(&session.id, cp.seq).unwrap(),
            vec!["/repo/a.txt".to_string(), "/repo/b.txt".to_string()]
        );

        // Validation failure must reject the entire batch with zero partial writes.
        let h3 = "3".repeat(64);
        let err = db
            .record_write_ledger_batch(
                &session.id,
                &[
                    ("/repo/c.txt".to_string(), h3.clone()),
                    ("".to_string(), "4".repeat(64)),
                ],
            )
            .unwrap_err();
        assert!(matches!(err, StorageError::InvalidInput(_)));
        assert!(!db
            .is_hash_in_write_ledger(&session.id, "/repo/c.txt", &h3)
            .unwrap());
    }
}
