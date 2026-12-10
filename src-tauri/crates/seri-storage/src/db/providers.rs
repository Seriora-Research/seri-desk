use rusqlite::{params, Connection, OptionalExtension, Row};
use url::Url;
use uuid::Uuid;

use crate::error::StorageError;
use crate::models::{
    CatalogCacheEntry, CreateCredentialAccountInput, CreateLocalEndpointInput,
    CredentialAccountKind, CredentialAccountRecord, LocalEndpointRecord, LocalModelOverrideRecord,
    LocalPreset, UpdateLocalEndpointInput, UpsertLocalModelOverrideInput,
};
use crate::redact::redact_text;
use crate::secrets::SecretId;

use super::{now_ms, Database, MAX_CREDENTIAL_LABEL_CHARS};

impl Database {
    pub fn get_catalog_cache(
        &self,
        source: &str,
    ) -> Result<Option<CatalogCacheEntry>, StorageError> {
        let source = source.trim();
        if source.is_empty() {
            return Err(StorageError::InvalidInput(
                "catalog cache source must not be empty".to_string(),
            ));
        }
        let conn = self.read_lock()?;
        conn.query_row(
            "SELECT source, etag, payload_json, fetched_at_ms
             FROM provider_catalog_cache
             WHERE source = ?1",
            params![source],
            |row| {
                Ok(CatalogCacheEntry {
                    source: row.get(0)?,
                    etag: row.get(1)?,
                    payload_json: row.get(2)?,
                    fetched_at_ms: row.get(3)?,
                })
            },
        )
        .optional()
        .map_err(StorageError::from)
    }

    pub fn put_catalog_cache(
        &self,
        source: &str,
        etag: Option<&str>,
        payload_json: &str,
        fetched_at_ms: i64,
    ) -> Result<(), StorageError> {
        let source = source.trim();
        if source.is_empty() {
            return Err(StorageError::InvalidInput(
                "catalog cache source must not be empty".to_string(),
            ));
        }
        let conn = self.lock()?;
        conn.execute(
            "INSERT INTO provider_catalog_cache (source, etag, payload_json, fetched_at_ms)
             VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT(source) DO UPDATE SET
                 etag = excluded.etag,
                 payload_json = excluded.payload_json,
                 fetched_at_ms = excluded.fetched_at_ms",
            params![source, etag, payload_json, fetched_at_ms],
        )?;
        self.bump_catalog_generation();
        Ok(())
    }

    pub fn touch_catalog_cache(
        &self,
        source: &str,
        etag: Option<&str>,
        fetched_at_ms: i64,
    ) -> Result<bool, StorageError> {
        let source = source.trim();
        if source.is_empty() {
            return Err(StorageError::InvalidInput(
                "catalog cache source must not be empty".to_string(),
            ));
        }
        let conn = self.lock()?;
        let updated = conn.execute(
            "UPDATE provider_catalog_cache
             SET etag = COALESCE(?2, etag),
                 fetched_at_ms = ?3
             WHERE source = ?1",
            params![source, etag, fetched_at_ms],
        )?;
        Ok(updated > 0)
    }

    pub fn list_local_endpoints(&self) -> Result<Vec<LocalEndpointRecord>, StorageError> {
        let conn = self.read_lock()?;
        let mut stmt = conn.prepare(
            "SELECT id, name, preset, base_url, enabled, created_at_ms, updated_at_ms
             FROM local_endpoints
             ORDER BY created_at_ms ASC, id ASC",
        )?;
        let rows = stmt.query_map([], map_local_endpoint_row)?;
        let mut endpoints = Vec::new();
        for row in rows {
            endpoints.push(row?);
        }
        Ok(endpoints)
    }

    pub fn get_local_endpoint(
        &self,
        id: &str,
    ) -> Result<Option<LocalEndpointRecord>, StorageError> {
        let conn = self.read_lock()?;
        get_local_endpoint_tx(&conn, id)
    }

