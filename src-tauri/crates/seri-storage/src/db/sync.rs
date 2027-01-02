use std::collections::HashSet;

use rusqlite::{params, OptionalExtension, Row};
use uuid::Uuid;

use crate::error::StorageError;
use crate::models::{
    DeviceProjectRootsRecord, PlanRecord, PlanStatus, PortableMessageRecord, ReviewProposalKind,
    ReviewProposalStatus, SyncAppliedSegmentRecord, SyncDeviceStateRecord, SyncMessageApplyOutcome,
    SyncOutboxRecord, SyncTombstoneRecord, SyncedProjectPayload, SyncedReviewProposalPayload,
    SyncedSessionPayload, TreeBlueprint, GENERAL_PROJECT_ID,
};
use crate::redact::redact_text;

use super::{now_ms, Database};

fn map_sync_device_state(row: &Row<'_>) -> rusqlite::Result<SyncDeviceStateRecord> {
    Ok(SyncDeviceStateRecord {
        device_id: row.get(0)?,
        device_name: row.get(1)?,
        vault_id: row.get(2)?,
        protocol_version: row.get::<_, i64>(3)?.max(1) as u32,
        hlc_last_ms: row.get(4)?,
        hlc_last_counter: row.get::<_, i64>(5)?.max(0) as u32,
        last_pushed_seq: row.get(6)?,
        last_sync_at_ms: row.get(7)?,
        created_at_ms: row.get(8)?,
    })
}

impl Database {
    pub fn ensure_sync_device_state(
        &self,
        default_name: &str,
    ) -> Result<SyncDeviceStateRecord, StorageError> {
        let conn = self.lock()?;
        if let Some(existing) = conn
            .query_row(
                "SELECT device_id, device_name, vault_id, protocol_version, hlc_last_ms,
                        hlc_last_counter, last_pushed_seq, last_sync_at_ms, created_at_ms
                 FROM sync_device_state
                 WHERE singleton = 1",
                [],
                map_sync_device_state,
            )
            .optional()?
        {
            return Ok(existing);
        }

        let now = now_ms();
        let device_id = format!("dev-{}", Uuid::new_v4().simple());
        let clean_name = {
            let trimmed = default_name.trim();
            if trimmed.is_empty() {
                "This computer".to_string()
            } else {
                trimmed.chars().take(64).collect()
            }
        };
        conn.execute(
            "INSERT INTO sync_device_state
                (singleton, device_id, device_name, vault_id, protocol_version,
                 hlc_last_ms, hlc_last_counter, last_pushed_seq, last_sync_at_ms, created_at_ms)
             VALUES (1, ?1, ?2, NULL, 1, ?3, 0, 0, NULL, ?3)",
            params![device_id, clean_name, now],
        )?;
        Ok(SyncDeviceStateRecord {
            device_id,
            device_name: clean_name,
            vault_id: None,
            protocol_version: 1,
            hlc_last_ms: now,
            hlc_last_counter: 0,
            last_pushed_seq: 0,
            last_sync_at_ms: None,
            created_at_ms: now,
        })
    }

    pub fn get_sync_device_state(&self) -> Result<Option<SyncDeviceStateRecord>, StorageError> {
        let conn = self.read_lock()?;
        conn.query_row(
            "SELECT device_id, device_name, vault_id, protocol_version, hlc_last_ms,
                    hlc_last_counter, last_pushed_seq, last_sync_at_ms, created_at_ms
             FROM sync_device_state
             WHERE singleton = 1",
            [],
            map_sync_device_state,
        )
        .optional()
        .map_err(Into::into)
    }

    pub fn get_sync_device_id(&self) -> Result<Option<String>, StorageError> {
        let conn = self.read_lock()?;
        conn.query_row(
            "SELECT device_id FROM sync_device_state WHERE singleton = 1",
            [],
            |row| row.get(0),
        )
        .optional()
        .map_err(Into::into)
    }

    pub fn update_sync_device_vault(
        &self,
        vault_id: Option<&str>,
        device_name: Option<&str>,
    ) -> Result<SyncDeviceStateRecord, StorageError> {
        let current = self.ensure_sync_device_state(device_name.unwrap_or("This computer"))?;
        let next_name = device_name
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(|s| s.chars().take(64).collect::<String>())
            .unwrap_or(current.device_name);
        let conn = self.lock()?;
        conn.execute(
            "UPDATE sync_device_state
             SET vault_id = ?1, device_name = ?2
             WHERE singleton = 1",
            params![vault_id, next_name],
        )?;
        conn.query_row(
            "SELECT device_id, device_name, vault_id, protocol_version, hlc_last_ms,
                    hlc_last_counter, last_pushed_seq, last_sync_at_ms, created_at_ms
             FROM sync_device_state
             WHERE singleton = 1",
            [],
            map_sync_device_state,
        )
        .map_err(Into::into)
    }

    pub fn advance_sync_hlc_state(
        &self,
        last_ms: i64,
        last_counter: u32,
        last_pushed_seq: Option<i64>,
        last_sync_at_ms: Option<i64>,
    ) -> Result<(), StorageError> {
        let conn = self.lock()?;
        conn.execute(
            "UPDATE sync_device_state
             SET hlc_last_ms = MAX(hlc_last_ms, ?1),
                 hlc_last_counter = CASE
                     WHEN ?1 > hlc_last_ms THEN ?2
                     WHEN ?1 = hlc_last_ms THEN MAX(hlc_last_counter, ?2)
                     ELSE hlc_last_counter
                 END,
                 last_pushed_seq = COALESCE(?3, last_pushed_seq),
                 last_sync_at_ms = COALESCE(?4, last_sync_at_ms)
             WHERE singleton = 1",
            params![
                last_ms,
                last_counter as i64,
                last_pushed_seq,
                last_sync_at_ms
            ],
        )?;
        Ok(())
    }

