use std::collections::{BTreeMap, HashSet};
use std::sync::Arc;

use seri_core::DEFAULT_CONTEXT_WINDOW;
use seri_providers::{
    apply_local_model_override, capabilities_for_local_model, codex_request_headers,
    default_local_capabilities, enrich_catalog_models, grok_request_headers, inference_base_url,
    resolve_execution_options, CatalogModel, CredentialKind, ModelPricing, ModelTier,
    OAuthSessionManager, OpenRouterOptions, ProtocolAdapterKind, ProviderCapabilities,
    ProviderRegistry, ReasoningEffort, ReasoningSupport, TurnExecutionOptions, CODEX_PROVIDER_ID,
    DEFAULT_LOCAL_CONTEXT_WINDOW, DEFAULT_LOCAL_MAX_OUTPUT_TOKENS, GROK_PROVIDER_ID,
};
use seri_storage::models::LocalPreset;
use seri_storage::secrets::{SecretKey, SecretStore};
use seri_storage::Database;
use tokio_util::sync::CancellationToken;

use crate::commands::{
    load_catalog_with_cached_overlays, load_codex_oauth_config_from_db,
    load_grok_oauth_config_from_db,
};
use crate::credentials::{resolve_api_key_credential_with, resolve_subscription_account_with};
use crate::state::{AppState, CatalogMemoryCache};

pub(super) const OAUTH_REFRESH_SKEW_MS: i64 = 60_000;

pub(crate) struct ResolvedTurnTarget {
    pub(crate) provider_id: String,
    pub(crate) model_id: String,
    pub(crate) credential_kind: CredentialKind,
    #[allow(dead_code)]
    pub(crate) credential_id: Option<String>,
    #[allow(dead_code)]
    pub(crate) account_label: Option<String>,
    pub(crate) adapter: ProtocolAdapterKind,
    pub(crate) base_url: String,
    pub(crate) api_key: Option<String>,
    pub(crate) extra_headers: BTreeMap<String, String>,
    pub(crate) capabilities: ProviderCapabilities,
    pub(crate) reasoning_support: ReasoningSupport,
    pub(crate) openrouter: Option<OpenRouterOptions>,
    pub(crate) context_window: u32,
    pub(crate) max_output_tokens: Option<u32>,
    pub(crate) pricing: Option<ModelPricing>,
    pub(crate) model_display_name: String,
    pub(crate) model_tier: ModelTier,
    pub(crate) service_tier: Option<String>,
    pub(crate) ollama_num_ctx: Option<u32>,
    pub(crate) openrouter_sort: Option<String>,
}

