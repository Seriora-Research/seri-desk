use std::collections::{HashMap, HashSet};

use serde::{Deserialize, Serialize};

use crate::types::{CatalogModel, CredentialKind};

pub const ANTHROPIC_1M_BETA_HEADER: &str = "context-1m-2025-08-07";
pub const OPENAI_PRIORITY_SERVICE_TIER: &str = "priority";
pub const OPENROUTER_FAST_SORT: &str = "throughput";

const ANTHROPIC_BASE_CONTEXT_WINDOW: u32 = 200_000;
const ANTHROPIC_EXTENDED_CONTEXT_WINDOW: u32 = 1_000_000;
const ANTHROPIC_1M_MODEL_PREFIXES: &[&str] = &["claude-sonnet-4", "claude-opus-4"];
const OPENAI_PRIORITY_MODEL_PREFIXES: &[&str] = &["gpt-5", "gpt-4.1", "o3", "o4"];
const LOCAL_CONTEXT_RUNGS: &[u32] = &[8_192, 16_384, 32_768, 65_536, 131_072];

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum ContextWireStrategy {
    ClientBudgetOnly,
    AnthropicBetaHeader { header: String },
    OllamaNumCtx,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct ContextTier {
    pub id: String,
    pub label: String,
    pub tokens: u32,
    pub is_default: bool,
    pub wire: ContextWireStrategy,
}

#[derive(
    Debug,
    Clone,
    Copy,
    Default,
    PartialEq,
    Eq,
    PartialOrd,
    Ord,
    Hash,
    Serialize,
    Deserialize,
    specta::Type,
)]
#[serde(rename_all = "kebab-case")]
pub enum ModelTier {
    LocalSmall,
    #[default]
    Standard,
    Frontier,
}

impl ModelTier {
    pub const ALL: [ModelTier; 3] = [
        ModelTier::Frontier,
        ModelTier::Standard,
        ModelTier::LocalSmall,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            ModelTier::LocalSmall => "local-small",
            ModelTier::Standard => "standard",
            ModelTier::Frontier => "frontier",
        }
    }

    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "local-small" | "local_small" | "local" => Some(ModelTier::LocalSmall),
            "standard" | "mid" => Some(ModelTier::Standard),
            "frontier" | "strong" => Some(ModelTier::Frontier),
            _ => None,
        }
    }

    pub fn is_eligible_source_for(self, target: ModelTier) -> bool {
        self >= target
    }
}

fn contains_token_delimited(haystack: &str, needle: &str) -> bool {
    let mut start = 0;
    while let Some(pos) = haystack[start..].find(needle) {
        let abs = start + pos;
        let before_ok = abs == 0
            || !haystack[..abs]
                .chars()
                .next_back()
                .is_some_and(|c| c.is_ascii_alphanumeric());
        let after = abs + needle.len();
        let after_ok = after == haystack.len()
            || !haystack[after..]
                .chars()
                .next()
                .is_some_and(|c| c.is_ascii_alphanumeric());
        if before_ok && after_ok {
            return true;
        }
        start = abs + needle.len();
    }
    false
}

