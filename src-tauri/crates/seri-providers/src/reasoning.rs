use serde_json::{json, Value};

use crate::types::{ReasoningEffort, ReasoningSupport, ReasoningWireFormat};

pub fn applied_reasoning_effort(
    support: &ReasoningSupport,
    requested: ReasoningEffort,
) -> Option<ReasoningEffort> {
    match support {
        ReasoningSupport::None => None,
        ReasoningSupport::Toggle => match requested {
            ReasoningEffort::Off => Some(ReasoningEffort::Off),
            ReasoningEffort::Low
            | ReasoningEffort::Medium
            | ReasoningEffort::High
            | ReasoningEffort::Max => Some(ReasoningEffort::Medium),
        },
        ReasoningSupport::Effort { values } => {
            if values.contains(&requested) {
                Some(requested)
            } else {
                None
            }
        }
    }
}

pub fn build_reasoning_payload(
    wire: ReasoningWireFormat,
    support: &ReasoningSupport,
    requested: ReasoningEffort,
) -> Option<Value> {
    if wire == ReasoningWireFormat::None {
        return None;
    }

    let applied = applied_reasoning_effort(support, requested)?;

    if applied == ReasoningEffort::Off {
        return Some(match wire {
            ReasoningWireFormat::None => unreachable!(),
            ReasoningWireFormat::AnthropicThinking => {
                json!({ "thinking": { "type": "disabled" } })
            }
            ReasoningWireFormat::GoogleThinkingConfig => {
                json!({ "thinkingConfig": { "thinkingBudget": 0 } })
            }
            ReasoningWireFormat::OpenAiReasoningEffort => {
                json!({ "reasoning_effort": "none" })
            }
            ReasoningWireFormat::OpenRouterReasoning => {
                json!({ "reasoning": { "enabled": false } })
            }
            ReasoningWireFormat::VercelGateway => {
                json!({ "gateway": { "reasoningEffort": "none" } })
            }
        });
    }

    Some(match wire {
        ReasoningWireFormat::None => unreachable!(),
        ReasoningWireFormat::AnthropicThinking => {
            let budget_tokens = anthropic_budget_tokens(applied);
            json!({
                "thinking": {
                    "type": "enabled",
                    "budget_tokens": budget_tokens
                }
            })
        }
        ReasoningWireFormat::GoogleThinkingConfig => {
            json!({
                "thinkingConfig": {
                    "thinkingLevel": applied.as_str()
                }
            })
        }
        ReasoningWireFormat::OpenAiReasoningEffort => {
            json!({ "reasoning_effort": applied.as_str() })
        }
        ReasoningWireFormat::OpenRouterReasoning => match support {
            ReasoningSupport::Toggle => json!({ "reasoning": { "enabled": true } }),
            ReasoningSupport::Effort { .. } => {
                json!({ "reasoning": { "effort": applied.as_str() } })
            }
            ReasoningSupport::None => unreachable!(),
        },
        ReasoningWireFormat::VercelGateway => {
            json!({
                "gateway": {
                    "reasoningEffort": applied.as_str()
                }
            })
        }
    })
}