#[allow(clippy::too_many_arguments)]
pub(crate) async fn resolve_turn_target(
    state: &AppState,
    session_id: &str,
    provider_id: &str,
    model_id: &str,
    credential_kind: CredentialKind,
    credential_id: Option<&str>,
    execution: &TurnExecutionOptions,
    cancel: &CancellationToken,
) -> Result<ResolvedTurnTarget, String> {
    let provider_id = provider_id.trim();
    let model_id = model_id.trim();
    let credential_id = credential_id.map(str::trim).filter(|s| !s.is_empty());
    if provider_id.is_empty() {
        return Err("Provider ID cannot be empty.".to_string());
    }
    if model_id.is_empty() {
        return Err("Model ID cannot be empty.".to_string());
    }

    match credential_kind {
        CredentialKind::ApiKey => resolve_api_key_target_with(
            &state.db,
            Some(state.catalog_cache.as_ref()),
            state.secrets.as_ref(),
            session_id,
            provider_id,
            model_id,
            credential_id,
            execution,
        ),
        CredentialKind::Subscription => {
            resolve_subscription_target_with(
                &state.db,
                Some(state.catalog_cache.as_ref()),
                &state.oauth,
                session_id,
                provider_id,
                model_id,
                credential_id,
                execution,
                cancel,
            )
            .await
        }
        CredentialKind::Local => {
            if credential_id.is_some() {
                return Err("Local endpoints do not support credential accounts.".to_string());
            }
            resolve_local_target_with(
                &state.db,
                state.secrets.as_ref(),
                provider_id,
                model_id,
                execution,
            )
        }
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) fn resolve_api_key_target_with(
    db: &Database,
    catalog_cache: Option<&CatalogMemoryCache>,
    secrets: &dyn SecretStore,
    session_id: &str,
    provider_id: &str,
    model_id: &str,
    credential_id: Option<&str>,
    execution: &TurnExecutionOptions,
) -> Result<ResolvedTurnTarget, String> {
    let registry = ProviderRegistry::with_builtins();
    let adapter = registry
        .adapter_for(provider_id, CredentialKind::ApiKey)
        .map_err(|err| err.to_string())?;
    let mut capabilities = registry
        .capabilities_for(provider_id, CredentialKind::ApiKey)
        .map_err(|err| err.to_string())?
        .clone();
    let base_url = registry
        .base_url_for(provider_id, CredentialKind::ApiKey)
        .map_err(|err| err.to_string())?
        .to_string();

    let (api_key, account) =
        resolve_api_key_credential_with(db, secrets, provider_id, credential_id)?;

    let (catalog_model, enriched_model) = find_enriched_catalog_model_in_db(
        db,
        catalog_cache,
        provider_id,
        model_id,
        CredentialKind::ApiKey,
    );
    let (_base_context, max_output_tokens, pricing, reasoning_support, model_display_name) =
        apply_catalog_metadata(&mut capabilities, catalog_model.as_ref(), model_id);
    let resolved = resolve_execution_options(&enriched_model, execution);

    let mut extra_headers = BTreeMap::new();
    if let Some(beta) = resolved.anthropic_beta.as_deref() {
        merge_anthropic_beta_into_headers(&mut extra_headers, beta);
    }

    let openrouter = if provider_id == "openrouter" {
        Some(OpenRouterOptions {
            session_id: Some(session_id.to_string()),
            provider_order: None,
        })
    } else {
        None
    };

    Ok(ResolvedTurnTarget {
        provider_id: provider_id.to_string(),
        model_id: resolved.effective_model_id,
        credential_kind: CredentialKind::ApiKey,
        credential_id: Some(account.id),
        account_label: Some(account.label),
        adapter,
        base_url,
        api_key: Some(api_key),
        extra_headers,
        capabilities,
        reasoning_support,
        openrouter,
        context_window: resolved.effective_context_window,
        max_output_tokens,
        pricing,
        model_display_name,
        model_tier: enriched_model.model_tier,
        service_tier: resolved.service_tier,
        ollama_num_ctx: resolved.ollama_num_ctx,
        openrouter_sort: resolved.openrouter_sort,
    })
}

#[allow(clippy::too_many_arguments)]
fn finalize_subscription_target(
    db: &Database,
    catalog_cache: Option<&CatalogMemoryCache>,
    session_id: &str,
    provider_id: &str,
    model_id: &str,
    credential_id: String,
    account_label: String,
    grant: seri_providers::OAuthGrant,
    execution: &TurnExecutionOptions,
) -> Result<ResolvedTurnTarget, String> {
    let registry = ProviderRegistry::with_builtins();
    let adapter = registry
        .adapter_for(provider_id, CredentialKind::Subscription)
        .map_err(|err| err.to_string())?;
    let mut capabilities = registry
        .capabilities_for(provider_id, CredentialKind::Subscription)
        .map_err(|err| err.to_string())?
        .clone();

    let (catalog_model, enriched_model) = find_enriched_catalog_model_in_db(
        db,
        catalog_cache,
        provider_id,
        model_id,
        CredentialKind::Subscription,
    );
    let (_base_context, mut max_output_tokens, _pricing, reasoning_support, model_display_name) =
        apply_catalog_metadata(&mut capabilities, catalog_model.as_ref(), model_id);
    if !capabilities.supports_max_output_tokens {
        max_output_tokens = None;
    }
    let resolved = resolve_execution_options(&enriched_model, execution);

    let (base_url, mut extra_headers) = match provider_id {
        GROK_PROVIDER_ID => {
            let config = load_grok_oauth_config_from_db(db)?;
            let headers = grok_request_headers(
                &grant,
                &config,
                &resolved.effective_model_id,
                Some(session_id),
            );
            (config.proxy_base_url, headers)
        }
        CODEX_PROVIDER_ID => {
            let config = load_codex_oauth_config_from_db(db)?;
            let headers = codex_request_headers(&grant, &config, session_id);
            (config.backend_base_url, headers)
        }
        _ => {
            return Err(format!(
                "Provider '{provider_id}' does not support consumer subscriptions."
            ));
        }
    };

    if let Some(beta) = resolved.anthropic_beta.as_deref() {
        merge_anthropic_beta_into_headers(&mut extra_headers, beta);
    }

    Ok(ResolvedTurnTarget {
        provider_id: provider_id.to_string(),
        model_id: resolved.effective_model_id,
        credential_kind: CredentialKind::Subscription,
        credential_id: Some(credential_id),
        account_label: Some(account_label),
        adapter,
        base_url,
        api_key: Some(grant.access_token),
        extra_headers,
        capabilities,
        reasoning_support,
        openrouter: None,
        context_window: resolved.effective_context_window,
        max_output_tokens,
        pricing: None,
        model_display_name,
        model_tier: enriched_model.model_tier,
        service_tier: resolved.service_tier,
        ollama_num_ctx: resolved.ollama_num_ctx,
        openrouter_sort: resolved.openrouter_sort,
    })
}

#[allow(clippy::too_many_arguments)]
pub(super) fn resolve_fresh_subscription_target_with(
    db: &Database,
    catalog_cache: Option<&CatalogMemoryCache>,
    oauth: &OAuthSessionManager,
    session_id: &str,
    provider_id: &str,
    model_id: &str,
    credential_id: Option<&str>,
    execution: &TurnExecutionOptions,
) -> Result<ResolvedTurnTarget, String> {
    let account = resolve_subscription_account_with(db, oauth, provider_id, credential_id)?;
    let grant = oauth
        .load_grant_for_slot(&account.secret_id)
        .map_err(|err| err.to_string())?
        .ok_or_else(|| {
            format!(
                "Consumer subscription '{}' ({provider_id}) is not connected. Reconnect it in Settings.",
                account.label
            )
        })?;
    finalize_subscription_target(
        db,
        catalog_cache,
        session_id,
        provider_id,
        model_id,
        account.id,
        account.label,
        grant,
        execution,
    )
}

#[allow(clippy::too_many_arguments)]
pub(super) async fn resolve_subscription_target_with(
    db: &Database,
    catalog_cache: Option<&CatalogMemoryCache>,
    oauth: &OAuthSessionManager,
    session_id: &str,
    provider_id: &str,
    model_id: &str,
    credential_id: Option<&str>,
    execution: &TurnExecutionOptions,
    cancel: &CancellationToken,
) -> Result<ResolvedTurnTarget, String> {
    let account = resolve_subscription_account_with(db, oauth, provider_id, credential_id)?;

    let grant = match provider_id {
        GROK_PROVIDER_ID => {
            let config = load_grok_oauth_config_from_db(db)?;
            oauth
                .ensure_fresh_grok_grant_for_slot(
                    &account.secret_id,
                    &config,
                    OAUTH_REFRESH_SKEW_MS,
                    cancel.clone(),
                )
                .await
                .map_err(|err| err.to_string())?
        }
        CODEX_PROVIDER_ID => {
            let config = load_codex_oauth_config_from_db(db)?;
            oauth
                .ensure_fresh_codex_grant_for_slot(
                    &account.secret_id,
                    &config,
                    OAUTH_REFRESH_SKEW_MS,
                    cancel.clone(),
                )
                .await
                .map_err(|err| err.to_string())?
        }
        _ => {
            return Err(format!(
                "Provider '{provider_id}' does not support consumer subscriptions."
            ));
        }
    };

    finalize_subscription_target(
        db,
        catalog_cache,
        session_id,
        provider_id,
        model_id,
        account.id,
        account.label,
        grant,
        execution,
    )
}

pub(super) fn resolve_local_target_with(
    db: &Database,
    secrets: &dyn SecretStore,
    provider_id: &str,
    model_id: &str,
    execution: &TurnExecutionOptions,
) -> Result<ResolvedTurnTarget, String> {
    let endpoint = db
        .get_local_endpoint(provider_id)
        .map_err(|err| err.to_string())?
        .ok_or_else(|| format!("Local endpoint '{provider_id}' not found."))?;
    if !endpoint.enabled {
        return Err(format!("Local endpoint '{}' is disabled.", endpoint.name));
    }

    let base_url = inference_base_url(endpoint.preset, &endpoint.base_url);
    let key = SecretKey::provider_api_key(&endpoint.id).map_err(|err| err.to_string())?;
    let api_key = secrets
        .get(&key)
        .map_err(|err| err.to_string())?
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());

    let overrides = db
        .list_local_model_overrides(&endpoint.id)
        .map_err(|err| err.to_string())?;
    let override_rec = overrides.iter().find(|ov| ov.model_id == model_id);

    let mut local_model = CatalogModel {
        provider_id: endpoint.id.clone(),
        model_id: model_id.to_string(),
        display_name: model_id.to_string(),
        credential_kind: CredentialKind::Local,
        context_window: DEFAULT_LOCAL_CONTEXT_WINDOW,
        max_output_tokens: DEFAULT_LOCAL_MAX_OUTPUT_TOKENS,
        supports_tool_calling: true,
        supports_vision: false,
        reasoning: ReasoningSupport::None,
        pricing: None,
        context_tiers: Vec::new(),
        speed_tiers: Vec::new(),
        model_tier: ModelTier::default(),
    };
    if let Some(ov) = override_rec {
        apply_local_model_override(&mut local_model, ov);
    }

    let ollama_ids = if endpoint.preset == LocalPreset::Ollama {
        HashSet::from([endpoint.id.clone()])
    } else {
        HashSet::new()
    };
    let mut models = vec![local_model];
    enrich_catalog_models(&mut models, &ollama_ids);
    let local_model = models.pop().expect("local model vec has one entry");

    let capabilities =
        capabilities_for_local_model(default_local_capabilities(), &local_model, override_rec);
    let resolved = resolve_execution_options(&local_model, execution);

    Ok(ResolvedTurnTarget {
        provider_id: endpoint.id,
        model_id: resolved.effective_model_id,
        credential_kind: CredentialKind::Local,
        credential_id: None,
        account_label: None,
        adapter: ProtocolAdapterKind::OpenAiChatCompat,
        base_url,
        api_key,
        extra_headers: BTreeMap::new(),
        capabilities,
        reasoning_support: local_model.reasoning,
        openrouter: None,
        context_window: resolved.effective_context_window,
        max_output_tokens: Some(local_model.max_output_tokens),
        pricing: None,
        model_display_name: local_model.display_name,
        model_tier: local_model.model_tier,
        service_tier: resolved.service_tier,
        ollama_num_ctx: resolved.ollama_num_ctx,
        openrouter_sort: resolved.openrouter_sort,
    })
}

