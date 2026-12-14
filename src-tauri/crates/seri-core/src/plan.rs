use std::collections::{HashMap, HashSet};

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use seri_providers::ToolDefinition;
use seri_storage::models::CreatePlanInput;
use seri_storage::Database;
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

use crate::error::CoreError;
use crate::events::TurnEvent;
use crate::interrupt::{
    InterruptGate, InterruptRequest, InterruptResponse, PlanQuestionAnswer, PlanQuestionPrompt,
};
use crate::loop_engine::ToolExecutionOutcome;

pub const ASK_USER_TOOL_NAME: &str = "ask_user";
pub const ASK_PLAN_QUESTIONS_TOOL_NAME: &str = "ask_plan_questions";
pub const SUBMIT_PLAN_TOOL_NAME: &str = "submit_plan";

pub const MIN_ASK_CHOICES: usize = 2;
pub const MAX_ASK_CHOICES: usize = 6;
pub const MIN_PLAN_QUESTIONS: usize = 1;
pub const MAX_PLAN_QUESTIONS: usize = 3;

pub const PLAN_MODE_OVERLAY: &str = "\
# Plan Mode (Read-Only)
You are currently in Plan Mode. File mutations and shell execution are disabled.
Inspect the relevant files, workspace, or web context with read-only tools first — never ask questions you can answer by inspecting what is already available.
If key preferences, scope, or trade-offs remain genuinely ambiguous, call `ask_plan_questions` with 1 to 3 concise questions (2 to 6 distinct options each, putting your recommended option first).
When ready, call `submit_plan` with a clear title and an actionable Markdown plan covering goal, findings/constraints, concrete steps, risks, and verification. Calling `submit_plan` ends the planning turn so the user can review and approve before execution begins.";

pub const ASK_USER_OVERLAY: &str = "\
# Asking the user
Investigate first using your tools before asking. Use `ask_user` only when a concrete preference, trade-off, or high-impact decision cannot be inferred from local state or prior context.
Offer 2 to 6 distinct, concise choices (putting your recommended default first when appropriate). Always inspect the returned JSON `outcome` (`picked`, `other`, `cancelled`, or `invalid`) before proceeding.";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AskUserArgs {
    pub question: String,
    pub choices: Vec<String>,
    pub allow_other: bool,
    pub multi_select: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SubmitPlanArgs {
    pub title: String,
    pub markdown: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "outcome", rename_all = "kebab-case")]