    pub fn set_device_project_roots(
        &self,
        project_id: &str,
        device_id: &str,
        roots: &[String],
    ) -> Result<DeviceProjectRootsRecord, StorageError> {
        let cleaned: Vec<String> = roots
            .iter()
            .map(|r| r.trim().to_string())
            .filter(|r| !r.is_empty())
            .collect();
        let roots_json = serde_json::to_string(&cleaned)
            .map_err(|err| StorageError::InvalidInput(err.to_string()))?;
        let now = now_ms();
        let mut conn = self.lock()?;
        let tx = conn.transaction()?;
        tx.execute(
            "INSERT INTO device_project_roots (project_id, device_id, roots_json, updated_at_ms)
             VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT(project_id, device_id) DO UPDATE SET
                roots_json = excluded.roots_json,
                updated_at_ms = excluded.updated_at_ms",
            params![project_id, device_id, roots_json, now],
        )?;
        let local_id: Option<String> = tx
            .query_row(
                "SELECT device_id FROM sync_device_state WHERE singleton = 1",
                [],
                |row| row.get(0),
            )
            .optional()?;
        if local_id.as_deref() == Some(device_id) {
            tx.execute(
                "UPDATE projects SET roots_json = ?1, updated_at_ms = ?2 WHERE id = ?3",
                params![roots_json, now, project_id],
            )?;
        }
        tx.commit()?;
        Ok(DeviceProjectRootsRecord {
            project_id: project_id.to_string(),
            device_id: device_id.to_string(),
            roots: cleaned,
            updated_at_ms: now,
        })
    }

    pub fn get_device_project_roots(
        &self,
        project_id: &str,
        device_id: &str,
    ) -> Result<Option<DeviceProjectRootsRecord>, StorageError> {
        let conn = self.read_lock()?;
        let row = conn
            .query_row(
                "SELECT project_id, device_id, roots_json, updated_at_ms
                 FROM device_project_roots
                 WHERE project_id = ?1 AND device_id = ?2",
                params![project_id, device_id],
                |r| {
                    let raw: String = r.get(2)?;
                    Ok((
                        r.get::<_, String>(0)?,
                        r.get::<_, String>(1)?,
                        raw,
                        r.get::<_, i64>(3)?,
                    ))
                },
            )
            .optional()?;
        match row {
            Some((pid, did, raw, updated_at_ms)) => {
                let roots: Vec<String> = serde_json::from_str(&raw).unwrap_or_default();
                Ok(Some(DeviceProjectRootsRecord {
                    project_id: pid,
                    device_id: did,
                    roots,
                    updated_at_ms,
                }))
            }
            None => Ok(None),
        }
    }

    pub fn backfill_message_sync_metadata(
        &self,
        session_id: &str,
        origin_device_id: &str,
    ) -> Result<usize, StorageError> {
        let mut conn = self.lock()?;
        let tx = conn.transaction()?;
        let rows: Vec<(i64, u32, Option<String>, i64)> = {
            let mut stmt = tx.prepare(
                "SELECT id, seq, msg_uuid, created_at_ms
                 FROM messages
                 WHERE session_id = ?1
                 ORDER BY seq ASC",
            )?;
            let mapped = stmt.query_map(params![session_id], |r| {
                Ok((r.get(0)?, r.get::<_, i64>(1)? as u32, r.get(2)?, r.get(3)?))
            })?;
            mapped.collect::<Result<Vec<_>, _>>()?
        };

        let mut prev_uuid: Option<String> = None;
        let mut updated = 0usize;
        for (id, seq, existing_uuid, created_at_ms) in rows {
            let msg_uuid = existing_uuid.unwrap_or_else(|| Uuid::new_v4().to_string());
            let hlc = format!(
                "{:016}-{:06}-{}",
                created_at_ms.max(0),
                seq,
                origin_device_id
            );
            let changed = tx.execute(
                "UPDATE messages
                 SET msg_uuid = COALESCE(msg_uuid, ?1),
                     parent_msg_uuid = COALESCE(parent_msg_uuid, ?2),
                     origin_device_id = COALESCE(origin_device_id, ?3),
                     hlc = COALESCE(hlc, ?4)
                 WHERE id = ?5 AND (msg_uuid IS NULL OR origin_device_id IS NULL OR hlc IS NULL)",
                params![msg_uuid, prev_uuid, origin_device_id, hlc, id],
            )?;
            updated += changed;
            prev_uuid = Some(msg_uuid);
        }
        tx.commit()?;
        Ok(updated)
    }

    pub fn list_portable_session_messages(
        &self,
        session_id: &str,
        origin_device_id: &str,
    ) -> Result<Vec<PortableMessageRecord>, StorageError> {
        self.backfill_message_sync_metadata(session_id, origin_device_id)?;
        let conn = self.read_lock()?;
        let mut stmt = conn.prepare(
            "SELECT msg_uuid, parent_msg_uuid, origin_device_id, hlc, session_id, seq, role, json, search_text, created_at_ms
             FROM messages
             WHERE session_id = ?1
             ORDER BY seq ASC",
        )?;
        let rows = stmt
            .query_map(params![session_id], |r| {
                Ok(PortableMessageRecord {
                    msg_uuid: r.get(0)?,
                    parent_msg_uuid: r.get(1)?,
                    origin_device_id: r.get(2)?,
                    hlc: r.get(3)?,
                    session_id: r.get(4)?,
                    seq: r.get::<_, i64>(5)? as u32,
                    role: r.get(6)?,
                    json: r.get(7)?,
                    search_text: r.get(8)?,
                    created_at_ms: r.get(9)?,
                })
            })?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(rows)
    }

