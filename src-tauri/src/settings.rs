use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use seri_core::{is_valid_agent_name, RoleRouteOverride, RoleRouteTable};
use seri_providers::ReasoningEffort;
use seri_storage::secrets::SecretKey;
use seri_tools::{WebSearchConfig, WebSearchProvider};
use url::Url;

use crate::state::AppState;

pub const WEB_SEARCH_CONFIG_SETTING_KEY: &str = "tools.web_search";
pub const WEB_SEARCH_TAVILY_SECRET_ID: &str = "web_search_tavily";
pub const WEB_SEARCH_BRAVE_SECRET_ID: &str = "web_search_brave";
pub const SUBAGENT_ROLE_ROUTES_SETTING_KEY: &str = "subagents.role_routes";

const MAX_MODEL_SPEC_LEN: usize = 256;

const PROVIDER_DUCKDUCKGO: &str = "duckduckgo";
const PROVIDER_TAVILY: &str = "tavily";
const PROVIDER_BRAVE: &str = "brave";
const PROVIDER_SEARXNG: &str = "searxng";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct WebSearchConfigView {
    pub provider: String,
    pub searxng_url: Option<String>,
    pub has_tavily_key: bool,
    pub has_brave_key: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct SaveWebSearchConfigInput {
    pub provider: String,
    pub searxng_url: Option<String>,
    pub api_key: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct StoredWebSearchSettings {
    provider: String,
    searxng_url: Option<String>,
}

impl Default for StoredWebSearchSettings {
    fn default() -> Self {
        Self {
            provider: PROVIDER_DUCKDUCKGO.to_string(),
            searxng_url: None,
        }
    }
}

fn normalize_provider_name(raw: &str) -> Result<String, String> {
    let normalized = raw.trim().to_ascii_lowercase();
    match normalized.as_str() {
        PROVIDER_DUCKDUCKGO | PROVIDER_TAVILY | PROVIDER_BRAVE | PROVIDER_SEARXNG => Ok(normalized),
        other => Err(format!(
            "Unsupported web search provider '{other}'. Expected duckduckgo, tavily, brave, or searxng."
        )),
    }
}

fn validate_searxng_url(raw: &str) -> Result<String, String> {
    let trimmed = raw.trim();
    let parsed = Url::parse(trimmed).map_err(|err| format!("Invalid SearXNG URL: {err}"))?;
    if !matches!(parsed.scheme(), "http" | "https") || parsed.host_str().is_none() {
        return Err("SearXNG URL must be an http(s) URL with a host.".to_string());
    }
    Ok(trimmed.trim_end_matches('/').to_string())
}

fn secret_id_for_provider(provider: &str) -> Option<&'static str> {
    match provider {
        PROVIDER_TAVILY => Some(WEB_SEARCH_TAVILY_SECRET_ID),
        PROVIDER_BRAVE => Some(WEB_SEARCH_BRAVE_SECRET_ID),
        _ => None,
    }
}

fn load_tool_secret(state: &AppState, secret_id: &str) -> Result<Option<String>, String> {
    let key = SecretKey::tool_api_key(secret_id).map_err(|err| err.to_string())?;
    Ok(state
        .secrets
        .get(&key)
        .map_err(|err| err.to_string())?
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty()))
}

fn load_stored_web_search_settings(state: &AppState) -> Result<StoredWebSearchSettings, String> {
    let Some(value) = state
        .db
        .get_setting(WEB_SEARCH_CONFIG_SETTING_KEY)
        .map_err(|err| err.to_string())?
    else {
        return Ok(StoredWebSearchSettings::default());
    };
    let mut parsed: StoredWebSearchSettings = serde_json::from_value(value).unwrap_or_default();
    if normalize_provider_name(&parsed.provider).is_err() {
        parsed.provider = PROVIDER_DUCKDUCKGO.to_string();
    }
    Ok(parsed)
}

pub fn get_web_search_config_impl(state: &AppState) -> Result<WebSearchConfigView, String> {
    let stored = load_stored_web_search_settings(state)?;
    let has_tavily_key = load_tool_secret(state, WEB_SEARCH_TAVILY_SECRET_ID)?.is_some();
    let has_brave_key = load_tool_secret(state, WEB_SEARCH_BRAVE_SECRET_ID)?.is_some();

    Ok(WebSearchConfigView {
        provider: stored.provider,
        searxng_url: stored.searxng_url,
        has_tavily_key,
        has_brave_key,
    })
}

