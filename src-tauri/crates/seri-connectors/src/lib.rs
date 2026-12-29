//! Scalable external integrations engine for Seri Desktop.
//!
//! Unifies MCP-backed SaaS connectors (Linear, Notion, GitHub, Sentry) and native
//! bidirectional chat bridges (Telegram, Slack, WhatsApp) under one declarative
//! `ConnectorDescriptor` registry and non-bypassable security pipeline.

pub mod auth;
pub mod descriptor;
pub mod error;
pub mod mcp_adapter;
pub mod presets;
pub mod registry;
pub mod runtime;
pub mod traits;

pub use auth::{
    discover_mcp_oauth_metadata, import_github_cli_token, run_mcp_oauth_pkce_flow,
    LocalImportOutcome, McpOAuthFlowOptions, McpOAuthFlowResult, OAuthDiscoveryMetadata,
};
pub use descriptor::{
    AuthFlowSpec, ConfigFieldSpec, ConfigFieldType, ConnectorAccountView, ConnectorAuthMode,
    ConnectorAuthProgressEvent, ConnectorBackendKind, ConnectorCapabilities, ConnectorCategory,
    ConnectorDescriptor, ConnectorHealthResult, ConnectorOverview, ConnectorStatus,
    ConnectorStatusChangedEvent, ConnectorToolView, SelectOption, SetupHelperAction,
    DEFAULT_CIMD_CLIENT_ID_URL, DEFAULT_OAUTH_CALLBACK_PATH, DEFAULT_OAUTH_LOOPBACK_PORT,
};
pub use error::ConnectorError;
pub use mcp_adapter::{McpBackedConnector, McpConnectorAccountConfig};
pub use presets::builtin_mcp_connectors;
pub use registry::ConnectorRegistry;
pub use runtime::{
    discover_project_connector_tools, wrap_connector_tool_output, ConnectorDiscoveryEnv,
    DiscoveredConnectorTool, ProjectConnectorTools,
};
pub use traits::{
    ApprovalRenderer, BoxFuture, ChannelAdapter, ChannelFormattingProfile, ChannelMarkdownDialect,
    ChannelSession, Connector, ConnectorContext, ConnectorToolResult, ConnectorToolSpec,
    DownloadedAttachment, InboundAttachmentKind, InboundAttachmentRef, InboundEnvelope,
    InboundEvent, OutboundButton, OutboundButtonStyle, OutboundMessage, OutboundTarget,
    RemoteApprovalAction, SentMessageReceipt, ToolAdapter, VerifiedIdentity,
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
            .register::<ConnectorAuthProgressEvent>();

        let exported = Typescript::default()
            .export(&types, PassthroughFormat)
            .unwrap();
        assert!(exported.contains("ConnectorDescriptor"));
        assert!(exported.contains("ConnectorOverview"));
        assert!(exported.contains("ConnectorAuthProgressEvent"));
    }
}