    /// Applies an incoming ordered message chain for `session_id`.
    /// - Fast path: incoming chain extends or matches local tip -> appends missing tail messages.
    /// - Divergence: local and remote both appended different turns after a shared parent UUID ->
    ///   reports `SyncMessageApplyOutcome::Diverged` so `SyncEngine` can deterministically auto-fork
    ///   without interleaving turns or breaking `toolCall`/`toolResult` pairs.
    pub fn apply_synced_session_messages(
        &self,
        session_id: &str,
        local_device_id: &str,
        incoming: &[PortableMessageRecord],
    ) -> Result<SyncMessageApplyOutcome, StorageError> {
        if incoming.is_empty() {
            return Ok(SyncMessageApplyOutcome::NoOp);
        }
        let local = self.list_portable_session_messages(session_id, local_device_id)?;

        // Check shared prefix by msg_uuid.
        let mut common = 0usize;
        while common < local.len()
            && common < incoming.len()
            && local[common].msg_uuid == incoming[common].msg_uuid
        {
            common += 1;
        }

        if common == incoming.len() {
            return Ok(SyncMessageApplyOutcome::NoOp);
        }

        if common == local.len() {
            // Clean fast-path append!
            let mut conn = self.lock()?;
            let tx = conn.transaction()?;
            let mut next_seq = local.len() as i64;
            let mut appended = 0usize;
            for msg in &incoming[common..] {
                let redacted_json = redact_text(&msg.json).text;
                let redacted_search = redact_text(&msg.search_text).text;
                let inserted = tx.execute(
                    "INSERT OR IGNORE INTO messages
                        (session_id, seq, role, json, search_text, created_at_ms,
                         msg_uuid, parent_msg_uuid, origin_device_id, hlc)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
                    params![
                        session_id,
                        next_seq,
                        msg.role,
                        redacted_json,
                        redacted_search,
                        msg.created_at_ms,
                        msg.msg_uuid,
                        msg.parent_msg_uuid,
                        msg.origin_device_id,
                        msg.hlc,
                    ],
                )?;
                if inserted > 0 {
                    next_seq += 1;
                    appended += 1;
                }
            }
            tx.commit()?;
            return Ok(SyncMessageApplyOutcome::Appended(appended));
        }

        // Check if incoming is an incremental tail whose first parent_msg_uuid equals our local tip.
        if let (Some(local_tip), Some(first_inc)) = (local.last(), incoming.first()) {
            if first_inc.parent_msg_uuid.as_deref() == Some(local_tip.msg_uuid.as_str()) {
                let mut conn = self.lock()?;
                let tx = conn.transaction()?;
                let mut next_seq = local.len() as i64;
                let mut appended = 0usize;
                for msg in incoming {
                    let redacted_json = redact_text(&msg.json).text;
                    let redacted_search = redact_text(&msg.search_text).text;
                    let inserted = tx.execute(
                        "INSERT OR IGNORE INTO messages
                            (session_id, seq, role, json, search_text, created_at_ms,
                             msg_uuid, parent_msg_uuid, origin_device_id, hlc)
                         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
                        params![
                            session_id,
                            next_seq,
                            msg.role,
                            redacted_json,
                            redacted_search,
                            msg.created_at_ms,
                            msg.msg_uuid,
                            msg.parent_msg_uuid,
                            msg.origin_device_id,
                            msg.hlc,
                        ],
                    )?;
                    if inserted > 0 {
                        next_seq += 1;
                        appended += 1;
                    }
                }
                tx.commit()?;
                return Ok(SyncMessageApplyOutcome::Appended(appended));
            }
        }

        let local_div_hlc = local.get(common).map(|m| m.hlc.clone()).unwrap_or_default();
        let remote_div_hlc = incoming
            .get(common)
            .map(|m| m.hlc.clone())
            .unwrap_or_default();

        Ok(SyncMessageApplyOutcome::Diverged {
            common_prefix_len: common,
            local_tip_hlc: local_div_hlc,
            remote_first_hlc: remote_div_hlc,
        })
    }

    pub fn try_advance_field_clock(
        &self,
        entity_type: &str,
        entity_id: &str,
        field_name: &str,
        hlc: &str,
    ) -> Result<bool, StorageError> {
        let conn = self.lock()?;
        let existing: Option<String> = conn
            .query_row(
                "SELECT hlc FROM sync_field_clocks
                 WHERE entity_type = ?1 AND entity_id = ?2 AND field_name = ?3",
                params![entity_type, entity_id, field_name],
                |r| r.get(0),
            )
            .optional()?;
        if let Some(prev) = existing {
            if hlc <= prev.as_str() {
                return Ok(false);
            }
        }
        conn.execute(
            "INSERT INTO sync_field_clocks (entity_type, entity_id, field_name, hlc)
             VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT(entity_type, entity_id, field_name) DO UPDATE SET hlc = excluded.hlc",
            params![entity_type, entity_id, field_name, hlc],
        )?;
        Ok(true)
    }

    pub fn record_sync_tombstone(
        &self,
        entity_type: &str,
        entity_id: &str,
        deleted_hlc: &str,
    ) -> Result<(), StorageError> {
        let conn = self.lock()?;
        conn.execute(
            "INSERT INTO sync_tombstones (entity_type, entity_id, deleted_hlc)
             VALUES (?1, ?2, ?3)
             ON CONFLICT(entity_type, entity_id) DO UPDATE SET
                deleted_hlc = CASE
                    WHEN excluded.deleted_hlc > sync_tombstones.deleted_hlc
                    THEN excluded.deleted_hlc
                    ELSE sync_tombstones.deleted_hlc
                END",
            params![entity_type, entity_id, deleted_hlc],
        )?;
        Ok(())
    }

    pub fn is_tombstoned_at_or_after(
        &self,
        entity_type: &str,
        entity_id: &str,
        hlc: &str,
    ) -> Result<bool, StorageError> {
        let conn = self.read_lock()?;
        let deleted: Option<String> = conn
            .query_row(
                "SELECT deleted_hlc FROM sync_tombstones
                 WHERE entity_type = ?1 AND entity_id = ?2",
                params![entity_type, entity_id],
                |r| r.get(0),
            )
            .optional()?;
        Ok(deleted.is_some_and(|d| d.as_str() >= hlc))
    }

