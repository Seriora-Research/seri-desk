use rusqlite::{params, OptionalExtension, Row};
use uuid::Uuid;

use crate::error::StorageError;
use crate::models::{
    DeviceCapabilityCacheRecord, NewPairedDeviceInput, PairedDeviceRecord, PairedDeviceRole,
    PreviewTunnelRecord, SshHostProfileRecord, WebAuthnCredentialRecord,
};
use crate::redact::redact_text;

use super::{now_ms, Database};

const MAX_DEVICE_NAME_CHARS: usize = 80;
const MAX_DEVICE_PLATFORM_CHARS: usize = 40;

fn map_paired_device_row(row: &Row<'_>) -> rusqlite::Result<PairedDeviceRecord> {
    let raw_role: String = row.get(3)?;
    let role = PairedDeviceRole::from_db_str(&raw_role).ok_or_else(|| {
        rusqlite::Error::FromSqlConversionFailure(
            3,
            rusqlite::types::Type::Text,
            format!("invalid paired device role '{raw_role}'").into(),
        )
    })?;
    Ok(PairedDeviceRecord {
        id: row.get(0)?,
        name: row.get(1)?,
        platform: row.get(2)?,
        role,
        created_at_ms: row.get(4)?,
        last_seen_ms: row.get(5)?,
        revoked_at_ms: row.get(6)?,
    })
}

fn normalize_device_name(raw: &str) -> Result<String, StorageError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(StorageError::InvalidInput(
            "device name must not be empty".to_string(),
        ));
    }
    let redacted = redact_text(trimmed).text;
    let clamped: String = redacted.chars().take(MAX_DEVICE_NAME_CHARS).collect();
    if clamped.trim().is_empty() {
        return Err(StorageError::InvalidInput(
            "device name must not be empty".to_string(),
        ));
    }
    Ok(clamped)
}

fn normalize_platform(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return "mobile".to_string();
    }
    trimmed
        .chars()
        .take(MAX_DEVICE_PLATFORM_CHARS)
        .collect::<String>()
}

fn validate_token_hash(raw: &str) -> Result<String, StorageError> {
    let trimmed = raw.trim();
    if trimmed.len() != 64 || !trimmed.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(StorageError::InvalidInput(
            "device token hash must be a 64-character hex SHA-256 digest".to_string(),
        ));
    }
    Ok(trimmed.to_ascii_lowercase())
}

impl Database {
    pub fn insert_paired_device(
        &self,
        input: NewPairedDeviceInput,
    ) -> Result<PairedDeviceRecord, StorageError> {
        let name = normalize_device_name(&input.name)?;
        let platform = normalize_platform(&input.platform);
        let token_hash = validate_token_hash(&input.token_hash)?;
        let id = input
            .id
            .map(|v| v.trim().to_string())
            .filter(|v| !v.is_empty())
            .unwrap_or_else(|| Uuid::new_v4().to_string());
        let now = now_ms();

        let conn = self.lock()?;
        conn.execute(
            "INSERT INTO paired_devices
                (id, name, platform, role, token_hash, created_at_ms, last_seen_ms, revoked_at_ms)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?6, NULL)",
            params![id, name, platform, input.role.as_str(), token_hash, now],
        )?;

