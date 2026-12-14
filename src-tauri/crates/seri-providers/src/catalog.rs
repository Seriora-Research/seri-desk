use std::collections::{BTreeMap, BTreeSet};
use std::time::Duration;

use reqwest::header::{ETAG, IF_NONE_MATCH};
use reqwest::{Client, StatusCode};
use serde_json::Value;
use seri_storage::Database;

use crate::error::ProviderError;
use crate::registry::BUILTIN_PROVIDER_IDS;
use crate::types::{CatalogModel, CredentialKind, ModelPricing, ReasoningEffort, ReasoningSupport};

pub const MODELS_DEV_CACHE_SOURCE: &str = "models.dev";
pub const MODELS_DEV_API_URL: &str = "https://models.dev/api.json";
pub const DEFAULT_CATALOG_TTL_MS: i64 = 24 * 60 * 60 * 1000;
pub const CATALOG_REFRESH_TIMEOUT: Duration = Duration::from_secs(10);

const BUNDLED_CATALOG_SNAPSHOT_JSON: &str = include_str!("catalog_snapshot.json");

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CatalogSource {
    BundledFallback,
    SqliteCache,
    LiveRefresh,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CatalogRefreshOutcome {
    Updated,
    NotModified,
    Fallback,
}

#[derive(Debug, Clone)]
pub struct CatalogService {
    base_models: Vec<CatalogModel>,
    subscription_overlays: BTreeMap<String, Vec<CatalogModel>>,
    local_models: Vec<CatalogModel>,
    source: CatalogSource,
    fetched_at_ms: Option<i64>,
    etag: Option<String>,
}

impl CatalogService {
    pub fn from_bundled() -> Result<Self, ProviderError> {
        let base_models = parse_models_dev_json(BUNDLED_CATALOG_SNAPSHOT_JSON)?;
        Ok(Self {
            base_models,
            subscription_overlays: BTreeMap::new(),
            local_models: Vec::new(),
            source: CatalogSource::BundledFallback,
            fetched_at_ms: None,
            etag: None,
        })
    }

    pub fn from_models(base_models: Vec<CatalogModel>) -> Self {
        Self {
            base_models,
            subscription_overlays: BTreeMap::new(),
            local_models: Vec::new(),
            source: CatalogSource::BundledFallback,
            fetched_at_ms: None,
            etag: None,
        }
    }

    pub fn load_from_db(db: &Database) -> Result<Self, ProviderError> {
        if let Some(cached) = db.get_catalog_cache(MODELS_DEV_CACHE_SOURCE)? {
            if let Ok(base_models) = parse_models_dev_json(&cached.payload_json) {
                return Ok(Self {
                    base_models,
                    subscription_overlays: BTreeMap::new(),
                    local_models: Vec::new(),
                    source: CatalogSource::SqliteCache,
                    fetched_at_ms: Some(cached.fetched_at_ms),
                    etag: cached.etag,
                });
            }
        }
        Self::from_bundled()
    }

    pub fn update_from_models_dev_json(
        &mut self,
        db: &Database,
        raw_json: &str,
        etag: Option<&str>,
        now_ms: i64,
    ) -> Result<(), ProviderError> {
        let parsed = parse_models_dev_json(raw_json)?;
        db.put_catalog_cache(MODELS_DEV_CACHE_SOURCE, etag, raw_json, now_ms)?;
        self.base_models = parsed;
        self.source = CatalogSource::LiveRefresh;
        self.fetched_at_ms = Some(now_ms);
        self.etag = etag.map(ToOwned::to_owned);
        Ok(())
    }

    pub fn is_stale(&self, now_ms: i64, ttl_ms: i64) -> bool {
        match self.fetched_at_ms {
            None => true,
            Some(fetched) => now_ms.saturating_sub(fetched) >= ttl_ms,
        }
    }

    pub fn source(&self) -> CatalogSource {
        self.source
    }

    pub fn fetched_at_ms(&self) -> Option<i64> {
        self.fetched_at_ms
    }

    pub fn etag(&self) -> Option<&str> {
        self.etag.as_deref()
    }

    pub fn apply_subscription_overlay(
        &mut self,
        provider_id: impl Into<String>,
        models: Vec<CatalogModel>,
    ) {
        let provider_id = provider_id.into();
        let normalized = models
            .into_iter()
            .map(|mut model| {
                model.provider_id = provider_id.clone();
                model.credential_kind = CredentialKind::Subscription;
                model
            })
            .collect();
        self.subscription_overlays.insert(provider_id, normalized);
    }

    pub fn clear_subscription_overlay(&mut self, provider_id: &str) -> bool {
        self.subscription_overlays.remove(provider_id).is_some()
    }

    pub fn apply_local_models(&mut self, models: Vec<CatalogModel>) {
        self.local_models = models
            .into_iter()
            .map(|mut model| {
                model.credential_kind = CredentialKind::Local;
                model
            })
            .collect();
    }

    pub fn models_iter(&self) -> impl Iterator<Item = &CatalogModel> {
        self.base_models
            .iter()
            .chain(self.subscription_overlays.values().flat_map(|v| v.iter()))
            .chain(self.local_models.iter())
    }

    pub fn models(&self) -> Vec<CatalogModel> {
        self.models_iter().cloned().collect()
    }

    pub fn find_model(
        &self,
        provider_id: &str,
        model_id: &str,
        credential_kind: CredentialKind,
    ) -> Option<&CatalogModel> {
        match credential_kind {
            CredentialKind::ApiKey => self
                .base_models
                .iter()
                .find(|m| m.provider_id == provider_id && m.model_id == model_id),
            CredentialKind::Subscription => self
                .subscription_overlays
                .get(provider_id)
                .and_then(|models| models.iter().find(|m| m.model_id == model_id)),
            CredentialKind::Local => self
                .local_models
                .iter()
                .find(|m| m.provider_id == provider_id && m.model_id == model_id),
        }
    }

    pub fn find_any_model(&self, provider_id: &str, model_id: &str) -> Option<&CatalogModel> {
        self.find_model(provider_id, model_id, CredentialKind::Subscription)
            .or_else(|| self.find_model(provider_id, model_id, CredentialKind::ApiKey))
            .or_else(|| self.find_model(provider_id, model_id, CredentialKind::Local))
    }
}

pub async fn refresh_models_dev_catalog(
    http_client: &Client,
    db: &Database,
    url_override: Option<&str>,
    now_ms: i64,
) -> Result<(CatalogService, CatalogRefreshOutcome), ProviderError> {
    let cached = db.get_catalog_cache(MODELS_DEV_CACHE_SOURCE)?;
    let url = url_override.unwrap_or(MODELS_DEV_API_URL);

    let mut request = http_client.get(url).timeout(CATALOG_REFRESH_TIMEOUT);
    if let Some(etag) = cached
        .as_ref()
        .and_then(|entry| entry.etag.as_deref())
        .map(str::trim)
        .filter(|etag| !etag.is_empty())
    {
        request = request.header(IF_NONE_MATCH, etag);
    }

    let Ok(response) = request.send().await else {
        return Ok((
            CatalogService::load_from_db(db)?,
            CatalogRefreshOutcome::Fallback,
        ));
    };

    let response_etag = response
        .headers()
        .get(ETAG)
        .and_then(|val| val.to_str().ok())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToOwned::to_owned);

    match response.status() {
        StatusCode::NOT_MODIFIED => {
            if cached.is_some()
                && db.touch_catalog_cache(
                    MODELS_DEV_CACHE_SOURCE,
                    response_etag.as_deref(),
                    now_ms,
                )?
            {
                let service = CatalogService::load_from_db(db)?;
                return Ok((service, CatalogRefreshOutcome::NotModified));
            }
            Ok((
                CatalogService::load_from_db(db)?,
                CatalogRefreshOutcome::Fallback,
            ))
        }
        StatusCode::OK => {
            let Ok(body) = response.text().await else {
                return Ok((
                    CatalogService::load_from_db(db)?,
                    CatalogRefreshOutcome::Fallback,
                ));
            };
            let mut service = CatalogService::load_from_db(db)?;
            if service
                .update_from_models_dev_json(db, &body, response_etag.as_deref(), now_ms)
                .is_ok()
            {
                Ok((service, CatalogRefreshOutcome::Updated))
            } else {
                Ok((service, CatalogRefreshOutcome::Fallback))
            }
        }
        _ => Ok((
            CatalogService::load_from_db(db)?,
            CatalogRefreshOutcome::Fallback,
        )),
    }
}

