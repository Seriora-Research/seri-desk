use std::collections::{HashMap, HashSet};
use std::time::{Duration, Instant};

use futures_util::future::join_all;
use futures_util::stream::{self, StreamExt};
use reqwest::{Client, RequestBuilder};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use seri_storage::models::{LocalEndpointRecord, LocalModelOverrideRecord, LocalPreset};
use seri_storage::secrets::{SecretKey, SecretStore};
use seri_storage::Database;

use crate::adapters::join_endpoint;
use crate::catalog::CatalogService;
use crate::error::ProviderError;
use crate::registry::ProviderRegistry;
use crate::routing::CredentialSnapshot;
use crate::types::{
    CatalogModel, CredentialKind, ProviderCapabilities, ProviderKind, ReasoningSupport,
    ReasoningWireFormat,
};

const USER_AGENT: &str = concat!("seri-desk/", env!("CARGO_PKG_VERSION"));

pub const DEFAULT_LOCAL_PROBE_TIMEOUT: Duration = Duration::from_millis(1_500);
pub const OLLAMA_SHOW_CONCURRENCY: usize = 4;
pub const DEFAULT_LOCAL_CONTEXT_WINDOW: u32 = 32_768;
pub const DEFAULT_LOCAL_MAX_OUTPUT_TOKENS: u32 = 8_192;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct PresetTemplate {
    pub preset: LocalPreset,
    pub default_name: &'static str,
    pub default_base_url: &'static str,
}

pub const LOCAL_PRESET_TEMPLATES: [PresetTemplate; 4] = [
    PresetTemplate {
        preset: LocalPreset::Ollama,
        default_name: "Ollama",
        default_base_url: "http://127.0.0.1:11434",
    },
    PresetTemplate {
        preset: LocalPreset::LmStudio,
        default_name: "LM Studio",
        default_base_url: "http://127.0.0.1:1234/v1",
    },
    PresetTemplate {
        preset: LocalPreset::LlamaCpp,
        default_name: "llama.cpp",
        default_base_url: "http://127.0.0.1:8080/v1",
    },
    PresetTemplate {
        preset: LocalPreset::Custom,
        default_name: "Custom Local",
        default_base_url: "http://127.0.0.1:8000/v1",
    },
];

pub const fn local_preset_templates() -> &'static [PresetTemplate] {
    &LOCAL_PRESET_TEMPLATES
}

