use serde::{Deserialize, Serialize};
use seri_storage::secrets::SecretKey;
use seri_tools::{WebSearchConfig, WebSearchProvider};
use url::Url;

use crate::state::AppState;

pub const WEB_SEARCH_CONFIG_SETTING_KEY: &str = "tools.web_search";
pub const WEB_SEARCH_TAVILY_SECRET_ID: &str = "web_search_tavily";
pub const WEB_SEARCH_BRAVE_SECRET_ID: &str = "web_search_brave";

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
}
