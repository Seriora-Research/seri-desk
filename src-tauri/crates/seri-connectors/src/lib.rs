//! Scalable external integrations engine for Seri Desktop.
//!
//! Unifies MCP-backed SaaS connectors (Linear, Notion, GitHub, Sentry) and native
//! bidirectional chat bridges (Telegram, Slack, WhatsApp) under one declarative
//! `ConnectorDescriptor` registry and non-bypassable security pipeline.

pub mod auth;
pub mod builtins;
pub mod descriptor;
pub mod error;
pub mod mcp_adapter;
pub mod presets;
pub mod registry;
pub mod runtime;
pub mod traits;
pub mod transport;

pub use auth::{
    discover_mcp_oauth_metadata, import_github_cli_token, import_google_workspace_cli_token,
    refresh_standard_oauth_token, run_mcp_oauth_pkce_flow, run_standard_oauth_pkce_flow,
    LocalImportOutcome, McpOAuthFlowOptions, McpOAuthFlowResult, OAuthDiscoveryMetadata,
    StandardOAuthPkceOptions,
};
pub use builtins::{
    builtin_native_connectors,
    discord::DiscordConnector,
    google_workspace::{
        google_workspace_scopes, resolve_google_oauth_client, GoogleWorkspaceAccountConfig,
        GoogleWorkspaceConnector, GoogleWorkspaceSecretRecord,
    },
    slack::SlackConnector,
    telegram::TelegramConnector,
    whatsapp::WhatsAppConnector,
};
pub use descriptor::{
    AuthFlowSpec, ConfigFieldSpec, ConfigFieldType, ConnectorAccountView, ConnectorAuthMode,
    ConnectorAuthProgressEvent, ConnectorBackendKind, ConnectorCapabilities, ConnectorCategory,
    ConnectorDescriptor, ConnectorHealthResult, ConnectorOverview, ConnectorStatus,
    ConnectorStatusChangedEvent, ConnectorToolView, SelectOption, SetupHelperAction,
    DEFAULT_CIMD_CLIENT_ID_URL, DEFAULT_OAUTH_CALLBACK_PATH, DEFAULT_OAUTH_LOOPBACK_PORT,
};
pub use error::ConnectorError;
pub use mcp_adapter::{
    custom_mcp_server_name, extract_primary_token, infer_tool_read_only,
    infer_tool_read_only_with_schema, McpBackedConnector, McpConnectorAccountConfig,
    CUSTOM_MCP_CONNECTOR_PREFIX,
};
pub use presets::builtin_mcp_connectors;
pub use registry::ConnectorRegistry;
pub use runtime::{
    deliver_proactive_message, discover_connector_tools_for_accounts,
    discover_project_connector_tools, discover_session_connector_tools,
    parse_pairing_code_from_message, parse_text_approval_command, sanitize_outbound_text,
    split_markdown_chunks, wrap_connector_tool_output, ApprovalBridge, BridgeRoutingPolicy,
    BridgedTurnRequest, BridgedTurnResult, ChatBridgeSupervisor, ConnectorDiscoveryEnv,
    ConnectorToolScopeFilter, DiscoveredConnectorTool, OutboundReplySink, PairingChallengeView,
    PairingRegistry, PendingPairingCandidate, ProjectConnectorTools, TurnDispatchBridge,
};
pub use traits::{
    ApprovalRenderer, BoxFuture, ChannelAdapter, ChannelFormattingProfile, ChannelMarkdownDialect,
    ChannelSession, Connector, ConnectorContext, ConnectorToolResult, ConnectorToolSpec,
    DownloadedAttachment, InboundAttachmentKind, InboundAttachmentRef, InboundEnvelope,
    InboundEvent, OutboundButton, OutboundButtonStyle, OutboundMessage, OutboundTarget,
    RemoteApprovalAction, SentMessageReceipt, ToolAdapter, VerifiedIdentity,
};
pub use transport::{
    detect_wake_jump, now_ms, run_long_poll_loop, run_websocket_loop, BackoffState,
    LongPollOutcome, WsFrameControl, WsUrlOutcome,
};

#[cfg(test)]
mod specta_tests {
    use std::borrow::Cow;

    use specta::{datatype::DataType, Format, FormatError, Types};
    use specta_typescript::Typescript;

    use super::*;

    struct PassthroughFormat;

    impl Format for PassthroughFormat {
        fn map_types(&'_ self, types: &Types) -> Result<Cow<'_, Types>, FormatError> {
            Ok(Cow::Owned(types.clone()))
        }

        fn map_type(
            &'_ self,
            _types: &Types,
            dt: &DataType,
        ) -> Result<Cow<'_, DataType>, FormatError> {
            Ok(Cow::Owned(dt.clone()))
        }
    }

    #[test]
    fn connector_types_export_cleanly_with_specta() {
        let types = Types::default()
            .register::<ConnectorDescriptor>()
            .register::<ConnectorOverview>()
            .register::<ConnectorAccountView>()
            .register::<ConnectorToolView>()
            .register::<ConnectorHealthResult>()
            .register::<ConnectorStatusChangedEvent>()
            .register::<ConnectorAuthProgressEvent>()
            .register::<PairingChallengeView>()
            .register::<PendingPairingCandidate>();

        let exported = Typescript::default()
            .export(&types, PassthroughFormat)
            .unwrap();
        assert!(exported.contains("ConnectorDescriptor"));
        assert!(exported.contains("ConnectorOverview"));
        assert!(exported.contains("ConnectorAuthProgressEvent"));
        assert!(exported.contains("PairingChallengeView"));
        assert!(exported.contains("PendingPairingCandidate"));
    }
}