        Ok(PairedDeviceRecord {
            id,
            name,
            platform,
            role: input.role,
            created_at_ms: now,
            last_seen_ms: Some(now),
            revoked_at_ms: None,
        })
    }

    pub fn upsert_device_capabilities_cache(
        &self,
        device_id: &str,
        capabilities_json: &str,
    ) -> Result<DeviceCapabilityCacheRecord, StorageError> {
        let trimmed = device_id.trim();
        if trimmed.is_empty() {
            return Err(StorageError::InvalidInput(
                "device_id must not be empty".to_string(),
            ));
        }
        let redacted = redact_text(capabilities_json).text;
        let now = now_ms();
        let conn = self.lock()?;
        conn.execute(
            "INSERT INTO device_capabilities_cache (device_id, capabilities_json, updated_at_ms)
             VALUES (?1, ?2, ?3)
             ON CONFLICT(device_id) DO UPDATE SET
                 capabilities_json = excluded.capabilities_json,
                 updated_at_ms = excluded.updated_at_ms",
            params![trimmed, redacted, now],
        )?;
        Ok(DeviceCapabilityCacheRecord {
            device_id: trimmed.to_string(),
            capabilities_json: redacted,
            updated_at_ms: now,
        })
    }

    pub fn get_device_capabilities_cache(
        &self,
        device_id: &str,
    ) -> Result<Option<DeviceCapabilityCacheRecord>, StorageError> {
        let trimmed = device_id.trim();
        if trimmed.is_empty() {
            return Ok(None);
        }
        let conn = self.read_lock()?;
        conn.query_row(
            "SELECT device_id, capabilities_json, updated_at_ms
             FROM device_capabilities_cache
             WHERE device_id = ?1",
            params![trimmed],
            |r| {
                Ok(DeviceCapabilityCacheRecord {
                    device_id: r.get(0)?,
                    capabilities_json: r.get(1)?,
                    updated_at_ms: r.get(2)?,
                })
            },
        )
        .optional()
        .map_err(Into::into)
    }

    pub fn list_device_capabilities_cache(
        &self,
    ) -> Result<Vec<DeviceCapabilityCacheRecord>, StorageError> {
        let conn = self.read_lock()?;
        let mut stmt = conn.prepare(
            "SELECT device_id, capabilities_json, updated_at_ms
             FROM device_capabilities_cache
             ORDER BY updated_at_ms DESC",
        )?;
        let rows = stmt
            .query_map([], |r| {
                Ok(DeviceCapabilityCacheRecord {
                    device_id: r.get(0)?,
                    capabilities_json: r.get(1)?,
                    updated_at_ms: r.get(2)?,
                })
            })?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(rows)
    }

    pub fn delete_device_capabilities_cache(&self, device_id: &str) -> Result<bool, StorageError> {
        let conn = self.lock()?;
        let removed = conn.execute(
            "DELETE FROM device_capabilities_cache WHERE device_id = ?1",
            params![device_id.trim()],
        )?;
        Ok(removed > 0)
    }

    pub fn upsert_ssh_host_profile(
        &self,
        host_alias: &str,
        daemon_port: u16,
        touch_last_used: bool,
    ) -> Result<SshHostProfileRecord, StorageError> {
        let trimmed = host_alias.trim();
        if trimmed.is_empty() || trimmed.len() > 128 {
            return Err(StorageError::InvalidInput(
                "SSH host alias must be 1..=128 characters".to_string(),
            ));
        }
        let port = if daemon_port < 1024 {
            return Err(StorageError::InvalidInput(
                "seri-daemon port must be >= 1024".to_string(),
            ));
        } else {
            daemon_port
        };
        let used_ms = if touch_last_used {
            Some(now_ms())
        } else {
            None
        };
        let conn = self.lock()?;
        conn.execute(
            "INSERT INTO ssh_host_profiles (host_alias, daemon_port, last_used_at_ms)
             VALUES (?1, ?2, ?3)
             ON CONFLICT(host_alias) DO UPDATE SET
                 daemon_port = excluded.daemon_port,
                 last_used_at_ms = COALESCE(excluded.last_used_at_ms, ssh_host_profiles.last_used_at_ms)",
            params![trimmed, i64::from(port), used_ms],
        )?;
        let last_used_at_ms: Option<i64> = conn
            .query_row(
                "SELECT last_used_at_ms FROM ssh_host_profiles WHERE host_alias = ?1",
                params![trimmed],
                |r| r.get(0),
            )
            .optional()?
            .flatten();
        Ok(SshHostProfileRecord {
            host_alias: trimmed.to_string(),
            daemon_port: port,
            last_used_at_ms,
        })
    }

    pub fn list_ssh_host_profiles(&self) -> Result<Vec<SshHostProfileRecord>, StorageError> {
        let conn = self.read_lock()?;
        let mut stmt = conn.prepare(
            "SELECT host_alias, daemon_port, last_used_at_ms
             FROM ssh_host_profiles
             ORDER BY COALESCE(last_used_at_ms, 0) DESC, host_alias ASC",
        )?;
        let rows = stmt
            .query_map([], |r| {
                let port_i64: i64 = r.get(1)?;
                Ok(SshHostProfileRecord {
                    host_alias: r.get(0)?,
                    daemon_port: u16::try_from(port_i64.clamp(1024, 65535)).unwrap_or(47892),
                    last_used_at_ms: r.get(2)?,
                })
            })?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(rows)
    }

    pub fn get_ssh_host_profile(
        &self,
        host_alias: &str,
    ) -> Result<Option<SshHostProfileRecord>, StorageError> {
        let conn = self.read_lock()?;
        conn.query_row(
            "SELECT host_alias, daemon_port, last_used_at_ms
             FROM ssh_host_profiles
             WHERE host_alias = ?1",
            params![host_alias.trim()],
            |r| {
                let port_i64: i64 = r.get(1)?;
                Ok(SshHostProfileRecord {
                    host_alias: r.get(0)?,
                    daemon_port: u16::try_from(port_i64.clamp(1024, 65535)).unwrap_or(47892),
                    last_used_at_ms: r.get(2)?,
                })
            },
        )
        .optional()
        .map_err(Into::into)
    }

    pub fn delete_ssh_host_profile(&self, host_alias: &str) -> Result<bool, StorageError> {
        let conn = self.lock()?;
        let removed = conn.execute(
            "DELETE FROM ssh_host_profiles WHERE host_alias = ?1",
            params![host_alias.trim()],
        )?;
        Ok(removed > 0)
    }

    pub fn insert_preview_tunnel(&self, record: &PreviewTunnelRecord) -> Result<(), StorageError> {
        let clean_label = record.label.as_deref().map(|l| redact_text(l).text);
        let conn = self.lock()?;
        conn.execute(
            "INSERT INTO preview_tunnels
                (id, session_id, target_port, listen_port, label, created_at_ms, expires_at_ms, revoked_at_ms)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            params![
                record.id,
                record.session_id,
                i64::from(record.target_port),
                i64::from(record.listen_port),
                clean_label,
                record.created_at_ms,
                record.expires_at_ms,
                record.revoked_at_ms,
            ],
        )?;
        Ok(())
    }

    pub fn revoke_preview_tunnel_record(&self, tunnel_id: &str) -> Result<bool, StorageError> {
        let conn = self.lock()?;
        let changed = conn.execute(
            "UPDATE preview_tunnels SET revoked_at_ms = COALESCE(revoked_at_ms, ?2) WHERE id = ?1",
            params![tunnel_id.trim(), now_ms()],
        )?;
        Ok(changed > 0)
    }

    pub fn upsert_webauthn_credential(
        &self,
        device_id: &str,
        credential_id_b64: &str,
        public_key_cose: &[u8],
        sign_count: u32,
    ) -> Result<WebAuthnCredentialRecord, StorageError> {
        let now = now_ms();
        let conn = self.lock()?;
        conn.execute(
            "INSERT INTO webauthn_credentials
                (device_id, credential_id_b64, public_key_cose, sign_count, created_at_ms)
             VALUES (?1, ?2, ?3, ?4, ?5)
             ON CONFLICT(device_id) DO UPDATE SET
                credential_id_b64 = excluded.credential_id_b64,
                public_key_cose = excluded.public_key_cose,
                sign_count = excluded.sign_count",
            params![
                device_id.trim(),
                credential_id_b64.trim(),
                public_key_cose,
                i64::from(sign_count),
                now,
            ],
        )?;
        Ok(WebAuthnCredentialRecord {
            device_id: device_id.trim().to_string(),
            credential_id_b64: credential_id_b64.trim().to_string(),
            public_key_cose: public_key_cose.to_vec(),
            sign_count,
            created_at_ms: now,
        })
    }

    pub fn get_webauthn_credential(
        &self,
        device_id: &str,
    ) -> Result<Option<WebAuthnCredentialRecord>, StorageError> {
        let conn = self.read_lock()?;
        conn.query_row(
            "SELECT device_id, credential_id_b64, public_key_cose, sign_count, created_at_ms
             FROM webauthn_credentials
             WHERE device_id = ?1",
            params![device_id.trim()],
            |r| {
                let sc: i64 = r.get(3)?;
                Ok(WebAuthnCredentialRecord {
                    device_id: r.get(0)?,
                    credential_id_b64: r.get(1)?,
                    public_key_cose: r.get(2)?,
                    sign_count: u32::try_from(sc.max(0)).unwrap_or(u32::MAX),
                    created_at_ms: r.get(4)?,
                })
            },
        )
        .optional()
        .map_err(Into::into)
    }

    pub fn delete_webauthn_credential(&self, device_id: &str) -> Result<bool, StorageError> {
        let conn = self.lock()?;
        let removed = conn.execute(
            "DELETE FROM webauthn_credentials WHERE device_id = ?1",
            params![device_id.trim()],
        )?;
        Ok(removed > 0)
    }

    pub fn list_paired_devices(
        &self,
        include_revoked: bool,
    ) -> Result<Vec<PairedDeviceRecord>, StorageError> {
        let conn = self.read_lock()?;
        let sql = if include_revoked {
            "SELECT id, name, platform, role, created_at_ms, last_seen_ms, revoked_at_ms
             FROM paired_devices
             ORDER BY revoked_at_ms IS NOT NULL ASC, COALESCE(last_seen_ms, created_at_ms) DESC"
        } else {
            "SELECT id, name, platform, role, created_at_ms, last_seen_ms, revoked_at_ms
             FROM paired_devices
             WHERE revoked_at_ms IS NULL
             ORDER BY COALESCE(last_seen_ms, created_at_ms) DESC"
        };
        let mut stmt = conn.prepare(sql)?;
        let rows = stmt
            .query_map([], map_paired_device_row)?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(rows)
    }

    pub fn get_paired_device(&self, id: &str) -> Result<Option<PairedDeviceRecord>, StorageError> {
        let conn = self.read_lock()?;
        conn.query_row(
            "SELECT id, name, platform, role, created_at_ms, last_seen_ms, revoked_at_ms
             FROM paired_devices
             WHERE id = ?1",
            params![id.trim()],
            map_paired_device_row,
        )
        .optional()
        .map_err(Into::into)
    }

    pub fn find_active_paired_device_by_token_hash(
        &self,
        token_hash: &str,
    ) -> Result<Option<PairedDeviceRecord>, StorageError> {
        let normalized = match validate_token_hash(token_hash) {
            Ok(v) => v,
            Err(_) => return Ok(None),
        };
        let conn = self.read_lock()?;
        conn.query_row(
            "SELECT id, name, platform, role, created_at_ms, last_seen_ms, revoked_at_ms
             FROM paired_devices
             WHERE token_hash = ?1 AND revoked_at_ms IS NULL",
            params![normalized],
            map_paired_device_row,
        )
        .optional()
        .map_err(Into::into)
    }

    pub fn touch_paired_device_last_seen(
        &self,
        id: &str,
        seen_at_ms: i64,
    ) -> Result<bool, StorageError> {
        let conn = self.lock()?;
        let changed = conn.execute(
            "UPDATE paired_devices
             SET last_seen_ms = ?2
             WHERE id = ?1 AND revoked_at_ms IS NULL",
            params![id.trim(), seen_at_ms],
        )?;
        Ok(changed > 0)
    }

    pub fn rename_paired_device(
        &self,
        id: &str,
        name: &str,
    ) -> Result<Option<PairedDeviceRecord>, StorageError> {
        let clean_name = normalize_device_name(name)?;
        let conn = self.lock()?;
        let changed = conn.execute(
            "UPDATE paired_devices
             SET name = ?2
             WHERE id = ?1 AND revoked_at_ms IS NULL",
            params![id.trim(), clean_name],
        )?;
        if changed == 0 {
            return Ok(None);
        }
        conn.query_row(
            "SELECT id, name, platform, role, created_at_ms, last_seen_ms, revoked_at_ms
             FROM paired_devices
             WHERE id = ?1",
            params![id.trim()],
            map_paired_device_row,
        )
        .optional()
        .map_err(Into::into)
    }

    pub fn revoke_paired_device(&self, id: &str) -> Result<bool, StorageError> {
        let now = now_ms();
        let conn = self.lock()?;
        let changed = conn.execute(
            "UPDATE paired_devices
             SET revoked_at_ms = ?2
             WHERE id = ?1 AND revoked_at_ms IS NULL",
            params![id.trim(), now],
        )?;
        Ok(changed > 0)
    }

    pub fn revoke_all_paired_devices(&self) -> Result<u64, StorageError> {
        let now = now_ms();
        let conn = self.lock()?;
        let changed = conn.execute(
            "UPDATE paired_devices
             SET revoked_at_ms = ?1
             WHERE revoked_at_ms IS NULL",
            params![now],
        )?;
        Ok(changed as u64)
    }

    pub fn delete_paired_device(&self, id: &str) -> Result<bool, StorageError> {
        let conn = self.lock()?;
        let changed = conn.execute(
            "DELETE FROM paired_devices WHERE id = ?1",
            params![id.trim()],
        )?;
        Ok(changed > 0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_hash(ch: char) -> String {
        std::iter::repeat_n(ch, 64).collect()
    }

    #[test]
    fn paired_devices_crud_and_revocation_work() {
        let db = Database::open_in_memory().unwrap();
        let hash = sample_hash('a');
        let created = db
            .insert_paired_device(NewPairedDeviceInput {
                id: None,
                name: "Lionel iPhone".to_string(),
                platform: "iOS".to_string(),
                role: PairedDeviceRole::Companion,
                token_hash: hash.clone(),
            })
            .unwrap();

        assert_eq!(created.name, "Lionel iPhone");
        assert_eq!(created.platform, "iOS");
        assert_eq!(created.role, PairedDeviceRole::Companion);
        assert!(created.revoked_at_ms.is_none());

        let found = db
            .find_active_paired_device_by_token_hash(&hash)
            .unwrap()
            .expect("active device should resolve");
        assert_eq!(found.id, created.id);

        let renamed = db
            .rename_paired_device(&created.id, "Personal iPhone")
            .unwrap()
            .expect("rename should succeed");
        assert_eq!(renamed.name, "Personal iPhone");

        assert!(db
            .touch_paired_device_last_seen(&created.id, created.created_at_ms + 5000)
            .unwrap());

        assert!(db.revoke_paired_device(&created.id).unwrap());
        assert!(db
            .find_active_paired_device_by_token_hash(&hash)
            .unwrap()
            .is_none());
        assert!(db.list_paired_devices(false).unwrap().is_empty());
        assert_eq!(db.list_paired_devices(true).unwrap().len(), 1);
    }

    #[test]
    fn paired_devices_reject_invalid_token_hash_or_empty_name() {
        let db = Database::open_in_memory().unwrap();
        assert!(db
            .insert_paired_device(NewPairedDeviceInput {
                id: None,
                name: "   ".to_string(),
                platform: "iOS".to_string(),
                role: PairedDeviceRole::Companion,
                token_hash: sample_hash('b'),
            })
            .is_err());

        assert!(db
            .insert_paired_device(NewPairedDeviceInput {
                id: None,
                name: "Phone".to_string(),
                platform: "iOS".to_string(),
                role: PairedDeviceRole::Companion,
                token_hash: "not-a-sha256".to_string(),
            })
            .is_err());
    }
}