    pub fn create_local_endpoint(
        &self,
        input: CreateLocalEndpointInput,
    ) -> Result<LocalEndpointRecord, StorageError> {
        let name = validate_local_endpoint_name(&input.name)?;
        let base_url = validate_local_endpoint_url(&input.base_url)?;
        let id = format!("local-{}-{}", input.preset.as_str(), Uuid::new_v4());
        let now = now_ms();

        let conn = self.lock()?;
        conn.execute(
            "INSERT INTO local_endpoints (id, name, preset, base_url, enabled, created_at_ms, updated_at_ms)
             VALUES (?1, ?2, ?3, ?4, 1, ?5, ?5)",
            params![id, name, input.preset.as_str(), base_url, now],
        )?;

        Ok(LocalEndpointRecord {
            id,
            name,
            preset: input.preset,
            base_url,
            enabled: true,
            created_at_ms: now,
            updated_at_ms: now,
        })
    }

    pub fn update_local_endpoint(
        &self,
        id: &str,
        input: UpdateLocalEndpointInput,
    ) -> Result<LocalEndpointRecord, StorageError> {
        let conn = self.lock()?;
        let mut endpoint = get_local_endpoint_tx(&conn, id)?
            .ok_or_else(|| StorageError::NotFound(format!("local endpoint '{id}'")))?;

        if let Some(name) = input.name {
            endpoint.name = validate_local_endpoint_name(&name)?;
        }
        if let Some(base_url) = input.base_url {
            endpoint.base_url = validate_local_endpoint_url(&base_url)?;
        }
        if let Some(enabled) = input.enabled {
            endpoint.enabled = enabled;
        }
        endpoint.updated_at_ms = now_ms();

        conn.execute(
            "UPDATE local_endpoints
             SET name = ?1, base_url = ?2, enabled = ?3, updated_at_ms = ?4
             WHERE id = ?5",
            params![
                endpoint.name,
                endpoint.base_url,
                i64::from(endpoint.enabled),
                endpoint.updated_at_ms,
                endpoint.id
            ],
        )?;

        Ok(endpoint)
    }

    pub fn delete_local_endpoint(&self, id: &str) -> Result<bool, StorageError> {
        let conn = self.lock()?;
        let changed = conn.execute("DELETE FROM local_endpoints WHERE id = ?1", params![id])?;
        Ok(changed > 0)
    }

    pub fn list_local_model_overrides(
        &self,
        endpoint_id: &str,
    ) -> Result<Vec<LocalModelOverrideRecord>, StorageError> {
        let conn = self.read_lock()?;
        let mut stmt = conn.prepare(
            "SELECT endpoint_id, model_id, context_window, max_output_tokens,
                    supports_tool_calling, supports_vision, reasoning_wire_format, updated_at_ms
             FROM local_model_overrides
             WHERE endpoint_id = ?1
             ORDER BY model_id ASC",
        )?;
        let rows = stmt.query_map(params![endpoint_id], map_local_model_override_row)?;
        let mut overrides = Vec::new();
        for row in rows {
            overrides.push(row?);
        }
        Ok(overrides)
    }

    pub fn upsert_local_model_override(
        &self,
        input: UpsertLocalModelOverrideInput,
    ) -> Result<LocalModelOverrideRecord, StorageError> {
        let model_id = input.model_id.trim();
        if model_id.is_empty() {
            return Err(StorageError::InvalidInput(
                "local model override model_id must not be empty".to_string(),
            ));
        }
        if input.context_window == Some(0) {
            return Err(StorageError::InvalidInput(
                "context_window must be greater than 0".to_string(),
            ));
        }
        if input.max_output_tokens == Some(0) {
            return Err(StorageError::InvalidInput(
                "max_output_tokens must be greater than 0".to_string(),
            ));
        }
        let reasoning_wire_format = input
            .reasoning_wire_format
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(ToOwned::to_owned);

        let conn = self.lock()?;
        if get_local_endpoint_tx(&conn, &input.endpoint_id)?.is_none() {
            return Err(StorageError::NotFound(format!(
                "local endpoint '{}'",
                input.endpoint_id
            )));
        }

        let now = now_ms();
        conn.execute(
            "INSERT INTO local_model_overrides (
                 endpoint_id, model_id, context_window, max_output_tokens,
                 supports_tool_calling, supports_vision, reasoning_wire_format, updated_at_ms
             )
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
             ON CONFLICT(endpoint_id, model_id) DO UPDATE SET
                 context_window = excluded.context_window,
                 max_output_tokens = excluded.max_output_tokens,
                 supports_tool_calling = excluded.supports_tool_calling,
                 supports_vision = excluded.supports_vision,
                 reasoning_wire_format = excluded.reasoning_wire_format,
                 updated_at_ms = excluded.updated_at_ms",
            params![
                input.endpoint_id,
                model_id,
                input.context_window.map(i64::from),
                input.max_output_tokens.map(i64::from),
                input.supports_tool_calling.map(i64::from),
                input.supports_vision.map(i64::from),
                reasoning_wire_format,
                now
            ],
        )?;

