pub mod approval_bridge;
pub mod outbound;
pub mod pairing;
pub mod supervisor;
pub mod tool_provider;

pub use approval_bridge::{parse_text_approval_command, ApprovalBridge};
pub use outbound::{
    deliver_proactive_message, sanitize_outbound_text, split_markdown_chunks, OutboundReplySink,
};
pub use pairing::{
    parse_pairing_code_from_message, PairingChallengeView, PairingRegistry, PendingPairingCandidate,
};
pub use supervisor::{
    BridgeRoutingPolicy, BridgedTurnRequest, BridgedTurnResult, ChatBridgeSupervisor,
    TurnDispatchBridge,
};
pub use tool_provider::{
    discover_connector_tools_for_accounts, discover_project_connector_tools,
    discover_session_connector_tools, wrap_connector_tool_output, ConnectorDiscoveryEnv,
    ConnectorToolScopeFilter, DiscoveredConnectorTool, ProjectConnectorTools,
};