pub fn classify_model_tier(
    _provider_id: &str,
    model_id: &str,
    credential_kind: CredentialKind,
) -> ModelTier {
    let slug = model_id
        .trim()
        .rsplit('/')
        .next()
        .unwrap_or(model_id)
        .to_ascii_lowercase();

    if credential_kind == CredentialKind::Local {
        const LARGE_LOCAL_TOKENS: &[&str] =
            &["70b", "72b", "120b", "123b", "235b", "405b", "671b", "685b"];
        if LARGE_LOCAL_TOKENS
            .iter()
            .any(|tok| contains_token_delimited(&slug, tok))
            || slug.contains("deepseek-r1")
            || slug.contains("deepseek-v3")
            || slug.contains("deepseek-v4")
        {
            return ModelTier::Standard;
        }
        return ModelTier::LocalSmall;
    }

    const STANDARD_DISQUALIFIERS: &[&str] = &[
        "mini", "nano", "flash", "haiku", "lite", "small", "instant", "fast",
    ];
    if STANDARD_DISQUALIFIERS
        .iter()
        .any(|tok| contains_token_delimited(&slug, tok))
    {
        return ModelTier::Standard;
    }

    const SMALL_PARAM_TOKENS: &[&str] = &[
        "1b", "2b", "3b", "4b", "7b", "8b", "9b", "12b", "14b", "16b", "24b", "27b", "32b",
    ];
    if SMALL_PARAM_TOKENS
        .iter()
        .any(|tok| contains_token_delimited(&slug, tok))
    {
        return ModelTier::Standard;
    }

    const FRONTIER_MARKERS: &[&str] = &[
        "opus",
        "sonnet",
        "gpt-5",
        "gpt-4.5",
        "o3",
        "o4",
        "codex",
        "grok-4",
        "grok-3",
        "gemini-2.5-pro",
        "gemini-3",
        "gemini-4",
        "deepseek-r1",
        "deepseek-v3",
        "deepseek-v4",
        "qwen3-max",
        "qwen4-max",
        "qwen-max",
        "kimi-k2",
        "glm-4.5",
        "glm-5",
    ];
    if FRONTIER_MARKERS.iter().any(|marker| slug.contains(marker)) {
        return ModelTier::Frontier;
    }

    ModelTier::Standard
}