        Ok(LocalModelOverrideRecord {
            endpoint_id: input.endpoint_id,
            model_id: model_id.to_string(),
            context_window: input.context_window,
            max_output_tokens: input.max_output_tokens,
            supports_tool_calling: input.supports_tool_calling,
            supports_vision: input.supports_vision,
            reasoning_wire_format,
            updated_at_ms: now,
        })
    }

    pub fn delete_local_model_override(
        &self,
        endpoint_id: &str,
        model_id: &str,
    ) -> Result<bool, StorageError> {
        let conn = self.lock()?;
        let changed = conn.execute(
            "DELETE FROM local_model_overrides WHERE endpoint_id = ?1 AND model_id = ?2",
            params![endpoint_id, model_id],
        )?;
        Ok(changed > 0)
    }

    pub fn list_credential_accounts(
        &self,
        kind: Option<CredentialAccountKind>,
        provider_id: Option<&str>,
    ) -> Result<Vec<CredentialAccountRecord>, StorageError> {
        let conn = self.read_lock()?;
        let normalized_provider = provider_id
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_ascii_lowercase);
        let mut records = Vec::new();
        match (kind, normalized_provider.as_deref()) {
            (Some(kind), Some(provider)) => {
                let mut stmt = conn.prepare(
                    "SELECT id, kind, provider_id, label, secret_id, masked_hint,
                            is_default, created_at_ms, updated_at_ms
                     FROM credential_accounts
                     WHERE kind = ?1 AND provider_id = ?2
                     ORDER BY provider_id ASC, is_default DESC, created_at_ms ASC, rowid ASC",
                )?;
                let rows =
                    stmt.query_map(params![kind.as_str(), provider], map_credential_account_row)?;
                for row in rows {
                    records.push(row?);
                }
            }
            (Some(kind), None) => {
                let mut stmt = conn.prepare(
                    "SELECT id, kind, provider_id, label, secret_id, masked_hint,
                            is_default, created_at_ms, updated_at_ms
                     FROM credential_accounts
                     WHERE kind = ?1
                     ORDER BY provider_id ASC, is_default DESC, created_at_ms ASC, rowid ASC",
                )?;
                let rows = stmt.query_map(params![kind.as_str()], map_credential_account_row)?;
                for row in rows {
                    records.push(row?);
                }
            }
            (None, Some(provider)) => {
                let mut stmt = conn.prepare(
                    "SELECT id, kind, provider_id, label, secret_id, masked_hint,
                            is_default, created_at_ms, updated_at_ms
                     FROM credential_accounts
                     WHERE provider_id = ?1
                     ORDER BY provider_id ASC, is_default DESC, created_at_ms ASC, rowid ASC",
                )?;
                let rows = stmt.query_map(params![provider], map_credential_account_row)?;
                for row in rows {
                    records.push(row?);
                }
            }
            (None, None) => {
                let mut stmt = conn.prepare(
                    "SELECT id, kind, provider_id, label, secret_id, masked_hint,
                            is_default, created_at_ms, updated_at_ms
                     FROM credential_accounts
                     ORDER BY provider_id ASC, is_default DESC, created_at_ms ASC, rowid ASC",
                )?;
                let rows = stmt.query_map([], map_credential_account_row)?;
                for row in rows {
                    records.push(row?);
                }
            }
        }
        Ok(records)
    }

    pub fn get_credential_account(
        &self,
        id: &str,
    ) -> Result<Option<CredentialAccountRecord>, StorageError> {
        let conn = self.read_lock()?;
        get_credential_account_tx(&conn, id)
    }

    pub fn get_credential_account_by_secret_id(
        &self,
        secret_id: &str,
    ) -> Result<Option<CredentialAccountRecord>, StorageError> {
        let conn = self.read_lock()?;
        conn.query_row(
            "SELECT id, kind, provider_id, label, secret_id, masked_hint,
                    is_default, created_at_ms, updated_at_ms
             FROM credential_accounts
             WHERE secret_id = ?1",
            params![secret_id],
            map_credential_account_row,
        )
        .optional()
        .map_err(StorageError::from)
    }

    pub fn get_default_credential_account(
        &self,
        kind: CredentialAccountKind,
        provider_id: &str,
    ) -> Result<Option<CredentialAccountRecord>, StorageError> {
        let provider_id = validate_credential_provider_id(provider_id)?;
        let conn = self.read_lock()?;
        conn.query_row(
            "SELECT id, kind, provider_id, label, secret_id, masked_hint,
                    is_default, created_at_ms, updated_at_ms
             FROM credential_accounts
             WHERE kind = ?1 AND provider_id = ?2
             ORDER BY is_default DESC, created_at_ms ASC, rowid ASC
             LIMIT 1",
            params![kind.as_str(), provider_id],
            map_credential_account_row,
        )
        .optional()
        .map_err(StorageError::from)
    }

    pub fn create_credential_account(
        &self,
        input: CreateCredentialAccountInput,
    ) -> Result<CredentialAccountRecord, StorageError> {
        let provider_id = validate_credential_provider_id(&input.provider_id)?;
        let label = validate_credential_label(&input.label)?;
        let secret_id = SecretId::new(input.secret_id.trim())?;
        let masked_hint = normalize_credential_hint(input.masked_hint.as_deref());
        let id = match input.id {
            Some(raw) => {
                let trimmed = raw.trim();
                if trimmed.is_empty() {
                    return Err(StorageError::InvalidInput(
                        "credential account id must not be empty".to_string(),
                    ));
                }
                trimmed.to_string()
            }
            None => Uuid::new_v4().to_string(),
        };

        let now = now_ms();
        let mut conn = self.lock()?;
        let tx = conn.transaction()?;

        let sibling_count: i64 = tx.query_row(
            "SELECT COUNT(*) FROM credential_accounts WHERE kind = ?1 AND provider_id = ?2",
            params![input.kind.as_str(), provider_id],
            |row| row.get(0),
        )?;
        let is_default = sibling_count == 0 || input.is_default;
        if is_default {
            tx.execute(
                "UPDATE credential_accounts
                 SET is_default = 0, updated_at_ms = ?1
                 WHERE kind = ?2 AND provider_id = ?3 AND is_default != 0",
                params![now, input.kind.as_str(), provider_id],
            )?;
        }

        tx.execute(
            "INSERT INTO credential_accounts (
                 id, kind, provider_id, label, secret_id, masked_hint,
                 is_default, created_at_ms, updated_at_ms
             )
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?8)",
            params![
                id,
                input.kind.as_str(),
                provider_id,
                label,
                secret_id.as_str(),
                masked_hint,
                i64::from(is_default),
                now,
            ],
        )?;
        tx.commit()?;

        Ok(CredentialAccountRecord {
            id,
            kind: input.kind,
            provider_id,
            label,
            secret_id: secret_id.as_str().to_string(),
            masked_hint,
            is_default,
            created_at_ms: now,
            updated_at_ms: now,
        })
    }

    pub fn rename_credential_account(
        &self,
        id: &str,
        label: &str,
    ) -> Result<CredentialAccountRecord, StorageError> {
        let label = validate_credential_label(label)?;
        let now = now_ms();
        let conn = self.lock()?;
        let changed = conn.execute(
            "UPDATE credential_accounts
             SET label = ?1, updated_at_ms = ?2
             WHERE id = ?3",
            params![label, now, id],
        )?;
        if changed == 0 {
            return Err(StorageError::NotFound(format!("credential account '{id}'")));
        }
        get_credential_account_tx(&conn, id)?
            .ok_or_else(|| StorageError::NotFound(format!("credential account '{id}'")))
    }

    pub fn update_credential_account_hint(
        &self,
        id: &str,
        masked_hint: Option<&str>,
    ) -> Result<CredentialAccountRecord, StorageError> {
        let normalized_hint = normalize_credential_hint(masked_hint);
        let now = now_ms();
        let conn = self.lock()?;
        let changed = conn.execute(
            "UPDATE credential_accounts
             SET masked_hint = ?1, updated_at_ms = ?2
             WHERE id = ?3",
            params![normalized_hint, now, id],
        )?;
        if changed == 0 {
            return Err(StorageError::NotFound(format!("credential account '{id}'")));
        }
        get_credential_account_tx(&conn, id)?
            .ok_or_else(|| StorageError::NotFound(format!("credential account '{id}'")))
    }

    pub fn set_default_credential_account(
        &self,
        id: &str,
    ) -> Result<CredentialAccountRecord, StorageError> {
        let now = now_ms();
        let mut conn = self.lock()?;
        let tx = conn.transaction()?;

        let target = get_credential_account_tx(&tx, id)?
            .ok_or_else(|| StorageError::NotFound(format!("credential account '{id}'")))?;

        tx.execute(
            "UPDATE credential_accounts
             SET is_default = 0, updated_at_ms = ?1
             WHERE kind = ?2 AND provider_id = ?3 AND id != ?4 AND is_default != 0",
            params![now, target.kind.as_str(), target.provider_id, id],
        )?;
        tx.execute(
            "UPDATE credential_accounts
             SET is_default = 1, updated_at_ms = ?1
             WHERE id = ?2",
            params![now, id],
        )?;

        let updated = get_credential_account_tx(&tx, id)?
            .ok_or_else(|| StorageError::NotFound(format!("credential account '{id}'")))?;
        tx.commit()?;
        Ok(updated)
    }

    pub fn delete_credential_account(
        &self,
        id: &str,
    ) -> Result<Option<CredentialAccountRecord>, StorageError> {
        let now = now_ms();
        let mut conn = self.lock()?;
        let tx = conn.transaction()?;

        let Some(existing) = get_credential_account_tx(&tx, id)? else {
            return Ok(None);
        };

        tx.execute("DELETE FROM credential_accounts WHERE id = ?1", params![id])?;

        if existing.is_default {
            let next_default_id: Option<String> = tx
                .query_row(
                    "SELECT id
                     FROM credential_accounts
                     WHERE kind = ?1 AND provider_id = ?2
                     ORDER BY created_at_ms ASC, rowid ASC
                     LIMIT 1",
                    params![existing.kind.as_str(), existing.provider_id],
                    |row| row.get(0),
                )
                .optional()?;
            if let Some(next_id) = next_default_id {
                tx.execute(
                    "UPDATE credential_accounts
                     SET is_default = 1, updated_at_ms = ?1
                     WHERE id = ?2",
                    params![now, next_id],
                )?;
            }
        }

        tx.commit()?;
        Ok(Some(existing))
    }
}