pub enum AskUserOutcome {
    Picked {
        choice: String,
        choices: Vec<String>,
    },
    Other {
        text: String,
    },
    Cancelled,
    Invalid {
        issues: Vec<String>,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ValidatedPlanAnswer {
    pub id: String,
    pub selected: Vec<String>,
    pub other_text: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "outcome", rename_all = "kebab-case")]
pub enum PlanQuestionsOutcome {
    Picked { answers: Vec<ValidatedPlanAnswer> },
    Other { answers: Vec<ValidatedPlanAnswer> },
    Cancelled,
    Invalid { issues: Vec<String> },
}

pub fn is_plan_mode_tool(name: &str) -> bool {
    matches!(
        name,
        ASK_USER_TOOL_NAME | ASK_PLAN_QUESTIONS_TOOL_NAME | SUBMIT_PLAN_TOOL_NAME
    )
}

pub fn ask_user_tool_definition() -> ToolDefinition {
    ToolDefinition {
        name: ASK_USER_TOOL_NAME.to_string(),
        description: "Ask the user a structured multiple-choice question (2 to 6 unique choices) and wait for their reply.".to_string(),
        parameters: json!({
            "type": "object",
            "properties": {
                "question": {
                    "type": "string",
                    "description": "Concise question to present to the user."
                },
                "choices": {
                    "type": "array",
                    "description": "2 to 6 distinct non-empty choice labels.",
                    "minItems": MIN_ASK_CHOICES,
                    "maxItems": MAX_ASK_CHOICES,
                    "items": { "type": "string" }
                },
                "allow_other": {
                    "type": "boolean",
                    "description": "Whether the user may enter a custom free-text response (default true)."
                },
                "multi_select": {
                    "type": "boolean",
                    "description": "Whether the user may select multiple choices (default false)."
                }
            },
            "required": ["question", "choices"],
            "additionalProperties": false
        }),
    }
}

pub fn ask_plan_questions_tool_definition() -> ToolDefinition {
    ToolDefinition {
        name: ASK_PLAN_QUESTIONS_TOOL_NAME.to_string(),
        description: "Ask 1 to 3 clarifying multiple-choice questions before finalizing a plan."
            .to_string(),
        parameters: json!({
            "type": "object",
            "properties": {
                "questions": {
                    "type": "array",
                    "description": "1 to 3 clarifying questions.",
                    "minItems": MIN_PLAN_QUESTIONS,
                    "maxItems": MAX_PLAN_QUESTIONS,
                    "items": {
                        "type": "object",
                        "properties": {
                            "id": {
                                "type": "string",
                                "description": "Unique identifier for this question."
                            },
                            "question": {
                                "type": "string",
                                "description": "Clarifying question text."
                            },
                            "options": {
                                "type": "array",
                                "description": "2 to 6 distinct non-empty option labels.",
                                "minItems": MIN_ASK_CHOICES,
                                "maxItems": MAX_ASK_CHOICES,
                                "items": { "type": "string" }
                            },
                            "allow_other": {
                                "type": "boolean",
                                "description": "Whether custom free-text input is allowed (default true)."
                            },
                            "multi_select": {
                                "type": "boolean",
                                "description": "Whether multiple options may be picked (default false)."
                            }
                        },
                        "required": ["id", "question", "options"],
                        "additionalProperties": false
                    }
                }
            },
            "required": ["questions"],
            "additionalProperties": false
        }),
    }
}

pub fn submit_plan_tool_definition() -> ToolDefinition {
    ToolDefinition {
        name: SUBMIT_PLAN_TOOL_NAME.to_string(),
        description: "Submit the completed Markdown implementation plan for user review and end the planning turn.".to_string(),
        parameters: json!({
            "type": "object",
            "properties": {
                "title": {
                    "type": "string",
                    "description": "Short title summarizing the plan."
                },
                "markdown": {
                    "type": "string",
                    "description": "Complete actionable plan written in Markdown."
                }
            },
            "required": ["title", "markdown"],
            "additionalProperties": false
        }),
    }
}

pub fn strip_mutating_tool_definitions<F>(
    defs: Vec<ToolDefinition>,
    is_read_only: F,
) -> Vec<ToolDefinition>
where
    F: Fn(&str) -> bool,
{
    defs.into_iter()
        .filter(|def| is_read_only(&def.name) || is_plan_mode_tool(&def.name))
        .collect()
}

pub fn plan_mode_tool_definitions<F>(
    base_defs: Vec<ToolDefinition>,
    is_read_only: F,
) -> Vec<ToolDefinition>
where
    F: Fn(&str) -> bool,
{
    let mut defs = strip_mutating_tool_definitions(base_defs, is_read_only);
    let mut seen: HashSet<String> = defs.iter().map(|d| d.name.clone()).collect();
    for extra in [
        ask_user_tool_definition(),
        ask_plan_questions_tool_definition(),
        submit_plan_tool_definition(),
    ] {
        if seen.insert(extra.name.clone()) {
            defs.push(extra);
        }
    }
    defs
}

pub fn parse_ask_user_args(args: &Value) -> Result<AskUserArgs, Vec<String>> {
    let Some(obj) = args.as_object() else {
        return Err(vec!["ask_user arguments must be a JSON object".to_string()]);
    };

    let mut issues = Vec::new();

    let question = obj
        .get("question")
        .or_else(|| obj.get("prompt"))
        .and_then(Value::as_str)
        .map(str::trim)
        .unwrap_or("");
    if question.is_empty() {
        issues.push("question is empty".to_string());
    }

    let raw_choices = obj.get("choices").or_else(|| obj.get("options"));
    let choices = parse_choice_list(raw_choices, "choices", &mut issues);

    let allow_other = parse_optional_bool(obj, "allow_other", "allowOther", true, &mut issues);
    let multi_select = parse_optional_bool(obj, "multi_select", "multiSelect", false, &mut issues);

    if !issues.is_empty() {
        return Err(issues);
    }

    Ok(AskUserArgs {
        question: question.to_string(),
        choices,
        allow_other,
        multi_select,
    })
}

pub fn parse_plan_questions_args(args: &Value) -> Result<Vec<PlanQuestionPrompt>, Vec<String>> {
    let Some(obj) = args.as_object() else {
        return Err(vec![
            "ask_plan_questions arguments must be a JSON object".to_string()
        ]);
    };

    let Some(raw_questions) = obj.get("questions").and_then(Value::as_array) else {
        return Err(vec!["questions must be an array".to_string()]);
    };

    let mut issues = Vec::new();
    if !(MIN_PLAN_QUESTIONS..=MAX_PLAN_QUESTIONS).contains(&raw_questions.len()) {
        issues.push(format!(
            "questions must contain {MIN_PLAN_QUESTIONS} to {MAX_PLAN_QUESTIONS} items"
        ));
        return Err(issues);
    }

    let mut prompts = Vec::with_capacity(raw_questions.len());
    let mut seen_ids = HashSet::with_capacity(raw_questions.len());

    for (index, item) in raw_questions.iter().enumerate() {
        let Some(q_obj) = item.as_object() else {
            issues.push(format!("questions[{index}] must be an object"));
            continue;
        };

        let id = q_obj
            .get("id")
            .and_then(Value::as_str)
            .map(str::trim)
            .unwrap_or("");
        if id.is_empty() {
            issues.push(format!("questions[{index}].id is empty"));
        } else if !seen_ids.insert(id.to_string()) {
            issues.push(format!("duplicate question id '{id}'"));
        }

        let question = q_obj
            .get("question")
            .or_else(|| q_obj.get("prompt"))
            .and_then(Value::as_str)
            .map(str::trim)
            .unwrap_or("");
        if question.is_empty() {
            issues.push(format!("questions[{index}].question is empty"));
        }

        let raw_options = q_obj.get("options").or_else(|| q_obj.get("choices"));
        let options = parse_choice_list(
            raw_options,
            &format!("questions[{index}].options"),
            &mut issues,
        );

        let allow_other =
            parse_optional_bool(q_obj, "allow_other", "allowOther", true, &mut issues);
        let multi_select =
            parse_optional_bool(q_obj, "multi_select", "multiSelect", false, &mut issues);

        prompts.push(PlanQuestionPrompt {
            id: id.to_string(),
            question: question.to_string(),
            options,
            allow_other,
            multi_select,
        });
    }

    if !issues.is_empty() {
        return Err(issues);
    }

    Ok(prompts)
}

pub fn parse_submit_plan_args(args: &Value) -> Result<SubmitPlanArgs, Vec<String>> {
    let Some(obj) = args.as_object() else {
        return Err(vec![
            "submit_plan arguments must be a JSON object".to_string()
        ]);
    };

    let mut issues = Vec::new();
    let title = obj
        .get("title")
        .and_then(Value::as_str)
        .map(str::trim)
        .unwrap_or("");
    if title.is_empty() {
        issues.push("title is empty".to_string());
    }

    let markdown = obj
        .get("markdown")
        .and_then(Value::as_str)
        .map(str::trim)
        .unwrap_or("");
    if markdown.is_empty() {
        issues.push("markdown is empty".to_string());
    }

    if !issues.is_empty() {
        return Err(issues);
    }

    Ok(SubmitPlanArgs {
        title: title.to_string(),
        markdown: markdown.to_string(),
    })
}

pub fn validate_ask_user_reply(
    args: &AskUserArgs,
    selected: &[String],
    other_text: Option<&str>,
    cancelled: bool,
) -> AskUserOutcome {
    if cancelled {
        return AskUserOutcome::Cancelled;
    }

    let trimmed_other = other_text
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(ToOwned::to_owned);

    if selected.is_empty() {
        return match trimmed_other {
            Some(text) if args.allow_other => AskUserOutcome::Other { text },
            Some(_) => AskUserOutcome::Invalid {
                issues: vec!["other is not allowed".to_string()],
            },
            None => AskUserOutcome::Invalid {
                issues: vec!["no choice or custom answer was provided".to_string()],
            },
        };
    }

    if trimmed_other.is_some() && !args.allow_other {
        return AskUserOutcome::Invalid {
            issues: vec!["other is not allowed".to_string()],
        };
    }

    if !args.multi_select && selected.len() > 1 {
        return AskUserOutcome::Invalid {
            issues: vec!["multiple selections are not allowed".to_string()],
        };
    }

    let mut normalized = Vec::with_capacity(selected.len());
    let mut seen = HashSet::with_capacity(selected.len());
    for raw in selected {
        let choice = raw.trim();
        if !args.choices.iter().any(|allowed| allowed == choice) {
            return AskUserOutcome::Invalid {
                issues: vec![format!("picked choice '{choice}' is not in the list")],
            };
        }
        if !seen.insert(choice.to_string()) {
            return AskUserOutcome::Invalid {
                issues: vec![format!("duplicate picked choice '{choice}'")],
            };
        }
        normalized.push(choice.to_string());
    }

    if let Some(text) = trimmed_other {
        if !args.multi_select {
            return AskUserOutcome::Invalid {
                issues: vec![
                    "cannot combine picked choice and other text in single-select mode".to_string(),
                ],
            };
        }
        normalized.push(text);
    }

    let first = normalized[0].clone();
    AskUserOutcome::Picked {
        choice: first,
        choices: normalized,
    }
}

pub fn validate_plan_questions_reply(
    prompts: &[PlanQuestionPrompt],
    answers: &[PlanQuestionAnswer],
    cancelled: bool,
) -> PlanQuestionsOutcome {
    if cancelled {
        return PlanQuestionsOutcome::Cancelled;
    }

    let prompt_map: HashMap<&str, &PlanQuestionPrompt> =
        prompts.iter().map(|p| (p.id.as_str(), p)).collect();
    let mut seen_ids = HashSet::with_capacity(answers.len());
    let mut validated = Vec::with_capacity(answers.len());
    let mut issues = Vec::new();
    let mut any_other = false;

    for answer in answers {
        let id = answer.id.trim();
        let Some(prompt) = prompt_map.get(id) else {
            issues.push(format!("unknown question id '{id}'"));
            continue;
        };
        if !seen_ids.insert(id.to_string()) {
            issues.push(format!("duplicate answer for question '{id}'"));
            continue;
        }

        let trimmed_other = answer
            .other_text
            .as_deref()
            .map(str::trim)
            .filter(|v| !v.is_empty())
            .map(ToOwned::to_owned);

        if answer.selected.is_empty() && trimmed_other.is_none() {
            issues.push(format!("question '{id}' has no answer"));
            continue;
        }

        if trimmed_other.is_some() && !prompt.allow_other {
            issues.push(format!("question '{id}' does not allow custom other text"));
            continue;
        }

        if !prompt.multi_select && answer.selected.len() > 1 {
            issues.push(format!(
                "question '{id}' does not allow multiple selections"
            ));
            continue;
        }

        if !prompt.multi_select && !answer.selected.is_empty() && trimmed_other.is_some() {
            issues.push(format!(
                "question '{id}' cannot combine picked option and other text in single-select mode"
            ));
            continue;
        }

        let mut normalized_selected = Vec::with_capacity(answer.selected.len());
        let mut seen_choices = HashSet::with_capacity(answer.selected.len());
        let mut choice_failed = false;
        for raw in &answer.selected {
            let choice = raw.trim();
            if !prompt.options.iter().any(|opt| opt == choice) {
                issues.push(format!(
                    "question '{id}': picked choice '{choice}' is not in the offered options"
                ));
                choice_failed = true;
                break;
            }
            if !seen_choices.insert(choice.to_string()) {
                issues.push(format!("question '{id}': duplicate choice '{choice}'"));
                choice_failed = true;
                break;
            }
            normalized_selected.push(choice.to_string());
        }
        if choice_failed {
            continue;
        }

        if trimmed_other.is_some() {
            any_other = true;
        }

        validated.push(ValidatedPlanAnswer {
            id: id.to_string(),
            selected: normalized_selected,
            other_text: trimmed_other,
        });
    }

    for prompt in prompts {
        if !seen_ids.contains(&prompt.id) {
            issues.push(format!("missing answer for question '{}'", prompt.id));
        }
    }

    if !issues.is_empty() {
        return PlanQuestionsOutcome::Invalid { issues };
    }

    if any_other {
        PlanQuestionsOutcome::Other { answers: validated }
    } else {
        PlanQuestionsOutcome::Picked { answers: validated }
    }
}

pub async fn execute_ask_user<F>(
    gate: &InterruptGate,
    session_id: &str,
    args: &Value,
    on_event: &mut F,
    cancel: CancellationToken,
) -> ToolExecutionOutcome
where
    F: FnMut(TurnEvent),
{
    let parsed = match parse_ask_user_args(args) {
        Ok(parsed) => parsed,
        Err(issues) => return serialize_non_throwing_outcome(&AskUserOutcome::Invalid { issues }),
    };

    let interrupt_id = Uuid::new_v4().to_string();
    let request = InterruptRequest::AskUser {
        interrupt_id: interrupt_id.clone(),
        question: parsed.question.clone(),
        options: parsed.choices.clone(),
        allow_other: parsed.allow_other,
        multi_select: parsed.multi_select,
    };

    on_event(TurnEvent::InterruptRequested {
        request: request.clone(),
    });
    let response = gate.request(session_id, request, &cancel).await;
    on_event(TurnEvent::InterruptResolved { interrupt_id });

    let outcome = match response {
        Ok(InterruptResponse::AskUserAnswer {
            selected,
            other_text,
            cancelled,
        }) => validate_ask_user_reply(&parsed, &selected, other_text.as_deref(), cancelled),
        Err(CoreError::Cancelled) => AskUserOutcome::Cancelled,
        Ok(_) => AskUserOutcome::Invalid {
            issues: vec!["received mismatched interrupt response for ask_user".to_string()],
        },
        Err(err) => AskUserOutcome::Invalid {
            issues: vec![err.to_string()],
        },
    };

    serialize_non_throwing_outcome(&outcome)
}

pub async fn execute_ask_plan_questions<F>(
    gate: &InterruptGate,
    session_id: &str,
    args: &Value,
    on_event: &mut F,
    cancel: CancellationToken,
) -> ToolExecutionOutcome
where
    F: FnMut(TurnEvent),
{
    let prompts = match parse_plan_questions_args(args) {
        Ok(prompts) => prompts,
        Err(issues) => {
            return serialize_non_throwing_outcome(&PlanQuestionsOutcome::Invalid { issues })
        }
    };

    let interrupt_id = Uuid::new_v4().to_string();
    let request = InterruptRequest::PlanQuestions {
        interrupt_id: interrupt_id.clone(),
        questions: prompts.clone(),
    };

    on_event(TurnEvent::InterruptRequested {
        request: request.clone(),
    });
    let response = gate.request(session_id, request, &cancel).await;
    on_event(TurnEvent::InterruptResolved { interrupt_id });

    let outcome = match response {
        Ok(InterruptResponse::PlanQuestionsAnswer { answers, cancelled }) => {
            validate_plan_questions_reply(&prompts, &answers, cancelled)
        }
        Err(CoreError::Cancelled) => PlanQuestionsOutcome::Cancelled,
        Ok(_) => PlanQuestionsOutcome::Invalid {
            issues: vec![
                "received mismatched interrupt response for ask_plan_questions".to_string(),
            ],
        },
        Err(err) => PlanQuestionsOutcome::Invalid {
            issues: vec![err.to_string()],
        },
    };

    serialize_non_throwing_outcome(&outcome)
}

pub fn execute_submit_plan<F>(
    db: &Database,
    session_id: &str,
    project_id: &str,
    args: &Value,
    on_event: &mut F,
) -> ToolExecutionOutcome
where
    F: FnMut(TurnEvent),
{
    let parsed = match parse_submit_plan_args(args) {
        Ok(parsed) => parsed,
        Err(issues) => {
            return ToolExecutionOutcome::Error {
                message: format!("Invalid submit_plan arguments: {}", issues.join("; ")),
            };
        }
    };

    let record = match db.insert_plan(CreatePlanInput {
        session_id: session_id.to_string(),
        project_id: project_id.to_string(),
        title: parsed.title,
        markdown: parsed.markdown,
    }) {
        Ok(record) => record,
        Err(err) => {
            return ToolExecutionOutcome::Error {
                message: format!("Failed to save plan: {err}"),
            };
        }
    };

    let output = serde_json::to_string(&json!({
        "planId": record.id,
        "title": record.title,
        "status": record.status,
    }))
    .unwrap_or_else(|_| "{}".to_string());
    let preview = format!("Submitted plan \"{}\"", record.title);

    on_event(TurnEvent::PlanArtifact { plan: record });

    ToolExecutionOutcome::PlanSubmitted {
        output,
        output_preview: preview,
    }
}

fn serialize_non_throwing_outcome<T: Serialize>(value: &T) -> ToolExecutionOutcome {
    let output = serde_json::to_string(value).unwrap_or_else(|_| {
        "{\"outcome\":\"invalid\",\"issues\":[\"serialization error\"]}".to_string()
    });
    ToolExecutionOutcome::Ok {
        output_preview: output.clone(),
        output,
    }
}

fn parse_choice_list(
    raw: Option<&Value>,
    field_name: &str,
    issues: &mut Vec<String>,
) -> Vec<String> {
    let Some(arr) = raw.and_then(Value::as_array) else {
        issues.push(format!("{field_name} must be an array of strings"));
        return Vec::new();
    };

    let mut choices = Vec::with_capacity(arr.len());
    let mut seen = HashSet::with_capacity(arr.len());
    let mut had_duplicate = false;
    let mut had_non_string = false;

    for entry in arr {
        let Some(text) = entry.as_str() else {
            had_non_string = true;
            continue;
        };
        let label = text.trim();
        if label.is_empty() {
            continue;
        }
        if !seen.insert(label.to_string()) {
            had_duplicate = true;
        }
        choices.push(label.to_string());
    }

    if had_non_string {
        issues.push(format!("{field_name} entries must be strings"));
    }
    if !(MIN_ASK_CHOICES..=MAX_ASK_CHOICES).contains(&choices.len()) {
        issues.push(format!(
            "{field_name} must have {MIN_ASK_CHOICES} to {MAX_ASK_CHOICES} non-empty labels"
        ));
    }
    if had_duplicate {
        issues.push(format!("{field_name} must be unique"));
    }

    choices
}

fn parse_optional_bool(
    obj: &serde_json::Map<String, Value>,
    snake: &str,
    camel: &str,
    default: bool,
    issues: &mut Vec<String>,
) -> bool {
    match obj.get(snake).or_else(|| obj.get(camel)) {
        None | Some(Value::Null) => default,
        Some(Value::Bool(flag)) => *flag,
        Some(_) => {
            issues.push(format!("{snake} must be a boolean"));
            default
        }
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;
    use std::future::Future;
    use std::pin::Pin;
    use std::sync::{Arc, Mutex};
    use std::time::Duration;

    use futures_util::stream;
    use seri_providers::{
        ChatMessage, ContentPart, CredentialKind, FinishReason, MessageRole, ProviderCapabilities,
        ReasoningSupport, ReasoningWireFormat, StallConfig, StreamChunk, StreamRequest, TokenUsage,
    };
    use seri_storage::models::{CreateSessionInput, PlanStatus, GENERAL_PROJECT_ID};

    use super::*;
    use crate::compaction::{SummaryGenerator, SummaryReply, SummaryRequest};
    use crate::events::DoneReason;
    use crate::history::ConversationArchive;
    use crate::loop_engine::{
        run_turn, ModelStreamer, ProviderChunkStream, SessionTurnRegistry, StreamFuture,
        ToolCallContext, ToolExecutor, TurnConfig, TurnContext,
    };

    fn dummy_tool(name: &str) -> ToolDefinition {
        ToolDefinition {
            name: name.to_string(),
            description: name.to_string(),
            parameters: json!({ "type": "object" }),
        }
    }

    #[test]
    fn strip_mutating_tool_definitions_keeps_read_only_and_plan_tools_only() {
        let defs = vec![
            dummy_tool("read_file"),
            dummy_tool("grep"),
            dummy_tool("glob"),
            dummy_tool("write_file"),
            dummy_tool("edit"),
            dummy_tool("shell"),
            dummy_tool("web_fetch"),
            submit_plan_tool_definition(),
        ];

        let stripped = strip_mutating_tool_definitions(defs, |name| {
            matches!(name, "read_file" | "grep" | "glob")
        });
        let names: Vec<&str> = stripped.iter().map(|d| d.name.as_str()).collect();
        assert_eq!(names, vec!["read_file", "grep", "glob", "submit_plan"]);

        let plan_defs = plan_mode_tool_definitions(
            vec![dummy_tool("read_file"), dummy_tool("write_file")],
            |name| name == "read_file",
        );
        let plan_names: Vec<&str> = plan_defs.iter().map(|d| d.name.as_str()).collect();
        assert_eq!(
            plan_names,
            vec!["read_file", "ask_user", "ask_plan_questions", "submit_plan"]
        );
    }

    #[test]
    fn argument_parsers_enforce_choice_and_question_bounds() {
        let ok_ask = parse_ask_user_args(&json!({
            "question": "Pick database engine",
            "choices": ["SQLite", "DuckDB"],
            "allow_other": false,
            "multi_select": true
        }))
        .unwrap();
        assert_eq!(ok_ask.question, "Pick database engine");
        assert_eq!(ok_ask.choices, vec!["SQLite", "DuckDB"]);
        assert!(!ok_ask.allow_other);
        assert!(ok_ask.multi_select);

        assert!(parse_ask_user_args(&json!({
            "question": "Too few",
            "choices": ["Only one"]
        }))
        .is_err());
        assert!(parse_ask_user_args(&json!({
            "question": "Duplicate",
            "choices": ["A", " A "]
        }))
        .is_err());
        assert!(parse_ask_user_args(&json!({
            "question": "Too many",
            "choices": ["1", "2", "3", "4", "5", "6", "7"]
        }))
        .is_err());

        let ok_pq = parse_plan_questions_args(&json!({
            "questions": [
                { "id": "q1", "question": "Storage?", "options": ["SQLite", "JSON"] },
                { "id": "q2", "question": "UI?", "options": ["Modal", "Drawer", "Inline"] }
            ]
        }))
        .unwrap();
        assert_eq!(ok_pq.len(), 2);

        assert!(parse_plan_questions_args(&json!({ "questions": [] })).is_err());
        assert!(parse_plan_questions_args(&json!({
            "questions": [
                { "id": "q1", "question": "1", "options": ["A", "B"] },
                { "id": "q2", "question": "2", "options": ["A", "B"] },
                { "id": "q3", "question": "3", "options": ["A", "B"] },
                { "id": "q4", "question": "4", "options": ["A", "B"] }
            ]
        }))
        .is_err());
        assert!(parse_plan_questions_args(&json!({
            "questions": [
                { "id": "dup", "question": "1", "options": ["A", "B"] },
                { "id": "dup", "question": "2", "options": ["A", "B"] }
            ]
        }))
        .is_err());

        assert!(parse_submit_plan_args(&json!({ "title": "  ", "markdown": "ok" })).is_err());
        assert!(parse_submit_plan_args(&json!({ "title": "ok", "markdown": "" })).is_err());
        let ok_plan = parse_submit_plan_args(&json!({
            "title": " Phase 5 Plan ",
            "markdown": " ## Goals "
        }))
        .unwrap();
        assert_eq!(ok_plan.title, "Phase 5 Plan");
        assert_eq!(ok_plan.markdown, "## Goals");
    }

    #[tokio::test]
    async fn execute_ask_user_parks_on_interrupt_gate_and_validates_human_replies() {
        let gate = InterruptGate::new();
        let cancel = CancellationToken::new();

        // Invalid tool arguments return structured non-throwing JSON without parking on gate.
        let mut events = Vec::new();
        let bad_args_outcome = execute_ask_user(
            &gate,
            "s-1",
            &json!({ "question": "Bad", "choices": ["OnlyOne"] }),
            &mut |ev| events.push(ev),
            cancel.clone(),
        )
        .await;
        assert!(events.is_empty());
        let ToolExecutionOutcome::Ok { output, .. } = bad_args_outcome else {
            panic!("expected non-throwing Ok outcome");
        };
        let parsed: AskUserOutcome = serde_json::from_str(&output).unwrap();
        assert!(matches!(parsed, AskUserOutcome::Invalid { .. }));

        // Valid pick
        let gate_bg = gate.clone();
        let cancel_bg = cancel.clone();
        let task = tokio::spawn(async move {
            let mut evs = Vec::new();
            let res = execute_ask_user(
                &gate_bg,
                "s-1",
                &json!({
                    "question": "Pick runtime",
                    "choices": ["Tokio", "AsyncStd"],
                    "allow_other": false
                }),
                &mut |ev| evs.push(ev),
                cancel_bg,
            )
            .await;
            (res, evs)
        });

        tokio::time::sleep(Duration::from_millis(20)).await;
        let pending = gate.pending_request("s-1").await.unwrap();
        let id = pending.interrupt_id().to_string();
        gate.resolve(
            "s-1",
            &id,
            InterruptResponse::AskUserAnswer {
                selected: vec!["Tokio".to_string()],
                other_text: None,
                cancelled: false,
            },
        )
        .await
        .unwrap();

        let (outcome, evs) = task.await.unwrap();
        assert!(matches!(evs[0], TurnEvent::InterruptRequested { .. }));
        assert!(matches!(evs[1], TurnEvent::InterruptResolved { .. }));
        let ToolExecutionOutcome::Ok { output, .. } = outcome else {
            panic!("expected Ok");
        };
        let picked: AskUserOutcome = serde_json::from_str(&output).unwrap();
        assert_eq!(
            picked,
            AskUserOutcome::Picked {
                choice: "Tokio".to_string(),
                choices: vec!["Tokio".to_string()],
            }
        );

        // Out-of-list choice produces structured invalid outcome
        let gate_bg2 = gate.clone();
        let cancel_bg2 = cancel.clone();
        let task2 = tokio::spawn(async move {
            execute_ask_user(
                &gate_bg2,
                "s-1",
                &json!({
                    "question": "Pick runtime",
                    "choices": ["Tokio", "AsyncStd"],
                    "allow_other": false
                }),
                &mut |_| {},
                cancel_bg2,
            )
            .await
        });
        tokio::time::sleep(Duration::from_millis(20)).await;
        let id2 = gate
            .pending_request("s-1")
            .await
            .unwrap()
            .interrupt_id()
            .to_string();
        gate.resolve(
            "s-1",
            &id2,
            InterruptResponse::AskUserAnswer {
                selected: vec!["Smol".to_string()],
                other_text: None,
                cancelled: false,
            },
        )
        .await
        .unwrap();
        let ToolExecutionOutcome::Ok { output: out2, .. } = task2.await.unwrap() else {
            panic!("expected Ok");
        };
        assert!(matches!(
            serde_json::from_str::<AskUserOutcome>(&out2).unwrap(),
            AskUserOutcome::Invalid { .. }
        ));

        // Cancelled reply produces structured cancelled outcome
        let gate_bg3 = gate.clone();
        let cancel_bg3 = cancel.clone();
        let task3 = tokio::spawn(async move {
            execute_ask_user(
                &gate_bg3,
                "s-1",
                &json!({
                    "question": "Pick runtime",
                    "choices": ["Tokio", "AsyncStd"]
                }),
                &mut |_| {},
                cancel_bg3,
            )
            .await
        });
        tokio::time::sleep(Duration::from_millis(20)).await;
        let id3 = gate
            .pending_request("s-1")
            .await
            .unwrap()
            .interrupt_id()
            .to_string();
        gate.resolve(
            "s-1",
            &id3,
            InterruptResponse::AskUserAnswer {
                selected: vec![],
                other_text: None,
                cancelled: true,
            },
        )
        .await
        .unwrap();
        let ToolExecutionOutcome::Ok { output: out3, .. } = task3.await.unwrap() else {
            panic!("expected Ok");
        };
        assert_eq!(
            serde_json::from_str::<AskUserOutcome>(&out3).unwrap(),
            AskUserOutcome::Cancelled
        );
    }

    #[tokio::test]
    async fn execute_ask_plan_questions_validates_all_answers_and_supports_other() {
        let gate = InterruptGate::new();
        let cancel = CancellationToken::new();

        let gate_bg = gate.clone();
        let cancel_bg = cancel.clone();
        let task = tokio::spawn(async move {
            execute_ask_plan_questions(
                &gate_bg,
                "s-plan",
                &json!({
                    "questions": [
                        { "id": "q1", "question": "DB?", "options": ["SQLite", "Postgres"], "allow_other": false },
                        { "id": "q2", "question": "Cache?", "options": ["Memory", "Disk"], "allow_other": true }
                    ]
                }),
                &mut |_| {},
                cancel_bg,
            )
            .await
        });

        tokio::time::sleep(Duration::from_millis(20)).await;
        let id = gate
            .pending_request("s-plan")
            .await
            .unwrap()
            .interrupt_id()
            .to_string();
        gate.resolve(
            "s-plan",
            &id,
            InterruptResponse::PlanQuestionsAnswer {
                answers: vec![
                    PlanQuestionAnswer {
                        id: "q1".to_string(),
                        selected: vec!["SQLite".to_string()],
                        other_text: None,
                    },
                    PlanQuestionAnswer {
                        id: "q2".to_string(),
                        selected: vec![],
                        other_text: Some("Hybrid LRU".to_string()),
                    },
                ],
                cancelled: false,
            },
        )
        .await
        .unwrap();

        let ToolExecutionOutcome::Ok { output, .. } = task.await.unwrap() else {
            panic!("expected Ok");
        };
        let parsed: PlanQuestionsOutcome = serde_json::from_str(&output).unwrap();
        assert_eq!(
            parsed,
            PlanQuestionsOutcome::Other {
                answers: vec![
                    ValidatedPlanAnswer {
                        id: "q1".to_string(),
                        selected: vec!["SQLite".to_string()],
                        other_text: None,
                    },
                    ValidatedPlanAnswer {
                        id: "q2".to_string(),
                        selected: vec![],
                        other_text: Some("Hybrid LRU".to_string()),
                    },
                ],
            }
        );
    }

    struct SingleSubmitPlanStreamer;

    impl ModelStreamer for SingleSubmitPlanStreamer {
        fn stream<'a>(
            &'a self,
            _request: StreamRequest,
            _cancel: CancellationToken,
        ) -> StreamFuture<'a> {
            Box::pin(async move {
                let chunks: Vec<Result<StreamChunk, seri_providers::ProviderError>> = vec![
                    Ok(StreamChunk::ToolCallComplete {
                        id: "call-plan".to_string(),
                        name: SUBMIT_PLAN_TOOL_NAME.to_string(),
                        arguments: json!({
                            "title": "Add Plan Mode",
                            "markdown": "## Steps\n1. Strip mutating tools\n2. Persist plan"
                        }),
                    }),
                    Ok(StreamChunk::ToolCallComplete {
                        id: "call-trailing".to_string(),
                        name: "read_file".to_string(),
                        arguments: json!({ "path": "Cargo.toml" }),
                    }),
                    Ok(StreamChunk::Usage {
                        usage: TokenUsage {
                            input_tokens: 50,
                            output_tokens: 30,
                            cache_read_tokens: 0,
                            cache_write_tokens: 0,
                        },
                        actual_cost_usd: None,
                        served_provider: Some("openai".to_string()),
                    }),
                    Ok(StreamChunk::Done {
                        finish_reason: FinishReason::ToolCalls,
                    }),
                ];
                let s: ProviderChunkStream = Box::pin(stream::iter(chunks));
                Ok(s)
            })
        }
    }