pub const fn preset_template(preset: LocalPreset) -> PresetTemplate {
    match preset {
        LocalPreset::Ollama => LOCAL_PRESET_TEMPLATES[0],
        LocalPreset::LmStudio => LOCAL_PRESET_TEMPLATES[1],
        LocalPreset::LlamaCpp => LOCAL_PRESET_TEMPLATES[2],
        LocalPreset::Custom => LOCAL_PRESET_TEMPLATES[3],
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "lowercase")]
pub enum LocalHealthStatus {
    Online,
    Offline,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct LocalEndpointDiscovery {
    pub endpoint: LocalEndpointRecord,
    pub status: LocalHealthStatus,
    pub latency_ms: Option<u32>,
    pub error: Option<String>,
    pub models: Vec<CatalogModel>,
    pub overrides: Vec<LocalModelOverrideRecord>,
}

pub fn strip_v1_suffix(base_url: &str) -> String {
    let trimmed = base_url.trim().trim_end_matches('/');
    if trimmed.len() >= 3 && trimmed[trimmed.len() - 3..].eq_ignore_ascii_case("/v1") {
        trimmed[..trimmed.len() - 3]
            .trim_end_matches('/')
            .to_string()
    } else {
        trimmed.to_string()
    }
}

pub fn ollama_api_root(base_url: &str) -> String {
    strip_v1_suffix(base_url)
}

pub fn inference_base_url(preset: LocalPreset, base_url: &str) -> String {
    match preset {
        LocalPreset::Ollama => format!("{}/v1", ollama_api_root(base_url)),
        LocalPreset::LmStudio | LocalPreset::LlamaCpp | LocalPreset::Custom => {
            base_url.trim().trim_end_matches('/').to_string()
        }
    }
}

pub fn parse_reasoning_wire_format(raw: &str) -> Option<ReasoningWireFormat> {
    let normalized: String = raw
        .chars()
        .filter(char::is_ascii_alphanumeric)
        .map(|ch| ch.to_ascii_lowercase())
        .collect();

    match normalized.as_str() {
        "none" => Some(ReasoningWireFormat::None),
        "anthropicthinking" => Some(ReasoningWireFormat::AnthropicThinking),
        "googlethinkingconfig" => Some(ReasoningWireFormat::GoogleThinkingConfig),
        "openaireasoningeffort" => Some(ReasoningWireFormat::OpenAiReasoningEffort),
        "openrouterreasoning" => Some(ReasoningWireFormat::OpenRouterReasoning),
        "vercelgateway" => Some(ReasoningWireFormat::VercelGateway),
        _ => None,
    }
}

pub fn apply_local_model_override(
    model: &mut CatalogModel,
    override_rec: &LocalModelOverrideRecord,
) {
    if let Some(context_window) = override_rec.context_window.filter(|&v| v > 0) {
        model.context_window = context_window;
        if override_rec.max_output_tokens.is_none() && model.max_output_tokens > context_window {
            model.max_output_tokens = context_window;
        }
    }
    if let Some(max_output_tokens) = override_rec.max_output_tokens.filter(|&v| v > 0) {
        model.max_output_tokens = max_output_tokens;
    }
    if let Some(supports_tool_calling) = override_rec.supports_tool_calling {
        model.supports_tool_calling = supports_tool_calling;
    }
    if let Some(supports_vision) = override_rec.supports_vision {
        model.supports_vision = supports_vision;
    }
    if let Some(raw_wire) = override_rec.reasoning_wire_format.as_deref() {
        if let Some(wire) = parse_reasoning_wire_format(raw_wire) {
            match wire {
                ReasoningWireFormat::None => {
                    model.reasoning = ReasoningSupport::None;
                }
                _ if model.reasoning == ReasoningSupport::None => {
                    model.reasoning = ReasoningSupport::Toggle;
                }
                _ => {}
            }
        }
    }
}

pub fn capabilities_for_local_model(
    mut base: ProviderCapabilities,
    model: &CatalogModel,
    override_rec: Option<&LocalModelOverrideRecord>,
) -> ProviderCapabilities {
    base.supports_tool_calling = model.supports_tool_calling;
    base.supports_vision = model.supports_vision;

    if let Some(wire) = override_rec
        .and_then(|ov| ov.reasoning_wire_format.as_deref())
        .and_then(parse_reasoning_wire_format)
    {
        base.reasoning_wire_format = wire;
    } else if model.reasoning != ReasoningSupport::None
        && base.reasoning_wire_format == ReasoningWireFormat::None
    {
        base.reasoning_wire_format = ReasoningWireFormat::OpenAiReasoningEffort;
    }

    base
}

pub fn sync_local_endpoints_into_registry(
    registry: &mut ProviderRegistry,
    endpoints: &[LocalEndpointRecord],
) -> Result<(), ProviderError> {
    let enabled_ids: HashSet<&str> = endpoints
        .iter()
        .filter(|ep| ep.enabled)
        .map(|ep| ep.id.as_str())
        .collect();

    let stale_ids: Vec<String> = registry
        .list()
        .iter()
        .filter(|desc| {
            desc.kind == ProviderKind::LocalRuntime && !enabled_ids.contains(desc.id.as_str())
        })
        .map(|desc| desc.id.clone())
        .collect();

    for stale_id in stale_ids {
        registry.unregister_local_endpoint(&stale_id);
    }

    for endpoint in endpoints.iter().filter(|ep| ep.enabled) {
        let chat_base_url = inference_base_url(endpoint.preset, &endpoint.base_url);
        registry.register_local_endpoint(&endpoint.id, &endpoint.name, chat_base_url, None)?;
    }

    Ok(())
}

pub fn apply_discoveries_to_catalog(
    catalog: &mut CatalogService,
    discoveries: &[LocalEndpointDiscovery],
) {
    let models = discoveries
        .iter()
        .filter(|d| d.endpoint.enabled && d.status == LocalHealthStatus::Online)
        .flat_map(|d| d.models.iter().cloned())
        .collect();
    catalog.apply_local_models(models);
}

pub fn add_online_local_endpoints_to_snapshot(
    mut snapshot: CredentialSnapshot,
    discoveries: &[LocalEndpointDiscovery],
) -> CredentialSnapshot {
    for discovery in discoveries {
        if discovery.endpoint.enabled && discovery.status == LocalHealthStatus::Online {
            snapshot = snapshot.with_local_endpoint(discovery.endpoint.id.clone());
        }
    }
    snapshot
}

#[derive(Debug, Clone)]
pub struct LocalRuntimeService {
    http: Client,
    probe_timeout: Duration,
}

impl LocalRuntimeService {
    pub fn new() -> Result<Self, ProviderError> {
        Self::with_timeout(DEFAULT_LOCAL_PROBE_TIMEOUT)
    }