fn get_local_endpoint_tx(
    conn: &Connection,
    id: &str,
) -> Result<Option<LocalEndpointRecord>, StorageError> {
    conn.query_row(
        "SELECT id, name, preset, base_url, enabled, created_at_ms, updated_at_ms
         FROM local_endpoints
         WHERE id = ?1",
        params![id],
        map_local_endpoint_row,
    )
    .optional()
    .map_err(StorageError::from)
}

fn map_local_endpoint_row(row: &Row<'_>) -> rusqlite::Result<LocalEndpointRecord> {
    let preset_str: String = row.get(2)?;
    let preset = LocalPreset::from_db_str(&preset_str).ok_or_else(|| {
        rusqlite::Error::FromSqlConversionFailure(
            2,
            rusqlite::types::Type::Text,
            Box::new(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                format!("unknown local preset '{preset_str}'"),
            )),
        )
    })?;
    let enabled_int: i64 = row.get(4)?;

    Ok(LocalEndpointRecord {
        id: row.get(0)?,
        name: row.get(1)?,
        preset,
        base_url: row.get(3)?,
        enabled: enabled_int != 0,
        created_at_ms: row.get(5)?,
        updated_at_ms: row.get(6)?,
    })
}

fn validate_credential_provider_id(raw: &str) -> Result<String, StorageError> {
    let normalized = raw.trim().to_ascii_lowercase();
    if normalized.is_empty() {
        return Err(StorageError::InvalidInput(
            "credential account provider_id must not be empty".to_string(),
        ));
    }
    Ok(normalized)
}