pub fn parse_models_dev_json(raw: &str) -> Result<Vec<CatalogModel>, ProviderError> {
    let root: Value = serde_json::from_str(raw)
        .map_err(|err| ProviderError::Catalog(format!("invalid catalog JSON: {err}")))?;
    let root_obj = root
        .as_object()
        .ok_or_else(|| ProviderError::Catalog("catalog JSON root must be an object".to_string()))?;

    let mut entries = Vec::new();
    for provider_id in BUILTIN_PROVIDER_IDS {
        let Some(models_obj) = root_obj
            .get(provider_id)
            .and_then(Value::as_object)
            .and_then(|provider| provider.get("models"))
            .and_then(Value::as_object)
        else {
            continue;
        };

        let mut provider_entries = Vec::new();
        for model_value in models_obj.values() {
            if let Some(model) = parse_models_dev_entry(provider_id, model_value) {
                provider_entries.push(model);
            }
        }
        provider_entries.sort_by(|a, b| a.model_id.cmp(&b.model_id));
        entries.extend(provider_entries);
    }

    if entries.is_empty() {
        return Err(ProviderError::Catalog(
            "catalog JSON contained no usable tool-capable models".to_string(),
        ));
    }

    Ok(entries)
}

fn parse_models_dev_entry(provider_id: &str, raw: &Value) -> Option<CatalogModel> {
    let obj = raw.as_object()?;
    let model_id = non_empty_str(obj.get("id"))?;
    let display_name = non_empty_str(obj.get("name"))?;

    if obj.get("tool_call").and_then(Value::as_bool) != Some(true) {
        return None;
    }

    let limit = obj.get("limit")?.as_object()?;
    let context_window = positive_u32(limit.get("context"))?;
    let max_output_tokens = positive_u32(limit.get("output"))?;

    let supports_vision = obj
        .get("modalities")
        .and_then(Value::as_object)
        .and_then(|m| m.get("input"))
        .and_then(Value::as_array)
        .is_some_and(|inputs| inputs.iter().any(|item| item.as_str() == Some("image")));

    let reasoning = parse_reasoning_support(
        obj.get("reasoning_options"),
        obj.get("reasoning")
            .and_then(Value::as_bool)
            .unwrap_or(false),
    );
    let pricing = obj.get("cost").and_then(parse_pricing);

    Some(CatalogModel {
        provider_id: provider_id.to_string(),
        model_id: model_id.to_string(),
        display_name: display_name.to_string(),
        credential_kind: CredentialKind::ApiKey,
        context_window,
        max_output_tokens,
        supports_tool_calling: true,
        supports_vision,
        reasoning,
        pricing,
        context_tiers: Vec::new(),
        speed_tiers: Vec::new(),
        model_tier: crate::capabilities::ModelTier::default(),
    })
}