pub fn save_web_search_config_impl(
    state: &AppState,
    input: SaveWebSearchConfigInput,
) -> Result<WebSearchConfigView, String> {
    let provider = normalize_provider_name(&input.provider)?;
    let existing = load_stored_web_search_settings(state)?;

    let searxng_url = match input.searxng_url {
        Some(raw) => {
            if raw.trim().is_empty() {
                None
            } else {
                Some(validate_searxng_url(&raw)?)
            }
        }
        None => existing.searxng_url,
    };

    if provider == PROVIDER_SEARXNG && searxng_url.is_none() {
        return Err("SearXNG URL is required when SearXNG is selected.".to_string());
    }

    if let (Some(secret_id), Some(raw_key)) = (secret_id_for_provider(&provider), input.api_key) {
        let key = SecretKey::tool_api_key(secret_id).map_err(|err| err.to_string())?;
        let trimmed = raw_key.trim();
        if trimmed.is_empty() {
            state.secrets.delete(&key).map_err(|err| err.to_string())?;
        } else {
            state
                .secrets
                .set(&key, trimmed)
                .map_err(|err| err.to_string())?;
        }
    }

    let next_stored = StoredWebSearchSettings {
        provider,
        searxng_url,
    };
    let value = serde_json::to_value(&next_stored).map_err(|err| err.to_string())?;
    state
        .db
        .set_setting(WEB_SEARCH_CONFIG_SETTING_KEY, &value)
        .map_err(|err| err.to_string())?;

    get_web_search_config_impl(state)
}

