use std::collections::{HashMap, HashSet};
use std::sync::{Mutex, OnceLock};

use serde::{Deserialize, Serialize};
use seri_providers::{validate_api_key, KeyValidationResult, ProviderRegistry};
use seri_storage::db::MAX_CREDENTIAL_LABEL_CHARS;
use seri_storage::models::{
    CreateCredentialAccountInput, CredentialAccountKind, CredentialAccountRecord,
};
use seri_storage::secrets::{mask_secret, SecretKey, SecretStore};
use seri_storage::Database;
use specta_typescript::Number;
use uuid::Uuid;

use crate::commands::ProviderStatusView;
use crate::state::AppState;

const LEGACY_ADOPTED_LABEL: &str = "Default";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum LegacySyncKind {
    ApiKey,
    OauthSub,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
struct LegacySyncKey {
    scope: String,
    kind: LegacySyncKind,
    provider_id: String,
}

static LEGACY_SYNC_REVISIONS: OnceLock<Mutex<HashMap<LegacySyncKey, String>>> = OnceLock::new();

fn legacy_sync_cache() -> &'static Mutex<HashMap<LegacySyncKey, String>> {
    LEGACY_SYNC_REVISIONS.get_or_init(|| Mutex::new(HashMap::new()))
}

fn state_sync_scope(state: &AppState) -> String {
    state.data_dir.to_string_lossy().into_owned()
}

fn has_synced_legacy_revision(scope: &str, kind: LegacySyncKind, provider_id: &str) -> bool {
    let key = LegacySyncKey {
        scope: scope.to_string(),
        kind,
        provider_id: provider_id.to_string(),
    };
    legacy_sync_cache()
        .lock()
        .map(|g| g.contains_key(&key))
        .unwrap_or(false)
}

fn record_synced_legacy_revision(
    scope: &str,
    kind: LegacySyncKind,
    provider_id: &str,
    revision: String,
) {
    let key = LegacySyncKey {
        scope: scope.to_string(),
        kind,
        provider_id: provider_id.to_string(),
    };
    if let Ok(mut guard) = legacy_sync_cache().lock() {
        guard.insert(key, revision);
    }
}

