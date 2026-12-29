use serde::{Deserialize, Serialize};
use seri_providers::{CostReport, TokenUsage};
use seri_storage::models::PlanRecord;

use crate::interrupt::InterruptRequest;
use crate::queue::QueuedAttachment;
use crate::subagents::SubagentStatus;
use crate::todo::TodoItem;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "kebab-case")]
pub enum DoneReason {
    NoToolCall,
    MaxIterations,
    Aborted,
    TimedOut,
    RepeatedDenials,
    DestructiveDenied,
    PlanSubmitted,
    ModelRefusal,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "kebab-case")]
pub enum DenialKind {
    Blocked,
    Declined,
    Hook,
    Containment,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, specta::Type)]
#[serde(
    tag = "type",
    rename_all = "kebab-case",
    rename_all_fields = "camelCase"
)]
pub enum TurnEvent {
    TextDelta {
        text: String,
    },
    ReasoningDelta {
        text: String,
    },
    ToolCall {
        call_id: String,
        name: String,
        arguments_json: String,
    },
    ToolResult {
        call_id: String,
        name: String,
        output_preview: String,
        is_error: bool,
    },
    PermissionDenied {
        call_id: String,
        name: String,
        kind: DenialKind,
        reason: String,
    },
    InterruptRequested {
        request: InterruptRequest,
    },
    InterruptResolved {
        interrupt_id: String,
    },
    PlanArtifact {
        plan: PlanRecord,
    },
    TodoUpdated {
        items: Vec<TodoItem>,
    },
    SubagentEvent {
        subagent_id: String,
        role: String,
        status: SubagentStatus,
        summary: String,
        usage: TokenUsage,
        cost: CostReport,
    },
    Compacted {
        window_start: u32,
        tokens_before: u32,
        tokens_after: u32,
    },
    CompactionHeld {
        remaining_turns: u32,
    },
    MessageTrimmed {
        seq: u32,
        tokens_after: u32,
    },
    Usage {
        usage: TokenUsage,
        cost: CostReport,
        served_provider: String,
        latency_ms: u32,
    },
    Retry {
        attempt: u32,
        reason: String,
    },
    Warning {
        message: String,
    },
    UserMessageInjected {
        id: String,
        text: String,
        attachments: Vec<QueuedAttachment>,
    },
    Done {
        reason: DoneReason,
        total_usage: TokenUsage,
        total_cost: CostReport,
    },
    Error {
        message: String,
    },
}

#[cfg(test)]
mod tests {
    use std::borrow::Cow;

    use super::*;
    use seri_providers::CostStatus;
    use specta::{datatype::DataType, Format, FormatError, Types};
    use specta_typescript::Typescript;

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
    fn turn_event_exports_cleanly_with_specta_typescript() {
        let types = Types::default()
            .register::<DoneReason>()
            .register::<DenialKind>()
            .register::<TurnEvent>();

        let exported = Typescript::default()
            .export(&types, PassthroughFormat)
            .unwrap();

        assert!(exported.contains("export type DoneReason"));
        assert!(exported.contains("export type DenialKind"));
        assert!(exported.contains("export type TurnEvent"));
        assert!(exported.contains("export type InterruptRequest"));
        assert!(exported.contains("export type PlanRecord"));
        assert!(exported.contains("export type TodoItem"));
        assert!(exported.contains("export type SubagentStatus"));
        assert!(exported.contains("export type TokenUsage"));
        assert!(exported.contains("export type CostReport"));
        assert!(exported.contains("arguments_json"));
        assert!(exported.contains("output_preview"));
        assert!(exported.contains("remaining_turns"));
        assert!(exported.contains("served_provider"));
        assert!(exported.contains("total_usage"));
        assert!(exported.contains("total_cost"));
        assert!(exported.contains("NoToolCall"));
        assert!(exported.contains("ModelRefusal"));
        assert!(exported.contains("Containment"));
    }

    #[test]
    fn turn_event_serde_roundtrips_kebab_case_tag_and_camel_case_fields() {
        let event = TurnEvent::Done {
            reason: DoneReason::NoToolCall,
            total_usage: TokenUsage {
                input_tokens: 120,
                output_tokens: 45,
                cache_read_tokens: 30,
                cache_write_tokens: 0,
            },
            total_cost: CostReport {
                amount_usd: Some(0.002),
                status: CostStatus::Estimated,
                source: "catalog_pricing".to_string(),
            },
        };
        let serialized = serde_json::to_value(&event).unwrap();
        assert_eq!(serialized["type"], "done");
        assert_eq!(serialized["reason"], "no-tool-call");
        assert_eq!(serialized["totalUsage"]["inputTokens"], 120);
        let roundtripped: TurnEvent = serde_json::from_value(serialized).unwrap();
        assert_eq!(roundtripped, event);

        let interrupt_event = TurnEvent::InterruptRequested {
            request: InterruptRequest::AskUser {
                interrupt_id: "int-42".to_string(),
                question: "Proceed?".to_string(),
                options: vec!["Yes".to_string()],
                allow_other: true,
                multi_select: false,
            },
        };
        let interrupt_json = serde_json::to_value(&interrupt_event).unwrap();
        assert_eq!(interrupt_json["type"], "interrupt-requested");
        assert_eq!(interrupt_json["request"]["kind"], "ask-user");
        assert_eq!(interrupt_json["request"]["interruptId"], "int-42");
        let interrupt_roundtrip: TurnEvent = serde_json::from_value(interrupt_json).unwrap();
        assert_eq!(interrupt_roundtrip, interrupt_event);

        let resolved_event = TurnEvent::InterruptResolved {
            interrupt_id: "int-42".to_string(),
        };
        let resolved_json = serde_json::to_value(&resolved_event).unwrap();
        assert_eq!(resolved_json["type"], "interrupt-resolved");
        assert_eq!(resolved_json["interruptId"], "int-42");
        let resolved_roundtrip: TurnEvent = serde_json::from_value(resolved_json).unwrap();
        assert_eq!(resolved_roundtrip, resolved_event);

        let subagent_event = TurnEvent::SubagentEvent {
            subagent_id: "call-1:0".to_string(),
            role: "explore".to_string(),
            status: SubagentStatus::Succeeded,
            summary: "Found 3 files".to_string(),
            usage: TokenUsage {
                input_tokens: 50,
                output_tokens: 10,
                cache_read_tokens: 0,
                cache_write_tokens: 0,
            },
            cost: CostReport {
                amount_usd: Some(0.0005),
                status: CostStatus::Estimated,
                source: "catalog_pricing".to_string(),
            },
        };
        let subagent_json = serde_json::to_value(&subagent_event).unwrap();
        assert_eq!(subagent_json["type"], "subagent-event");
        assert_eq!(subagent_json["subagentId"], "call-1:0");
        assert_eq!(subagent_json["status"], "succeeded");
        let subagent_roundtrip: TurnEvent = serde_json::from_value(subagent_json).unwrap();
        assert_eq!(subagent_roundtrip, subagent_event);
    }
}