    pub fn with_timeout(probe_timeout: Duration) -> Result<Self, ProviderError> {
        let http = Client::builder()
            .user_agent(USER_AGENT)
            .tcp_nodelay(true)
            .connect_timeout(probe_timeout)
            .timeout(probe_timeout)
            .build()
            .map_err(|err| {
                ProviderError::Http(format!("failed to build local HTTP client: {err}"))
            })?;
        Ok(Self {
            http,
            probe_timeout,
        })
    }

    pub fn with_http_client(http: Client, probe_timeout: Duration) -> Self {
        Self {
            http,
            probe_timeout,
        }
    }

    pub fn probe_timeout(&self) -> Duration {
        self.probe_timeout
    }

    pub async fn discover_endpoint(
        &self,
        endpoint: &LocalEndpointRecord,
        overrides: &[LocalModelOverrideRecord],
        secrets: Option<&dyn SecretStore>,
    ) -> LocalEndpointDiscovery {
        let started = Instant::now();
        let api_key = load_optional_api_key(&endpoint.id, secrets);
        let override_map: HashMap<&str, &LocalModelOverrideRecord> = overrides
            .iter()
            .map(|ov| (ov.model_id.as_str(), ov))
            .collect();

        let result = match endpoint.preset {
            LocalPreset::Ollama => {
                self.discover_ollama(endpoint, api_key.as_deref(), &override_map)
                    .await
            }
            LocalPreset::LmStudio | LocalPreset::Custom => {
                self.discover_openai_compat(endpoint, api_key.as_deref(), &override_map)
                    .await
            }
            LocalPreset::LlamaCpp => {
                self.discover_llama_cpp(endpoint, api_key.as_deref(), &override_map)
                    .await
            }
        };

        let latency_ms = u32::try_from(started.elapsed().as_millis()).unwrap_or(u32::MAX);

        match result {
            Ok(mut models) => {
                models.sort_by(|a, b| a.model_id.cmp(&b.model_id));
                LocalEndpointDiscovery {
                    endpoint: endpoint.clone(),
                    status: LocalHealthStatus::Online,
                    latency_ms: Some(latency_ms),
                    error: None,
                    models,
                    overrides: overrides.to_vec(),
                }
            }
            Err(err) => LocalEndpointDiscovery {
                endpoint: endpoint.clone(),
                status: LocalHealthStatus::Offline,
                latency_ms: Some(latency_ms),
                error: Some(err),
                models: Vec::new(),
                overrides: overrides.to_vec(),
            },
        }
    }

    pub async fn discover_all(
        &self,
        db: &Database,
        secrets: Option<&dyn SecretStore>,
    ) -> Result<Vec<LocalEndpointDiscovery>, ProviderError> {
        let endpoints = db.list_local_endpoints()?;
        let mut items = Vec::with_capacity(endpoints.len());
        for endpoint in endpoints {
            let overrides = db.list_local_model_overrides(&endpoint.id)?;
            items.push((endpoint, overrides));
        }

        let futures = items.into_iter().map(|(endpoint, overrides)| async move {
            if !endpoint.enabled {
                return LocalEndpointDiscovery {
                    endpoint,
                    status: LocalHealthStatus::Offline,
                    latency_ms: None,
                    error: Some("endpoint is disabled".to_string()),
                    models: Vec::new(),
                    overrides,
                };
            }
            self.discover_endpoint(&endpoint, &overrides, secrets).await
        });

        Ok(join_all(futures).await)
    }