    pub fn list_sync_tombstones(&self) -> Result<Vec<SyncTombstoneRecord>, StorageError> {
        let conn = self.read_lock()?;
        let mut stmt = conn.prepare(
            "SELECT entity_type, entity_id, deleted_hlc
             FROM sync_tombstones
             ORDER BY deleted_hlc ASC",
        )?;
        let rows = stmt
            .query_map([], |r| {
                Ok(SyncTombstoneRecord {
                    entity_type: r.get(0)?,
                    entity_id: r.get(1)?,
                    deleted_hlc: r.get(2)?,
                })
            })?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(rows)
    }

    pub fn is_sync_segment_applied(
        &self,
        origin_device_id: &str,
        segment_seq: i64,
    ) -> Result<bool, StorageError> {
        let conn = self.read_lock()?;
        let found: Option<i64> = conn
            .query_row(
                "SELECT 1 FROM sync_applied_segments
                 WHERE origin_device_id = ?1 AND segment_seq = ?2",
                params![origin_device_id, segment_seq],
                |r| r.get(0),
            )
            .optional()?;
        Ok(found.is_some())
    }

    pub fn record_sync_segment_applied(
        &self,
        origin_device_id: &str,
        segment_seq: i64,
        blake3_hash: &str,
    ) -> Result<(), StorageError> {
        let conn = self.lock()?;
        conn.execute(
            "INSERT OR IGNORE INTO sync_applied_segments
                (origin_device_id, segment_seq, blake3_hash, applied_at_ms)
             VALUES (?1, ?2, ?3, ?4)",
            params![origin_device_id, segment_seq, blake3_hash, now_ms()],
        )?;
        Ok(())
    }

    pub fn list_applied_sync_segments(
        &self,
    ) -> Result<Vec<SyncAppliedSegmentRecord>, StorageError> {
        let conn = self.read_lock()?;
        let mut stmt = conn.prepare(
            "SELECT origin_device_id, segment_seq, blake3_hash, applied_at_ms
             FROM sync_applied_segments
             ORDER BY applied_at_ms DESC",
        )?;
        let rows = stmt
            .query_map([], |r| {
                Ok(SyncAppliedSegmentRecord {
                    origin_device_id: r.get(0)?,
                    segment_seq: r.get(1)?,
                    blake3_hash: r.get(2)?,
                    applied_at_ms: r.get(3)?,
                })
            })?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(rows)
    }

