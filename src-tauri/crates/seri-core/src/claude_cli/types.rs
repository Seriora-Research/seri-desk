use serde::{Deserialize, Serialize};
use serde_json::Value;
use thiserror::Error;

#[derive(Debug, Error)]
pub enum ClaudeError {
    #[error("invalid Claude CLI input: {0}")]
    InvalidInput(String),
    #[error("failed to spawn Claude CLI: {0}")]
    SpawnFailed(String),
    #[error("Claude CLI I/O error: {0}")]
    Io(String),
    #[error("Claude CLI JSON error: {0}")]
    Json(String),
    #[error("Claude CLI request timed out after {0}ms")]
    Timeout(u64),
    #[error("Claude CLI turn cancelled")]
    Cancelled,
    #[error("Claude CLI protocol error: {0}")]
    Protocol(String),
    #[error("Claude CLI blocked by Anthropic ToS legal gate: {0}")]
    LegalGateBlocked(String),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ClaudeAuthStatus {
    pub logged_in: bool,
    pub auth_method: String,
    pub api_provider: Option<String>,
    pub subscription_type: Option<String>,
    pub email: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ClaudeLegalGateDecision {
    Allowed {
        billing_mode: String,
        plan_label: String,
    },
    BlockedConsumerSubscription {
        subscription_type: String,
        reason: String,
    },
    NotAuthenticated {
        reason: String,
    },
}

impl ClaudeLegalGateDecision {
    pub fn is_allowed(&self) -> bool {
        matches!(self, Self::Allowed { .. })
    }
}

/// Evaluates Anthropic Terms of Service compliance (Phase 20 Legal Gate — Scenario B).
///
/// Anthropic's Legal & Compliance policy restricts consumer Claude.ai OAuth subscriptions
/// (Free/Pro/Max/Ultra) from being routed through third-party coding harnesses or desktop apps,
/// while explicitly permitting commercial Anthropic Console API keys, Amazon Bedrock, Google
/// Cloud Vertex AI, Microsoft Foundry, and Enterprise credentials through the unmodified
/// official `claude` binary.
pub fn evaluate_claude_legal_gate(status: &ClaudeAuthStatus) -> ClaudeLegalGateDecision {
    let method = status.auth_method.trim().to_ascii_lowercase();
    let provider = status
        .api_provider
        .as_deref()
        .unwrap_or("")
        .trim()
        .to_ascii_lowercase();
    let sub_type = status
        .subscription_type
        .as_deref()
        .unwrap_or("")
        .trim()
        .to_ascii_lowercase();

    if !status.logged_in || method.is_empty() || method == "none" {
        return ClaudeLegalGateDecision::NotAuthenticated {
            reason: "Claude Code CLI is not authenticated. Configure an Anthropic API key (`ANTHROPIC_API_KEY`), Amazon Bedrock, Google Vertex AI, Microsoft Foundry, or Enterprise credentials, then re-check `claude auth status`.".to_string(),
        };
    }

    // Cloud inference providers (Bedrock / Vertex / Foundry) are always commercially billed.
    if matches!(
        provider.as_str(),
        "bedrock" | "vertex" | "foundry" | "aws" | "gcp" | "azure"
    ) || method == "third_party"
    {
        let label = match provider.as_str() {
            "bedrock" | "aws" => "Amazon Bedrock",
            "vertex" | "gcp" => "Google Vertex AI",
            "foundry" | "azure" => "Microsoft Foundry",
            _ => "Third-party Cloud",
        };
        return ClaudeLegalGateDecision::Allowed {
            billing_mode: "cloud".to_string(),
            plan_label: label.to_string(),
        };
    }

    // Direct Anthropic Console API key / helper scripts are explicitly permitted.
    if matches!(method.as_str(), "api_key" | "api_key_helper" | "console") {
        return ClaudeLegalGateDecision::Allowed {
            billing_mode: "api".to_string(),
            plan_label: "Commercial API".to_string(),
        };
    }

    // Explicit enterprise tier is commercial.
    if sub_type == "enterprise" {
        return ClaudeLegalGateDecision::Allowed {
            billing_mode: "enterprise".to_string(),
            plan_label: "Enterprise".to_string(),
        };
    }

    // Consumer Claude.ai OAuth / Pro / Max / Free / Team subscriptions are fail-closed blocked.
    if matches!(method.as_str(), "claude.ai" | "oauth_token" | "oauth")
        || matches!(
            sub_type.as_str(),
            "pro" | "max" | "free" | "ultra" | "team" | "plus"
        )
    {
        let tier_display = if sub_type.is_empty() {
            "consumer OAuth".to_string()
        } else {
            sub_type.clone()
        };
        return ClaudeLegalGateDecision::BlockedConsumerSubscription {
            subscription_type: tier_display.clone(),
            reason: format!(
                "Claude Code CLI is signed in with a consumer subscription ({tier_display} via `{method}`). Under Anthropic's Terms of Service, third-party apps cannot invoke consumer Claude Pro/Max OAuth quotas. Authenticate Claude Code CLI with an Anthropic Console API key, Amazon Bedrock, Google Vertex AI, Microsoft Foundry, or Enterprise credentials."
            ),
        };
    }

    ClaudeLegalGateDecision::NotAuthenticated {
        reason: format!(
            "Unrecognized Claude Code CLI auth method '{method}'. Use an Anthropic Console API key, Bedrock, Vertex AI, Foundry, or Enterprise credentials."
        ),
    }
}

pub fn parse_claude_auth_status(stdout: &str) -> Option<ClaudeAuthStatus> {
    let trimmed = stdout.trim();
    if trimmed.is_empty() {
        return None;
    }

    if let Ok(value) = serde_json::from_str::<Value>(trimmed) {
        if let Some(obj) = value.as_object() {
            let logged_in = obj
                .get("loggedIn")
                .or_else(|| obj.get("logged_in"))
                .and_then(Value::as_bool)
                .unwrap_or(false);
            let auth_method = obj
                .get("authMethod")
                .or_else(|| obj.get("auth_method"))
                .and_then(Value::as_str)
                .unwrap_or(if logged_in { "unknown" } else { "none" })
                .to_string();
            let api_provider = obj
                .get("apiProvider")
                .or_else(|| obj.get("api_provider"))
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(ToString::to_string);
            let subscription_type = obj
                .get("subscriptionType")
                .or_else(|| obj.get("subscription_type"))
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(ToString::to_string);
            let email = obj
                .get("email")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(ToString::to_string);
            return Some(ClaudeAuthStatus {
                logged_in,
                auth_method,
                api_provider,
                subscription_type,
                email,
            });
        }
    }

    // Fallback: try parsing the first JSON object embedded in mixed output.
    if let (Some(start), Some(end)) = (trimmed.find('{'), trimmed.rfind('}')) {
        if end > start {
            if let Some(parsed) = parse_claude_auth_status(&trimmed[start..=end]) {
                return Some(parsed);
            }
        }
    }

    None
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ClaudeModelInfo {
    pub id: String,
    pub display_name: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClaudeInitInfo {
    pub session_id: Option<String>,
    pub model: Option<String>,
    pub models: Vec<ClaudeModelInfo>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ClaudePermissionRequest {
    pub request_id: String,
    pub tool_name: String,
    pub input: Value,
    pub description: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum ClaudePermissionDecision {
    Allow { updated_input: Option<Value> },
    Deny { message: String },
}

#[derive(Debug, Clone, PartialEq)]
pub struct ClaudeTurnResult {
    pub session_id: Option<String>,
    pub is_error: bool,
    pub result_text: String,
    pub total_cost_usd: Option<f64>,
    pub input_tokens: u64,
    pub output_tokens: u64,
}

#[derive(Debug, Clone, Default)]
pub struct ClaudeSpawnOptions {
    pub model: Option<String>,
    pub resume_session_id: Option<String>,
    pub plan_mode: bool,
    pub read_only_no_tools: bool,
}

pub fn build_claude_spawn_args(opts: &ClaudeSpawnOptions) -> Vec<String> {
    let mut args = vec![
        "--input-format".to_string(),
        "stream-json".to_string(),
        "--output-format".to_string(),
        "stream-json".to_string(),
        "--verbose".to_string(),
        "--include-partial-messages".to_string(),
    ];

    if opts.read_only_no_tools {
        args.extend([
            "--tools".to_string(),
            String::new(),
            "--strict-mcp-config".to_string(),
            "--setting-sources".to_string(),
            String::new(),
            "--permission-mode".to_string(),
            "dontAsk".to_string(),
            "--no-session-persistence".to_string(),
        ]);
    } else {
        args.extend(["--permission-prompt-tool".to_string(), "stdio".to_string()]);
        if opts.plan_mode {
            args.extend(["--permission-mode".to_string(), "plan".to_string()]);
        }
        if let Some(resume) = opts
            .resume_session_id
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            args.extend(["--resume".to_string(), resume.to_string()]);
        }
    }

    if let Some(model) = opts
        .model
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        args.extend(["--model".to_string(), model.to_string()]);
    }

    args
}