    async fn discover_ollama(
        &self,
        endpoint: &LocalEndpointRecord,
        api_key: Option<&str>,
        override_map: &HashMap<&str, &LocalModelOverrideRecord>,
    ) -> Result<Vec<CatalogModel>, String> {
        let root = ollama_api_root(&endpoint.base_url);
        let tags_url = join_endpoint(&root, "api/tags");
        let tags_json = self.get_json(&tags_url, api_key).await?;
        let model_names = parse_ollama_tags(&tags_json)?;

        let show_url = join_endpoint(&root, "api/show");
        let probed: Vec<(String, OllamaModelMetadata)> = stream::iter(model_names)
            .map(|model_id| {
                let show_url = show_url.clone();
                async move {
                    let meta = self
                        .fetch_ollama_show_metadata(&show_url, &model_id, api_key)
                        .await
                        .unwrap_or_default();
                    (model_id, meta)
                }
            })
            .buffer_unordered(OLLAMA_SHOW_CONCURRENCY)
            .collect()
            .await;

        let mut models = Vec::with_capacity(probed.len());
        for (model_id, meta) in probed {
            let context_window = meta.context_window.unwrap_or(DEFAULT_LOCAL_CONTEXT_WINDOW);
            let max_output_tokens = DEFAULT_LOCAL_MAX_OUTPUT_TOKENS.min(context_window);
            let reasoning = if meta.supports_thinking == Some(true) {
                ReasoningSupport::Toggle
            } else {
                ReasoningSupport::None
            };

            let mut model = CatalogModel {
                provider_id: endpoint.id.clone(),
                model_id: model_id.clone(),
                display_name: model_id.clone(),
                credential_kind: CredentialKind::Local,
                context_window,
                max_output_tokens,
                supports_tool_calling: meta.supports_tool_calling.unwrap_or(true),
                supports_vision: meta.supports_vision.unwrap_or(false),
                reasoning,
                pricing: None,
                context_tiers: Vec::new(),
                speed_tiers: Vec::new(),
                model_tier: crate::capabilities::ModelTier::default(),
            };

            if let Some(override_rec) = override_map.get(model_id.as_str()) {
                apply_local_model_override(&mut model, override_rec);
            }
            models.push(model);
        }

        Ok(models)
    }

    async fn fetch_ollama_show_metadata(
        &self,
        show_url: &str,
        model_id: &str,
        api_key: Option<&str>,
    ) -> Option<OllamaModelMetadata> {
        let builder = apply_optional_bearer(
            self.http
                .post(show_url)
                .timeout(self.probe_timeout)
                .json(&json!({ "name": model_id })),
            api_key,
        );
        let response = builder.send().await.ok()?;
        if !response.status().is_success() {
            return None;
        }
        let body: Value = response.json().await.ok()?;
        Some(parse_ollama_show_metadata(&body))
    }

    async fn discover_openai_compat(
        &self,
        endpoint: &LocalEndpointRecord,
        api_key: Option<&str>,
        override_map: &HashMap<&str, &LocalModelOverrideRecord>,
    ) -> Result<Vec<CatalogModel>, String> {
        let models_url = join_endpoint(&endpoint.base_url, "models");
        let payload = self.get_json(&models_url, api_key).await?;
        let listed = parse_openai_models_list(&payload)?;

        Ok(build_openai_catalog_models(
            &endpoint.id,
            listed,
            None,
            override_map,
        ))
    }

    async fn discover_llama_cpp(
        &self,
        endpoint: &LocalEndpointRecord,
        api_key: Option<&str>,
        override_map: &HashMap<&str, &LocalModelOverrideRecord>,
    ) -> Result<Vec<CatalogModel>, String> {
        let models_url = join_endpoint(&endpoint.base_url, "models");
        let props_url = join_endpoint(&strip_v1_suffix(&endpoint.base_url), "props");

        let (models_res, props_res) = tokio::join!(
            self.get_json(&models_url, api_key),
            self.get_json(&props_url, api_key),
        );

        let payload = models_res?;
        let listed = parse_openai_models_list(&payload)?;
        let props = props_res.ok().map(|raw| parse_llama_cpp_props(&raw));

        Ok(build_openai_catalog_models(
            &endpoint.id,
            listed,
            props.as_ref(),
            override_map,
        ))
    }