    pub fn enqueue_sync_outbox(
        &self,
        hlc: &str,
        entity_type: &str,
        entity_id: &str,
        op_kind: &str,
        payload_json: &str,
    ) -> Result<SyncOutboxRecord, StorageError> {
        let op_id = Uuid::new_v4().to_string();
        let now = now_ms();
        let redacted_payload = redact_text(payload_json).text;
        let conn = self.lock()?;
        conn.execute(
            "INSERT INTO sync_outbox
                (op_id, hlc, entity_type, entity_id, op_kind, payload_json, segment_id, created_at_ms)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, NULL, ?7)",
            params![op_id, hlc, entity_type, entity_id, op_kind, redacted_payload, now],
        )?;
        let local_seq = conn.last_insert_rowid();
        Ok(SyncOutboxRecord {
            local_seq,
            op_id,
            hlc: hlc.to_string(),
            entity_type: entity_type.to_string(),
            entity_id: entity_id.to_string(),
            op_kind: op_kind.to_string(),
            payload_json: redacted_payload,
            segment_id: None,
            created_at_ms: now,
        })
    }

    pub fn list_pending_sync_outbox(
        &self,
        limit: usize,
    ) -> Result<Vec<SyncOutboxRecord>, StorageError> {
        let conn = self.read_lock()?;
        let mut stmt = conn.prepare(
            "SELECT local_seq, op_id, hlc, entity_type, entity_id, op_kind, payload_json, segment_id, created_at_ms
             FROM sync_outbox
             WHERE segment_id IS NULL
             ORDER BY local_seq ASC
             LIMIT ?1",
        )?;
        let rows = stmt
            .query_map(params![limit.max(1) as i64], |r| {
                Ok(SyncOutboxRecord {
                    local_seq: r.get(0)?,
                    op_id: r.get(1)?,
                    hlc: r.get(2)?,
                    entity_type: r.get(3)?,
                    entity_id: r.get(4)?,
                    op_kind: r.get(5)?,
                    payload_json: r.get(6)?,
                    segment_id: r.get(7)?,
                    created_at_ms: r.get(8)?,
                })
            })?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(rows)
    }

    pub fn mark_sync_outbox_pushed(
        &self,
        local_seqs: &[i64],
        segment_id: &str,
    ) -> Result<usize, StorageError> {
        if local_seqs.is_empty() {
            return Ok(0);
        }
        let mut conn = self.lock()?;
        let tx = conn.transaction()?;
        let mut updated = 0usize;
        for seq in local_seqs {
            updated += tx.execute(
                "UPDATE sync_outbox SET segment_id = ?1 WHERE local_seq = ?2 AND segment_id IS NULL",
                params![segment_id, seq],
            )?;
        }
        tx.commit()?;
        Ok(updated)
    }

    pub fn protect_sync_blob(&self, sha256: &str, ttl_ms: i64) -> Result<(), StorageError> {
        let clean = sha256.trim().to_ascii_lowercase();
        if clean.is_empty() {
            return Ok(());
        }
        let expires = now_ms().saturating_add(ttl_ms.max(60_000));
        let conn = self.lock()?;
        conn.execute(
            "INSERT INTO sync_protected_blobs (sha256, expires_at_ms)
             VALUES (?1, ?2)
             ON CONFLICT(sha256) DO UPDATE SET expires_at_ms = MAX(expires_at_ms, excluded.expires_at_ms)",
            params![clean, expires],
        )?;
        Ok(())
    }

    pub fn list_protected_sync_blob_shas(&self) -> Result<HashSet<String>, StorageError> {
        let conn = self.read_lock()?;
        let now = now_ms();
        let mut stmt =
            conn.prepare("SELECT sha256 FROM sync_protected_blobs WHERE expires_at_ms > ?1")?;
        let rows = stmt
            .query_map(params![now], |r| r.get::<_, String>(0))?
            .collect::<Result<HashSet<_>, _>>()?;
        Ok(rows)
    }

    pub fn prune_expired_protected_blobs(&self) -> Result<usize, StorageError> {
        let conn = self.lock()?;
        let removed = conn.execute(
            "DELETE FROM sync_protected_blobs WHERE expires_at_ms <= ?1",
            params![now_ms()],
        )?;
        Ok(removed)
    }

    pub fn set_schedule_owner_device(
        &self,
        schedule_id: &str,
        owner_device_id: Option<&str>,
    ) -> Result<bool, StorageError> {
        let conn = self.lock()?;
        let changed = conn.execute(
            "UPDATE schedules SET owner_device_id = ?2, updated_at_ms = ?3 WHERE id = ?1",
            params![schedule_id.trim(), owner_device_id, now_ms()],
        )?;
        Ok(changed > 0)
    }

    pub fn get_schedule_owner_device(
        &self,
        schedule_id: &str,
    ) -> Result<Option<String>, StorageError> {
        let conn = self.read_lock()?;
        conn.query_row(
            "SELECT owner_device_id FROM schedules WHERE id = ?1",
            params![schedule_id.trim()],
            |r| r.get::<_, Option<String>>(0),
        )
        .optional()
        .map(|opt| opt.flatten())
        .map_err(Into::into)
    }

    pub fn set_connector_owner_device(
        &self,
        account_id: &str,
        owner_device_id: Option<&str>,
    ) -> Result<bool, StorageError> {
        let conn = self.lock()?;
        let changed = conn.execute(
            "UPDATE connector_accounts SET owner_device_id = ?2, updated_at_ms = ?3 WHERE id = ?1",
            params![account_id.trim(), owner_device_id, now_ms()],
        )?;
        Ok(changed > 0)
    }

    pub fn get_connector_owner_device(
        &self,
        account_id: &str,
    ) -> Result<Option<String>, StorageError> {
        let conn = self.read_lock()?;
        conn.query_row(
            "SELECT owner_device_id FROM connector_accounts WHERE id = ?1",
            params![account_id.trim()],
            |r| r.get::<_, Option<String>>(0),
        )
        .optional()
        .map(|opt| opt.flatten())
        .map_err(Into::into)
    }

    pub fn set_review_proposal_logical_target(
        &self,
        proposal_id: &str,
        logical_target: &str,
    ) -> Result<bool, StorageError> {
        let conn = self.lock()?;
        let changed = conn.execute(
            "UPDATE review_proposals SET logical_target = ?2 WHERE id = ?1",
            params![proposal_id.trim(), logical_target.trim()],
        )?;
        Ok(changed > 0)
    }

    pub fn upsert_synced_project(
        &self,
        payload: &SyncedProjectPayload,
        hlc: &str,
    ) -> Result<bool, StorageError> {
        if self.is_tombstoned_at_or_after("project", &payload.id, hlc)? {
            return Ok(false);
        }
        if !self.try_advance_field_clock("project", &payload.id, "meta", hlc)? {
            return Ok(false);
        }
        let clean_name = redact_text(&payload.name).text;
        let settings_json = match &payload.default_route {
            Some(route) => serde_json::json!({ "defaultRoute": route }).to_string(),
            None => "{}".to_string(),
        };
        let conn = self.lock()?;
        // Synced projects NEVER overwrite local `roots_json` on an existing project, and start
        // with empty `roots_json = '[]'` ("Chat only on this device") when newly synced.
        conn.execute(
            "INSERT INTO projects
                (id, name, kind, roots_json, settings_json, archived, pinned, created_at_ms, updated_at_ms)
             VALUES (?1, ?2, ?3, '[]', ?4, ?5, ?6, ?7, ?8)
             ON CONFLICT(id) DO UPDATE SET
                name = excluded.name,
                settings_json = excluded.settings_json,
                archived = CASE WHEN projects.id = ?9 THEN 0 ELSE excluded.archived END,
                pinned = excluded.pinned,
                updated_at_ms = MAX(projects.updated_at_ms, excluded.updated_at_ms)",
            params![
                payload.id,
                clean_name,
                payload.kind.as_str(),
                settings_json,
                if payload.archived && payload.id != GENERAL_PROJECT_ID { 1i64 } else { 0i64 },
                if payload.pinned { 1i64 } else { 0i64 },
                payload.created_at_ms,
                payload.updated_at_ms,
                GENERAL_PROJECT_ID,
            ],
        )?;
        Ok(true)
    }

    pub fn upsert_synced_session(
        &self,
        payload: &SyncedSessionPayload,
        hlc: &str,
    ) -> Result<bool, StorageError> {
        if self.is_tombstoned_at_or_after("session", &payload.id, hlc)? {
            return Ok(false);
        }
        let advance_meta = self.try_advance_field_clock("session", &payload.id, "meta", hlc)?;
        let clean_title = redact_text(&payload.title).text;
        let clean_recap = payload
            .compact_recap_json
            .as_deref()
            .map(|r| redact_text(r).text);
        let clean_prompt = payload
            .system_prompt_override
            .as_deref()
            .map(|p| redact_text(p).text);

        let conn = self.lock()?;
        // Ensure parent_session_id exists locally before linking (avoid FK violations if partial).
        let valid_parent: Option<String> = match payload.parent_session_id.as_deref() {
            Some(pid) => {
                let exists: Option<i64> = conn
                    .query_row("SELECT 1 FROM sessions WHERE id = ?1", params![pid], |r| {
                        r.get(0)
                    })
                    .optional()?;
                exists.map(|_| pid.to_string())
            }
            None => None,
        };

        let existing: Option<i64> = conn
            .query_row(
                "SELECT 1 FROM sessions WHERE id = ?1",
                params![payload.id],
                |r| r.get(0),
            )
            .optional()?;

        if existing.is_none() {
            conn.execute(
                "INSERT INTO sessions
                    (id, project_id, parent_session_id, fork_from_seq, title,
                     model_provider, model_id, credential_kind, reasoning_effort,
                     compact_window_start, compact_recap_json, archivist_cursor,
                     agent_name, system_prompt_override, pinned, archived, marked_unread, sort_order,
                     execution_device_id, execution_ssh_host, isolation_mode,
                     created_at_ms, updated_at_ms)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18, ?19, ?20, ?21, ?22, ?23)",
                params![
                    payload.id,
                    payload.project_id,
                    valid_parent,
                    payload.fork_from_seq.map(i64::from),
                    clean_title,
                    payload.model_provider,
                    payload.model_id,
                    payload.credential_kind,
                    payload.reasoning_effort,
                    i64::from(payload.compact_window_start),
                    clean_recap,
                    i64::from(payload.archivist_cursor),
                    payload.agent_name,
                    clean_prompt,
                    if payload.pinned { 1i64 } else { 0i64 },
                    if payload.archived { 1i64 } else { 0i64 },
                    if payload.marked_unread { 1i64 } else { 0i64 },
                    payload.sort_order,
                    payload.execution_device_id,
                    payload.execution_ssh_host,
                    payload.isolation_mode.as_str(),
                    payload.created_at_ms,
                    payload.updated_at_ms,
                ],
            )?;
            return Ok(true);
        }

        // Always advance archivist_cursor monotonically so no machine re-curates old turns!
        conn.execute(
            "UPDATE sessions
             SET archivist_cursor = MAX(archivist_cursor, ?2)
             WHERE id = ?1",
            params![payload.id, i64::from(payload.archivist_cursor)],
        )?;

        if !advance_meta {
            return Ok(false);
        }

        conn.execute(
            "UPDATE sessions
             SET title = ?2,
                 parent_session_id = COALESCE(?3, parent_session_id),
                 fork_from_seq = COALESCE(?4, fork_from_seq),
                 model_provider = COALESCE(?5, model_provider),
                 model_id = COALESCE(?6, model_id),
                 credential_kind = COALESCE(?7, credential_kind),
                 reasoning_effort = COALESCE(?8, reasoning_effort),
                 compact_window_start = MAX(compact_window_start, ?9),
                 compact_recap_json = COALESCE(?10, compact_recap_json),
                 pinned = ?11,
                 archived = ?12,
                 marked_unread = ?13,
                 sort_order = COALESCE(?14, sort_order),
                 execution_device_id = ?15,
                 execution_ssh_host = ?16,
                 isolation_mode = ?17,
                 updated_at_ms = MAX(updated_at_ms, ?18)
             WHERE id = ?1",
            params![
                payload.id,
                clean_title,
                valid_parent,
                payload.fork_from_seq.map(i64::from),
                payload.model_provider,
                payload.model_id,
                payload.credential_kind,
                payload.reasoning_effort,
                i64::from(payload.compact_window_start),
                clean_recap,
                if payload.pinned { 1i64 } else { 0i64 },
                if payload.archived { 1i64 } else { 0i64 },
                if payload.marked_unread { 1i64 } else { 0i64 },
                payload.sort_order,
                payload.execution_device_id,
                payload.execution_ssh_host,
                payload.isolation_mode.as_str(),
                payload.updated_at_ms,
            ],
        )?;
        Ok(true)
    }

    pub fn upsert_synced_plan(&self, plan: &PlanRecord, hlc: &str) -> Result<bool, StorageError> {
        if !self.try_advance_field_clock("plan", &plan.id, "state", hlc)? {
            return Ok(false);
        }
        let clean_title = redact_text(&plan.title).text;
        let clean_md = redact_text(&plan.markdown).text;
        let clean_fb = plan.feedback.as_deref().map(|f| redact_text(f).text);
        let conn = self.lock()?;
        let session_exists: Option<i64> = conn
            .query_row(
                "SELECT 1 FROM sessions WHERE id = ?1",
                params![plan.session_id],
                |r| r.get(0),
            )
            .optional()?;
        if session_exists.is_none() {
            return Ok(false);
        }
        conn.execute(
            "INSERT INTO plans
                (id, session_id, project_id, title, markdown, status, feedback, created_at_ms, updated_at_ms)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)
             ON CONFLICT(id) DO UPDATE SET
                title = excluded.title,
                markdown = excluded.markdown,
                status = excluded.status,
                feedback = excluded.feedback,
                updated_at_ms = MAX(plans.updated_at_ms, excluded.updated_at_ms)",
            params![
                plan.id,
                plan.session_id,
                plan.project_id,
                clean_title,
                clean_md,
                plan.status.as_str(),
                clean_fb,
                plan.created_at_ms,
                plan.updated_at_ms,
            ],
        )?;
        Ok(true)
    }

    pub fn upsert_synced_tree_blueprint(
        &self,
        bp: &TreeBlueprint,
        hlc: &str,
    ) -> Result<bool, StorageError> {
        if self.is_tombstoned_at_or_after("tree_blueprint", &bp.id, hlc)? {
            return Ok(false);
        }
        if !self.try_advance_field_clock("tree_blueprint", &bp.id, "state", hlc)? {
            return Ok(false);
        }
        let children_json = serde_json::to_string(&bp.children)
            .map_err(|err| StorageError::InvalidInput(err.to_string()))?;
        let conn = self.lock()?;
        conn.execute(
            "INSERT INTO tree_blueprints
                (id, name, description, agent_name, system_prompt_override, workspace_mode,
                 model_provider, model_id, credential_kind, credential_id, reasoning_effort,
                 children_json, created_at_ms, updated_at_ms)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, NULL, ?10, ?11, ?12, ?13)
             ON CONFLICT(id) DO UPDATE SET
                name = excluded.name,
                description = excluded.description,
                agent_name = excluded.agent_name,
                system_prompt_override = excluded.system_prompt_override,
                workspace_mode = excluded.workspace_mode,
                model_provider = excluded.model_provider,
                model_id = excluded.model_id,
                credential_kind = excluded.credential_kind,
                reasoning_effort = excluded.reasoning_effort,
                children_json = excluded.children_json,
                updated_at_ms = MAX(tree_blueprints.updated_at_ms, excluded.updated_at_ms)",
            params![
                bp.id,
                redact_text(&bp.name).text,
                redact_text(&bp.description).text,
                bp.agent_name,
                bp.system_prompt_override
                    .as_deref()
                    .map(|p| redact_text(p).text),
                bp.workspace_mode.as_str(),
                bp.model_provider,
                bp.model_id,
                bp.credential_kind,
                bp.reasoning_effort,
                redact_text(&children_json).text,
                bp.created_at_ms,
                bp.updated_at_ms,
            ],
        )?;
        Ok(true)
    }

    pub fn get_session_sync_extras(
        &self,
        session_id: &str,
    ) -> Result<(u32, Option<String>, u32), StorageError> {
        let conn = self.read_lock()?;
        let row = conn
            .query_row(
                "SELECT compact_window_start, compact_recap_json, archivist_cursor
                 FROM sessions
                 WHERE id = ?1",
                params![session_id],
                |r| {
                    Ok((
                        r.get::<_, i64>(0)?.max(0) as u32,
                        r.get::<_, Option<String>>(1)?,
                        r.get::<_, i64>(2)?.max(0) as u32,
                    ))
                },
            )
            .optional()?;
        Ok(row.unwrap_or((0, None, 0)))
    }

    pub fn upsert_synced_review_proposal(
        &self,
        proposal: &SyncedReviewProposalPayload,
        resolved_local_path: &str,
        hlc: &str,
    ) -> Result<bool, StorageError> {
        if !self.try_advance_field_clock("review_proposal", &proposal.id, "state", hlc)? {
            return Ok(false);
        }
        let conn = self.lock()?;
        conn.execute(
            "INSERT INTO review_proposals
                (id, kind, scope, project_id, target_path, logical_target,
                 title, proposed_content, base_sha256, status, created_at_ms, resolved_at_ms)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, NULL, ?9, ?10, ?11)
             ON CONFLICT(id) DO UPDATE SET
                status = excluded.status,
                resolved_at_ms = COALESCE(excluded.resolved_at_ms, review_proposals.resolved_at_ms),
                logical_target = COALESCE(excluded.logical_target, review_proposals.logical_target)",
            params![
                proposal.id,
                proposal.kind.as_str(),
                proposal.scope,
                proposal.project_id,
                resolved_local_path,
                proposal.logical_target,
                redact_text(&proposal.title).text,
                redact_text(&proposal.proposed_content).text,
                proposal.status.as_str(),
                proposal.created_at_ms,
                proposal.resolved_at_ms,
            ],
        )?;
        Ok(true)
    }

    pub fn list_portable_review_proposals(
        &self,
    ) -> Result<Vec<SyncedReviewProposalPayload>, StorageError> {
        let conn = self.read_lock()?;
        let mut stmt = conn.prepare(
            "SELECT id, kind, scope, project_id, target_path, logical_target,
                    title, proposed_content, status, created_at_ms, resolved_at_ms
             FROM review_proposals
             WHERE kind IN ('memory', 'policy', 'skill')
             ORDER BY created_at_ms ASC",
        )?;
        let rows = stmt
            .query_map([], |r| {
                let raw_kind: String = r.get(1)?;
                let kind = ReviewProposalKind::from_db_str(&raw_kind)
                    .unwrap_or(ReviewProposalKind::Memory);
                let raw_status: String = r.get(8)?;
                let status = ReviewProposalStatus::from_db_str(&raw_status)
                    .unwrap_or(ReviewProposalStatus::Pending);
                let scope: String = r.get(2)?;
                let project_id: Option<String> = r.get(3)?;
                let target_path: String = r.get(4)?;
                let logical_target: Option<String> = r.get(5)?;
                let computed_logical = logical_target.unwrap_or_else(|| {
                    derive_logical_target(kind, &scope, project_id.as_deref(), &target_path)
                });
                Ok(SyncedReviewProposalPayload {
                    id: r.get(0)?,
                    kind,
                    scope,
                    project_id,
                    logical_target: computed_logical,
                    title: r.get(6)?,
                    proposed_content: r.get(7)?,
                    status,
                    created_at_ms: r.get(9)?,
                    resolved_at_ms: r.get(10)?,
                })
            })?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(rows)
    }

    pub fn list_all_plans(&self) -> Result<Vec<PlanRecord>, StorageError> {
        let conn = self.read_lock()?;
        let mut stmt = conn.prepare(
            "SELECT id, session_id, project_id, title, markdown, status, feedback, created_at_ms, updated_at_ms
             FROM plans
             ORDER BY created_at_ms ASC",
        )?;
        let rows = stmt
            .query_map([], |r| {
                let raw_status: String = r.get(5)?;
                let status = PlanStatus::from_db_str(&raw_status).unwrap_or(PlanStatus::Pending);
                Ok(PlanRecord {
                    id: r.get(0)?,
                    session_id: r.get(1)?,
                    project_id: r.get(2)?,
                    title: r.get(3)?,
                    markdown: r.get(4)?,
                    status,
                    feedback: r.get(6)?,
                    created_at_ms: r.get(7)?,
                    updated_at_ms: r.get(8)?,
                })
            })?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(rows)
    }
}