fn validate_credential_label(raw: &str) -> Result<String, StorageError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(StorageError::InvalidInput(
            "credential account label must not be empty".to_string(),
        ));
    }
    if trimmed.chars().count() > MAX_CREDENTIAL_LABEL_CHARS {
        return Err(StorageError::InvalidInput(format!(
            "credential account label exceeds {MAX_CREDENTIAL_LABEL_CHARS} characters"
        )));
    }
    Ok(redact_text(trimmed).text)
}

fn normalize_credential_hint(raw: Option<&str>) -> Option<String> {
    raw.map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| redact_text(s).text)
}

fn get_credential_account_tx(
    conn: &Connection,
    id: &str,
) -> Result<Option<CredentialAccountRecord>, StorageError> {
    conn.query_row(
        "SELECT id, kind, provider_id, label, secret_id, masked_hint,
                is_default, created_at_ms, updated_at_ms
         FROM credential_accounts
         WHERE id = ?1",
        params![id],
        map_credential_account_row,
    )
    .optional()
    .map_err(StorageError::from)
}

fn map_credential_account_row(row: &Row<'_>) -> rusqlite::Result<CredentialAccountRecord> {
    let kind_str: String = row.get(1)?;
    let kind = CredentialAccountKind::from_db_str(&kind_str).ok_or_else(|| {
        rusqlite::Error::FromSqlConversionFailure(
            1,
            rusqlite::types::Type::Text,
            Box::new(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                format!("unknown credential account kind '{kind_str}'"),
            )),
        )
    })?;
    let is_default_int: i64 = row.get(6)?;

    Ok(CredentialAccountRecord {
        id: row.get(0)?,
        kind,
        provider_id: row.get(2)?,
        label: row.get(3)?,
        secret_id: row.get(4)?,
        masked_hint: row.get(5)?,
        is_default: is_default_int != 0,
        created_at_ms: row.get(7)?,
        updated_at_ms: row.get(8)?,
    })
}