fn non_empty_str(value: Option<&Value>) -> Option<&str> {
    value.and_then(Value::as_str).filter(|s| !s.is_empty())
}

fn positive_u32(value: Option<&Value>) -> Option<u32> {
    let n = value?.as_f64()?;
    if !n.is_finite() || n <= 0.0 || n > f64::from(u32::MAX) {
        return None;
    }
    Some(n as u32)
}

fn non_negative_f64(value: Option<&Value>) -> Option<f64> {
    let n = value?.as_f64()?;
    if !n.is_finite() || n < 0.0 {
        return None;
    }
    Some(n)
}

fn parse_pricing(raw: &Value) -> Option<ModelPricing> {
    let obj = raw.as_object()?;
    let input_per_million_usd = non_negative_f64(obj.get("input"))?;
    let output_per_million_usd = non_negative_f64(obj.get("output"))?;
    Some(ModelPricing {
        input_per_million_usd,
        output_per_million_usd,
        cache_read_per_million_usd: non_negative_f64(obj.get("cache_read")),
        cache_write_per_million_usd: non_negative_f64(obj.get("cache_write")),
    })
}

fn parse_reasoning_effort_token(raw: &str) -> Option<ReasoningEffort> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "off" | "none" => Some(ReasoningEffort::Off),
        "low" => Some(ReasoningEffort::Low),
        "medium" => Some(ReasoningEffort::Medium),
        "high" => Some(ReasoningEffort::High),
        "max" | "xhigh" => Some(ReasoningEffort::Max),
        _ => None,
    }
}