fn merge_anthropic_beta_into_headers(headers: &mut BTreeMap<String, String>, beta: &str) {
    let mut flags: Vec<String> = Vec::new();
    let existing_keys: Vec<String> = headers
        .keys()
        .filter(|k| k.eq_ignore_ascii_case("anthropic-beta"))
        .cloned()
        .collect();
    for key in existing_keys {
        if let Some(value) = headers.remove(&key) {
            for flag in value.split(',').map(str::trim).filter(|s| !s.is_empty()) {
                if !flags.iter().any(|existing| existing == flag) {
                    flags.push(flag.to_string());
                }
            }
        }
    }
    for flag in beta.split(',').map(str::trim).filter(|s| !s.is_empty()) {
        if !flags.iter().any(|existing| existing == flag) {
            flags.push(flag.to_string());
        }
    }
    if !flags.is_empty() {
        headers.insert("anthropic-beta".to_string(), flags.join(","));
    }
}

pub(super) fn load_or_populate_enriched_catalog(
    db: &Database,
    catalog_cache: Option<&CatalogMemoryCache>,
) -> Arc<Vec<CatalogModel>> {
    let generation = db.catalog_generation();
    if let Some(cached) = catalog_cache.and_then(|c| c.get_for_generation(generation)) {
        return cached;
    }

    let mut models = load_catalog_with_cached_overlays(db)
        .map(|catalog| catalog.models())
        .unwrap_or_default();
    enrich_catalog_models(&mut models, &HashSet::new());

    match catalog_cache {
        Some(cache) => cache.set_for_generation(db.catalog_generation(), models),
        None => Arc::new(models),
    }
}