    struct NoopSummaryGenerator;

    impl SummaryGenerator for NoopSummaryGenerator {
        fn generate<'a>(
            &'a self,
            _request: SummaryRequest,
            _cancel: CancellationToken,
        ) -> Pin<Box<dyn Future<Output = Result<SummaryReply, CoreError>> + Send + 'a>> {
            Box::pin(async { Err(CoreError::Compaction("not used".to_string())) })
        }
    }

    struct SubmitPlanTestExecutor {
        db: Database,
        emitted: Arc<Mutex<Vec<TurnEvent>>>,
        trailing_called: Arc<Mutex<bool>>,
    }

    impl ToolExecutor for SubmitPlanTestExecutor {
        fn definitions(&self) -> Vec<ToolDefinition> {
            plan_mode_tool_definitions(
                vec![dummy_tool("read_file"), dummy_tool("write_file")],
                |n| n == "read_file",
            )
        }

        fn is_read_only(&self, name: &str) -> bool {
            name == "read_file"
        }

        fn execute<'a>(
            &'a self,
            name: &'a str,
            arguments: &'a Value,
            ctx: ToolCallContext,
            _cancel: CancellationToken,
        ) -> Pin<Box<dyn Future<Output = ToolExecutionOutcome> + Send + 'a>> {
            Box::pin(async move {
                if name == SUBMIT_PLAN_TOOL_NAME {
                    return execute_submit_plan(
                        &self.db,
                        &ctx.session_id,
                        &ctx.project_id,
                        arguments,
                        &mut |ev| self.emitted.lock().unwrap().push(ev),
                    );
                }
                *self.trailing_called.lock().unwrap() = true;
                ToolExecutionOutcome::Ok {
                    output: "read".to_string(),
                    output_preview: "read".to_string(),
                }
            })
        }
    }

    #[tokio::test]
    async fn submit_plan_persists_plan_emits_artifact_and_stops_turn_with_plan_submitted() {
        let db = Database::open_in_memory().unwrap();
        let session = db
            .create_session(CreateSessionInput {
                project_id: GENERAL_PROJECT_ID.to_string(),
                title: Some("Plan test".to_string()),
            })
            .unwrap();

        let mut archive = ConversationArchive::default();
        archive.push(ChatMessage {
            role: MessageRole::User,
            parts: vec![ContentPart::Text {
                text: "Draft a plan".to_string(),
            }],
        });

        let emitted = Arc::new(Mutex::new(Vec::new()));
        let trailing_called = Arc::new(Mutex::new(false));
        let executor = SubmitPlanTestExecutor {
            db: db.clone(),
            emitted: Arc::clone(&emitted),
            trailing_called: Arc::clone(&trailing_called),
        };

        let ctx = TurnContext {
            project_id: GENERAL_PROJECT_ID.to_string(),
            session_id: session.id.clone(),
            workspace_roots: Vec::new(),
            base_request: StreamRequest {
                provider_id: "openai".to_string(),
                model_id: "gpt-5".to_string(),
                credential_kind: CredentialKind::ApiKey,
                base_url: "https://api.openai.com/v1".to_string(),
                api_key: Some("test-key".to_string()),
                extra_headers: BTreeMap::new(),
                system_prompt: Some(PLAN_MODE_OVERLAY.to_string()),
                messages: Vec::new(),
                tools: Vec::new(),
                max_output_tokens: None,
                temperature: None,
                seed: None,
                reasoning_effort: None,
                capabilities: ProviderCapabilities {
                    requires_streaming: true,
                    supports_max_output_tokens: true,
                    supports_temperature: true,
                    supports_seed: false,
                    supports_vision: false,
                    supports_tool_calling: true,
                    reasoning_wire_format: ReasoningWireFormat::None,
                    needs_refusal_recovery: false,
                    supports_prompt_cache_pinning: false,
                },
                reasoning_support: ReasoningSupport::None,
                openrouter: None,
                service_tier: None,
                ollama_num_ctx: None,
                openrouter_sort: None,
                stall: StallConfig::default(),
            },
            config: TurnConfig::default(),
            compaction_hold: None,
        };

        let registry = SessionTurnRegistry::new();
        let mut turn_events = Vec::new();
        let outcome = run_turn(
            ctx,
            &mut archive,
            &db,
            &registry,
            &SingleSubmitPlanStreamer,
            &NoopSummaryGenerator,
            &executor,
            CancellationToken::new(),
            |ev| turn_events.push(ev),
        )
        .await
        .unwrap();

        assert_eq!(outcome.reason, DoneReason::PlanSubmitted);
        assert_eq!(outcome.iterations, 1);
        assert!(!*trailing_called.lock().unwrap());

        let plans = db.list_session_plans(&session.id).unwrap();
        assert_eq!(plans.len(), 1);
        assert_eq!(plans[0].title, "Add Plan Mode");
        assert_eq!(plans[0].status, PlanStatus::Pending);

        let artifact_events = emitted.lock().unwrap();
        assert_eq!(artifact_events.len(), 1);
        assert!(matches!(
            &artifact_events[0],
            TurnEvent::PlanArtifact { plan } if plan.id == plans[0].id
        ));
    }
}