fn map_optional_u32(row: &Row<'_>, index: usize) -> rusqlite::Result<Option<u32>> {
    let raw: Option<i64> = row.get(index)?;
    raw.map(|value| {
        u32::try_from(value).map_err(|err| {
            rusqlite::Error::FromSqlConversionFailure(
                index,
                rusqlite::types::Type::Integer,
                Box::new(err),
            )
        })
    })
    .transpose()
}

fn map_local_model_override_row(row: &Row<'_>) -> rusqlite::Result<LocalModelOverrideRecord> {
    let supports_tool_calling: Option<i64> = row.get(4)?;
    let supports_vision: Option<i64> = row.get(5)?;

    Ok(LocalModelOverrideRecord {
        endpoint_id: row.get(0)?,
        model_id: row.get(1)?,
        context_window: map_optional_u32(row, 2)?,
        max_output_tokens: map_optional_u32(row, 3)?,
        supports_tool_calling: supports_tool_calling.map(|v| v != 0),
        supports_vision: supports_vision.map(|v| v != 0),
        reasoning_wire_format: row.get(6)?,
        updated_at_ms: row.get(7)?,
    })
}

fn validate_local_endpoint_name(raw: &str) -> Result<String, StorageError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(StorageError::InvalidInput(
            "local endpoint name must not be empty".to_string(),
        ));
    }
    Ok(trimmed.to_string())
}

fn validate_local_endpoint_url(raw: &str) -> Result<String, StorageError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(StorageError::InvalidInput(
            "local endpoint base_url must not be empty".to_string(),
        ));
    }
    let parsed = Url::parse(trimmed).map_err(|err| {
        StorageError::InvalidInput(format!(
            "invalid local endpoint base_url '{trimmed}': {err}"
        ))
    })?;
    if !matches!(parsed.scheme(), "http" | "https") {
        return Err(StorageError::InvalidInput(format!(
            "local endpoint base_url must use http:// or https://, got '{}'",
            parsed.scheme()
        )));
    }
    let after_scheme = trimmed
        .split_once("://")
        .map(|(_, rest)| rest)
        .unwrap_or("");
    if !parsed.has_host() || after_scheme.is_empty() || after_scheme.starts_with('/') {
        return Err(StorageError::InvalidInput(
            "local endpoint base_url must include a host".to_string(),
        ));
    }
    Ok(trimmed.trim_end_matches('/').to_string())
}