const fn anthropic_budget_tokens(effort: ReasoningEffort) -> u32 {
    match effort {
        ReasoningEffort::Off => 0,
        ReasoningEffort::Low => 4_000,
        ReasoningEffort::Medium => 10_000,
        ReasoningEffort::High => 20_000,
        ReasoningEffort::Max => 32_000,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn all_efforts() -> ReasoningSupport {
        ReasoningSupport::Effort {
            values: vec![
                ReasoningEffort::Off,
                ReasoningEffort::Low,
                ReasoningEffort::Medium,
                ReasoningEffort::High,
                ReasoningEffort::Max,
            ],
        }
    }

    #[test]
    fn applied_reasoning_effort_drops_illegal_tiers_and_maps_toggle() {
        assert_eq!(
            applied_reasoning_effort(&ReasoningSupport::None, ReasoningEffort::High),
            None
        );
        assert_eq!(
            applied_reasoning_effort(&ReasoningSupport::Toggle, ReasoningEffort::Off),
            Some(ReasoningEffort::Off)
        );
        assert_eq!(
            applied_reasoning_effort(&ReasoningSupport::Toggle, ReasoningEffort::High),
            Some(ReasoningEffort::Medium)
        );

        let limited = ReasoningSupport::Effort {
            values: vec![ReasoningEffort::Low, ReasoningEffort::High],
        };
        assert_eq!(
            applied_reasoning_effort(&limited, ReasoningEffort::Low),
            Some(ReasoningEffort::Low)
        );
        assert_eq!(
            applied_reasoning_effort(&limited, ReasoningEffort::Max),
            None
        );
        assert_eq!(
            applied_reasoning_effort(&limited, ReasoningEffort::Off),
            None
        );
    }

    #[test]
    fn builds_exact_payloads_for_all_five_wire_formats_when_enabled_and_off() {
        let support = all_efforts();

        assert_eq!(
            build_reasoning_payload(ReasoningWireFormat::None, &support, ReasoningEffort::High),
            None
        );

        assert_eq!(
            build_reasoning_payload(
                ReasoningWireFormat::AnthropicThinking,
                &support,
                ReasoningEffort::Low
            ),
            Some(json!({ "thinking": { "type": "enabled", "budget_tokens": 4000 } }))
        );
        assert_eq!(
            build_reasoning_payload(
                ReasoningWireFormat::AnthropicThinking,
                &support,
                ReasoningEffort::Medium
            ),
            Some(json!({ "thinking": { "type": "enabled", "budget_tokens": 10000 } }))
        );
        assert_eq!(
            build_reasoning_payload(
                ReasoningWireFormat::AnthropicThinking,
                &support,
                ReasoningEffort::High
            ),
            Some(json!({ "thinking": { "type": "enabled", "budget_tokens": 20000 } }))
        );
        assert_eq!(
            build_reasoning_payload(
                ReasoningWireFormat::AnthropicThinking,
                &support,
                ReasoningEffort::Max
            ),
            Some(json!({ "thinking": { "type": "enabled", "budget_tokens": 32000 } }))
        );
        assert_eq!(
            build_reasoning_payload(
                ReasoningWireFormat::AnthropicThinking,
                &support,
                ReasoningEffort::Off
            ),
            Some(json!({ "thinking": { "type": "disabled" } }))
        );

        assert_eq!(
            build_reasoning_payload(
                ReasoningWireFormat::GoogleThinkingConfig,
                &support,
                ReasoningEffort::High
            ),
            Some(json!({ "thinkingConfig": { "thinkingLevel": "high" } }))
        );
        assert_eq!(
            build_reasoning_payload(
                ReasoningWireFormat::GoogleThinkingConfig,
                &support,
                ReasoningEffort::Off
            ),
            Some(json!({ "thinkingConfig": { "thinkingBudget": 0 } }))
        );

        assert_eq!(
            build_reasoning_payload(
                ReasoningWireFormat::OpenAiReasoningEffort,
                &support,
                ReasoningEffort::Medium
            ),
            Some(json!({ "reasoning_effort": "medium" }))
        );
        assert_eq!(
            build_reasoning_payload(
                ReasoningWireFormat::OpenAiReasoningEffort,
                &support,
                ReasoningEffort::Off
            ),
            Some(json!({ "reasoning_effort": "none" }))
        );

        assert_eq!(
            build_reasoning_payload(
                ReasoningWireFormat::OpenRouterReasoning,
                &support,
                ReasoningEffort::High
            ),
            Some(json!({ "reasoning": { "effort": "high" } }))
        );
        assert_eq!(
            build_reasoning_payload(
                ReasoningWireFormat::OpenRouterReasoning,
                &ReasoningSupport::Toggle,
                ReasoningEffort::High
            ),
            Some(json!({ "reasoning": { "enabled": true } }))
        );
        assert_eq!(
            build_reasoning_payload(
                ReasoningWireFormat::OpenRouterReasoning,
                &support,
                ReasoningEffort::Off
            ),
            Some(json!({ "reasoning": { "enabled": false } }))
        );

        assert_eq!(
            build_reasoning_payload(
                ReasoningWireFormat::VercelGateway,
                &support,
                ReasoningEffort::Low
            ),
            Some(json!({ "gateway": { "reasoningEffort": "low" } }))
        );
        assert_eq!(
            build_reasoning_payload(
                ReasoningWireFormat::VercelGateway,
                &support,
                ReasoningEffort::Off
            ),
            Some(json!({ "gateway": { "reasoningEffort": "none" } }))
        );
    }
}