pub fn derive_logical_target(
    kind: ReviewProposalKind,
    scope: &str,
    project_id: Option<&str>,
    target_path: &str,
) -> String {
    match kind {
        ReviewProposalKind::Memory => match scope {
            "user" => "memory:user".to_string(),
            "memory-global" => "memory:global".to_string(),
            _ => match project_id {
                Some(pid) if !pid.trim().is_empty() => format!("memory:project:{}", pid.trim()),
                _ => "memory:global".to_string(),
            },
        },
        ReviewProposalKind::Policy => format!("policy:{scope}"),
        ReviewProposalKind::Skill => {
            let skill_name = std::path::Path::new(target_path)
                .parent()
                .and_then(|p| p.file_name())
                .and_then(|s| s.to_str())
                .unwrap_or("unnamed");
            format!("skill:global:{skill_name}")
        }
        ReviewProposalKind::ReflexPatch | ReviewProposalKind::ConnectorAction => {
            target_path.to_string()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::{
        CreateScheduleInput, CreateSessionInput, ProjectKind, ScheduleCadenceKind,
        ScheduleTargetKind,
    };

    #[test]
    fn sync_device_state_project_roots_and_owner_guards_work() {
        let db = Database::open_in_memory().unwrap();
        let dev = db.ensure_sync_device_state("Workstation").unwrap();
        assert!(dev.device_id.starts_with("dev-"));

        // Synced project starts chat-only until bound locally.
        assert!(db
            .upsert_synced_project(
                &SyncedProjectPayload {
                    id: "proj-1".to_string(),
                    name: "Alpha".to_string(),
                    kind: ProjectKind::Workspace,
                    archived: false,
                    pinned: true,
                    default_route: None,
                    created_at_ms: 1000,
                    updated_at_ms: 1000,
                },
                "0000000000001000-000001-dev-a",
            )
            .unwrap());
        let proj = db.get_project("proj-1").unwrap().unwrap();
        assert!(proj.roots.is_empty());

        db.set_device_project_roots("proj-1", &dev.device_id, &["C:\\repo\\alpha".to_string()])
            .unwrap();
        let bound = db.get_project("proj-1").unwrap().unwrap();
        assert_eq!(bound.roots, vec!["C:\\repo\\alpha"]);

        // Schedule owned by another device must NOT be claimed locally.
        let sched = db
            .create_schedule(CreateScheduleInput {
                project_id: GENERAL_PROJECT_ID.to_string(),
                name: "Morning digest".to_string(),
                prompt: "Summarize".to_string(),
                cadence_kind: ScheduleCadenceKind::Interval,
                cadence_value: "60".to_string(),
                timezone: Some("UTC".to_string()),
                allow_web_tools: false,
                retention_days: Some(7),
                max_duration_seconds: Some(60),
                enabled: Some(true),
                next_run_at_ms: Some(100),
                target_kind: ScheduleTargetKind::Prompt,
                reflex_id: None,
                misfire_policy: None,
                misfire_window_seconds: None,
                model_provider: None,
                model_id: None,
                credential_kind: None,
                credential_id: None,
                reasoning_effort: None,
                capability_grants: None,
                delivery_targets: None,
                notify_only_on_actionable: None,
                reflex_params: None,
                ..Default::default()
            })
            .unwrap();
        db.set_schedule_owner_device(&sched.id, Some("dev-mac-mini"))
            .unwrap();
        let claimed = db.claim_due_schedules_atomic(500).unwrap();
        assert!(claimed.is_empty());

        // Transfer ownership to this device -> now claimed!
        db.set_schedule_owner_device(&sched.id, Some(&dev.device_id))
            .unwrap();
        let claimed_after = db.claim_due_schedules_atomic(500).unwrap();
        assert_eq!(claimed_after.len(), 1);
    }

    #[test]
    fn synced_messages_append_on_fast_path_and_detect_offline_divergence() {
        let db = Database::open_in_memory().unwrap();
        let dev = db.ensure_sync_device_state("PC").unwrap();
        let sess = db
            .create_session(CreateSessionInput {
                project_id: GENERAL_PROJECT_ID.to_string(),
                title: Some("Sync Chat".to_string()),
            })
            .unwrap();

        let msg1 = PortableMessageRecord {
            msg_uuid: "m-1".to_string(),
            parent_msg_uuid: None,
            origin_device_id: "dev-remote".to_string(),
            hlc: "0000000000001000-000001-dev-remote".to_string(),
            session_id: sess.id.clone(),
            seq: 0,
            role: "user".to_string(),
            json: r#"{"role":"user","parts":[{"type":"text","text":"hi"}]}"#.to_string(),
            search_text: "hi".to_string(),
            created_at_ms: 1000,
        };
        let msg2_a = PortableMessageRecord {
            msg_uuid: "m-2a".to_string(),
            parent_msg_uuid: Some("m-1".to_string()),
            origin_device_id: dev.device_id.clone(),
            hlc: "0000000000002000-000001-dev-a".to_string(),
            session_id: sess.id.clone(),
            seq: 1,
            role: "assistant".to_string(),
            json: r#"{"role":"assistant","parts":[{"type":"text","text":"reply A"}]}"#.to_string(),
            search_text: "reply A".to_string(),
            created_at_ms: 2000,
        };
        let msg2_b = PortableMessageRecord {
            msg_uuid: "m-2b".to_string(),
            parent_msg_uuid: Some("m-1".to_string()),
            origin_device_id: "dev-b".to_string(),
            hlc: "0000000000002100-000001-dev-b".to_string(),
            session_id: sess.id.clone(),
            seq: 1,
            role: "assistant".to_string(),
            json: r#"{"role":"assistant","parts":[{"type":"text","text":"reply B"}]}"#.to_string(),
            search_text: "reply B".to_string(),
            created_at_ms: 2100,
        };

        assert_eq!(
            db.apply_synced_session_messages(&sess.id, &dev.device_id, &[msg1.clone(), msg2_a])
                .unwrap(),
            SyncMessageApplyOutcome::Appended(2)
        );
        match db
            .apply_synced_session_messages(&sess.id, &dev.device_id, &[msg1, msg2_b])
            .unwrap()
        {
            SyncMessageApplyOutcome::Diverged {
                common_prefix_len, ..
            } => assert_eq!(common_prefix_len, 1),
            other => panic!("expected Diverged, got {other:?}"),
        }
    }
}
