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
                mcp_endpoint_aliases: vec![],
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
                mcp_endpoint_aliases: vec![],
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
                mcp_endpoint_aliases: vec![],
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
                mcp_endpoint_aliases: vec![],
                account_config_schema: vec![],
                binding_config_schema: vec![],
            },
            "https://mcp.sentry.dev/mcp",
            None,
        )),
        // 5. Vercel — Official Remote MCP (1-click OAuth 2.1 + API Token fallback)
        Arc::new(McpBackedConnector::new(
            ConnectorDescriptor {
                id: "vercel".to_string(),
                display_name: "Vercel".to_string(),
                tagline: "Inspect deployments, runtime logs, domains, and projects via Vercel MCP."
                    .to_string(),
                category: ConnectorCategory::DevOps,
                backend: ConnectorBackendKind::McpRemote,
                icon_key: "vercel".to_string(),
                docs_url: Some("https://vercel.com/docs/mcp/vercel-mcp".to_string()),
                capabilities: tools_only_caps(),
                auth_modes: vec![
                    ConnectorAuthMode {
                        id: "mcp-oauth".to_string(),
                        label: "1-Click OAuth".to_string(),
                        badge: Some("Recommended".to_string()),
                        description:
                            "Sign in with Vercel in your browser. Tokens stay in your OS Keychain."
                                .to_string(),
                        unlocked_capabilities: tools_only_caps(),
                        flow: AuthFlowSpec::McpOAuth {
                            mcp_endpoint_url: "https://mcp.vercel.com".to_string(),
                            readonly_endpoint_url: None,
                            fallback_scopes: vec![],
                            scopes_summary: vec![
                                "List projects, inspect deployments, and stream build or runtime logs"
                                    .to_string(),
                                "Mutating operations require Permission Gate approval".to_string(),
                            ],
                        },
                    },
                    ConnectorAuthMode {
                        id: "api-key".to_string(),
                        label: "Access Token".to_string(),
                        badge: None,
                        description: "Connect using a Vercel personal access token.".to_string(),
                        unlocked_capabilities: tools_only_caps(),
                        flow: AuthFlowSpec::SecretPaste {
                            helper_actions: vec![SetupHelperAction::OpenUrl {
                                label: "Create Vercel Token".to_string(),
                                url: "https://vercel.com/account/tokens".to_string(),
                            }],
                            numbered_hints: vec![
                                "Open Vercel Account Settings -> Tokens and create a scoped token."
                                    .to_string(),
                                "Paste the token below; Seri stores it in your OS Keychain."
                                    .to_string(),
                            ],
                            fields: vec![secret_token_field(
                                "token",
                                "Vercel Token",
                                "Paste Vercel access token...",
                                None,
                            )],
                            smart_prefix_routing: false,
                            requires_pairing_step: false,
                        },
                    },
                ],
                mcp_endpoint_aliases: vec![],
                account_config_schema: vec![],
                binding_config_schema: vec![],
            },
            "https://mcp.vercel.com",
            None,
        )),
        // 6. Cloudflare — Official Remote MCP (1-click OAuth 2.1)
        Arc::new(McpBackedConnector::new(
            ConnectorDescriptor {
                id: "cloudflare".to_string(),
                display_name: "Cloudflare".to_string(),
                tagline:
                    "Query Workers, D1, R2, KV, DNS records, and observability logs via Cloudflare MCP."
                        .to_string(),
                category: ConnectorCategory::DevOps,
                backend: ConnectorBackendKind::McpRemote,
                icon_key: "cloudflare".to_string(),
                docs_url: Some(
                    "https://developers.cloudflare.com/agents/model-context-protocol/mcp-servers-for-cloudflare/"
                        .to_string(),
                ),
                capabilities: tools_only_caps(),
                auth_modes: vec![ConnectorAuthMode {
                    id: "mcp-oauth".to_string(),
                    label: "1-Click OAuth".to_string(),
                    badge: Some("Recommended".to_string()),
                    description: "Authorize Cloudflare Remote MCP in your browser.".to_string(),
                    unlocked_capabilities: tools_only_caps(),
                    flow: AuthFlowSpec::McpOAuth {
                        mcp_endpoint_url: "https://mcp.cloudflare.com/mcp".to_string(),
                        readonly_endpoint_url: None,
                        fallback_scopes: vec![],
                        scopes_summary: vec![
                            "Inspect Workers, KV, D1, R2, DNS, and observability traces"
                                .to_string(),
                            "Write actions require Permission Gate approval".to_string(),
                        ],
                    },
                }],
                mcp_endpoint_aliases: vec![],
                account_config_schema: vec![],
                binding_config_schema: vec![],
            },
            "https://mcp.cloudflare.com/mcp",
            None,
        )),
        // 7. Supabase — Official Remote MCP (1-click OAuth 2.1 + Read-Only toggle)
        Arc::new(McpBackedConnector::new(
            ConnectorDescriptor {
                id: "supabase".to_string(),
                display_name: "Supabase".to_string(),
                tagline:
                    "Inspect Postgres schemas, run queries, and view Edge Function logs via Supabase MCP."
                        .to_string(),
                category: ConnectorCategory::DevOps,
                backend: ConnectorBackendKind::McpRemote,
                icon_key: "supabase".to_string(),
                docs_url: Some("https://supabase.com/docs/guides/getting-started/mcp".to_string()),
                capabilities: tools_only_caps(),
                auth_modes: vec![ConnectorAuthMode {
                    id: "mcp-oauth".to_string(),
                    label: "1-Click OAuth".to_string(),
                    badge: Some("Recommended".to_string()),
                    description:
                        "Sign in with Supabase in your browser with optional read-only mode."
                            .to_string(),
                    unlocked_capabilities: tools_only_caps(),
                    flow: AuthFlowSpec::McpOAuth {
                        mcp_endpoint_url: "https://mcp.supabase.com/mcp".to_string(),
                        readonly_endpoint_url: Some(
                            "https://mcp.supabase.com/mcp?read_only=true".to_string(),
                        ),
                        fallback_scopes: vec![],
                        scopes_summary: vec![
                            "Inspect tables, migrations, advisors, and logs".to_string(),
                            "Enable Read-Only to restrict queries to non-mutating SQL".to_string(),
                        ],
                    },
                }],
                mcp_endpoint_aliases: vec![],
                account_config_schema: vec![],
                binding_config_schema: vec![],
            },
            "https://mcp.supabase.com/mcp",
            Some("https://mcp.supabase.com/mcp?read_only=true".to_string()),
        )),
        // 8. PostHog — Official Remote MCP (1-click OAuth 2.1 + Personal API Key fallback)
        Arc::new(McpBackedConnector::new(
            ConnectorDescriptor {
                id: "posthog".to_string(),
                display_name: "PostHog".to_string(),
                tagline:
                    "Analyze product funnels, feature flags, experiments, and errors via PostHog MCP."
                        .to_string(),
                category: ConnectorCategory::Productivity,
                backend: ConnectorBackendKind::McpRemote,
                icon_key: "posthog".to_string(),
                docs_url: Some("https://posthog.com/docs/model-context-protocol".to_string()),
                capabilities: tools_only_caps(),
                auth_modes: vec![
                    ConnectorAuthMode {
                        id: "mcp-oauth".to_string(),
                        label: "1-Click OAuth".to_string(),
                        badge: Some("Recommended".to_string()),
                        description: "Sign in with PostHog in your browser.".to_string(),
                        unlocked_capabilities: tools_only_caps(),
                        flow: AuthFlowSpec::McpOAuth {
                            mcp_endpoint_url: "https://mcp.posthog.com/mcp".to_string(),
                            readonly_endpoint_url: None,
                            fallback_scopes: vec![],
                            scopes_summary: vec![
                                "Query insights, events, error tracking, and feature flags"
                                    .to_string(),
                            ],
                        },
                    },
                    ConnectorAuthMode {
                        id: "api-key".to_string(),
                        label: "Personal API Key".to_string(),
                        badge: None,
                        description: "Paste a PostHog personal API key (`phx_...`).".to_string(),
                        unlocked_capabilities: tools_only_caps(),
                        flow: AuthFlowSpec::SecretPaste {
                            helper_actions: vec![SetupHelperAction::OpenUrl {
                                label: "Create PostHog API Key".to_string(),
                                url: "https://app.posthog.com/settings/user-api-keys".to_string(),
                            }],
                            numbered_hints: vec![
                                "Open PostHog User Settings -> Personal API Keys and create a key."
                                    .to_string(),
                                "Paste the key (`phx_...`) below.".to_string(),
                            ],
                            fields: vec![secret_token_field(
                                "token",
                                "PostHog Personal API Key",
                                "phx_...",
                                Some("phx_"),
                            )],
                            smart_prefix_routing: true,
                            requires_pairing_step: false,
                        },
                    },
                ],
                mcp_endpoint_aliases: vec!["https://mcp-eu.posthog.com/mcp".to_string()],
                account_config_schema: vec![],
                binding_config_schema: vec![],
            },
            "https://mcp.posthog.com/mcp",
            None,
        )),
        // 9. Figma — Official Remote MCP (1-click OAuth 2.1)
        Arc::new(McpBackedConnector::new(
            ConnectorDescriptor {
                id: "figma".to_string(),
                display_name: "Figma".to_string(),
                tagline:
                    "Read design frames, variables, components, and specs directly via Figma MCP."
                        .to_string(),
                category: ConnectorCategory::Productivity,
                backend: ConnectorBackendKind::McpRemote,
                icon_key: "figma".to_string(),
                docs_url: Some(
                    "https://help.figma.com/hc/en-us/articles/32132100833559-Guide-to-the-Dev-Mode-MCP-Server"
                        .to_string(),
                ),
                capabilities: tools_only_caps(),
                auth_modes: vec![ConnectorAuthMode {
                    id: "mcp-oauth".to_string(),
                    label: "1-Click OAuth".to_string(),
                    badge: Some("Recommended".to_string()),
                    description: "Sign in with Figma in your browser to inspect frames and tokens."
                        .to_string(),
                    unlocked_capabilities: tools_only_caps(),
                    flow: AuthFlowSpec::McpOAuth {
                        mcp_endpoint_url: "https://mcp.figma.com/mcp".to_string(),
                        readonly_endpoint_url: None,
                        fallback_scopes: vec![],
                        scopes_summary: vec![
                            "Read selected Figma frames, design tokens, and component specs"
                                .to_string(),
                        ],
                    },
                }],
                mcp_endpoint_aliases: vec!["https://mcp.figma-gov.com/mcp".to_string()],
                account_config_schema: vec![],
                binding_config_schema: vec![],
            },
            "https://mcp.figma.com/mcp",
            None,
        )),
        // 10. Atlassian (Jira + Confluence) — Official Remote MCP (1-click OAuth 2.1)
        Arc::new(McpBackedConnector::new(
            ConnectorDescriptor {
                id: "atlassian".to_string(),
                display_name: "Atlassian".to_string(),
                tagline:
                    "Search and manage Jira issues and Confluence pages via Atlassian Rovo MCP."
                        .to_string(),
                category: ConnectorCategory::IssueTracking,
                backend: ConnectorBackendKind::McpRemote,
                icon_key: "atlassian".to_string(),
                docs_url: Some("https://www.atlassian.com/platform/remote-mcp-server".to_string()),
                capabilities: tools_only_caps(),
                auth_modes: vec![ConnectorAuthMode {
                    id: "mcp-oauth".to_string(),
                    label: "1-Click OAuth".to_string(),
                    badge: Some("Recommended".to_string()),
                    description: "Sign in with Atlassian for Jira and Confluence in your browser."
                        .to_string(),
                    unlocked_capabilities: tools_only_caps(),
                    flow: AuthFlowSpec::McpOAuth {
                        mcp_endpoint_url: "https://mcp.atlassian.com/v2/mcp".to_string(),
                        readonly_endpoint_url: None,
                        fallback_scopes: vec![],
                        scopes_summary: vec![
                            "Search and read Jira issues and Confluence pages".to_string(),
                            "Create or update tickets and pages with Permission Gate approval"
                                .to_string(),
                        ],
                    },
                }],
                mcp_endpoint_aliases: vec![],
                account_config_schema: vec![],
                binding_config_schema: vec![],
            },
            "https://mcp.atlassian.com/v2/mcp",
            None,
        )),
    ]
}