    async fn get_json(&self, url: &str, api_key: Option<&str>) -> Result<Value, String> {
        let builder =
            apply_optional_bearer(self.http.get(url).timeout(self.probe_timeout), api_key);
        let response = builder
            .send()
            .await
            .map_err(|err| format!("request failed: {err}"))?;
        let status = response.status();
        if !status.is_success() {
            return Err(format!("HTTP {}", status.as_u16()));
        }
        response
            .json::<Value>()
            .await
            .map_err(|err| format!("invalid JSON response: {err}"))
    }
}

fn load_optional_api_key(endpoint_id: &str, secrets: Option<&dyn SecretStore>) -> Option<String> {
    let store = secrets?;
    let key = SecretKey::provider_api_key(endpoint_id).ok()?;
    store
        .get(&key)
        .ok()
        .flatten()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
}

fn apply_optional_bearer(builder: RequestBuilder, api_key: Option<&str>) -> RequestBuilder {
    match api_key.map(str::trim).filter(|k| !k.is_empty()) {
        Some(token) => builder.bearer_auth(token),
        None => builder,
    }
}

fn build_openai_catalog_models(
    endpoint_id: &str,
    listed: Vec<OpenAiListedModel>,
    llama_props: Option<&LlamaCppProps>,
    override_map: &HashMap<&str, &LocalModelOverrideRecord>,
) -> Vec<CatalogModel> {
    let mut models = Vec::with_capacity(listed.len());
    for entry in listed {
        let context_window = llama_props
            .and_then(|p| p.n_ctx)
            .or(entry.context_window)
            .unwrap_or(DEFAULT_LOCAL_CONTEXT_WINDOW);
        let max_output_tokens = DEFAULT_LOCAL_MAX_OUTPUT_TOKENS.min(context_window);
        let supports_vision = llama_props.and_then(|p| p.supports_vision).unwrap_or(false);

        let mut model = CatalogModel {
            provider_id: endpoint_id.to_string(),
            model_id: entry.id.clone(),
            display_name: entry.id.clone(),
            credential_kind: CredentialKind::Local,
            context_window,
            max_output_tokens,
            supports_tool_calling: true,
            supports_vision,
            reasoning: ReasoningSupport::None,
            pricing: None,
            context_tiers: Vec::new(),
            speed_tiers: Vec::new(),
            model_tier: crate::capabilities::ModelTier::default(),
        };

        if let Some(override_rec) = override_map.get(entry.id.as_str()) {
            apply_local_model_override(&mut model, override_rec);
        }
        models.push(model);
    }
    models
}

#[derive(Debug, Default, PartialEq, Eq)]
struct OllamaModelMetadata {
    context_window: Option<u32>,
    supports_tool_calling: Option<bool>,
    supports_vision: Option<bool>,
    supports_thinking: Option<bool>,
}

#[derive(Debug, PartialEq, Eq)]
struct OpenAiListedModel {
    id: String,
    context_window: Option<u32>,
}

#[derive(Debug, Default, PartialEq, Eq)]
struct LlamaCppProps {
    n_ctx: Option<u32>,
    supports_vision: Option<bool>,
}

fn parse_ollama_tags(raw: &Value) -> Result<Vec<String>, String> {
    let models = raw
        .get("models")
        .and_then(Value::as_array)
        .ok_or_else(|| "Ollama /api/tags response missing 'models' array".to_string())?;

    let mut seen = HashSet::new();
    let mut names = Vec::new();
    for item in models {
        let name = item
            .get("name")
            .or_else(|| item.get("model"))
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty());
        if let Some(name) = name {
            if seen.insert(name.to_string()) {
                names.push(name.to_string());
            }
        }
    }
    Ok(names)
}

fn parse_ollama_show_metadata(raw: &Value) -> OllamaModelMetadata {
    let mut meta = OllamaModelMetadata::default();

    if let Some(params_str) = raw.get("parameters").and_then(Value::as_str) {
        meta.context_window = parse_ollama_num_ctx(params_str);
    }

    if meta.context_window.is_none() {
        if let Some(model_info) = raw.get("model_info").and_then(Value::as_object) {
            for (key, value) in model_info {
                let is_ctx_key = key == "context_length"
                    || (key.ends_with(".context_length") && !key.contains(".vision."));
                if is_ctx_key {
                    if let Some(ctx) = positive_u32(value) {
                        meta.context_window = Some(ctx);
                        break;
                    }
                }
            }
        }
    }

    if let Some(caps) = raw.get("capabilities").and_then(Value::as_array) {
        let has_cap = |needle: &str| {
            caps.iter()
                .filter_map(Value::as_str)
                .any(|cap| cap.eq_ignore_ascii_case(needle))
        };
        meta.supports_tool_calling = Some(has_cap("tools"));
        meta.supports_vision = Some(has_cap("vision"));
        meta.supports_thinking = Some(has_cap("thinking"));
    } else if raw
        .get("projector_info")
        .and_then(Value::as_object)
        .is_some_and(|map| !map.is_empty())
    {
        meta.supports_vision = Some(true);
    }

    meta
}