fn find_enriched_catalog_model_in_db(
    db: &Database,
    catalog_cache: Option<&CatalogMemoryCache>,
    provider_id: &str,
    model_id: &str,
    preferred_credential: CredentialKind,
) -> (Option<CatalogModel>, CatalogModel) {
    let snapshot = load_or_populate_enriched_catalog(db, catalog_cache);

    if let Some(exact) = snapshot.iter().find(|m| {
        m.provider_id == provider_id
            && m.model_id == model_id
            && m.credential_kind == preferred_credential
    }) {
        return (Some(exact.clone()), exact.clone());
    }

    let (found_in_db, target) = if let Some(fallback) = snapshot
        .iter()
        .find(|m| m.provider_id == provider_id && m.model_id == model_id)
    {
        let mut adapted = fallback.clone();
        adapted.credential_kind = preferred_credential;
        if preferred_credential == CredentialKind::Subscription {
            adapted.pricing = None;
        }
        (Some(fallback.clone()), adapted)
    } else {
        (
            None,
            CatalogModel {
                provider_id: provider_id.to_string(),
                model_id: model_id.to_string(),
                display_name: model_id.to_string(),
                credential_kind: preferred_credential,
                context_window: DEFAULT_CONTEXT_WINDOW,
                max_output_tokens: 0,
                supports_tool_calling: true,
                supports_vision: false,
                reasoning: ReasoningSupport::None,
                pricing: None,
                context_tiers: Vec::new(),
                speed_tiers: Vec::new(),
                model_tier: ModelTier::default(),
            },
        )
    };

    let needs_ref_pricing =
        target.pricing.is_none() && target.credential_kind != CredentialKind::Local;
    let target_slug_tail = model_id
        .rsplit('/')
        .next()
        .unwrap_or(model_id)
        .to_ascii_lowercase();
    let fast_variant = format!("{model_id}-fast");
    let build_fast_variant = format!("{model_id}-build-fast");

    let mut subset = Vec::with_capacity(4);
    subset.push(target);
    for candidate in snapshot.iter() {
        let is_paired_fast = candidate.provider_id == provider_id
            && candidate.credential_kind == preferred_credential
            && (candidate.model_id == fast_variant || candidate.model_id == build_fast_variant);
        let is_pricing_ref = needs_ref_pricing
            && candidate.credential_kind != CredentialKind::Local
            && candidate.pricing.is_some()
            && candidate
                .model_id
                .rsplit('/')
                .next()
                .unwrap_or(&candidate.model_id)
                .eq_ignore_ascii_case(&target_slug_tail);
        if is_paired_fast || is_pricing_ref {
            subset.push(candidate.clone());
        }
    }

    enrich_catalog_models(&mut subset, &HashSet::new());
    let enriched = subset.swap_remove(0);
    (found_in_db, enriched)
}