#[derive(
    Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize, specta::Type,
)]
#[serde(rename_all = "kebab-case")]
pub enum SpeedMode {
    #[default]
    Standard,
    Fast,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(
    tag = "kind",
    rename_all = "kebab-case",
    rename_all_fields = "camelCase"
)]
pub enum SpeedWireStrategy {
    Default,
    OpenAiServiceTier { tier: String },
    ModelIdVariant { model_id: String },
    OpenRouterSortThroughput,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct SpeedTier {
    pub mode: SpeedMode,
    pub label: String,
    pub wire: SpeedWireStrategy,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct TurnExecutionOptions {
    #[serde(default)]
    pub context_window: Option<u32>,
    #[serde(default)]
    pub speed_mode: SpeedMode,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedExecutionOptions {
    pub effective_model_id: String,
    pub effective_context_window: u32,
    pub effective_speed: SpeedMode,
    pub service_tier: Option<String>,
    pub anthropic_beta: Option<String>,
    pub ollama_num_ctx: Option<u32>,
    pub openrouter_sort: Option<String>,
}

struct ClientBudgetContextRule {
    provider_id: &'static str,
    min_context_window: u32,
    lower_tier_tokens: u32,
}

const CLIENT_BUDGET_CONTEXT_RULES: &[ClientBudgetContextRule] = &[
    ClientBudgetContextRule {
        provider_id: "xai",
        min_context_window: 400_000,
        lower_tier_tokens: 256_000,
    },
    ClientBudgetContextRule {
        provider_id: "openai",
        min_context_window: 400_000,
        lower_tier_tokens: 256_000,
    },
    ClientBudgetContextRule {
        provider_id: "google",
        min_context_window: 500_000,
        lower_tier_tokens: 256_000,
    },
    ClientBudgetContextRule {
        provider_id: "openrouter",
        min_context_window: 400_000,
        lower_tier_tokens: 256_000,
    },
    ClientBudgetContextRule {
        provider_id: "vercel",
        min_context_window: 400_000,
        lower_tier_tokens: 256_000,
    },
];

pub fn format_context_label(tokens: u32) -> String {
    if tokens >= 1_000_000 {
        let tenths = (u64::from(tokens) + 50_000) / 100_000;
        let whole = tenths / 10;
        let frac = tenths % 10;
        if frac == 0 {
            format!("{whole}M")
        } else {
            format!("{whole}.{frac}M")
        }
    } else if tokens >= 1_000 {
        if tokens.is_power_of_two() {
            format!("{}k", tokens / 1_024)
        } else {
            format!("{}k", (u64::from(tokens) + 500) / 1_000)
        }
    } else {
        tokens.to_string()
    }
}

fn make_context_tier(tokens: u32, is_default: bool, wire: ContextWireStrategy) -> ContextTier {
    let label = format_context_label(tokens);
    ContextTier {
        id: label.to_ascii_lowercase(),
        label,
        tokens,
        is_default,
        wire,
    }
}

fn make_speed_tiers(fast_wire: SpeedWireStrategy) -> Vec<SpeedTier> {
    vec![
        SpeedTier {
            mode: SpeedMode::Standard,
            label: "Standard".to_string(),
            wire: SpeedWireStrategy::Default,
        },
        SpeedTier {
            mode: SpeedMode::Fast,
            label: "Fast".to_string(),
            wire: fast_wire,
        },
    ]
}

fn derive_context_tiers(
    model: &CatalogModel,
    ollama_endpoint_ids: &HashSet<String>,
) -> Vec<ContextTier> {
    if model.context_window == 0 {
        return Vec::new();
    }

    if model.credential_kind == CredentialKind::Local {
        let wire = if ollama_endpoint_ids.contains(&model.provider_id) {
            ContextWireStrategy::OllamaNumCtx
        } else {
            ContextWireStrategy::ClientBudgetOnly
        };
        let max_label = format_context_label(model.context_window);
        let mut tiers: Vec<ContextTier> = LOCAL_CONTEXT_RUNGS
            .iter()
            .copied()
            .filter(|&rung| rung < model.context_window && format_context_label(rung) != max_label)
            .map(|tokens| make_context_tier(tokens, false, wire.clone()))
            .collect();
        tiers.push(make_context_tier(model.context_window, true, wire));
        return if tiers.len() >= 2 { tiers } else { Vec::new() };
    }

    if model.provider_id == "anthropic" && model.context_window >= ANTHROPIC_BASE_CONTEXT_WINDOW {
        let lower_id = model.model_id.to_ascii_lowercase();
        if ANTHROPIC_1M_MODEL_PREFIXES
            .iter()
            .any(|prefix| lower_id.starts_with(prefix))
        {
            let extended_tokens = model.context_window.max(ANTHROPIC_EXTENDED_CONTEXT_WINDOW);
            return vec![
                make_context_tier(
                    ANTHROPIC_BASE_CONTEXT_WINDOW,
                    true,
                    ContextWireStrategy::ClientBudgetOnly,
                ),
                make_context_tier(
                    extended_tokens,
                    false,
                    ContextWireStrategy::AnthropicBetaHeader {
                        header: ANTHROPIC_1M_BETA_HEADER.to_string(),
                    },
                ),
            ];
        }
    }

    if let Some(rule) = CLIENT_BUDGET_CONTEXT_RULES
        .iter()
        .find(|rule| rule.provider_id == model.provider_id)
    {
        if model.context_window >= rule.min_context_window
            && model.context_window > rule.lower_tier_tokens
        {
            return vec![
                make_context_tier(
                    rule.lower_tier_tokens,
                    false,
                    ContextWireStrategy::ClientBudgetOnly,
                ),
                make_context_tier(
                    model.context_window,
                    true,
                    ContextWireStrategy::ClientBudgetOnly,
                ),
            ];
        }
    }

    Vec::new()
}

fn find_paired_fast_variant(
    model: &CatalogModel,
    route_models: &HashMap<(String, CredentialKind), HashSet<String>>,
) -> Option<String> {
    let lower_id = model.model_id.to_ascii_lowercase();
    if lower_id.ends_with("-fast") {
        return None;
    }

    let siblings = route_models.get(&(model.provider_id.clone(), model.credential_kind))?;
    let candidates = [
        format!("{}-fast", model.model_id),
        format!("{}-build-fast", model.model_id),
    ];
    candidates
        .into_iter()
        .find(|candidate| siblings.contains(candidate))
}

fn derive_speed_tiers(
    model: &CatalogModel,
    route_models: &HashMap<(String, CredentialKind), HashSet<String>>,
) -> Vec<SpeedTier> {
    if model.credential_kind == CredentialKind::Local {
        return Vec::new();
    }

    if let Some(fast_model_id) = find_paired_fast_variant(model, route_models) {
        return make_speed_tiers(SpeedWireStrategy::ModelIdVariant {
            model_id: fast_model_id,
        });
    }

    let lower_id = model.model_id.to_ascii_lowercase();
    match (model.provider_id.as_str(), model.credential_kind) {
        ("openai", CredentialKind::ApiKey | CredentialKind::Subscription)
            if OPENAI_PRIORITY_MODEL_PREFIXES
                .iter()
                .any(|prefix| lower_id.starts_with(prefix)) =>
        {
            make_speed_tiers(SpeedWireStrategy::OpenAiServiceTier {
                tier: OPENAI_PRIORITY_SERVICE_TIER.to_string(),
            })
        }
        ("openrouter", CredentialKind::ApiKey) => {
            make_speed_tiers(SpeedWireStrategy::OpenRouterSortThroughput)
        }
        _ => Vec::new(),
    }
}

pub fn enrich_catalog_models(models: &mut [CatalogModel], ollama_endpoint_ids: &HashSet<String>) {
    let mut route_models: HashMap<(String, CredentialKind), HashSet<String>> = HashMap::new();
    for model in models.iter() {
        route_models
            .entry((model.provider_id.clone(), model.credential_kind))
            .or_default()
            .insert(model.model_id.clone());
    }

    for model in models.iter_mut() {
        model.context_tiers = derive_context_tiers(model, ollama_endpoint_ids);
        model.speed_tiers = derive_speed_tiers(model, &route_models);
    }
}

pub fn resolve_execution_options(
    model: &CatalogModel,
    requested: &TurnExecutionOptions,
) -> ResolvedExecutionOptions {
    let default_context_tier = model
        .context_tiers
        .iter()
        .find(|tier| tier.is_default)
        .or_else(|| model.context_tiers.first());

    let selected_context_tier = match requested.context_window {
        Some(tokens) => model
            .context_tiers
            .iter()
            .find(|tier| tier.tokens == tokens)
            .or(default_context_tier),
        None => default_context_tier,
    };

    let (effective_context_window, anthropic_beta, ollama_num_ctx) = match selected_context_tier {
        Some(tier) => {
            let tokens = tier.tokens.max(1);
            match &tier.wire {
                ContextWireStrategy::ClientBudgetOnly => (tokens, None, None),
                ContextWireStrategy::AnthropicBetaHeader { header } => {
                    (tokens, Some(header.clone()), None)
                }
                ContextWireStrategy::OllamaNumCtx => (tokens, None, Some(tokens)),
            }
        }
        None => (model.context_window.max(1), None, None),
    };

    let selected_speed_tier = model
        .speed_tiers
        .iter()
        .find(|tier| tier.mode == requested.speed_mode);

    let (effective_speed, effective_model_id, service_tier, openrouter_sort) =
        match selected_speed_tier {
            Some(tier) => match &tier.wire {
                SpeedWireStrategy::Default => (tier.mode, model.model_id.clone(), None, None),
                SpeedWireStrategy::OpenAiServiceTier { tier: wire_tier } => (
                    tier.mode,
                    model.model_id.clone(),
                    Some(wire_tier.clone()),
                    None,
                ),
                SpeedWireStrategy::ModelIdVariant { model_id } => {
                    (tier.mode, model_id.clone(), None, None)
                }
                SpeedWireStrategy::OpenRouterSortThroughput => (
                    tier.mode,
                    model.model_id.clone(),
                    None,
                    Some(OPENROUTER_FAST_SORT.to_string()),
                ),
            },
            None => (SpeedMode::Standard, model.model_id.clone(), None, None),
        };

    ResolvedExecutionOptions {
        effective_model_id,
        effective_context_window,
        effective_speed,
        service_tier,
        anthropic_beta,
        ollama_num_ctx,
        openrouter_sort,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::ReasoningSupport;

    fn make_model(
        provider_id: &str,
        model_id: &str,
        credential_kind: CredentialKind,
        context_window: u32,
    ) -> CatalogModel {
        CatalogModel {
            provider_id: provider_id.to_string(),
            model_id: model_id.to_string(),
            display_name: model_id.to_string(),
            credential_kind,
            context_window,
            max_output_tokens: 16_384,
            supports_tool_calling: true,
            supports_vision: true,
            reasoning: ReasoningSupport::None,
            pricing: None,
            context_tiers: Vec::new(),
            speed_tiers: Vec::new(),
        }
    }

    #[test]
    fn grok_4_7_gets_context_tiers_and_fast_only_when_paired_variant_exists() {
        let mut solo = vec![make_model(
            "xai",
            "grok-4.7",
            CredentialKind::Subscription,
            500_000,
        )];
        enrich_catalog_models(&mut solo, &HashSet::new());

        assert_eq!(solo[0].context_tiers.len(), 2);
        assert_eq!(solo[0].context_tiers[0].tokens, 256_000);
        assert_eq!(solo[0].context_tiers[0].label, "256k");
        assert!(!solo[0].context_tiers[0].is_default);
        assert_eq!(solo[0].context_tiers[1].tokens, 500_000);
        assert_eq!(solo[0].context_tiers[1].label, "500k");
        assert!(solo[0].context_tiers[1].is_default);
        assert!(solo[0].speed_tiers.is_empty());

        let fallback_fast = resolve_execution_options(
            &solo[0],
            &TurnExecutionOptions {
                context_window: Some(256_000),
                speed_mode: SpeedMode::Fast,
            },
        );
        assert_eq!(fallback_fast.effective_model_id, "grok-4.7");
        assert_eq!(fallback_fast.effective_context_window, 256_000);
        assert_eq!(fallback_fast.effective_speed, SpeedMode::Standard);
        assert_eq!(fallback_fast.service_tier, None);

        let mut paired = vec![
            make_model("xai", "grok-4.7", CredentialKind::Subscription, 500_000),
            make_model(
                "xai",
                "grok-4.7-fast",
                CredentialKind::Subscription,
                500_000,
            ),
            make_model("xai", "grok-4.7", CredentialKind::ApiKey, 500_000),
        ];
        enrich_catalog_models(&mut paired, &HashSet::new());

        assert_eq!(paired[0].speed_tiers.len(), 2);
        assert_eq!(
            paired[0].speed_tiers[1].wire,
            SpeedWireStrategy::ModelIdVariant {
                model_id: "grok-4.7-fast".to_string()
            }
        );
        assert!(paired[1].speed_tiers.is_empty());
        assert!(paired[2].speed_tiers.is_empty());

        let resolved_fast = resolve_execution_options(
            &paired[0],
            &TurnExecutionOptions {
                context_window: Some(256_000),
                speed_mode: SpeedMode::Fast,
            },
        );
        assert_eq!(resolved_fast.effective_model_id, "grok-4.7-fast");
        assert_eq!(resolved_fast.effective_context_window, 256_000);
        assert_eq!(resolved_fast.effective_speed, SpeedMode::Fast);

        let mut build_fast = vec![
            make_model("xai", "grok-4.7", CredentialKind::Subscription, 500_000),
            make_model(
                "xai",
                "grok-4.7-build-fast",
                CredentialKind::Subscription,
                500_000,
            ),
        ];
        enrich_catalog_models(&mut build_fast, &HashSet::new());
        assert_eq!(
            build_fast[0].speed_tiers[1].wire,
            SpeedWireStrategy::ModelIdVariant {
                model_id: "grok-4.7-build-fast".to_string()
            }
        );
    }

    #[test]
    fn openai_flagship_gets_context_tiers_and_priority_service_tier() {
        let mut models = vec![
            make_model(
                "openai",
                "gpt-5.6-luna",
                CredentialKind::Subscription,
                1_100_000,
            ),
            make_model("openai", "gpt-4.1", CredentialKind::ApiKey, 1_047_576),
            make_model("openai", "gpt-4o", CredentialKind::ApiKey, 128_000),
        ];
        enrich_catalog_models(&mut models, &HashSet::new());

        assert_eq!(models[0].context_tiers.len(), 2);
        assert_eq!(models[0].context_tiers[0].label, "256k");
        assert_eq!(models[0].context_tiers[1].label, "1.1M");
        assert!(models[0].context_tiers[1].is_default);
        assert_eq!(models[0].speed_tiers.len(), 2);
        assert_eq!(
            models[0].speed_tiers[1].wire,
            SpeedWireStrategy::OpenAiServiceTier {
                tier: "priority".to_string()
            }
        );

        let resolved = resolve_execution_options(
            &models[0],
            &TurnExecutionOptions {
                context_window: Some(256_000),
                speed_mode: SpeedMode::Fast,
            },
        );
        assert_eq!(resolved.effective_model_id, "gpt-5.6-luna");
        assert_eq!(resolved.effective_context_window, 256_000);
        assert_eq!(resolved.effective_speed, SpeedMode::Fast);
        assert_eq!(resolved.service_tier.as_deref(), Some("priority"));

        assert_eq!(models[1].context_tiers[1].label, "1M");
        assert_eq!(models[1].speed_tiers.len(), 2);

        assert!(models[2].context_tiers.is_empty());
        assert!(models[2].speed_tiers.is_empty());
    }

    #[test]
    fn anthropic_claude_4_gets_200k_and_1m_beta_tier_while_haiku_does_not() {
        let mut models = vec![
            make_model(
                "anthropic",
                "claude-sonnet-4-5",
                CredentialKind::ApiKey,
                200_000,
            ),
            make_model(
                "anthropic",
                "claude-opus-4-1",
                CredentialKind::ApiKey,
                200_000,
            ),
            make_model(
                "anthropic",
                "claude-haiku-4-5",
                CredentialKind::ApiKey,
                200_000,
            ),
        ];
        enrich_catalog_models(&mut models, &HashSet::new());

        for model in &models[..2] {
            assert_eq!(model.context_tiers.len(), 2);
            assert_eq!(model.context_tiers[0].tokens, 200_000);
            assert!(model.context_tiers[0].is_default);
            assert_eq!(
                model.context_tiers[0].wire,
                ContextWireStrategy::ClientBudgetOnly
            );
            assert_eq!(model.context_tiers[1].tokens, 1_000_000);
            assert_eq!(model.context_tiers[1].label, "1M");
            assert!(!model.context_tiers[1].is_default);
            assert_eq!(
                model.context_tiers[1].wire,
                ContextWireStrategy::AnthropicBetaHeader {
                    header: ANTHROPIC_1M_BETA_HEADER.to_string(),
                }
            );
            assert!(model.speed_tiers.is_empty());
        }

        let default_res = resolve_execution_options(&models[0], &TurnExecutionOptions::default());
        assert_eq!(default_res.effective_context_window, 200_000);
        assert_eq!(default_res.anthropic_beta, None);

        let one_m_res = resolve_execution_options(
            &models[0],
            &TurnExecutionOptions {
                context_window: Some(1_000_000),
                speed_mode: SpeedMode::Standard,
            },
        );
        assert_eq!(one_m_res.effective_context_window, 1_000_000);
        assert_eq!(
            one_m_res.anthropic_beta.as_deref(),
            Some(ANTHROPIC_1M_BETA_HEADER)
        );

        assert!(models[2].context_tiers.is_empty());
        let haiku_res = resolve_execution_options(
            &models[2],
            &TurnExecutionOptions {
                context_window: Some(1_000_000),
                speed_mode: SpeedMode::Fast,
            },
        );
        assert_eq!(haiku_res.effective_context_window, 200_000);
        assert_eq!(haiku_res.anthropic_beta, None);
        assert_eq!(haiku_res.effective_speed, SpeedMode::Standard);
    }

    #[test]
    fn openrouter_and_vercel_large_context_models_get_context_tiers_while_small_models_do_not() {
        let mut models = vec![
            make_model(
                "openrouter",
                "anthropic/claude-sonnet-4.5",
                CredentialKind::ApiKey,
                200_000,
            ),
            make_model(
                "openrouter",
                "openai/gpt-5.6-luna",
                CredentialKind::ApiKey,
                1_050_000,
            ),
            make_model("vercel", "xai/grok-4.7", CredentialKind::ApiKey, 500_000),
            make_model(
                "google",
                "gemini-2.5-pro",
                CredentialKind::ApiKey,
                1_048_576,
            ),
        ];
        enrich_catalog_models(&mut models, &HashSet::new());

        assert!(models[0].context_tiers.is_empty());
        assert_eq!(models[0].speed_tiers.len(), 2);
        assert_eq!(
            models[0].speed_tiers[1].wire,
            SpeedWireStrategy::OpenRouterSortThroughput
        );
        let or_fast = resolve_execution_options(
            &models[0],
            &TurnExecutionOptions {
                context_window: None,
                speed_mode: SpeedMode::Fast,
            },
        );
        assert_eq!(or_fast.openrouter_sort.as_deref(), Some("throughput"));

        assert_eq!(models[1].context_tiers.len(), 2);
        assert_eq!(models[1].context_tiers[0].tokens, 256_000);
        assert_eq!(models[1].context_tiers[0].label, "256k");
        assert!(!models[1].context_tiers[0].is_default);
        assert_eq!(models[1].context_tiers[1].tokens, 1_050_000);
        assert_eq!(models[1].context_tiers[1].label, "1.1M");
        assert!(models[1].context_tiers[1].is_default);
        assert_eq!(models[1].speed_tiers.len(), 2);
        let or_256k = resolve_execution_options(
            &models[1],
            &TurnExecutionOptions {
                context_window: Some(256_000),
                speed_mode: SpeedMode::Fast,
            },
        );
        assert_eq!(or_256k.effective_context_window, 256_000);
        assert_eq!(or_256k.openrouter_sort.as_deref(), Some("throughput"));

        assert_eq!(models[2].context_tiers.len(), 2);
        assert_eq!(models[2].context_tiers[0].tokens, 256_000);
        assert_eq!(models[2].context_tiers[1].tokens, 500_000);
        assert_eq!(models[2].context_tiers[1].label, "500k");

        assert_eq!(models[3].context_tiers.len(), 2);
        assert_eq!(models[3].context_tiers[0].tokens, 256_000);
        assert_eq!(models[3].context_tiers[1].tokens, 1_048_576);
        assert_eq!(models[3].context_tiers[1].label, "1M");
        assert!(models[3].speed_tiers.is_empty());
    }

    #[test]
    fn local_ollama_and_non_ollama_models_build_clean_rungs_without_fake_fast_mode() {
        let ollama_ids = HashSet::from(["local-ollama".to_string()]);
        let mut models = vec![
            make_model("local-ollama", "qwen3:32b", CredentialKind::Local, 65_536),
            make_model("local-lmstudio", "llama-3", CredentialKind::Local, 32_768),
            make_model("local-ollama", "tiny-8k", CredentialKind::Local, 8_192),
        ];
        enrich_catalog_models(&mut models, &ollama_ids);

        let ollama_labels: Vec<&str> = models[0]
            .context_tiers
            .iter()
            .map(|t| t.label.as_str())
            .collect();
        assert_eq!(ollama_labels, vec!["8k", "16k", "32k", "64k"]);
        assert!(models[0]
            .context_tiers
            .iter()
            .all(|t| t.wire == ContextWireStrategy::OllamaNumCtx));
        assert!(models[0].context_tiers[3].is_default);
        assert!(models[0].speed_tiers.is_empty());

        let ollama_32k = resolve_execution_options(
            &models[0],
            &TurnExecutionOptions {
                context_window: Some(32_768),
                speed_mode: SpeedMode::Fast,
            },
        );
        assert_eq!(ollama_32k.effective_context_window, 32_768);
        assert_eq!(ollama_32k.ollama_num_ctx, Some(32_768));
        assert_eq!(ollama_32k.effective_speed, SpeedMode::Standard);

        let lm_labels: Vec<&str> = models[1]
            .context_tiers
            .iter()
            .map(|t| t.label.as_str())
            .collect();
        assert_eq!(lm_labels, vec!["8k", "16k", "32k"]);
        assert!(models[1]
            .context_tiers
            .iter()
            .all(|t| t.wire == ContextWireStrategy::ClientBudgetOnly));
        let lm_16k = resolve_execution_options(
            &models[1],
            &TurnExecutionOptions {
                context_window: Some(16_384),
                speed_mode: SpeedMode::Standard,
            },
        );
        assert_eq!(lm_16k.effective_context_window, 16_384);
        assert_eq!(lm_16k.ollama_num_ctx, None);

        assert!(models[2].context_tiers.is_empty());
        assert!(models[2].speed_tiers.is_empty());
    }

    #[test]
    fn small_non_anthropic_non_local_models_get_empty_tiers_and_enrichment_is_idempotent() {
        let mut models = vec![make_model(
            "groq",
            "llama-3.3-70b-versatile",
            CredentialKind::ApiKey,
            131_072,
        )];
        enrich_catalog_models(&mut models, &HashSet::new());
        assert!(models[0].context_tiers.is_empty());
        assert!(models[0].speed_tiers.is_empty());

        let snapshot = models.clone();
        enrich_catalog_models(&mut models, &HashSet::new());
        assert_eq!(models, snapshot);

        let resolved = resolve_execution_options(
            &models[0],
            &TurnExecutionOptions {
                context_window: Some(999_999),
                speed_mode: SpeedMode::Fast,
            },
        );
        assert_eq!(resolved.effective_context_window, 131_072);
        assert_eq!(resolved.effective_speed, SpeedMode::Standard);
        assert_eq!(resolved.anthropic_beta, None);
        assert_eq!(resolved.service_tier, None);
        assert_eq!(resolved.ollama_num_ctx, None);
        assert_eq!(resolved.openrouter_sort, None);
    }

    #[test]
    fn legacy_catalog_model_json_without_tiers_deserializes_cleanly() {
        let legacy = serde_json::json!({
            "providerId": "xai",
            "modelId": "grok-4.7",
            "displayName": "Grok 4.7",
            "credentialKind": "subscription",
            "contextWindow": 500_000,
            "maxOutputTokens": 32_768,
            "supportsToolCalling": true,
            "supportsVision": true,
            "reasoning": { "type": "none" },
            "pricing": null
        });
        let parsed: CatalogModel = serde_json::from_value(legacy).unwrap();
        assert!(parsed.context_tiers.is_empty());
        assert!(parsed.speed_tiers.is_empty());
    }

    #[test]
    fn classify_model_tier_separates_frontier_standard_and_local_small() {
        assert_eq!(
            classify_model_tier("anthropic", "claude-opus-4-6", CredentialKind::ApiKey),
            ModelTier::Frontier
        );
        assert_eq!(
            classify_model_tier(
                "openrouter",
                "anthropic/claude-sonnet-4.5",
                CredentialKind::ApiKey
            ),
            ModelTier::Frontier
        );
        assert_eq!(
            classify_model_tier("openai", "gpt-5.4", CredentialKind::Subscription),
            ModelTier::Frontier
        );
        assert_eq!(
            classify_model_tier("xai", "grok-4.7", CredentialKind::Subscription),
            ModelTier::Frontier
        );
        assert_eq!(
            classify_model_tier("openrouter", "qwen/qwen4-max", CredentialKind::ApiKey),
            ModelTier::Frontier
        );

        assert_eq!(
            classify_model_tier("openai", "gpt-5-mini", CredentialKind::ApiKey),
            ModelTier::Standard
        );
        assert_eq!(
            classify_model_tier("anthropic", "claude-haiku-4-5", CredentialKind::ApiKey),
            ModelTier::Standard
        );
        assert_eq!(
            classify_model_tier("google", "gemini-2.5-flash", CredentialKind::ApiKey),
            ModelTier::Standard
        );
        assert_eq!(
            classify_model_tier("xai", "grok-4.7-fast", CredentialKind::Subscription),
            ModelTier::Standard
        );
        assert_eq!(
            classify_model_tier("openrouter", "qwen/qwen3-14b", CredentialKind::ApiKey),
            ModelTier::Standard
        );

        assert_eq!(
            classify_model_tier("local-ollama", "qwen3:8b", CredentialKind::Local),
            ModelTier::LocalSmall
        );
        assert_eq!(
            classify_model_tier("local-ollama", "llama3.3:70b", CredentialKind::Local),
            ModelTier::Standard
        );

        assert!(ModelTier::Frontier.is_eligible_source_for(ModelTier::Frontier));
        assert!(ModelTier::Frontier.is_eligible_source_for(ModelTier::Standard));
        assert!(!ModelTier::Standard.is_eligible_source_for(ModelTier::Frontier));
        assert!(!ModelTier::LocalSmall.is_eligible_source_for(ModelTier::Standard));
        assert_eq!(ModelTier::parse("local-small"), Some(ModelTier::LocalSmall));
        assert_eq!(ModelTier::parse("standard"), Some(ModelTier::Standard));
        assert_eq!(ModelTier::parse("frontier"), Some(ModelTier::Frontier));
    }
}