pub fn resolve_web_search_config(state: &AppState) -> WebSearchConfig {
    let Ok(stored) = load_stored_web_search_settings(state) else {
        return WebSearchConfig::default();
    };

    let provider = match stored.provider.as_str() {
        PROVIDER_TAVILY => match load_tool_secret(state, WEB_SEARCH_TAVILY_SECRET_ID) {
            Ok(Some(api_key)) => WebSearchProvider::Tavily { api_key },
            _ => WebSearchProvider::DuckDuckGoHtml,
        },
        PROVIDER_BRAVE => match load_tool_secret(state, WEB_SEARCH_BRAVE_SECRET_ID) {
            Ok(Some(api_key)) => WebSearchProvider::Brave { api_key },
            _ => WebSearchProvider::DuckDuckGoHtml,
        },
        PROVIDER_SEARXNG => match stored.searxng_url {
            Some(base_url) if !base_url.trim().is_empty() => {
                WebSearchProvider::Searxng { base_url }
            }
            _ => WebSearchProvider::DuckDuckGoHtml,
        },
        _ => WebSearchProvider::DuckDuckGoHtml,
    };

    WebSearchConfig {
        provider,
        endpoint_override: None,
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct SubagentRoleRouteEntry {
    pub role: String,
    pub model_spec: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct SubagentRoleRoutesView {
    pub routes: Vec<SubagentRoleRouteEntry>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct SaveSubagentRoleRoutesInput {
    pub routes: Vec<SubagentRoleRouteEntry>,
}

fn parse_effort_bracket(raw: &str) -> Result<ReasoningEffort, String> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "off" => Ok(ReasoningEffort::Off),
        "low" => Ok(ReasoningEffort::Low),
        "medium" => Ok(ReasoningEffort::Medium),
        "high" => Ok(ReasoningEffort::High),
        "max" => Ok(ReasoningEffort::Max),
        other => Err(format!(
            "Unsupported reasoning effort '{other}' in model spec. Expected off, low, medium, high, or max."
        )),
    }
}

pub fn parse_model_spec_to_override(raw: &str) -> Result<RoleRouteOverride, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.eq_ignore_ascii_case("inherit") {
        return Ok(RoleRouteOverride::default());
    }
    if trimmed.chars().count() > MAX_MODEL_SPEC_LEN {
        return Err(format!(
            "Subagent model spec exceeds maximum length of {MAX_MODEL_SPEC_LEN} characters."
        ));
    }
    if trimmed.chars().any(char::is_control) {
        return Err("Subagent model spec must not contain control characters.".to_string());
    }

    let (base_spec, effort) = if let Some(open_idx) = trimmed.rfind('[') {
        if !trimmed.ends_with(']') {
            return Err(format!(
                "Invalid subagent model spec '{trimmed}': unclosed effort bracket."
            ));
        }
        let effort_raw = &trimmed[open_idx + 1..trimmed.len() - 1];
        let parsed_effort = parse_effort_bracket(effort_raw)?;
        (trimmed[..open_idx].trim(), Some(parsed_effort))
    } else {
        (trimmed, None)
    };

    if base_spec.is_empty() {
        return Err(format!(
            "Invalid subagent model spec '{trimmed}': missing model identifier."
        ));
    }

    let (provider_id, model_id) = if let Some((provider, model)) = base_spec.split_once('/') {
        let provider = provider.trim();
        let model = model.trim();
        if provider.is_empty() || model.is_empty() {
            return Err(format!(
                "Invalid subagent model spec '{trimmed}': expected 'provider/model'."
            ));
        }
        (Some(provider.to_ascii_lowercase()), Some(model.to_string()))
    } else {
        (None, Some(base_spec.to_string()))
    };

    Ok(RoleRouteOverride {
        provider_id,
        model_id,
        effort,
    })
}

pub fn get_subagent_role_routes_impl(state: &AppState) -> Result<SubagentRoleRoutesView, String> {
    let Some(value) = state
        .db
        .get_setting(SUBAGENT_ROLE_ROUTES_SETTING_KEY)
        .map_err(|err| err.to_string())?
    else {
        return Ok(SubagentRoleRoutesView::default());
    };
    let view: SubagentRoleRoutesView = serde_json::from_value(value).unwrap_or_default();
    Ok(view)
}

pub fn save_subagent_role_routes_impl(
    state: &AppState,
    input: SaveSubagentRoleRoutesInput,
) -> Result<SubagentRoleRoutesView, String> {
    let mut normalized_by_role: BTreeMap<String, String> = BTreeMap::new();

    for entry in input.routes {
        let role = entry.role.trim().to_ascii_lowercase();
        if !is_valid_agent_name(&role) {
            return Err(format!(
                "Invalid subagent role '{role}': expected lowercase letters, digits, and hyphens."
            ));
        }
        let spec = entry.model_spec.trim();
        if spec.is_empty() || spec.eq_ignore_ascii_case("inherit") {
            normalized_by_role.remove(&role);
            continue;
        }
        parse_model_spec_to_override(spec)?;
        normalized_by_role.insert(role, spec.to_string());
    }

    let view = SubagentRoleRoutesView {
        routes: normalized_by_role
            .into_iter()
            .map(|(role, model_spec)| SubagentRoleRouteEntry { role, model_spec })
            .collect(),
    };
    let value = serde_json::to_value(&view).map_err(|err| err.to_string())?;
    state
        .db
        .set_setting(SUBAGENT_ROLE_ROUTES_SETTING_KEY, &value)
        .map_err(|err| err.to_string())?;
    Ok(view)
}

pub fn load_subagent_role_route_table(state: &AppState) -> RoleRouteTable {
    let Ok(view) = get_subagent_role_routes_impl(state) else {
        return RoleRouteTable::new();
    };
    let mut table = RoleRouteTable::new();
    for entry in view.routes {
        if let Ok(parsed) = parse_model_spec_to_override(&entry.model_spec) {
            if parsed.provider_id.is_some() || parsed.model_id.is_some() || parsed.effort.is_some()
            {
                table.insert(entry.role.to_ascii_lowercase(), parsed);
            }
        }
    }
    table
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

    #[test]
    fn web_search_config_defaults_and_keychain_secret_isolation() {
        let (_dir, state) = test_state();

        let initial = get_web_search_config_impl(&state).unwrap();
        assert_eq!(initial.provider, "duckduckgo");
        assert!(initial.searxng_url.is_none());
        assert!(!initial.has_tavily_key);
        assert!(!initial.has_brave_key);
        assert_eq!(
            resolve_web_search_config(&state).provider,
            WebSearchProvider::DuckDuckGoHtml
        );

        let saved_tavily = save_web_search_config_impl(
            &state,
            SaveWebSearchConfigInput {
                provider: "tavily".to_string(),
                searxng_url: None,
                api_key: Some("tvly-secret-token-9999".to_string()),
            },
        )
        .unwrap();
        assert_eq!(saved_tavily.provider, "tavily");
        assert!(saved_tavily.has_tavily_key);
        assert!(!saved_tavily.has_brave_key);
        assert_eq!(
            resolve_web_search_config(&state).provider,
            WebSearchProvider::Tavily {
                api_key: "tvly-secret-token-9999".to_string()
            }
        );

        let raw_setting = state
            .db
            .get_setting(WEB_SEARCH_CONFIG_SETTING_KEY)
            .unwrap()
            .unwrap()
            .to_string();
        assert!(
            !raw_setting.contains("tvly-secret-token-9999"),
            "SQLite settings must never store plaintext web search API keys"
        );

        let preserved = save_web_search_config_impl(
            &state,
            SaveWebSearchConfigInput {
                provider: "tavily".to_string(),
                searxng_url: None,
                api_key: None,
            },
        )
        .unwrap();
        assert!(preserved.has_tavily_key);

        let cleared = save_web_search_config_impl(
            &state,
            SaveWebSearchConfigInput {
                provider: "tavily".to_string(),
                searxng_url: None,
                api_key: Some(String::new()),
            },
        )
        .unwrap();
        assert!(!cleared.has_tavily_key);
        assert_eq!(
            resolve_web_search_config(&state).provider,
            WebSearchProvider::DuckDuckGoHtml
        );

        let saved_brave = save_web_search_config_impl(
            &state,
            SaveWebSearchConfigInput {
                provider: "brave".to_string(),
                searxng_url: None,
                api_key: Some("brv-key-12345".to_string()),
            },
        )
        .unwrap();
        assert!(saved_brave.has_brave_key);
        assert_eq!(
            resolve_web_search_config(&state).provider,
            WebSearchProvider::Brave {
                api_key: "brv-key-12345".to_string()
            }
        );
    }

    #[test]
    fn web_search_searxng_validates_url_and_rejects_invalid_provider() {
        let (_dir, state) = test_state();

        let missing_url = save_web_search_config_impl(
            &state,
            SaveWebSearchConfigInput {
                provider: "searxng".to_string(),
                searxng_url: None,
                api_key: None,
            },
        )
        .unwrap_err();
        assert!(missing_url.contains("SearXNG URL is required"));

        let bad_scheme = save_web_search_config_impl(
            &state,
            SaveWebSearchConfigInput {
                provider: "searxng".to_string(),
                searxng_url: Some("ftp://search.local".to_string()),
                api_key: None,
            },
        )
        .unwrap_err();
        assert!(bad_scheme.contains("http(s)"));

        let saved = save_web_search_config_impl(
            &state,
            SaveWebSearchConfigInput {
                provider: "searxng".to_string(),
                searxng_url: Some("https://search.example.com/".to_string()),
                api_key: None,
            },
        )
        .unwrap();
        assert_eq!(saved.provider, "searxng");
        assert_eq!(
            saved.searxng_url.as_deref(),
            Some("https://search.example.com")
        );
        assert_eq!(
            resolve_web_search_config(&state).provider,
            WebSearchProvider::Searxng {
                base_url: "https://search.example.com".to_string()
            }
        );

        let unknown = save_web_search_config_impl(
            &state,
            SaveWebSearchConfigInput {
                provider: "bing".to_string(),
                searxng_url: None,
                api_key: None,
            },
        )
        .unwrap_err();
        assert!(unknown.contains("Unsupported web search provider"));
    }

    #[test]
    fn subagent_role_routes_persist_and_build_role_route_table() {
        let (_dir, state) = test_state();

        let initial = get_subagent_role_routes_impl(&state).unwrap();
        assert!(initial.routes.is_empty());
        assert!(load_subagent_role_route_table(&state).is_empty());

        let saved = save_subagent_role_routes_impl(
            &state,
            SaveSubagentRoleRoutesInput {
                routes: vec![
                    SubagentRoleRouteEntry {
                        role: "Plan".to_string(),
                        model_spec: "openrouter/anthropic/claude-sonnet-4[high]".to_string(),
                    },
                    SubagentRoleRouteEntry {
                        role: "explore".to_string(),
                        model_spec: "anthropic/claude-sonnet-4-5".to_string(),
                    },
                ],
            },
        )
        .unwrap();
        assert_eq!(saved.routes.len(), 2);
        assert_eq!(saved.routes[0].role, "explore");
        assert_eq!(saved.routes[1].role, "plan");

        let table = load_subagent_role_route_table(&state);
        assert_eq!(
            table.get("explore"),
            Some(&RoleRouteOverride {
                provider_id: Some("anthropic".to_string()),
                model_id: Some("claude-sonnet-4-5".to_string()),
                effort: None,
            })
        );
        assert_eq!(
            table.get("plan"),
            Some(&RoleRouteOverride {
                provider_id: Some("openrouter".to_string()),
                model_id: Some("anthropic/claude-sonnet-4".to_string()),
                effort: Some(ReasoningEffort::High),
            })
        );

        let cleared = save_subagent_role_routes_impl(
            &state,
            SaveSubagentRoleRoutesInput {
                routes: vec![
                    SubagentRoleRouteEntry {
                        role: "explore".to_string(),
                        model_spec: "inherit".to_string(),
                    },
                    SubagentRoleRouteEntry {
                        role: "plan".to_string(),
                        model_spec: "   ".to_string(),
                    },
                ],
            },
        )
        .unwrap();
        assert!(cleared.routes.is_empty());
        assert!(load_subagent_role_route_table(&state).is_empty());

        assert!(save_subagent_role_routes_impl(
            &state,
            SaveSubagentRoleRoutesInput {
                routes: vec![SubagentRoleRouteEntry {
                    role: "explore".to_string(),
                    model_spec: "openai/".to_string(),
                }],
            },
        )
        .is_err());

        assert!(save_subagent_role_routes_impl(
            &state,
            SaveSubagentRoleRoutesInput {
                routes: vec![SubagentRoleRouteEntry {
                    role: "bad role!".to_string(),
                    model_spec: "openai/gpt-4.1".to_string(),
                }],
            },
        )
        .is_err());
    }
}
