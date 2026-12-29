use std::sync::Arc;

use crate::descriptor::{
    AuthFlowSpec, ConfigFieldSpec, ConfigFieldType, ConnectorAuthMode, ConnectorBackendKind,
    ConnectorCapabilities, ConnectorCategory, ConnectorDescriptor, SetupHelperAction,
};
use crate::mcp_adapter::McpBackedConnector;
use crate::traits::Connector;

fn tools_only_caps() -> ConnectorCapabilities {
    ConnectorCapabilities {
        tools: true,
        ..ConnectorCapabilities::default()
    }
}

fn secret_token_field(
    key: &str,
    label: &str,
    placeholder: &str,
    prefix_hint: Option<&str>,
) -> ConfigFieldSpec {
    ConfigFieldSpec {
        key: key.to_string(),
        label: label.to_string(),
        description: None,
        field_type: ConfigFieldType::Secret,
        required: true,
        placeholder: Some(placeholder.to_string()),
        default_value: None,
        prefix_hint: prefix_hint.map(ToOwned::to_owned),
    }
}

/// Declarative first-class Remote MCP connectors.
/// Adding a new SaaS integration (e.g. Jira, Asana, Figma) is ~25 lines here with zero frontend code.
pub fn builtin_mcp_connectors() -> Vec<Arc<dyn Connector>> {
    vec![
        // 1. Linear — Official Remote MCP (1-click OAuth 2.1 CIMD/DCR + API key fallback)
        Arc::new(McpBackedConnector::new(
            ConnectorDescriptor {
                id: "linear".to_string(),
                display_name: "Linear".to_string(),
                tagline: "Search, triage, create, and update issues & cycles via Linear MCP."
                    .to_string(),
                category: ConnectorCategory::IssueTracking,
                backend: ConnectorBackendKind::McpRemote,
                icon_key: "linear".to_string(),
                docs_url: Some("https://linear.app/docs/mcp".to_string()),
                capabilities: tools_only_caps(),
                auth_modes: vec![
                    ConnectorAuthMode {
                        id: "mcp-oauth".to_string(),
                        label: "1-Click OAuth".to_string(),
                        badge: Some("Recommended".to_string()),
                        description:
                            "Sign in with Linear in your browser. Tokens stay in your OS Keychain."
                                .to_string(),
                        unlocked_capabilities: tools_only_caps(),
                        flow: AuthFlowSpec::McpOAuth {
                            mcp_endpoint_url: "https://mcp.linear.app/mcp".to_string(),
                            readonly_endpoint_url: Some(
                                "https://mcp.linear.app/mcp/readonly".to_string(),
                            ),
                            fallback_scopes: vec![],
                            scopes_summary: vec![
                                "Search and read issues, projects, and comments".to_string(),
                                "Create or update issues when approved by your Permission Gate"
                                    .to_string(),
                            ],
                        },
                    },
                    ConnectorAuthMode {
                        id: "api-key".to_string(),
                        label: "Personal API Key".to_string(),
                        badge: None,
                        description: "Paste a Linear personal API key (`lin_api_...`).".to_string(),
                        unlocked_capabilities: tools_only_caps(),
                        flow: AuthFlowSpec::SecretPaste {
                            helper_actions: vec![SetupHelperAction::OpenUrl {
                                label: "Create Linear API Key".to_string(),
                                url: "https://linear.app/settings/account/security".to_string(),
                            }],
                            numbered_hints: vec![
                                "Open Linear Settings -> Security & access -> Personal API keys."
                                    .to_string(),
                                "Create a key for Seri Desktop and paste it below.".to_string(),
                            ],
                            fields: vec![secret_token_field(
                                "token",
                                "Linear API Key",
                                "lin_api_...",
                                Some("lin_api_"),
                            )],
                            smart_prefix_routing: true,
                            requires_pairing_step: false,
                        },
                    },
                ],
                account_config_schema: vec![],
                binding_config_schema: vec![],
            },
            "https://mcp.linear.app/mcp",
            Some("https://mcp.linear.app/mcp/readonly".to_string()),
        )),
        // 2. Notion — Official Remote MCP (1-click OAuth 2.1 CIMD/DCR)
        Arc::new(McpBackedConnector::new(
            ConnectorDescriptor {
                id: "notion".to_string(),
                display_name: "Notion".to_string(),
                tagline: "Search pages, query databases, and draft docs via Notion MCP."
                    .to_string(),
                category: ConnectorCategory::Knowledge,
                backend: ConnectorBackendKind::McpRemote,
                icon_key: "notion".to_string(),
                docs_url: Some("https://developers.notion.com/docs/mcp".to_string()),
                capabilities: tools_only_caps(),
                auth_modes: vec![
                    ConnectorAuthMode {
                        id: "mcp-oauth".to_string(),
                        label: "1-Click OAuth".to_string(),
                        badge: Some("Recommended".to_string()),
                        description: "Choose which Notion pages Seri can access in your browser."
                            .to_string(),
                        unlocked_capabilities: tools_only_caps(),
                        flow: AuthFlowSpec::McpOAuth {
                            mcp_endpoint_url: "https://mcp.notion.com/mcp".to_string(),
                            readonly_endpoint_url: None,
                            fallback_scopes: vec![],
                            scopes_summary: vec![
                                "Read and search only the Notion pages you grant".to_string(),
                                "Create or update pages when approved by your Permission Gate"
                                    .to_string(),
                            ],
                        },
                    },
                    ConnectorAuthMode {
                        id: "api-key".to_string(),
                        label: "Integration Token".to_string(),
                        badge: None,
                        description: "Connect using a Notion internal integration token."
                            .to_string(),
                        unlocked_capabilities: tools_only_caps(),
                        flow: AuthFlowSpec::SecretPaste {
                            helper_actions: vec![SetupHelperAction::OpenUrl {
                                label: "Open Notion Integrations".to_string(),
                                url: "https://www.notion.so/profile/integrations".to_string(),
                            }],
                            numbered_hints: vec![
                                "Create an internal integration in Notion and share target pages with it."
                                    .to_string(),
                                "Paste the integration token (`ntn_...`) below.".to_string(),
                            ],
                            fields: vec![secret_token_field(
                                "token",
                                "Notion Token",
                                "ntn_...",
                                Some("ntn_"),
                            )],
                            smart_prefix_routing: true,
                            requires_pairing_step: false,
                        },
                    },
                ],
                account_config_schema: vec![],
                binding_config_schema: vec![],
            },
            "https://mcp.notion.com/mcp",
            None,
        )),
        // 3. GitHub — 1-Click OAuth / 1-Click Local `gh` CLI Import / PAT
        Arc::new(McpBackedConnector::new(
            ConnectorDescriptor {
                id: "github".to_string(),
                display_name: "GitHub".to_string(),
                tagline: "Inspect pull requests, issues, CI runs, and code via GitHub MCP."
                    .to_string(),
                category: ConnectorCategory::DevOps,
                backend: ConnectorBackendKind::McpRemote,
                icon_key: "github".to_string(),
                docs_url: Some("https://github.com/github/github-mcp-server".to_string()),
                capabilities: tools_only_caps(),
                auth_modes: vec![
                    ConnectorAuthMode {
                        id: "local-import".to_string(),
                        label: "Import from gh CLI".to_string(),
                        badge: Some("1-Click".to_string()),
                        description:
                            "Reuse your existing authenticated GitHub CLI session locally."
                                .to_string(),
                        unlocked_capabilities: tools_only_caps(),
                        flow: AuthFlowSpec::LocalImport {
                            source_label: "GitHub CLI (gh)".to_string(),
                            command_hint: "gh auth token".to_string(),
                            description: "Reads your local `gh` auth token and saves it in your OS Keychain."
                                .to_string(),
                        },
                    },
                    ConnectorAuthMode {
                        id: "mcp-oauth".to_string(),
                        label: "Browser OAuth".to_string(),
                        badge: None,
                        description: "Authorize GitHub MCP in your browser.".to_string(),
                        unlocked_capabilities: tools_only_caps(),
                        flow: AuthFlowSpec::McpOAuth {
                            mcp_endpoint_url: "https://api.githubcopilot.com/mcp/".to_string(),
                            readonly_endpoint_url: None,
                            fallback_scopes: vec![],
                            scopes_summary: vec![
                                "Read repositories, pull requests, and issues".to_string(),
                                "Comment or open PRs only with Permission Gate approval"
                                    .to_string(),
                            ],
                        },
                    },
                    ConnectorAuthMode {
                        id: "api-key".to_string(),
                        label: "Personal Access Token".to_string(),
                        badge: None,
                        description: "Connect with a fine-grained GitHub PAT.".to_string(),
                        unlocked_capabilities: tools_only_caps(),
                        flow: AuthFlowSpec::SecretPaste {
                            helper_actions: vec![SetupHelperAction::OpenUrl {
                                label: "Generate GitHub Token".to_string(),
                                url: "https://github.com/settings/personal-access-tokens/new"
                                    .to_string(),
                            }],
                            numbered_hints: vec![
                                "Create a fine-grained token with the repositories you want Seri to inspect."
                                    .to_string(),
                                "Paste the token (`github_pat_...` or `ghp_...`) below.".to_string(),
                            ],
                            fields: vec![secret_token_field(
                                "token",
                                "GitHub PAT",
                                "github_pat_...",
                                Some("github_pat_"),
                            )],
                            smart_prefix_routing: true,
                            requires_pairing_step: false,
                        },
                    },
                ],
                account_config_schema: vec![],
                binding_config_schema: vec![],
            },
            "https://api.githubcopilot.com/mcp/",
            None,
        )),
        // 4. Sentry — Official Remote MCP
        Arc::new(McpBackedConnector::new(
            ConnectorDescriptor {
                id: "sentry".to_string(),
                display_name: "Sentry".to_string(),
                tagline: "Investigate production stack traces, issues, and releases via Sentry MCP."
                    .to_string(),
                category: ConnectorCategory::DevOps,
                backend: ConnectorBackendKind::McpRemote,
                icon_key: "sentry".to_string(),
                docs_url: Some("https://docs.sentry.io/product/sentry-mcp/".to_string()),
                capabilities: tools_only_caps(),
                auth_modes: vec![ConnectorAuthMode {
                    id: "mcp-oauth".to_string(),
                    label: "1-Click OAuth".to_string(),
                    badge: Some("Recommended".to_string()),
                    description: "Sign in with Sentry in your browser.".to_string(),
                    unlocked_capabilities: tools_only_caps(),
                    flow: AuthFlowSpec::McpOAuth {
                        mcp_endpoint_url: "https://mcp.sentry.dev/mcp".to_string(),
                        readonly_endpoint_url: None,
                        fallback_scopes: vec![],
                        scopes_summary: vec![
                            "Query Sentry issues, events, and stack traces".to_string(),
                        ],
                    },
                }],
                account_config_schema: vec![],
                binding_config_schema: vec![],
            },
            "https://mcp.sentry.dev/mcp",
            None,
        )),
    ]
}
