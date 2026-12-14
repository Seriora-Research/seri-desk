use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::sync::{Mutex, OnceLock};

use serde::{Deserialize, Serialize};
use seri_providers::{
    borrowed_client_warning_for, discover_grok_endpoints, import_external_codex_grant_into_slot,
    poll_grok_device_flow_for_slot, reconnect_external_codex, set_codex_ignore,
    start_codex_pkce_flow, validate_api_key, CodexOAuthConfig, DeviceFlowChallenge,
    GrokOAuthConfig, KeyValidationResult, OAuthSessionManager, ProviderRegistry,
    SubscriptionStatus, CODEX_LOGIN_TIMEOUT, CODEX_PROVIDER_ID, GROK_PROVIDER_ID,
};
use seri_storage::db::MAX_CREDENTIAL_LABEL_CHARS;
use seri_storage::models::{
    CreateCredentialAccountInput, CredentialAccountKind, CredentialAccountRecord,
};
use seri_storage::secrets::{mask_secret, SecretKey, SecretStore};
use seri_storage::Database;
use specta_typescript::Number;
use uuid::Uuid;

use crate::commands::{
    load_codex_oauth_config, load_grok_oauth_config, ProviderStatusView, SubscriptionsOverview,
};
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
pub struct SubscriptionAccountView {
    pub id: String,
    pub provider_id: String,
    pub service_display_name: String,
    pub label: String,
    pub connected: bool,
    pub is_default: bool,
    pub account_id: Option<String>,
    pub plan_type: Option<String>,
    #[specta(type = Option<Number>)]
    pub expires_at_ms: Option<i64>,
    pub borrowed_client_warning: Option<String>,
    #[specta(type = Number)]
    pub created_at_ms: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct CredentialAccountsOverview {
    pub api_keys: Vec<ApiKeyAccountView>,
    pub subscriptions: Vec<SubscriptionAccountView>,
    pub grok_config: GrokOAuthConfig,
    pub codex_config: CodexOAuthConfig,
}

pub(crate) fn subscription_service_display_name(provider_id: &str) -> &'static str {
    match provider_id {
        CODEX_PROVIDER_ID => "ChatGPT",
        GROK_PROVIDER_ID => "Grok",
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

fn sync_legacy_subscription_in_scope(
    scope: Option<&str>,
    db: &Database,
    oauth: &OAuthSessionManager,
    provider_id: &str,
) -> Result<(), String> {
    let provider_id = provider_id.trim().to_ascii_lowercase();
    if !matches!(provider_id.as_str(), GROK_PROVIDER_ID | CODEX_PROVIDER_ID) {
        return Ok(());
    }
    if let Some(scope_key) = scope {
        if has_synced_legacy_revision(scope_key, LegacySyncKind::OauthSub, &provider_id) {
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
                LegacySyncKind::OauthSub,
                &provider_id,
                format!("adopted:{}:{}", existing.id, existing.secret_id),
            );
        }
        return Ok(());
    }
    let default_existing = db
        .get_default_credential_account(CredentialAccountKind::OauthSub, &provider_id)
        .map_err(|err| err.to_string())?;
    if scope.is_none() {
        if let Some(ref rec) = default_existing {
            let acct_scope = format!("acct:{}", rec.id);
            if has_synced_legacy_revision(&acct_scope, LegacySyncKind::OauthSub, &provider_id) {
                return Ok(());
            }
        }
    }
    let Some(grant) = oauth
        .load_grant_for_slot(&provider_id)
        .map_err(|err| err.to_string())?
    else {
        if let Some(rec) = default_existing {
            let revision = format!("active:{}:{}", rec.id, rec.secret_id);
            if let Some(scope_key) = scope {
                record_synced_legacy_revision(
                    scope_key,
                    LegacySyncKind::OauthSub,
                    &provider_id,
                    revision.clone(),
                );
            }
            record_synced_legacy_revision(
                &format!("acct:{}", rec.id),
                LegacySyncKind::OauthSub,
                &provider_id,
                revision,
            );
        }
        return Ok(());
    };
    let account_hint = grant.account_id.clone();
    let created = db.create_credential_account(CreateCredentialAccountInput {
        id: None,
        kind: CredentialAccountKind::OauthSub,
        provider_id: provider_id.clone(),
        label: LEGACY_ADOPTED_LABEL.to_string(),
        secret_id: provider_id.clone(),
        masked_hint: account_hint.clone(),
        is_default: false,
    });
    if let Some(scope_key) = scope {
        let revision = match created {
            Ok(rec) => format!("adopted:{}:{}", rec.id, rec.secret_id),
            Err(_) => format!("adopted:{provider_id}:{}", account_hint.unwrap_or_default()),
        };
        record_synced_legacy_revision(scope_key, LegacySyncKind::OauthSub, &provider_id, revision);
    }
    Ok(())
}

pub(crate) fn sync_legacy_subscription_for_provider(
    db: &Database,
    oauth: &OAuthSessionManager,
    provider_id: &str,
) -> Result<(), String> {
    sync_legacy_subscription_in_scope(None, db, oauth, provider_id)
}

fn sync_legacy_credentials_in_scope(
    scope: Option<&str>,
    db: &Database,
    secrets: &dyn SecretStore,
    oauth: &OAuthSessionManager,
) -> Result<(), String> {
    let registry = ProviderRegistry::with_builtins();
    for desc in registry.list() {
        sync_legacy_api_key_in_scope(scope, db, secrets, &desc.id)?;
    }
    for sub_provider in [GROK_PROVIDER_ID, CODEX_PROVIDER_ID] {
        sync_legacy_subscription_in_scope(scope, db, oauth, sub_provider)?;
    }
    Ok(())
}

pub(crate) fn sync_legacy_credentials(state: &AppState) -> Result<(), String> {
    let scope = state_sync_scope(state);
    sync_legacy_credentials_in_scope(
        Some(&scope),
        &state.db,
        state.secrets.as_ref(),
        &state.oauth,
    )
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

    let base = match kind {
        CredentialAccountKind::OauthSub => {
            subscription_service_display_name(provider_id).to_string()
        }
        CredentialAccountKind::ApiKey => {
            let registry = ProviderRegistry::with_builtins();
            provider_display_name(&registry, provider_id)
        }
    };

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

fn build_subscription_view(
    oauth: &OAuthSessionManager,
    record: &CredentialAccountRecord,
) -> Result<SubscriptionAccountView, String> {
    let status = oauth
        .subscription_status_for_slot(&record.provider_id, &record.secret_id)
        .map_err(|err| err.to_string())?;
    Ok(SubscriptionAccountView {
        id: record.id.clone(),
        provider_id: record.provider_id.clone(),
        service_display_name: subscription_service_display_name(&record.provider_id).to_string(),
        label: record.label.clone(),
        connected: status.connected,
        is_default: record.is_default,
        account_id: status.account_id.or_else(|| record.masked_hint.clone()),
        plan_type: status.plan_type,
        expires_at_ms: status.expires_at_ms,
        borrowed_client_warning: status.borrowed_client_warning,
        created_at_ms: record.created_at_ms,
    })
}

fn subscription_view_to_legacy_status(view: &SubscriptionAccountView) -> SubscriptionStatus {
    SubscriptionStatus {
        provider_id: view.provider_id.clone(),
        connected: view.connected,
        account_id: view.account_id.clone(),
        plan_type: view.plan_type.clone(),
        expires_at_ms: view.expires_at_ms,
        borrowed_client_warning: view.borrowed_client_warning.clone(),
    }
}

fn disconnected_subscription_status(provider_id: &str) -> SubscriptionStatus {
    SubscriptionStatus {
        provider_id: provider_id.to_string(),
        connected: false,
        account_id: None,
        plan_type: None,
        expires_at_ms: None,
        borrowed_client_warning: borrowed_client_warning_for(provider_id).map(ToOwned::to_owned),
    }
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

fn has_active_subscription_without_sync(
    db: &Database,
    oauth: &OAuthSessionManager,
    provider_id: &str,
) -> bool {
    db.list_credential_accounts(Some(CredentialAccountKind::OauthSub), Some(provider_id))
        .ok()
        .is_some_and(|rows| {
            rows.iter().any(|row| {
                oauth
                    .load_grant_for_slot(&row.secret_id)
                    .ok()
                    .flatten()
                    .is_some()
            })
        })
}

pub(crate) fn has_active_subscription_with(
    db: &Database,
    oauth: &OAuthSessionManager,
    provider_id: &str,
) -> bool {
    let provider_id = provider_id.trim().to_ascii_lowercase();
    if !matches!(provider_id.as_str(), GROK_PROVIDER_ID | CODEX_PROVIDER_ID) {
        return false;
    }
    if has_active_subscription_without_sync(db, oauth, &provider_id) {
        return true;
    }
    let _ = sync_legacy_subscription_for_provider(db, oauth, &provider_id);
    has_active_subscription_without_sync(db, oauth, &provider_id)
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

pub(crate) fn resolve_subscription_account_with(
    db: &Database,
    oauth: &OAuthSessionManager,
    provider_id: &str,
    credential_id: Option<&str>,
) -> Result<CredentialAccountRecord, String> {
    let provider_id = provider_id.trim().to_ascii_lowercase();
    if !matches!(provider_id.as_str(), GROK_PROVIDER_ID | CODEX_PROVIDER_ID) {
        return Err(format!(
            "Provider '{provider_id}' does not support consumer subscriptions."
        ));
    }

    let account = match credential_id.map(str::trim).filter(|s| !s.is_empty()) {
        Some(id) => {
            let rec = match db
                .get_credential_account(id)
                .map_err(|err| err.to_string())?
            {
                Some(rec) => rec,
                None => {
                    sync_legacy_subscription_for_provider(db, oauth, &provider_id)?;
                    db.get_credential_account(id)
                        .map_err(|err| err.to_string())?
                        .ok_or_else(|| format!("Consumer subscription account '{id}' not found."))?
                }
            };
            if rec.kind != CredentialAccountKind::OauthSub {
                return Err(format!(
                    "Credential account '{}' ({}) is not a consumer subscription account.",
                    rec.label, rec.id
                ));
            }
            if rec.provider_id != provider_id {
                return Err(format!(
                    "Subscription account '{}' belongs to provider '{}', not '{provider_id}'.",
                    rec.label, rec.provider_id
                ));
            }
            rec
        }
        None => match db
            .get_default_credential_account(CredentialAccountKind::OauthSub, &provider_id)
            .map_err(|err| err.to_string())?
        {
            Some(rec) => rec,
            None => {
                sync_legacy_subscription_for_provider(db, oauth, &provider_id)?;
                db.get_default_credential_account(CredentialAccountKind::OauthSub, &provider_id)
                    .map_err(|err| err.to_string())?
                    .ok_or_else(|| {
                        format!(
                            "No active consumer subscription connected for provider '{provider_id}'. Connect it in Settings."
                        )
                    })?
            }
        },
    };

    if oauth
        .load_grant_for_slot(&account.secret_id)
        .map_err(|err| err.to_string())?
        .is_none()
    {
        return Err(format!(
            "Consumer subscription '{}' ({provider_id}) is not connected. Reconnect it in Settings.",
            account.label
        ));
    }

    Ok(account)
}

pub(crate) fn list_credential_accounts_impl(
    state: &AppState,
) -> Result<CredentialAccountsOverview, String> {
    sync_legacy_credentials(state)?;

    let registry = ProviderRegistry::with_builtins();
    let sub_records = state
        .db
        .list_credential_accounts(Some(CredentialAccountKind::OauthSub), None)
        .map_err(|err| err.to_string())?;
    let api_records = state
        .db
        .list_credential_accounts(Some(CredentialAccountKind::ApiKey), None)
        .map_err(|err| err.to_string())?;

    let mut subscriptions = Vec::with_capacity(sub_records.len());
    let mut connected_sub_providers = HashSet::new();
    for rec in &sub_records {
        let view = build_subscription_view(&state.oauth, rec)?;
        if view.connected {
            connected_sub_providers.insert(rec.provider_id.clone());
        }
        subscriptions.push(view);
    }

    let mut api_keys = Vec::with_capacity(api_records.len());
    for rec in &api_records {
        api_keys.push(build_api_key_view(
            &registry,
            state.secrets.as_ref(),
            &connected_sub_providers,
            rec,
        )?);
    }

    let grok_config = load_grok_oauth_config(state)?;
    let codex_config = load_codex_oauth_config(state)?;

    Ok(CredentialAccountsOverview {
        api_keys,
        subscriptions,
        grok_config,
        codex_config,
    })
}

pub(crate) async fn add_api_key_account_impl(
    state: &AppState,
    provider_id: &str,
    label: Option<&str>,
    api_key: &str,
    skip_validation: bool,
) -> Result<AddApiKeyAccountResult, String> {
    let provider_id = provider_id.trim().to_ascii_lowercase();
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
    let descriptor = registry
        .get(&provider_id)
        .ok_or_else(|| format!("Unknown provider '{provider_id}'."))?;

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
    let mut connected_sub_providers = HashSet::new();
    if has_active_subscription_with(&state.db, &state.oauth, &provider_id) {
        connected_sub_providers.insert(provider_id);
    }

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
            state.cancel_oauth_connect(&existing.provider_id);
            state
                .oauth
                .disconnect_for_slot(&existing.secret_id)
                .map_err(|err| err.to_string())?;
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

    if existing.kind == CredentialAccountKind::OauthSub && existing.provider_id == CODEX_PROVIDER_ID
    {
        let remaining = state
            .db
            .list_credential_accounts(
                Some(CredentialAccountKind::OauthSub),
                Some(CODEX_PROVIDER_ID),
            )
            .map_err(|err| err.to_string())?;
        if remaining.is_empty() {
            set_codex_ignore(&state.db, true).map_err(|err| err.to_string())?;
        }
    }

    state.catalog_cache.invalidate();
    list_credential_accounts_impl(state)
}

enum SubscriptionSlotTarget {
    CreateNew {
        id: String,
        secret_id: String,
        label: String,
    },
    ReconnectExisting {
        record: CredentialAccountRecord,
        new_label: Option<String>,
    },
}

fn prepare_subscription_slot_target(
    db: &Database,
    provider_id: &str,
    label: Option<&str>,
    existing_account_id: Option<&str>,
) -> Result<SubscriptionSlotTarget, String> {
    if let Some(existing_id) = existing_account_id.map(str::trim).filter(|s| !s.is_empty()) {
        let record = db
            .get_credential_account(existing_id)
            .map_err(|err| err.to_string())?
            .ok_or_else(|| format!("Subscription account '{existing_id}' not found."))?;
        if record.kind != CredentialAccountKind::OauthSub || record.provider_id != provider_id {
            return Err(format!(
                "Account '{}' is not a {} subscription account.",
                record.label,
                subscription_service_display_name(provider_id)
            ));
        }
        let new_label = match label.map(str::trim).filter(|s| !s.is_empty()) {
            Some(trimmed) => {
                if trimmed.chars().count() > MAX_CREDENTIAL_LABEL_CHARS {
                    return Err(format!(
                        "Account label cannot exceed {MAX_CREDENTIAL_LABEL_CHARS} characters."
                    ));
                }
                Some(trimmed.to_string())
            }
            None => None,
        };
        Ok(SubscriptionSlotTarget::ReconnectExisting { record, new_label })
    } else {
        let resolved_label =
            normalize_or_auto_label(db, CredentialAccountKind::OauthSub, provider_id, label)?;
        let id = Uuid::new_v4().to_string();
        let secret_id = make_account_secret_id(provider_id, &id);
        Ok(SubscriptionSlotTarget::CreateNew {
            id,
            secret_id,
            label: resolved_label,
        })
    }
}

fn commit_subscription_slot_record(
    state: &AppState,
    provider_id: &str,
    target: SubscriptionSlotTarget,
    account_hint: Option<&str>,
) -> Result<SubscriptionAccountView, String> {
    let record = match target {
        SubscriptionSlotTarget::CreateNew {
            id,
            secret_id,
            label,
        } => match state
            .db
            .create_credential_account(CreateCredentialAccountInput {
                id: Some(id),
                kind: CredentialAccountKind::OauthSub,
                provider_id: provider_id.to_string(),
                label,
                secret_id: secret_id.clone(),
                masked_hint: account_hint.map(ToOwned::to_owned),
                is_default: false,
            }) {
            Ok(rec) => rec,
            Err(err) => {
                let _ = state.oauth.disconnect_for_slot(&secret_id);
                return Err(err.to_string());
            }
        },
        SubscriptionSlotTarget::ReconnectExisting {
            mut record,
            new_label,
        } => {
            if let Some(label) = new_label {
                record = state
                    .db
                    .rename_credential_account(&record.id, &label)
                    .map_err(|err| err.to_string())?;
            }
            state
                .db
                .update_credential_account_hint(&record.id, account_hint)
                .map_err(|err| err.to_string())?
        }
    };

    let scope = state_sync_scope(state);
    invalidate_legacy_sync_for_account(
        &scope,
        CredentialAccountKind::OauthSub,
        provider_id,
        Some(&record.id),
    );
    state.catalog_cache.invalidate();

    build_subscription_view(&state.oauth, &record)
}

pub(crate) async fn complete_grok_device_flow_account_impl(
    state: &AppState,
    device_code: &str,
    interval_secs: u32,
    expires_in_secs: u32,
    label: Option<&str>,
    existing_account_id: Option<&str>,
) -> Result<SubscriptionAccountView, String> {
    let trimmed_code = device_code.trim();
    if trimmed_code.is_empty() {
        return Err("Device code cannot be empty.".to_string());
    }

    let scope = state_sync_scope(state);
    sync_legacy_subscription_in_scope(Some(&scope), &state.db, &state.oauth, GROK_PROVIDER_ID)?;
    let target =
        prepare_subscription_slot_target(&state.db, GROK_PROVIDER_ID, label, existing_account_id)?;
    let slot_secret_id = match &target {
        SubscriptionSlotTarget::CreateNew { secret_id, .. } => secret_id.clone(),
        SubscriptionSlotTarget::ReconnectExisting { record, .. } => record.secret_id.clone(),
    };

    let config = load_grok_oauth_config(state)?;
    let cancel = state.begin_oauth_connect(GROK_PROVIDER_ID);

    let endpoints = match state.take_grok_endpoints(trimmed_code) {
        Some(cached) => cached,
        None => match discover_grok_endpoints(state.oauth.http_client(), &config.issuer, &cancel)
            .await
        {
            Ok(discovered) => discovered,
            Err(err) => {
                state.finish_oauth_connect(GROK_PROVIDER_ID, &cancel);
                return Err(err.to_string());
            }
        },
    };

    let challenge = DeviceFlowChallenge {
        user_code: String::new(),
        verification_uri: String::new(),
        verification_uri_complete: String::new(),
        device_code: trimmed_code.to_string(),
        interval_secs: u64::from(interval_secs.max(1)),
        expires_in_secs: u64::from(expires_in_secs.max(1)),
    };

    let poll_result = poll_grok_device_flow_for_slot(
        &state.oauth,
        &slot_secret_id,
        &config,
        &challenge,
        &endpoints,
        cancel.clone(),
    )
    .await;
    state.finish_oauth_connect(GROK_PROVIDER_ID, &cancel);

    let grant = poll_result.map_err(|err| err.to_string())?;
    commit_subscription_slot_record(state, GROK_PROVIDER_ID, target, grant.account_id.as_deref())
}

pub(crate) async fn connect_codex_pkce_account_with<F>(
    state: &AppState,
    label: Option<&str>,
    existing_account_id: Option<&str>,
    open_browser: F,
) -> Result<SubscriptionAccountView, String>
where
    F: FnOnce(&str),
{
    let scope = state_sync_scope(state);
    sync_legacy_subscription_in_scope(Some(&scope), &state.db, &state.oauth, CODEX_PROVIDER_ID)?;
    let target =
        prepare_subscription_slot_target(&state.db, CODEX_PROVIDER_ID, label, existing_account_id)?;
    let slot_secret_id = match &target {
        SubscriptionSlotTarget::CreateNew { secret_id, .. } => secret_id.clone(),
        SubscriptionSlotTarget::ReconnectExisting { record, .. } => record.secret_id.clone(),
    };

    let config = load_codex_oauth_config(state)?;
    let cancel = state.begin_oauth_connect(CODEX_PROVIDER_ID);

    let flow = match start_codex_pkce_flow(&config, None).await {
        Ok(flow) => flow,
        Err(err) => {
            state.finish_oauth_connect(CODEX_PROVIDER_ID, &cancel);
            return Err(err.to_string());
        }
    };

    open_browser(flow.authorize_url());

    let finish_result = flow
        .finish_for_slot(
            &state.oauth,
            &slot_secret_id,
            &config,
            Some(&state.db),
            CODEX_LOGIN_TIMEOUT,
            cancel.clone(),
        )
        .await;
    state.finish_oauth_connect(CODEX_PROVIDER_ID, &cancel);

    let grant = finish_result.map_err(|err| err.to_string())?;
    commit_subscription_slot_record(
        state,
        CODEX_PROVIDER_ID,
        target,
        grant.account_id.as_deref(),
    )
}

pub(crate) fn import_codex_cli_auth_account_impl(
    state: &AppState,
    label: Option<&str>,
    codex_home_override: Option<&Path>,
) -> Result<SubscriptionAccountView, String> {
    let scope = state_sync_scope(state);
    sync_legacy_subscription_in_scope(Some(&scope), &state.db, &state.oauth, CODEX_PROVIDER_ID)?;
    reconnect_external_codex(&state.db).map_err(|err| err.to_string())?;

    let target = prepare_subscription_slot_target(&state.db, CODEX_PROVIDER_ID, label, None)?;
    let slot_secret_id = match &target {
        SubscriptionSlotTarget::CreateNew { secret_id, .. } => secret_id.clone(),
        SubscriptionSlotTarget::ReconnectExisting { record, .. } => record.secret_id.clone(),
    };

    let imported = import_external_codex_grant_into_slot(
        &state.oauth,
        &slot_secret_id,
        &state.db,
        codex_home_override,
        false,
    )
    .map_err(|err| err.to_string())?;

    let Some(grant) = imported else {
        return Err("No ChatGPT session found in ~/.codex/auth.json.".to_string());
    };

    commit_subscription_slot_record(
        state,
        CODEX_PROVIDER_ID,
        target,
        grant.account_id.as_deref(),
    )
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
        let subscription_connected = if desc.supports_subscription {
            has_active_subscription_without_sync(&state.db, &state.oauth, &desc.id)
        } else {
            false
        };

        views.push(ProviderStatusView {
            id: desc.id.clone(),
            display_name: desc.display_name.clone(),
            kind: desc.kind,
            default_base_url: desc.default_base_url.clone(),
            configured,
            masked_key,
            supports_subscription: desc.supports_subscription,
            shadowed_by_subscription: subscription_connected,
        });
    }

    Ok(views)
}

pub(crate) async fn save_provider_api_key_impl(
    state: &AppState,
    provider_id: &str,
    api_key: &str,
    skip_validation: bool,
) -> Result<KeyValidationResult, String> {
    let provider_id_trimmed = provider_id.trim();
    let trimmed_key = api_key.trim();
    if trimmed_key.is_empty() {
        return Ok(KeyValidationResult {
            ok: false,
            checked: true,
            warning: None,
            error: Some("API key cannot be empty.".to_string()),
        });
    }

    let registry = ProviderRegistry::with_builtins();
    let normalized_builtin = provider_id_trimmed.to_ascii_lowercase();

    if let Some(descriptor) = registry.get(&normalized_builtin) {
        let scope = state_sync_scope(state);
        sync_legacy_api_key_in_scope(
            Some(&scope),
            &state.db,
            state.secrets.as_ref(),
            &normalized_builtin,
        )?;

        if let Some(existing) = state
            .db
            .get_default_credential_account(CredentialAccountKind::ApiKey, &normalized_builtin)
            .map_err(|err| err.to_string())?
        {
            let validation = if skip_validation {
                KeyValidationResult {
                    ok: true,
                    checked: false,
                    warning: None,
                    error: None,
                }
            } else {
                let result =
                    validate_api_key(&state.provider_client, descriptor, trimmed_key, None).await;
                if !result.ok {
                    return Ok(result);
                }
                result
            };

            let secret_key =
                SecretKey::provider_api_key(&existing.secret_id).map_err(|err| err.to_string())?;
            state
                .secrets
                .set(&secret_key, trimmed_key)
                .map_err(|err| err.to_string())?;
            let masked = mask_secret(trimmed_key);
            state
                .db
                .update_credential_account_hint(&existing.id, Some(&masked))
                .map_err(|err| err.to_string())?;
            invalidate_legacy_sync_for_account(
                &scope,
                CredentialAccountKind::ApiKey,
                &normalized_builtin,
                Some(&existing.id),
            );
            return Ok(validation);
        }

        let added = add_api_key_account_impl(
            state,
            &normalized_builtin,
            None,
            trimmed_key,
            skip_validation,
        )
        .await?;
        return Ok(added.validation);
    }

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
        return Ok(KeyValidationResult {
            ok: true,
            checked: false,
            warning: None,
            error: None,
        });
    }

    Err(format!("Unknown provider '{provider_id_trimmed}'."))
}

pub(crate) fn delete_provider_api_key_impl(
    state: &AppState,
    provider_id: &str,
) -> Result<(), String> {
    let trimmed = provider_id.trim();
    let registry = ProviderRegistry::with_builtins();
    let normalized = trimmed.to_ascii_lowercase();

    if registry.get(&normalized).is_some() {
        let scope = state_sync_scope(state);
        sync_legacy_api_key_in_scope(Some(&scope), &state.db, state.secrets.as_ref(), &normalized)?;
        if let Some(default_acc) = state
            .db
            .get_default_credential_account(CredentialAccountKind::ApiKey, &normalized)
            .map_err(|err| err.to_string())?
        {
            let _ = delete_credential_account_impl(state, &default_acc.id)?;
        }
        let legacy_key = SecretKey::provider_api_key(&normalized).map_err(|err| err.to_string())?;
        let _ = state.secrets.delete(&legacy_key);
        invalidate_legacy_sync_for_account(
            &scope,
            CredentialAccountKind::ApiKey,
            &normalized,
            None,
        );
        return Ok(());
    }

    let key = SecretKey::provider_api_key(trimmed).map_err(|err| err.to_string())?;
    state.secrets.delete(&key).map_err(|err| err.to_string())
}

fn default_subscription_status_for_provider(
    state: &AppState,
    provider_id: &str,
) -> Result<SubscriptionStatus, String> {
    let scope = state_sync_scope(state);
    sync_legacy_subscription_in_scope(Some(&scope), &state.db, &state.oauth, provider_id)?;
    let Some(default_acc) = state
        .db
        .get_default_credential_account(CredentialAccountKind::OauthSub, provider_id)
        .map_err(|err| err.to_string())?
    else {
        return Ok(disconnected_subscription_status(provider_id));
    };
    let view = build_subscription_view(&state.oauth, &default_acc)?;
    Ok(subscription_view_to_legacy_status(&view))
}

pub(crate) fn list_subscriptions_overview_impl(
    state: &AppState,
) -> Result<SubscriptionsOverview, String> {
    let grok = default_subscription_status_for_provider(state, GROK_PROVIDER_ID)?;
    let codex = default_subscription_status_for_provider(state, CODEX_PROVIDER_ID)?;
    let grok_config = load_grok_oauth_config(state)?;
    let codex_config = load_codex_oauth_config(state)?;

    Ok(SubscriptionsOverview {
        grok,
        codex,
        grok_config,
        codex_config,
    })
}

pub(crate) async fn complete_grok_device_flow_legacy_impl(
    state: &AppState,
    device_code: &str,
    interval_secs: u32,
    expires_in_secs: u32,
) -> Result<SubscriptionStatus, String> {
    let scope = state_sync_scope(state);
    sync_legacy_subscription_in_scope(Some(&scope), &state.db, &state.oauth, GROK_PROVIDER_ID)?;
    let existing_id = state
        .db
        .get_default_credential_account(CredentialAccountKind::OauthSub, GROK_PROVIDER_ID)
        .map_err(|err| err.to_string())?
        .map(|rec| rec.id);
    let view = complete_grok_device_flow_account_impl(
        state,
        device_code,
        interval_secs,
        expires_in_secs,
        None,
        existing_id.as_deref(),
    )
    .await?;
    Ok(subscription_view_to_legacy_status(&view))
}

pub(crate) async fn connect_codex_pkce_legacy_with<F>(
    state: &AppState,
    open_browser: F,
) -> Result<SubscriptionStatus, String>
where
    F: FnOnce(&str),
{
    let scope = state_sync_scope(state);
    sync_legacy_subscription_in_scope(Some(&scope), &state.db, &state.oauth, CODEX_PROVIDER_ID)?;
    let existing_id = state
        .db
        .get_default_credential_account(CredentialAccountKind::OauthSub, CODEX_PROVIDER_ID)
        .map_err(|err| err.to_string())?
        .map(|rec| rec.id);
    let view =
        connect_codex_pkce_account_with(state, None, existing_id.as_deref(), open_browser).await?;
    Ok(subscription_view_to_legacy_status(&view))
}

pub(crate) fn import_external_codex_auth_impl(
    state: &AppState,
    codex_home_override: Option<&Path>,
) -> Result<SubscriptionStatus, String> {
    let view = import_codex_cli_auth_account_impl(state, None, codex_home_override)?;
    Ok(subscription_view_to_legacy_status(&view))
}

pub(crate) fn disconnect_subscription_impl(
    state: &AppState,
    provider_id: &str,
) -> Result<SubscriptionStatus, String> {
    let provider_id = provider_id.trim().to_ascii_lowercase();
    if !matches!(provider_id.as_str(), GROK_PROVIDER_ID | CODEX_PROVIDER_ID) {
        return Err(format!(
            "Provider '{provider_id}' does not support consumer subscriptions."
        ));
    }

    state.cancel_oauth_connect(&provider_id);
    let scope = state_sync_scope(state);
    sync_legacy_subscription_in_scope(Some(&scope), &state.db, &state.oauth, &provider_id)?;

    if let Some(default_acc) = state
        .db
        .get_default_credential_account(CredentialAccountKind::OauthSub, &provider_id)
        .map_err(|err| err.to_string())?
    {
        let _ = delete_credential_account_impl(state, &default_acc.id)?;
    } else {
        state
            .oauth
            .disconnect_for_slot(&provider_id)
            .map_err(|err| err.to_string())?;
        if provider_id == CODEX_PROVIDER_ID {
            set_codex_ignore(&state.db, true).map_err(|err| err.to_string())?;
        }
    }

    invalidate_legacy_sync_for_account(&scope, CredentialAccountKind::OauthSub, &provider_id, None);
    state.catalog_cache.invalidate();
    default_subscription_status_for_provider(state, &provider_id)
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use seri_providers::OAuthGrant;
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

    fn sample_oauth_grant(access_token: &str, account_id: &str, expires_at_ms: i64) -> OAuthGrant {
        OAuthGrant {
            access_token: access_token.to_string(),
            refresh_token: Some(format!("rt-{access_token}")),
            obtained_at_ms: 1_700_000_000_000,
            expires_at_ms: Some(expires_at_ms),
            scope: Some("openid offline_access".to_string()),
            account_id: Some(account_id.to_string()),
            plan_type: Some("plus".to_string()),
        }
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
        state
            .oauth
            .save_grant(
                CODEX_PROVIDER_ID,
                &sample_oauth_grant("codex-legacy-tok", "acct_legacy_codex", 4_102_444_800_000),
            )
            .unwrap();

        sync_legacy_credentials(&state).unwrap();
        sync_legacy_credentials(&state).unwrap();

        let overview = list_credential_accounts_impl(&state).unwrap();
        assert_eq!(overview.api_keys.len(), 1);
        assert_eq!(overview.api_keys[0].provider_id, "anthropic");
        assert_eq!(overview.api_keys[0].label, "Default");
        assert!(overview.api_keys[0].is_default);
        assert_eq!(overview.api_keys[0].masked_key, mask_secret(api_key));

        assert_eq!(overview.subscriptions.len(), 1);
        assert_eq!(overview.subscriptions[0].provider_id, "openai");
        assert_eq!(overview.subscriptions[0].label, "Default");
        assert!(overview.subscriptions[0].connected);
        assert!(overview.subscriptions[0].is_default);
        assert_eq!(
            overview.subscriptions[0].account_id.as_deref(),
            Some("acct_legacy_codex")
        );
    }

    #[test]
    fn multi_account_codex_and_grok_subscriptions_resolve_and_disconnect_independently() {
        let (_dir, state) = test_state();

        let mut codex_ids = Vec::new();
        for i in 1..=3 {
            let id = Uuid::new_v4().to_string();
            let secret_id = make_account_secret_id(CODEX_PROVIDER_ID, &id);
            state
                .oauth
                .save_grant_for_slot(
                    &secret_id,
                    &sample_oauth_grant(
                        &format!("codex-tok-{i}"),
                        &format!("acct_chatgpt_{i}"),
                        4_102_444_800_000,
                    ),
                )
                .unwrap();
            let rec = state
                .db
                .create_credential_account(CreateCredentialAccountInput {
                    id: Some(id),
                    kind: CredentialAccountKind::OauthSub,
                    provider_id: CODEX_PROVIDER_ID.to_string(),
                    label: format!("ChatGPT #{i}"),
                    secret_id,
                    masked_hint: Some(format!("acct_chatgpt_{i}")),
                    is_default: false,
                })
                .unwrap();
            codex_ids.push(rec.id);
        }

        let mut grok_ids = Vec::new();
        for i in 1..=2 {
            let id = Uuid::new_v4().to_string();
            let secret_id = make_account_secret_id(GROK_PROVIDER_ID, &id);
            state
                .oauth
                .save_grant_for_slot(
                    &secret_id,
                    &sample_oauth_grant(
                        &format!("grok-tok-{i}"),
                        &format!("acct_grok_{i}"),
                        4_102_444_800_000,
                    ),
                )
                .unwrap();
            let rec = state
                .db
                .create_credential_account(CreateCredentialAccountInput {
                    id: Some(id),
                    kind: CredentialAccountKind::OauthSub,
                    provider_id: GROK_PROVIDER_ID.to_string(),
                    label: format!("Grok #{i}"),
                    secret_id,
                    masked_hint: Some(format!("acct_grok_{i}")),
                    is_default: false,
                })
                .unwrap();
            grok_ids.push(rec.id);
        }

        let overview = list_credential_accounts_impl(&state).unwrap();
        assert_eq!(overview.subscriptions.len(), 5);

        let default_codex =
            resolve_subscription_account_with(&state.db, &state.oauth, CODEX_PROVIDER_ID, None)
                .unwrap();
        assert_eq!(default_codex.id, codex_ids[0]);

        let explicit_codex_3 = resolve_subscription_account_with(
            &state.db,
            &state.oauth,
            CODEX_PROVIDER_ID,
            Some(&codex_ids[2]),
        )
        .unwrap();
        assert_eq!(explicit_codex_3.id, codex_ids[2]);
        assert_eq!(
            state
                .oauth
                .load_grant_for_slot(&explicit_codex_3.secret_id)
                .unwrap()
                .unwrap()
                .access_token,
            "codex-tok-3"
        );

        let cross_provider_err = resolve_subscription_account_with(
            &state.db,
            &state.oauth,
            GROK_PROVIDER_ID,
            Some(&codex_ids[0]),
        )
        .unwrap_err();
        assert!(cross_provider_err.contains("belongs to provider 'openai'"));

        let after_delete = delete_credential_account_impl(&state, &codex_ids[0]).unwrap();
        let remaining_codex: Vec<_> = after_delete
            .subscriptions
            .iter()
            .filter(|s| s.provider_id == CODEX_PROVIDER_ID)
            .collect();
        assert_eq!(remaining_codex.len(), 2);
        assert!(
            remaining_codex
                .iter()
                .find(|s| s.id == codex_ids[1])
                .unwrap()
                .is_default
        );
        assert_eq!(
            after_delete
                .subscriptions
                .iter()
                .filter(|s| s.provider_id == GROK_PROVIDER_ID)
                .count(),
            2
        );
    }

    #[test]
    fn import_codex_cli_auth_account_creates_distinct_labeled_slot() {
        let (dir, state) = test_state();
        let codex_home = dir.path().join("fake-codex-home");
        std::fs::create_dir_all(&codex_home).unwrap();
        std::fs::write(
            codex_home.join("auth.json"),
            serde_json::json!({
                "auth_mode": "chatgpt",
                "tokens": {
                    "access_token": "imported-tok-1",
                    "refresh_token": "imported-rt-1",
                    "account_id": "acct_cli_import"
                }
            })
            .to_string(),
        )
        .unwrap();

        let imported =
            import_codex_cli_auth_account_impl(&state, Some("CLI Work"), Some(&codex_home))
                .unwrap();
        assert!(imported.connected);
        assert!(imported.is_default);
        assert_eq!(imported.label, "CLI Work");
        assert_eq!(imported.account_id.as_deref(), Some("acct_cli_import"));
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
        delete_provider_api_key_impl(&state, "anthropic").unwrap();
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