fn apply_catalog_metadata(
    capabilities: &mut ProviderCapabilities,
    catalog_model: Option<&CatalogModel>,
    fallback_model_id: &str,
) -> (
    u32,
    Option<u32>,
    Option<ModelPricing>,
    ReasoningSupport,
    String,
) {
    match catalog_model {
        Some(model) => {
            capabilities.supports_vision = model.supports_vision;
            capabilities.supports_tool_calling = model.supports_tool_calling;
            let max_out = if model.max_output_tokens > 0 {
                Some(model.max_output_tokens)
            } else {
                None
            };
            (
                model.context_window.max(1),
                max_out,
                model.pricing.clone(),
                model.reasoning.clone(),
                model.display_name.clone(),
            )
        }
        None => (
            DEFAULT_CONTEXT_WINDOW,
            None,
            None,
            ReasoningSupport::None,
            fallback_model_id.to_string(),
        ),
    }
}

pub(crate) fn credential_kind_to_str(kind: CredentialKind) -> &'static str {
    match kind {
        CredentialKind::ApiKey => "apiKey",
        CredentialKind::Subscription => "subscription",
        CredentialKind::Local => "local",
    }
}

pub(crate) fn parse_credential_kind(raw: &str) -> Option<CredentialKind> {
    match raw.trim() {
        "apiKey" | "api_key" | "api-key" => Some(CredentialKind::ApiKey),
        "subscription" => Some(CredentialKind::Subscription),
        "local" => Some(CredentialKind::Local),
        _ => None,
    }
}

pub(crate) fn parse_reasoning_effort(raw: &str) -> Option<ReasoningEffort> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "off" => Some(ReasoningEffort::Off),
        "low" => Some(ReasoningEffort::Low),
        "medium" => Some(ReasoningEffort::Medium),
        "high" => Some(ReasoningEffort::High),
        "max" => Some(ReasoningEffort::Max),
        _ => None,
    }
}

pub(crate) fn reasoning_effort_to_str(effort: ReasoningEffort) -> &'static str {
    match effort {
        ReasoningEffort::Off => "off",
        ReasoningEffort::Low => "low",
        ReasoningEffort::Medium => "medium",
        ReasoningEffort::High => "high",
        ReasoningEffort::Max => "max",
    }
}