fn invalidate_legacy_sync_for_account(
    scope: &str,
    kind: CredentialAccountKind,
    provider_id: &str,
    account_id: Option<&str>,
) {
    let sync_kind = match kind {
        CredentialAccountKind::ApiKey => LegacySyncKind::ApiKey,
        CredentialAccountKind::OauthSub => LegacySyncKind::OauthSub,
    };
    let normalized = provider_id.trim().to_ascii_lowercase();
    if normalized.is_empty() {
        return;
    }
    if let Ok(mut guard) = legacy_sync_cache().lock() {
        guard.remove(&LegacySyncKey {
            scope: scope.to_string(),
            kind: sync_kind,
            provider_id: normalized.clone(),
        });
        if let Some(acct_id) = account_id {
            guard.remove(&LegacySyncKey {
                scope: format!("acct:{acct_id}"),
                kind: sync_kind,
                provider_id: normalized,
            });
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct ApiKeyAccountView {
    pub id: String,
    pub provider_id: String,
    pub provider_display_name: String,
    pub label: String,
    pub masked_key: String,
    pub is_default: bool,
    pub shadowed_by_subscription: bool,
    #[specta(type = Number)]
    pub created_at_ms: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct AddApiKeyAccountResult {
    pub validation: KeyValidationResult,
    pub account: Option<ApiKeyAccountView>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct CredentialAccountsOverview {
    pub api_keys: Vec<ApiKeyAccountView>,
}

pub(crate) fn subscription_service_display_name(provider_id: &str) -> &'static str {
    if let Some(desc) = seri_core::find_external_runtime_by_provider_id(provider_id) {
        return desc.display_name;
    }
    if seri_core::is_valid_custom_acp_id(provider_id) {
        return "Custom ACP";
    }
    match provider_id.trim().to_ascii_lowercase().as_str() {
        "openai" => "ChatGPT",
        "xai" => "Grok",
        _ => "Subscription",
    }
}

pub(crate) fn provider_display_name(registry: &ProviderRegistry, provider_id: &str) -> String {
    registry
        .get(provider_id)
        .map(|d| d.display_name.clone())
        .unwrap_or_else(|| provider_id.to_string())
}

fn sync_legacy_api_key_in_scope(
    scope: Option<&str>,
    db: &Database,
    secrets: &dyn SecretStore,
    provider_id: &str,
) -> Result<(), String> {
    let provider_id = provider_id.trim().to_ascii_lowercase();
    if provider_id.is_empty() {
        return Ok(());
    }
    if let Some(scope_key) = scope {
        if has_synced_legacy_revision(scope_key, LegacySyncKind::ApiKey, &provider_id) {
            return Ok(());
        }
    }
    if let Some(existing) = db
        .get_credential_account_by_secret_id(&provider_id)
        .map_err(|err| err.to_string())?
    {
        if let Some(scope_key) = scope {
            record_synced_legacy_revision(
                scope_key,
                LegacySyncKind::ApiKey,
                &provider_id,
                format!("adopted:{}:{}", existing.id, existing.secret_id),
            );
        }
        return Ok(());
    }
    let default_existing = db
        .get_default_credential_account(CredentialAccountKind::ApiKey, &provider_id)
        .map_err(|err| err.to_string())?;
    if scope.is_none() {
        if let Some(ref rec) = default_existing {
            let acct_scope = format!("acct:{}", rec.id);
            if has_synced_legacy_revision(&acct_scope, LegacySyncKind::ApiKey, &provider_id) {
                return Ok(());
            }
        }
    }
    let key = SecretKey::provider_api_key(&provider_id).map_err(|err| err.to_string())?;
    let Some(secret) = secrets
        .get(&key)
        .map_err(|err| err.to_string())?
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
    else {
        if let Some(rec) = default_existing {
            let revision = format!("active:{}:{}", rec.id, rec.secret_id);
            if let Some(scope_key) = scope {
                record_synced_legacy_revision(
                    scope_key,
                    LegacySyncKind::ApiKey,
                    &provider_id,
                    revision.clone(),
                );
            }
            record_synced_legacy_revision(
                &format!("acct:{}", rec.id),
                LegacySyncKind::ApiKey,
                &provider_id,
                revision,
            );
        }
        return Ok(());
    };
    let masked = mask_secret(&secret);
    let created = db.create_credential_account(CreateCredentialAccountInput {
        id: None,
        kind: CredentialAccountKind::ApiKey,
        provider_id: provider_id.clone(),
        label: LEGACY_ADOPTED_LABEL.to_string(),
        secret_id: provider_id.clone(),
        masked_hint: Some(masked.clone()),
        is_default: false,
    });
    if let Some(scope_key) = scope {
        let revision = match created {
            Ok(rec) => format!("adopted:{}:{}", rec.id, rec.secret_id),
            Err(_) => format!("adopted:{provider_id}:{masked}"),
        };
        record_synced_legacy_revision(scope_key, LegacySyncKind::ApiKey, &provider_id, revision);
    }
    Ok(())
}

pub(crate) fn sync_legacy_api_key_for_provider(
    db: &Database,
    secrets: &dyn SecretStore,
    provider_id: &str,
) -> Result<(), String> {
    sync_legacy_api_key_in_scope(None, db, secrets, provider_id)
}

fn sync_legacy_credentials_in_scope(
    scope: Option<&str>,
    db: &Database,
    secrets: &dyn SecretStore,
) -> Result<(), String> {
    let registry = ProviderRegistry::with_builtins();
    for desc in registry.list() {
        sync_legacy_api_key_in_scope(scope, db, secrets, &desc.id)?;
    }
    Ok(())
}

pub(crate) fn sync_legacy_credentials(state: &AppState) -> Result<(), String> {
    let scope = state_sync_scope(state);
    sync_legacy_credentials_in_scope(Some(&scope), &state.db, state.secrets.as_ref())
}

fn normalize_or_auto_label(
    db: &Database,
    kind: CredentialAccountKind,
    provider_id: &str,
    raw_label: Option<&str>,
) -> Result<String, String> {
    if let Some(trimmed) = raw_label.map(str::trim).filter(|s| !s.is_empty()) {
        if trimmed.chars().count() > MAX_CREDENTIAL_LABEL_CHARS {
            return Err(format!(
                "Account label cannot exceed {MAX_CREDENTIAL_LABEL_CHARS} characters."
            ));
        }
        return Ok(trimmed.to_string());
    }

    let registry = ProviderRegistry::with_builtins();
    let base = provider_display_name(&registry, provider_id);

    let existing = db
        .list_credential_accounts(Some(kind), Some(provider_id))
        .map_err(|err| err.to_string())?;
    let used: HashSet<&str> = existing.iter().map(|r| r.label.as_str()).collect();

    let mut index = existing.len() + 1;
    loop {
        let candidate = format!("{base} #{index}");
        if !used.contains(candidate.as_str()) {
            return Ok(candidate);
        }
        index += 1;
    }
}

fn make_account_secret_id(provider_id: &str, account_id: &str) -> String {
    format!("{provider_id}.{account_id}")
}

fn build_api_key_view(
    registry: &ProviderRegistry,
    secrets: &dyn SecretStore,
    connected_sub_providers: &HashSet<String>,
    record: &CredentialAccountRecord,
) -> Result<ApiKeyAccountView, String> {
    let key = SecretKey::provider_api_key(&record.secret_id).map_err(|err| err.to_string())?;
    let live_secret = secrets
        .get(&key)
        .map_err(|err| err.to_string())?
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());
    let masked_key = live_secret
        .as_deref()
        .map(mask_secret)
        .or_else(|| record.masked_hint.clone())
        .unwrap_or_default();

    Ok(ApiKeyAccountView {
        id: record.id.clone(),
        provider_id: record.provider_id.clone(),
        provider_display_name: provider_display_name(registry, &record.provider_id),
        label: record.label.clone(),
        masked_key,
        is_default: record.is_default,
        shadowed_by_subscription: connected_sub_providers.contains(&record.provider_id),
        created_at_ms: record.created_at_ms,
    })
}

fn has_active_api_key_without_sync(
    db: &Database,
    secrets: &dyn SecretStore,
    provider_id: &str,
) -> bool {
    db.list_credential_accounts(Some(CredentialAccountKind::ApiKey), Some(provider_id))
        .ok()
        .is_some_and(|rows| {
            rows.iter().any(|row| {
                SecretKey::provider_api_key(&row.secret_id)
                    .ok()
                    .and_then(|key| secrets.get(&key).ok().flatten())
                    .is_some_and(|val| !val.trim().is_empty())
            })
        })
}

pub(crate) fn has_active_api_key_with(
    db: &Database,
    secrets: &dyn SecretStore,
    provider_id: &str,
) -> bool {
    let provider_id = provider_id.trim().to_ascii_lowercase();
    if provider_id.is_empty() {
        return false;
    }
    if has_active_api_key_without_sync(db, secrets, &provider_id) {
        return true;
    }
    let _ = sync_legacy_api_key_for_provider(db, secrets, &provider_id);
    has_active_api_key_without_sync(db, secrets, &provider_id)
}

pub(crate) fn resolve_api_key_credential_with(
    db: &Database,
    secrets: &dyn SecretStore,
    provider_id: &str,
    credential_id: Option<&str>,
) -> Result<(String, CredentialAccountRecord), String> {
    let provider_id = provider_id.trim().to_ascii_lowercase();
    if provider_id.is_empty() {
        return Err("Provider ID cannot be empty.".to_string());
    }

    let account = match credential_id.map(str::trim).filter(|s| !s.is_empty()) {
        Some(id) => {
            let rec = match db
                .get_credential_account(id)
                .map_err(|err| err.to_string())?
            {
                Some(rec) => rec,
                None => {
                    sync_legacy_api_key_for_provider(db, secrets, &provider_id)?;
                    db.get_credential_account(id)
                        .map_err(|err| err.to_string())?
                        .ok_or_else(|| format!("API key account '{id}' not found."))?
                }
            };
            if rec.kind != CredentialAccountKind::ApiKey {
                return Err(format!(
                    "Credential account '{}' ({}) is not an API key account.",
                    rec.label, rec.id
                ));
            }
            if rec.provider_id != provider_id {
                return Err(format!(
                    "API key account '{}' belongs to provider '{}', not '{provider_id}'.",
                    rec.label, rec.provider_id
                ));
            }
            rec
        }
        None => match db
            .get_default_credential_account(CredentialAccountKind::ApiKey, &provider_id)
            .map_err(|err| err.to_string())?
        {
            Some(rec) => rec,
            None => {
                sync_legacy_api_key_for_provider(db, secrets, &provider_id)?;
                db.get_default_credential_account(CredentialAccountKind::ApiKey, &provider_id)
                    .map_err(|err| err.to_string())?
                    .ok_or_else(|| {
                        format!("No API key configured for provider '{provider_id}'. Add one in Settings.")
                    })?
            }
        },
    };

    let key = SecretKey::provider_api_key(&account.secret_id).map_err(|err| err.to_string())?;
    let secret = secrets
        .get(&key)
        .map_err(|err| err.to_string())?
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .ok_or_else(|| {
            format!(
                "API key for account '{}' ({provider_id}) is missing from the OS Keychain. Re-add it in Settings.",
                account.label
            )
        })?;

    Ok((secret, account))
}

pub(crate) fn list_credential_accounts_impl(
    state: &AppState,
) -> Result<CredentialAccountsOverview, String> {
    sync_legacy_credentials(state)?;

    let registry = ProviderRegistry::with_builtins();
    let api_records = state
        .db
        .list_credential_accounts(Some(CredentialAccountKind::ApiKey), None)
        .map_err(|err| err.to_string())?;

    let empty_sub_providers = HashSet::new();
    let mut api_keys = Vec::with_capacity(api_records.len());
    for rec in &api_records {
        api_keys.push(build_api_key_view(
            &registry,
            state.secrets.as_ref(),
            &empty_sub_providers,
            rec,
        )?);
    }

    Ok(CredentialAccountsOverview { api_keys })
}

pub(crate) async fn add_api_key_account_impl(
    state: &AppState,
    provider_id: &str,
    label: Option<&str>,
    api_key: &str,
    skip_validation: bool,
) -> Result<AddApiKeyAccountResult, String> {
    let provider_id_trimmed = provider_id.trim();
    let provider_id = provider_id_trimmed.to_ascii_lowercase();
    let trimmed_key = api_key.trim();
    if trimmed_key.is_empty() {
        return Ok(AddApiKeyAccountResult {
            validation: KeyValidationResult {
                ok: false,
                checked: true,
                warning: None,
                error: Some("API key cannot be empty.".to_string()),
            },
            account: None,
        });
    }

    let registry = ProviderRegistry::with_builtins();
    let Some(descriptor) = registry.get(&provider_id) else {
        let is_local = state
            .db
            .get_local_endpoint(provider_id_trimmed)
            .map_err(|err| err.to_string())?
            .is_some();
        if is_local {
            let secret_key =
                SecretKey::provider_api_key(provider_id_trimmed).map_err(|err| err.to_string())?;
            state
                .secrets
                .set(&secret_key, trimmed_key)
                .map_err(|err| err.to_string())?;
            return Ok(AddApiKeyAccountResult {
                validation: KeyValidationResult {
                    ok: true,
                    checked: false,
                    warning: None,
                    error: None,
                },
                account: None,
            });
        }
        return Err(format!("Unknown provider '{provider_id_trimmed}'."));
    };

    let scope = state_sync_scope(state);
    sync_legacy_api_key_in_scope(
        Some(&scope),
        &state.db,
        state.secrets.as_ref(),
        &provider_id,
    )?;
    let resolved_label = normalize_or_auto_label(
        &state.db,
        CredentialAccountKind::ApiKey,
        &provider_id,
        label,
    )?;

    let validation = if skip_validation {
        KeyValidationResult {
            ok: true,
            checked: false,
            warning: None,
            error: None,
        }
    } else {
        let result = validate_api_key(&state.provider_client, descriptor, trimmed_key, None).await;
        if !result.ok {
            return Ok(AddApiKeyAccountResult {
                validation: result,
                account: None,
            });
        }
        result
    };

    let account_id = Uuid::new_v4().to_string();
    let secret_id = make_account_secret_id(&provider_id, &account_id);
    let secret_key = SecretKey::provider_api_key(&secret_id).map_err(|err| err.to_string())?;
    state
        .secrets
        .set(&secret_key, trimmed_key)
        .map_err(|err| err.to_string())?;

    let masked = mask_secret(trimmed_key);
    let record = match state
        .db
        .create_credential_account(CreateCredentialAccountInput {
            id: Some(account_id),
            kind: CredentialAccountKind::ApiKey,
            provider_id: provider_id.clone(),
            label: resolved_label,
            secret_id,
            masked_hint: Some(masked),
            is_default: false,
        }) {
        Ok(rec) => rec,
        Err(err) => {
            let _ = state.secrets.delete(&secret_key);
            return Err(err.to_string());
        }
    };

    invalidate_legacy_sync_for_account(
        &scope,
        CredentialAccountKind::ApiKey,
        &provider_id,
        Some(&record.id),
    );
    let connected_sub_providers = HashSet::new();

    let view = build_api_key_view(
        &registry,
        state.secrets.as_ref(),
        &connected_sub_providers,
        &record,
    )?;

    Ok(AddApiKeyAccountResult {
        validation,
        account: Some(view),
    })
}

pub(crate) async fn test_api_key_account_impl(
    state: &AppState,
    account_id: &str,
) -> Result<KeyValidationResult, String> {
    let account_id = account_id.trim();
    if account_id.is_empty() {
        return Err("Account ID cannot be empty.".to_string());
    }

    sync_legacy_credentials(state)?;

    let account = state
        .db
        .get_credential_account(account_id)
        .map_err(|err| err.to_string())?
        .ok_or_else(|| format!("API key account '{account_id}' not found."))?;
    if account.kind != CredentialAccountKind::ApiKey {
        return Err(format!(
            "Account '{}' is not an API key account.",
            account.label
        ));
    }

    let registry = ProviderRegistry::with_builtins();
    let descriptor = registry
        .get(&account.provider_id)
        .ok_or_else(|| format!("Unknown provider '{}'.", account.provider_id))?;

    let key = SecretKey::provider_api_key(&account.secret_id).map_err(|err| err.to_string())?;
    let Some(secret) = state
        .secrets
        .get(&key)
        .map_err(|err| err.to_string())?
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
    else {
        return Ok(KeyValidationResult {
            ok: false,
            checked: true,
            warning: None,
            error: Some(format!(
                "API key for account '{}' is missing from the OS Keychain.",
                account.label
            )),
        });
    };

    Ok(validate_api_key(&state.provider_client, descriptor, &secret, None).await)
}

pub(crate) fn rename_credential_account_impl(
    state: &AppState,
    account_id: &str,
    label: &str,
) -> Result<CredentialAccountRecord, String> {
    let account_id = account_id.trim();
    if account_id.is_empty() {
        return Err("Account ID cannot be empty.".to_string());
    }
    state
        .db
        .rename_credential_account(account_id, label)
        .map_err(|err| err.to_string())
}

pub(crate) fn set_default_credential_account_impl(
    state: &AppState,
    account_id: &str,
) -> Result<CredentialAccountsOverview, String> {
    let account_id = account_id.trim();
    if account_id.is_empty() {
        return Err("Account ID cannot be empty.".to_string());
    }
    let updated = state
        .db
        .set_default_credential_account(account_id)
        .map_err(|err| err.to_string())?;
    let scope = state_sync_scope(state);
    invalidate_legacy_sync_for_account(
        &scope,
        updated.kind,
        &updated.provider_id,
        Some(&updated.id),
    );
    state.catalog_cache.invalidate();
    list_credential_accounts_impl(state)
}

pub(crate) fn delete_credential_account_impl(
    state: &AppState,
    account_id: &str,
) -> Result<CredentialAccountsOverview, String> {
    let account_id = account_id.trim();
    if account_id.is_empty() {
        return Err("Account ID cannot be empty.".to_string());
    }

    sync_legacy_credentials(state)?;

    let existing = state
        .db
        .get_credential_account(account_id)
        .map_err(|err| err.to_string())?
        .ok_or_else(|| format!("Credential account '{account_id}' not found."))?;

    match existing.kind {
        CredentialAccountKind::ApiKey => {
            let key =
                SecretKey::provider_api_key(&existing.secret_id).map_err(|err| err.to_string())?;
            state.secrets.delete(&key).map_err(|err| err.to_string())?;
        }
        CredentialAccountKind::OauthSub => {
            let _ = state.oauth.disconnect_for_slot(&existing.secret_id);
        }
    }

    state
        .db
        .delete_credential_account(account_id)
        .map_err(|err| err.to_string())?;
    let scope = state_sync_scope(state);
    invalidate_legacy_sync_for_account(
        &scope,
        existing.kind,
        &existing.provider_id,
        Some(&existing.id),
    );

    state.catalog_cache.invalidate();
    list_credential_accounts_impl(state)
}

pub(crate) fn collect_known_secret_literals(state: &AppState) -> Vec<String> {
    fn push_value(out: &mut Vec<String>, raw: &str) {
        let trimmed = raw.trim();
        if trimmed.len() < 12 {
            return;
        }
        out.push(trimmed.to_string());
        if let Ok(parsed) = serde_json::from_str::<serde_json::Value>(trimmed) {
            fn visit(out: &mut Vec<String>, val: &serde_json::Value) {
                match val {
                    serde_json::Value::String(s) => {
                        let t = s.trim();
                        if t.len() >= 12 {
                            out.push(t.to_string());
                        }
                    }
                    serde_json::Value::Array(items) => {
                        for item in items {
                            visit(out, item);
                        }
                    }
                    serde_json::Value::Object(map) => {
                        for v in map.values() {
                            visit(out, v);
                        }
                    }
                    _ => {}
                }
            }
            visit(out, &parsed);
        }
    }

    let mut literals = Vec::new();
    if let Ok(accounts) = state
        .db
        .list_credential_accounts(Some(CredentialAccountKind::ApiKey), None)
    {
        for rec in accounts {
            if let Ok(key) = SecretKey::provider_api_key(&rec.secret_id) {
                if let Ok(Some(val)) = state.secrets.get(&key) {
                    push_value(&mut literals, &val);
                }
            }
        }
    }
    if let Ok(connectors) = state.db.list_connector_accounts() {
        for acc in connectors {
            if let Ok(key) = SecretKey::connector_credential(&acc.secret_id) {
                if let Ok(Some(val)) = state.secrets.get(&key) {
                    push_value(&mut literals, &val);
                }
            }
            if let Ok(key) = SecretKey::mcp_oauth_token(&acc.secret_id) {
                if let Ok(Some(val)) = state.secrets.get(&key) {
                    push_value(&mut literals, &val);
                }
            }
        }
    }
    literals.sort();
    literals.dedup();
    literals
}

pub(crate) fn list_provider_statuses_impl(
    state: &AppState,
) -> Result<Vec<ProviderStatusView>, String> {
    sync_legacy_credentials(state)?;

    let registry = ProviderRegistry::with_builtins();
    let mut views = Vec::with_capacity(registry.list().len());

    for desc in registry.list() {
        let default_api = state
            .db
            .get_default_credential_account(CredentialAccountKind::ApiKey, &desc.id)
            .map_err(|err| err.to_string())?;

        let stored_secret = match default_api {
            Some(ref rec) => {
                let key =
                    SecretKey::provider_api_key(&rec.secret_id).map_err(|err| err.to_string())?;
                state
                    .secrets
                    .get(&key)
                    .map_err(|err| err.to_string())?
                    .map(|s| s.trim().to_string())
                    .filter(|s| !s.is_empty())
            }
            None => None,
        };

        let configured = stored_secret.is_some();
        let masked_key = stored_secret.as_deref().map(mask_secret);
        views.push(ProviderStatusView {
            id: desc.id.clone(),
            display_name: desc.display_name.clone(),
            kind: desc.kind,
            default_base_url: desc.default_base_url.clone(),
            configured,
            masked_key,
            supports_subscription: false,
            shadowed_by_subscription: false,
        });
    }

    Ok(views)
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use seri_storage::secrets::MemorySecretStore;
    use tempfile::tempdir;

    use super::*;

    fn test_state() -> (tempfile::TempDir, AppState) {
        let dir = tempdir().unwrap();
        let state = AppState::init_with_secrets(
            dir.path().to_path_buf(),
            Arc::new(MemorySecretStore::new()),
        )
        .unwrap();
        (dir, state)
    }

    #[tokio::test]
    async fn three_api_keys_for_same_provider_isolate_keychain_slots_and_never_leak_to_sqlite() {
        let (_dir, state) = test_state();

        let key_1 = "sk-or-v1-first-secret-key-111111111111";
        let key_2 = "sk-or-v1-second-secret-key-222222222222";
        let key_3 = "sk-or-v1-third-secret-key-333333333333";

        let r1 = add_api_key_account_impl(&state, "openrouter", Some("Personal"), key_1, true)
            .await
            .unwrap();
        assert!(r1.validation.ok);
        let acc1 = r1.account.unwrap();
        assert!(acc1.is_default);
        assert_eq!(acc1.label, "Personal");

        let r2 = add_api_key_account_impl(&state, "openrouter", Some("Work"), key_2, true)
            .await
            .unwrap();
        let acc2 = r2.account.unwrap();
        assert!(!acc2.is_default);

        let r3 = add_api_key_account_impl(&state, "openrouter", None, key_3, true)
            .await
            .unwrap();
        let acc3 = r3.account.unwrap();
        assert_eq!(acc3.label, "OpenRouter #3");
        assert!(!acc3.is_default);

        let overview = list_credential_accounts_impl(&state).unwrap();
        assert_eq!(overview.api_keys.len(), 3);

        let (resolved_default, default_rec) =
            resolve_api_key_credential_with(&state.db, state.secrets.as_ref(), "openrouter", None)
                .unwrap();
        assert_eq!(resolved_default, key_1);
        assert_eq!(default_rec.id, acc1.id);

        let (resolved_acc2, _) = resolve_api_key_credential_with(
            &state.db,
            state.secrets.as_ref(),
            "openrouter",
            Some(&acc2.id),
        )
        .unwrap();
        assert_eq!(resolved_acc2, key_2);

        let (resolved_acc3, _) = resolve_api_key_credential_with(
            &state.db,
            state.secrets.as_ref(),
            "openrouter",
            Some(&acc3.id),
        )
        .unwrap();
        assert_eq!(resolved_acc3, key_3);

        let switched = set_default_credential_account_impl(&state, &acc2.id).unwrap();
        assert_eq!(
            switched.api_keys.iter().find(|a| a.is_default).unwrap().id,
            acc2.id
        );

        let renamed = rename_credential_account_impl(&state, &acc2.id, "Work Prod").unwrap();
        assert_eq!(renamed.label, "Work Prod");

        let after_delete = delete_credential_account_impl(&state, &acc2.id).unwrap();
        assert_eq!(after_delete.api_keys.len(), 2);
        let promoted = after_delete.api_keys.iter().find(|a| a.is_default).unwrap();
        assert_eq!(promoted.id, acc1.id);

        let missing_err = resolve_api_key_credential_with(
            &state.db,
            state.secrets.as_ref(),
            "openrouter",
            Some(&acc2.id),
        )
        .unwrap_err();
        assert!(missing_err.contains("not found"));

        let db_rows = state
            .db
            .list_credential_accounts(Some(CredentialAccountKind::ApiKey), None)
            .unwrap();
        let serialized_rows = serde_json::to_string(&db_rows).unwrap();
        assert!(!serialized_rows.contains(key_1));
        assert!(!serialized_rows.contains(key_2));
        assert!(!serialized_rows.contains(key_3));
    }

    #[test]
    fn legacy_single_slot_keychain_entries_auto_adopt_idempotently() {
        let (_dir, state) = test_state();

        let api_key = "sk-ant-legacy-key-abcdef123456";
        state
            .secrets
            .set(&SecretKey::provider_api_key("anthropic").unwrap(), api_key)
            .unwrap();

        sync_legacy_credentials(&state).unwrap();
        sync_legacy_credentials(&state).unwrap();

        let overview = list_credential_accounts_impl(&state).unwrap();
        assert_eq!(overview.api_keys.len(), 1);
        assert_eq!(overview.api_keys[0].provider_id, "anthropic");
        assert_eq!(overview.api_keys[0].label, "Default");
        assert!(overview.api_keys[0].is_default);
        assert_eq!(overview.api_keys[0].masked_key, mask_secret(api_key));
    }

    #[tokio::test]
    async fn legacy_credential_sync_deduplicates_identical_revisions_and_invalidates_on_change() {
        use std::sync::atomic::{AtomicUsize, Ordering};

        struct CountingSecretStore {
            inner: MemorySecretStore,
            get_calls: AtomicUsize,
        }

        impl SecretStore for CountingSecretStore {
            fn get(&self, key: &SecretKey) -> Result<Option<String>, seri_storage::StorageError> {
                self.get_calls.fetch_add(1, Ordering::SeqCst);
                self.inner.get(key)
            }

            fn set(&self, key: &SecretKey, value: &str) -> Result<(), seri_storage::StorageError> {
                self.inner.set(key, value)
            }

            fn delete(&self, key: &SecretKey) -> Result<(), seri_storage::StorageError> {
                self.inner.delete(key)
            }
        }

        let dir = tempdir().unwrap();
        let store = Arc::new(CountingSecretStore {
            inner: MemorySecretStore::new(),
            get_calls: AtomicUsize::new(0),
        });
        let state = AppState::init_with_secrets(dir.path().to_path_buf(), store.clone()).unwrap();

        // Seed a legacy key for anthropic and sync repeatedly.
        let legacy_key = SecretKey::provider_api_key("anthropic").unwrap();
        state
            .secrets
            .set(&legacy_key, "sk-ant-legacy-dedup-11111111")
            .unwrap();

        let scope = state_sync_scope(&state);
        sync_legacy_api_key_in_scope(Some(&scope), &state.db, state.secrets.as_ref(), "anthropic")
            .unwrap();
        let after_first = store.get_calls.load(Ordering::SeqCst);
        assert_eq!(after_first, 1);

        // Repeated syncs on the same unchanged revision must skip Keychain reads completely.
        for _ in 0..5 {
            sync_legacy_api_key_in_scope(
                Some(&scope),
                &state.db,
                state.secrets.as_ref(),
                "anthropic",
            )
            .unwrap();
        }
        assert_eq!(store.get_calls.load(Ordering::SeqCst), after_first);

        // Multi-account modern provider also deduplicates legacy probes.
        let added = add_api_key_account_impl(
            &state,
            "openrouter",
            Some("Work"),
            "sk-or-v1-modern-key-99999999",
            true,
        )
        .await
        .unwrap();
        assert!(added.validation.ok);

        let before_modern_sync = store.get_calls.load(Ordering::SeqCst);
        sync_legacy_api_key_in_scope(
            Some(&scope),
            &state.db,
            state.secrets.as_ref(),
            "openrouter",
        )
        .unwrap();
        let after_first_modern_sync = store.get_calls.load(Ordering::SeqCst);
        assert_eq!(after_first_modern_sync, before_modern_sync + 1);

        for _ in 0..5 {
            sync_legacy_api_key_in_scope(
                Some(&scope),
                &state.db,
                state.secrets.as_ref(),
                "openrouter",
            )
            .unwrap();
        }
        assert_eq!(
            store.get_calls.load(Ordering::SeqCst),
            after_first_modern_sync
        );

        // Resolving an existing modern account must NOT probe the legacy slot at all (only reads the account's own secret).
        let before_resolve = store.get_calls.load(Ordering::SeqCst);
        let (resolved, _) =
            resolve_api_key_credential_with(&state.db, state.secrets.as_ref(), "openrouter", None)
                .unwrap();
        assert_eq!(resolved, "sk-or-v1-modern-key-99999999");
        assert_eq!(store.get_calls.load(Ordering::SeqCst), before_resolve + 1);

        // Deleting the adopted legacy account invalidates the cache so a newly written legacy key is picked up.
        let adopted_anthropic = state
            .db
            .get_default_credential_account(CredentialAccountKind::ApiKey, "anthropic")
            .unwrap()
            .expect("adopted legacy anthropic account");
        delete_credential_account_impl(&state, &adopted_anthropic.id).unwrap();
        state
            .secrets
            .set(&legacy_key, "sk-ant-legacy-dedup-22222222")
            .unwrap();
        sync_legacy_api_key_in_scope(Some(&scope), &state.db, state.secrets.as_ref(), "anthropic")
            .unwrap();
        let (re_adopted, _) =
            resolve_api_key_credential_with(&state.db, state.secrets.as_ref(), "anthropic", None)
                .unwrap();
        assert_eq!(re_adopted, "sk-ant-legacy-dedup-22222222");
    }
}