fn parse_ollama_num_ctx(parameters: &str) -> Option<u32> {
    for line in parameters.lines() {
        let mut tokens = line.split_whitespace();
        if tokens
            .next()
            .is_some_and(|key| key.eq_ignore_ascii_case("num_ctx"))
        {
            if let Some(val) = tokens.next().and_then(|s| s.parse::<u32>().ok()) {
                if val > 0 {
                    return Some(val);
                }
            }
        }
    }
    None
}

fn parse_openai_models_list(raw: &Value) -> Result<Vec<OpenAiListedModel>, String> {
    let data = raw
        .get("data")
        .and_then(Value::as_array)
        .ok_or_else(|| "OpenAI /models response missing 'data' array".to_string())?;

    let mut seen = HashSet::new();
    let mut models = Vec::new();
    for item in data {
        let Some(id) = item
            .get("id")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
        else {
            continue;
        };
        if !seen.insert(id.to_string()) {
            continue;
        }
        let context_window = item
            .get("loaded_context_length")
            .or_else(|| item.get("context_length"))
            .or_else(|| item.get("max_context_length"))
            .or_else(|| item.get("max_model_len"))
            .or_else(|| item.get("meta").and_then(|m| m.get("n_ctx_train")))
            .and_then(positive_u32);

        models.push(OpenAiListedModel {
            id: id.to_string(),
            context_window,
        });
    }
    Ok(models)
}

fn parse_llama_cpp_props(raw: &Value) -> LlamaCppProps {
    let n_ctx = raw
        .get("default_generation_settings")
        .and_then(|settings| settings.get("n_ctx"))
        .and_then(positive_u32);
    let supports_vision = raw
        .get("modalities")
        .and_then(|modalities| modalities.get("vision"))
        .and_then(Value::as_bool);

    LlamaCppProps {
        n_ctx,
        supports_vision,
    }
}