fn parse_reasoning_support(
    reasoning_options: Option<&Value>,
    reasoning_flag: bool,
) -> ReasoningSupport {
    let mut has_toggle = false;
    let mut has_budget_tokens = false;

    if let Some(options) = reasoning_options.and_then(Value::as_array) {
        for option in options {
            let Some(obj) = option.as_object() else {
                continue;
            };
            match obj.get("type").and_then(Value::as_str) {
                Some("effort") => {
                    if let Some(raw_values) = obj.get("values").and_then(Value::as_array) {
                        let parsed: BTreeSet<ReasoningEffort> = raw_values
                            .iter()
                            .filter_map(Value::as_str)
                            .filter_map(parse_reasoning_effort_token)
                            .collect();
                        if !parsed.is_empty() {
                            return ReasoningSupport::Effort {
                                values: parsed.into_iter().collect(),
                            };
                        }
                    }
                }
                Some("budget_tokens") => has_budget_tokens = true,
                Some("toggle") => has_toggle = true,
                _ => {}
            }
        }
    }

    if has_budget_tokens {
        return ReasoningSupport::Effort {
            values: vec![
                ReasoningEffort::Off,
                ReasoningEffort::Low,
                ReasoningEffort::Medium,
                ReasoningEffort::High,
                ReasoningEffort::Max,
            ],
        };
    }

    if has_toggle || reasoning_flag {
        ReasoningSupport::Toggle
    } else {
        ReasoningSupport::None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bundled_snapshot_parses_with_models_across_all_seven_builtin_providers() {
        let catalog = CatalogService::from_bundled().unwrap();
        assert_eq!(catalog.source(), CatalogSource::BundledFallback);
        assert!(catalog.is_stale(1_000, DEFAULT_CATALOG_TTL_MS));

        for provider_id in BUILTIN_PROVIDER_IDS {
            assert!(
                catalog
                    .models_iter()
                    .any(|m| m.provider_id == provider_id && m.supports_tool_calling),
                "expected bundled snapshot to contain at least one tool-capable model for '{provider_id}'"
            );
        }
    }

    #[test]
    fn parse_models_dev_json_filters_non_tool_models_and_maps_fields_precisely() {
        let raw = r#"{
            "anthropic": {
                "models": {
                    "claude-tool": {
                        "id": "claude-sonnet-4-5",
                        "name": "Claude Sonnet 4.5",
                        "tool_call": true,
                        "reasoning": true,
                        "reasoning_options": [
                            { "type": "effort", "values": ["high", "low", "xhigh", "none"] }
                        ],
                        "modalities": { "input": ["text", "image"] },
                        "limit": { "context": 200000, "output": 64000 },
                        "cost": { "input": 3.0, "output": 15.0, "cache_read": 0.3, "cache_write": 3.75 }
                    },
                    "claude-no-tools": {
                        "id": "claude-chat-only",
                        "name": "Chat Only",
                        "tool_call": false,
                        "limit": { "context": 200000, "output": 8192 }
                    }
                }
            },
            "openai": {
                "models": {
                    "missing-tool-call": {
                        "id": "gpt-missing-flag",
                        "name": "Missing Flag",
                        "limit": { "context": 128000, "output": 4096 }
                    },
                    "gpt-toggle": {
                        "id": "o3-mini",
                        "name": "o3 mini",
                        "tool_call": true,
                        "reasoning": true,
                        "limit": { "context": 200000, "output": 100000 }
                    }
                }
            },
            "ignored_vendor": {
                "models": {
                    "x": {
                        "id": "ignored",
                        "name": "Ignored",
                        "tool_call": true,
                        "limit": { "context": 32000, "output": 4096 }
                    }
                }
            }
        }"#;

        let models = parse_models_dev_json(raw).unwrap();
        assert_eq!(models.len(), 2);

        let claude = &models[0];
        assert_eq!(claude.provider_id, "anthropic");
        assert_eq!(claude.model_id, "claude-sonnet-4-5");
        assert!(claude.supports_vision);
        assert_eq!(
            claude.reasoning,
            ReasoningSupport::Effort {
                values: vec![
                    ReasoningEffort::Off,
                    ReasoningEffort::Low,
                    ReasoningEffort::High,
                    ReasoningEffort::Max,
                ]
            }
        );
        let pricing = claude.pricing.as_ref().unwrap();
        assert_eq!(pricing.input_per_million_usd, 3.0);
        assert_eq!(pricing.output_per_million_usd, 15.0);
        assert_eq!(pricing.cache_read_per_million_usd, Some(0.3));
        assert_eq!(pricing.cache_write_per_million_usd, Some(3.75));

        let o3 = &models[1];
        assert_eq!(o3.provider_id, "openai");
        assert_eq!(o3.model_id, "o3-mini");
        assert!(!o3.supports_vision);
        assert_eq!(o3.reasoning, ReasoningSupport::Toggle);
        assert!(o3.pricing.is_none());
    }

    #[test]
    fn parse_models_dev_json_rejects_invalid_or_empty_payloads() {
        assert!(matches!(
            parse_models_dev_json("not json"),
            Err(ProviderError::Catalog(_))
        ));
        assert!(matches!(
            parse_models_dev_json("[]"),
            Err(ProviderError::Catalog(_))
        ));
        assert!(matches!(
            parse_models_dev_json(
                r#"{"openai": {"models": {"a": {"id": "a", "name": "A", "tool_call": false, "limit": {"context": 1000, "output": 100}}}}}"#
            ),
            Err(ProviderError::Catalog(_))
        ));
    }

    #[test]
    fn catalog_service_persists_to_sqlite_checks_ttl_and_applies_overlays() {
        let db = Database::open_in_memory().unwrap();

        let mut service = CatalogService::load_from_db(&db).unwrap();
        assert_eq!(service.source(), CatalogSource::BundledFallback);

        let fresh_json = r#"{
            "openai": {
                "models": {
                    "gpt-5-pro": {
                        "id": "gpt-5-pro",
                        "name": "GPT-5 Pro",
                        "tool_call": true,
                        "limit": { "context": 400000, "output": 128000 },
                        "cost": { "input": 2.0, "output": 12.0 }
                    }
                }
            }
        }"#;
        service
            .update_from_models_dev_json(&db, fresh_json, Some("W/\"etag-1\""), 10_000)
            .unwrap();
        assert_eq!(service.source(), CatalogSource::LiveRefresh);
        assert_eq!(service.etag(), Some("W/\"etag-1\""));
        assert!(!service.is_stale(10_000 + DEFAULT_CATALOG_TTL_MS - 1, DEFAULT_CATALOG_TTL_MS));
        assert!(service.is_stale(10_000 + DEFAULT_CATALOG_TTL_MS, DEFAULT_CATALOG_TTL_MS));

        let mut reloaded = CatalogService::load_from_db(&db).unwrap();
        assert_eq!(reloaded.source(), CatalogSource::SqliteCache);
        assert_eq!(reloaded.fetched_at_ms(), Some(10_000));
        assert!(reloaded
            .find_model("openai", "gpt-5-pro", CredentialKind::ApiKey)
            .is_some());

        reloaded.apply_subscription_overlay(
            "xai",
            vec![CatalogModel {
                provider_id: "ignored".to_string(),
                model_id: "grok-4".to_string(),
                display_name: "Grok 4".to_string(),
                credential_kind: CredentialKind::ApiKey,
                context_window: 256_000,
                max_output_tokens: 32_768,
                supports_tool_calling: true,
                supports_vision: true,
                reasoning: ReasoningSupport::Toggle,
                pricing: None,
                context_tiers: Vec::new(),
                speed_tiers: Vec::new(),
                model_tier: crate::capabilities::ModelTier::default(),
            }],
        );
        let grok_sub = reloaded
            .find_model("xai", "grok-4", CredentialKind::Subscription)
            .unwrap();
        assert_eq!(grok_sub.provider_id, "xai");
        assert_eq!(grok_sub.credential_kind, CredentialKind::Subscription);

        reloaded.apply_subscription_overlay(
            "xai",
            vec![CatalogModel {
                provider_id: "xai".to_string(),
                model_id: "grok-4-fast".to_string(),
                display_name: "Grok 4 Fast".to_string(),
                credential_kind: CredentialKind::Subscription,
                context_window: 256_000,
                max_output_tokens: 32_768,
                supports_tool_calling: true,
                supports_vision: false,
                reasoning: ReasoningSupport::None,
                pricing: None,
                context_tiers: Vec::new(),
                speed_tiers: Vec::new(),
                model_tier: crate::capabilities::ModelTier::default(),
            }],
        );
        assert!(reloaded
            .find_model("xai", "grok-4", CredentialKind::Subscription)
            .is_none());
        assert!(reloaded
            .find_model("xai", "grok-4-fast", CredentialKind::Subscription)
            .is_some());

        reloaded.apply_local_models(vec![CatalogModel {
            provider_id: "local-ollama".to_string(),
            model_id: "qwen2.5-coder:32b".to_string(),
            display_name: "Qwen 2.5 Coder 32B".to_string(),
            credential_kind: CredentialKind::ApiKey,
            context_window: 32_768,
            max_output_tokens: 8_192,
            supports_tool_calling: true,
            supports_vision: false,
            reasoning: ReasoningSupport::None,
            pricing: None,
            context_tiers: Vec::new(),
            speed_tiers: Vec::new(),
            model_tier: crate::capabilities::ModelTier::default(),
        }]);
        let local = reloaded
            .find_model("local-ollama", "qwen2.5-coder:32b", CredentialKind::Local)
            .unwrap();
        assert_eq!(local.credential_kind, CredentialKind::Local);

        // Corrupt SQLite cache falls back cleanly to bundled snapshot.
        db.put_catalog_cache(MODELS_DEV_CACHE_SOURCE, None, "{bad json", 20_000)
            .unwrap();
        let fallback = CatalogService::load_from_db(&db).unwrap();
        assert_eq!(fallback.source(), CatalogSource::BundledFallback);
    }
}