fn positive_u32(value: &Value) -> Option<u32> {
    if let Some(n) = value.as_u64() {
        if n > 0 {
            return u32::try_from(n).ok();
        }
        return None;
    }
    let n = value.as_f64()?;
    if !n.is_finite() || n <= 0.0 || n > f64::from(u32::MAX) {
        return None;
    }
    Some(n as u32)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::registry::default_local_capabilities;

    #[test]
    fn preset_templates_and_url_normalization_cover_all_presets() {
        assert_eq!(local_preset_templates().len(), 4);
        assert_eq!(
            preset_template(LocalPreset::Ollama).default_base_url,
            "http://127.0.0.1:11434"
        );
        assert_eq!(
            preset_template(LocalPreset::LmStudio).default_base_url,
            "http://127.0.0.1:1234/v1"
        );
        assert_eq!(
            preset_template(LocalPreset::LlamaCpp).default_base_url,
            "http://127.0.0.1:8080/v1"
        );
        assert_eq!(
            preset_template(LocalPreset::Custom).default_base_url,
            "http://127.0.0.1:8000/v1"
        );

        assert_eq!(
            ollama_api_root("http://127.0.0.1:11434/v1/"),
            "http://127.0.0.1:11434"
        );
        assert_eq!(
            ollama_api_root("http://127.0.0.1:11434"),
            "http://127.0.0.1:11434"
        );
        assert_eq!(
            inference_base_url(LocalPreset::Ollama, "http://127.0.0.1:11434"),
            "http://127.0.0.1:11434/v1"
        );
        assert_eq!(
            inference_base_url(LocalPreset::Ollama, "http://127.0.0.1:11434/v1/"),
            "http://127.0.0.1:11434/v1"
        );
        assert_eq!(
            inference_base_url(LocalPreset::LmStudio, "http://127.0.0.1:1234/v1/"),
            "http://127.0.0.1:1234/v1"
        );
    }

    #[test]
    fn parses_ollama_show_metadata_from_model_info_parameters_and_capabilities() {
        let with_model_info = json!({
            "model_info": {
                "qwen2.context_length": 131072,
                "qwen2.vision.context_length": 4096
            },
            "capabilities": ["completion", "tools", "vision", "thinking"]
        });
        let meta = parse_ollama_show_metadata(&with_model_info);
        assert_eq!(meta.context_window, Some(131_072));
        assert_eq!(meta.supports_tool_calling, Some(true));
        assert_eq!(meta.supports_vision, Some(true));
        assert_eq!(meta.supports_thinking, Some(true));

        let with_num_ctx_override = json!({
            "parameters": "temperature 0.2\nnum_ctx                        16384\n",
            "model_info": {
                "llama.context_length": 131072
            },
            "capabilities": ["completion"]
        });
        let meta_override = parse_ollama_show_metadata(&with_num_ctx_override);
        assert_eq!(meta_override.context_window, Some(16_384));
        assert_eq!(meta_override.supports_tool_calling, Some(false));
        assert_eq!(meta_override.supports_vision, Some(false));
        assert_eq!(meta_override.supports_thinking, Some(false));
    }

    #[test]
    fn override_application_and_capabilities_mapping_take_precedence() {
        let mut model = CatalogModel {
            provider_id: "local-ollama-1".to_string(),
            model_id: "qwen2.5-coder:32b".to_string(),
            display_name: "qwen2.5-coder:32b".to_string(),
            credential_kind: CredentialKind::Local,
            context_window: 32_768,
            max_output_tokens: 8_192,
            supports_tool_calling: false,
            supports_vision: false,
            reasoning: ReasoningSupport::None,
            pricing: None,
            context_tiers: Vec::new(),
            speed_tiers: Vec::new(),
            model_tier: crate::capabilities::ModelTier::default(),
        };

        let ov = LocalModelOverrideRecord {
            endpoint_id: "local-ollama-1".to_string(),
            model_id: "qwen2.5-coder:32b".to_string(),
            context_window: Some(65_536),
            max_output_tokens: Some(16_384),
            supports_tool_calling: Some(true),
            supports_vision: Some(true),
            reasoning_wire_format: Some("openai-reasoning-effort".to_string()),
            updated_at_ms: 1_000,
        };

        apply_local_model_override(&mut model, &ov);
        assert_eq!(model.context_window, 65_536);
        assert_eq!(model.max_output_tokens, 16_384);
        assert!(model.supports_tool_calling);
        assert!(model.supports_vision);
        assert_eq!(model.reasoning, ReasoningSupport::Toggle);

        let caps = capabilities_for_local_model(default_local_capabilities(), &model, Some(&ov));
        assert!(caps.supports_tool_calling);
        assert!(caps.supports_vision);
        assert_eq!(
            caps.reasoning_wire_format,
            ReasoningWireFormat::OpenAiReasoningEffort
        );
    }

    #[test]
    fn sync_local_endpoints_into_registry_normalizes_urls_and_prunes_disabled_endpoints() {
        let mut registry = ProviderRegistry::with_builtins();
        let ollama = LocalEndpointRecord {
            id: "local-ollama-a".to_string(),
            name: "Ollama".to_string(),
            preset: LocalPreset::Ollama,
            base_url: "http://127.0.0.1:11434".to_string(),
            enabled: true,
            created_at_ms: 1,
            updated_at_ms: 1,
        };
        let disabled = LocalEndpointRecord {
            id: "local-lm-studio-b".to_string(),
            name: "LM Studio".to_string(),
            preset: LocalPreset::LmStudio,
            base_url: "http://127.0.0.1:1234/v1".to_string(),
            enabled: false,
            created_at_ms: 2,
            updated_at_ms: 2,
        };

        sync_local_endpoints_into_registry(&mut registry, &[ollama.clone(), disabled]).unwrap();
        assert_eq!(
            registry
                .base_url_for("local-ollama-a", CredentialKind::Local)
                .unwrap(),
            "http://127.0.0.1:11434/v1"
        );
        assert!(registry.get("local-lm-studio-b").is_none());

        sync_local_endpoints_into_registry(&mut registry, &[]).unwrap();
        assert!(registry.get("local-ollama-a").is_none());
        assert_eq!(registry.list().len(), 7);
    }
}
