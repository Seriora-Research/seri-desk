//! Seri Reflex (System 2 -> System 1): deterministic trajectory compiler,
//! safe parameter interpolator, and assertion evaluator.

use std::collections::{BTreeMap, HashMap, HashSet};

use serde::{Deserialize, Serialize};
use serde_json::Value;
use seri_providers::{ChatMessage, ContentPart};
use seri_storage::models::{ReflexAssertion, ReflexAssertionKind, ReflexParam, ReflexStep};
use seri_storage::redact::redact_text;

use crate::coordinator::{
    LIST_PROJECT_SESSIONS_TOOL_NAME, READ_SESSION_SUMMARY_TOOL_NAME,
    SEND_SESSION_MESSAGE_TOOL_NAME, SPAWN_AGENT_SESSION_TOOL_NAME,
};
use crate::error::CoreError;

const NON_REPLAYABLE_TOOLS: &[&str] = &[
    "todo",
    "ask_user",
    "submit_plan",
    "dispatch_subagents",
    LIST_PROJECT_SESSIONS_TOOL_NAME,
    READ_SESSION_SUMMARY_TOOL_NAME,
    SPAWN_AGENT_SESSION_TOOL_NAME,
    SEND_SESSION_MESSAGE_TOOL_NAME,
    "skill",
];

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct CompiledReflexDraft {
    pub project_id: String,
    pub source_session_id: String,
    pub name: String,
    pub description: String,
    pub params: Vec<ReflexParam>,
    pub steps: Vec<ReflexStep>,
    pub skipped_steps: u32,
    pub allow_self_heal: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AssertionReport {
    pub passed: bool,
    pub summary: String,
}

pub fn is_replayable_reflex_tool(tool_name: &str) -> bool {
    let trimmed = tool_name.trim();
    !trimmed.is_empty() && !NON_REPLAYABLE_TOOLS.contains(&trimmed)
}

pub fn compile_reflex_from_messages(
    project_id: &str,
    session_id: &str,
    session_title: &str,
    messages: &[ChatMessage],
) -> Result<CompiledReflexDraft, CoreError> {
    let mut call_meta: HashMap<String, (String, Value)> = HashMap::new();
    let mut successful_calls: Vec<(String, Value)> = Vec::new();
    let mut skipped_steps: u32 = 0;

    for msg in messages {
        for part in &msg.parts {
            match part {
                ContentPart::ToolCall {
                    id,
                    name,
                    arguments,
                } => {
                    call_meta.insert(id.clone(), (name.clone(), arguments.clone()));
                }
                ContentPart::ToolResult {
                    tool_call_id,
                    is_error,
                    ..
                } => {
                    let Some((name, arguments)) = call_meta.remove(tool_call_id) else {
                        continue;
                    };
                    if *is_error || !is_replayable_reflex_tool(&name) {
                        skipped_steps = skipped_steps.saturating_add(1);
                        continue;
                    }
                    successful_calls.push((name, arguments));
                }
                _ => {}
            }
        }
    }

    if successful_calls.is_empty() {
        return Err(CoreError::InvalidState(
            "No replayable successful tool steps found in this conversation to compile into a Reflex."
                .to_string(),
        ));
    }

    let mut params: Vec<ReflexParam> = Vec::new();
    let mut seen_params: HashSet<String> = HashSet::new();
    let mut steps: Vec<ReflexStep> = Vec::with_capacity(successful_calls.len());

    for (idx, (tool_name, raw_args)) in successful_calls.into_iter().enumerate() {
        let mut sanitized_args = redact_json_strings(&raw_args);
        extract_suggested_params(
            &tool_name,
            &mut sanitized_args,
            &mut params,
            &mut seen_params,
        );
        let label = format_step_label(&tool_name, &sanitized_args);
        let assertions = default_assertions_for_tool(&tool_name);
        let arguments_json =
            serde_json::to_string(&sanitized_args).unwrap_or_else(|_| "{}".to_string());

        steps.push(ReflexStep {
            id: format!("step-{}", idx + 1),
            label,
            tool_name,
            arguments_json,
            assertions,
            continue_on_error: false,
        });
    }

    let cleaned_title = session_title.trim();
    let name = if cleaned_title.is_empty() || cleaned_title.eq_ignore_ascii_case("New Conversation")
    {
        format!("Reflex ({} steps)", steps.len())
    } else {
        let truncated: String = cleaned_title.chars().take(72).collect();
        redact_text(&truncated).text
    };
    let description = format!(
        "Compiled deterministic workflow with {} step{} from conversation.",
        steps.len(),
        if steps.len() == 1 { "" } else { "s" }
    );

    Ok(CompiledReflexDraft {
        project_id: project_id.to_string(),
        source_session_id: session_id.to_string(),
        name,
        description,
        params,
        steps,
        skipped_steps,
        allow_self_heal: true,
    })
}

pub fn render_step_arguments(
    arguments_json: &str,
    param_values: &BTreeMap<String, String>,
) -> Result<Value, CoreError> {
    let parsed: Value = serde_json::from_str(arguments_json).map_err(|err| {
        CoreError::InvalidState(format!("invalid reflex step arguments JSON: {err}"))
    })?;
    interpolate_value(&parsed, param_values)
}

pub fn evaluate_assertions(
    assertions: &[ReflexAssertion],
    output: &str,
    is_error: bool,
) -> AssertionReport {
    if is_error {
        return AssertionReport {
            passed: false,
            summary: "Tool returned an error".to_string(),
        };
    }
    if assertions.is_empty() {
        return AssertionReport {
            passed: true,
            summary: "Tool succeeded".to_string(),
        };
    }

    let mut passed_notes = Vec::with_capacity(assertions.len());
    for assertion in assertions {
        match assertion.kind {
            ReflexAssertionKind::ExitCodeZero => {
                if let Some(code) = extract_shell_exit_code(output) {
                    if code != 0 {
                        return AssertionReport {
                            passed: false,
                            summary: format!("Expected exit code 0, got {code}"),
                        };
                    }
                }
                passed_notes.push("exit=0".to_string());
            }
            ReflexAssertionKind::NonEmptyOutput => {
                if output.trim().is_empty() {
                    return AssertionReport {
                        passed: false,
                        summary: "Expected non-empty output".to_string(),
                    };
                }
                passed_notes.push("non-empty".to_string());
            }
            ReflexAssertionKind::OutputContains => {
                let needle = assertion.value.as_deref().unwrap_or("");
                if !needle.is_empty() && !output.contains(needle) {
                    return AssertionReport {
                        passed: false,
                        summary: format!("Output missing expected text '{needle}'"),
                    };
                }
                passed_notes.push(format!("contains('{needle}')"));
            }
            ReflexAssertionKind::OutputNotContains => {
                let needle = assertion.value.as_deref().unwrap_or("");
                if !needle.is_empty() && output.contains(needle) {
                    return AssertionReport {
                        passed: false,
                        summary: format!("Output contained forbidden text '{needle}'"),
                    };
                }
                passed_notes.push(format!("excludes('{needle}')"));
            }
        }
    }

    AssertionReport {
        passed: true,
        summary: format!("Verified ({})", passed_notes.join(", ")),
    }
}

fn extract_shell_exit_code(output: &str) -> Option<i32> {
    for line in output.lines() {
        let trimmed = line.trim();
        for prefix in ["exit_code:", "Exit code:", "exit code:"] {
            if let Some(rest) = trimmed.strip_prefix(prefix) {
                if let Ok(code) = rest.trim().parse::<i32>() {
                    return Some(code);
                }
            }
        }
    }
    None
}

fn interpolate_value(
    value: &Value,
    param_values: &BTreeMap<String, String>,
) -> Result<Value, CoreError> {
    match value {
        Value::String(text) => Ok(Value::String(interpolate_string(text, param_values)?)),
        Value::Array(items) => {
            let mut out = Vec::with_capacity(items.len());
            for item in items {
                out.push(interpolate_value(item, param_values)?);
            }
            Ok(Value::Array(out))
        }
        Value::Object(map) => {
            let mut out = serde_json::Map::with_capacity(map.len());
            for (k, v) in map {
                out.insert(k.clone(), interpolate_value(v, param_values)?);
            }
            Ok(Value::Object(out))
        }
        other => Ok(other.clone()),
    }
}

fn interpolate_string(
    input: &str,
    param_values: &BTreeMap<String, String>,
) -> Result<String, CoreError> {
    let mut out = String::with_capacity(input.len());
    let mut rest = input;

    while let Some(start) = rest.find("{{") {
        out.push_str(&rest[..start]);
        let after_open = &rest[start + 2..];
        let Some(end) = after_open.find("}}") else {
            out.push_str(&rest[start..]);
            return Ok(out);
        };
        let raw_key = after_open[..end].trim();
        if raw_key.is_empty()
            || !raw_key
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
        {
            out.push_str(&rest[start..start + 2 + end + 2]);
            rest = &after_open[end + 2..];
            continue;
        }
        let Some(replacement) = param_values.get(raw_key) else {
            return Err(CoreError::InvalidState(format!(
                "missing required reflex parameter '{raw_key}'"
            )));
        };
        out.push_str(replacement);
        rest = &after_open[end + 2..];
    }

    out.push_str(rest);
    Ok(out)
}

fn redact_json_strings(value: &Value) -> Value {
    match value {
        Value::String(s) => Value::String(redact_text(s).text),
        Value::Array(items) => Value::Array(items.iter().map(redact_json_strings).collect()),
        Value::Object(map) => Value::Object(
            map.iter()
                .map(|(k, v)| (k.clone(), redact_json_strings(v)))
                .collect(),
        ),
        other => other.clone(),
    }
}

fn extract_suggested_params(
    tool_name: &str,
    args: &mut Value,
    params: &mut Vec<ReflexParam>,
    seen: &mut HashSet<String>,
) {
    let Some(map) = args.as_object_mut() else {
        return;
    };
    let candidate = match tool_name {
        "browser_open" | "web_fetch" => Some(("url", "target_url", "Target URL")),
        "web_search" => Some(("query", "search_query", "Search query")),
        _ => None,
    };
    let Some((field, param_name, param_label)) = candidate else {
        return;
    };
    if seen.contains(param_name) {
        return;
    }
    let Some(current_val) = map.get(field).and_then(Value::as_str).map(str::trim) else {
        return;
    };
    if current_val.is_empty() || current_val.contains("{{") {
        return;
    }
    seen.insert(param_name.to_string());
    params.push(ReflexParam {
        name: param_name.to_string(),
        label: param_label.to_string(),
        default_value: current_val.to_string(),
        required: true,
    });
    map.insert(
        field.to_string(),
        Value::String(format!("{{{{{param_name}}}}}")),
    );
}

fn default_assertions_for_tool(tool_name: &str) -> Vec<ReflexAssertion> {
    match tool_name {
        "shell" => vec![ReflexAssertion {
            kind: ReflexAssertionKind::ExitCodeZero,
            value: None,
        }],
        "read_file" | "web_fetch" | "web_search" | "browser_snapshot" => vec![ReflexAssertion {
            kind: ReflexAssertionKind::NonEmptyOutput,
            value: None,
        }],
        _ => Vec::new(),
    }
}

fn format_step_label(tool_name: &str, args: &Value) -> String {
    let get_str = |key: &str| {
        args.get(key)
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
    };
    let raw = match tool_name {
        "shell" => format!(
            "Run {}",
            get_str("command")
                .or_else(|| get_str("cmd"))
                .unwrap_or("command")
        ),
        "read_file" => format!("Read {}", get_str("path").unwrap_or("file")),
        "edit" => format!("Edit {}", get_str("path").unwrap_or("file")),
        "write_file" => format!("Write {}", get_str("path").unwrap_or("file")),
        "glob" => format!("List {}", get_str("pattern").unwrap_or("files")),
        "grep" => format!("Search {}", get_str("pattern").unwrap_or("pattern")),
        "web_fetch" => format!("Fetch {}", get_str("url").unwrap_or("page")),
        "web_search" => format!("Search web {}", get_str("query").unwrap_or("")),
        "browser_open" => format!("Open {}", get_str("url").unwrap_or("page")),
        "browser_snapshot" => "Inspect page accessibility tree".to_string(),
        "browser_click" => format!("Click {}", get_str("ref").unwrap_or("element")),
        "browser_type" => format!("Type into {}", get_str("ref").unwrap_or("element")),
        "browser_screenshot" => "Capture browser screenshot".to_string(),
        "browser_close" => "Close browser".to_string(),
        other => format!("Call {other}"),
    };
    let trimmed = raw.trim();
    if trimmed.chars().count() <= 80 {
        trimmed.to_string()
    } else {
        let mut s: String = trimmed.chars().take(77).collect();
        s.push_str("...");
        s
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use seri_providers::MessageRole;

    fn sample_messages() -> Vec<ChatMessage> {
        vec![
            ChatMessage {
                role: MessageRole::Assistant,
                parts: vec![
                    ContentPart::ToolCall {
                        id: "c-todo".to_string(),
                        name: "todo".to_string(),
                        arguments: json!({"items": []}),
                    },
                    ContentPart::ToolCall {
                        id: "c-fail".to_string(),
                        name: "shell".to_string(),
                        arguments: json!({"command": "bad-cmd"}),
                    },
                    ContentPart::ToolCall {
                        id: "c-open".to_string(),
                        name: "browser_open".to_string(),
                        arguments: json!({"url": "https://example.com/status"}),
                    },
                    ContentPart::ToolCall {
                        id: "c-shell".to_string(),
                        name: "shell".to_string(),
                        arguments: json!({"command": "echo ghp_1234567890abcdefghij1234 && cargo test"}),
                    },
                ],
            },
            ChatMessage {
                role: MessageRole::Tool,
                parts: vec![
                    ContentPart::ToolResult {
                        tool_call_id: "c-todo".to_string(),
                        content: "{\"items\":[]}".to_string(),
                        is_error: false,
                    },
                    ContentPart::ToolResult {
                        tool_call_id: "c-fail".to_string(),
                        content: "command not found".to_string(),
                        is_error: true,
                    },
                    ContentPart::ToolResult {
                        tool_call_id: "c-open".to_string(),
                        content: "Opened: https://example.com/status".to_string(),
                        is_error: false,
                    },
                    ContentPart::ToolResult {
                        tool_call_id: "c-shell".to_string(),
                        content: "exit_code: 0\nok".to_string(),
                        is_error: false,
                    },
                ],
            },
        ]
    }

    #[test]
    fn compiles_successful_replayable_steps_filters_meta_and_redacts_secrets() {
        let draft = compile_reflex_from_messages(
            "proj-1",
            "sess-1",
            "Daily health check",
            &sample_messages(),
        )
        .unwrap();

        assert_eq!(draft.name, "Daily health check");
        assert_eq!(draft.skipped_steps, 2); // todo + failed shell
        assert_eq!(draft.steps.len(), 2);
        assert_eq!(draft.steps[0].tool_name, "browser_open");
        assert_eq!(draft.params.len(), 1);
        assert_eq!(draft.params[0].name, "target_url");
        assert_eq!(draft.params[0].default_value, "https://example.com/status");
        assert!(draft.steps[0].arguments_json.contains("{{target_url}}"));
        assert_eq!(draft.steps[1].tool_name, "shell");
        assert!(!draft.steps[1].arguments_json.contains("ghp_1234567890"));
        assert!(draft.steps[1]
            .arguments_json
            .contains("[redacted:github-pat:1234]"));
        assert_eq!(
            draft.steps[1].assertions[0].kind,
            ReflexAssertionKind::ExitCodeZero
        );
    }

    #[test]
    fn interpolates_parameters_safely_without_json_injection_and_rejects_missing() {
        let mut values = BTreeMap::new();
        values.insert(
            "target_url".to_string(),
            "https://example.com/\"quoted\"".to_string(),
        );
        let rendered = render_step_arguments(r#"{"url":"{{target_url}}"}"#, &values).unwrap();
        assert_eq!(rendered["url"], "https://example.com/\"quoted\"");

        let missing = render_step_arguments(r#"{"url":"{{target_url}}"}"#, &BTreeMap::new());
        assert!(missing.is_err());
    }

    #[test]
    fn evaluates_exit_code_non_empty_and_substring_assertions() {
        let ok = evaluate_assertions(
            &[
                ReflexAssertion {
                    kind: ReflexAssertionKind::ExitCodeZero,
                    value: None,
                },
                ReflexAssertion {
                    kind: ReflexAssertionKind::OutputContains,
                    value: Some("all green".to_string()),
                },
                ReflexAssertion {
                    kind: ReflexAssertionKind::OutputNotContains,
                    value: Some("PANIC".to_string()),
                },
            ],
            "exit_code: 0\nall green",
            false,
        );
        assert!(ok.passed);

        let failed_exit = evaluate_assertions(
            &[ReflexAssertion {
                kind: ReflexAssertionKind::ExitCodeZero,
                value: None,
            }],
            "exit_code: 1\nfailed",
            false,
        );
        assert!(!failed_exit.passed);
        assert!(failed_exit.summary.contains("got 1"));
    }

    #[test]
    fn non_replayable_tools_rejects_actual_coordinator_tools() {
        assert!(!is_replayable_reflex_tool(SPAWN_AGENT_SESSION_TOOL_NAME));
        assert!(!is_replayable_reflex_tool(SEND_SESSION_MESSAGE_TOOL_NAME));
        assert!(!is_replayable_reflex_tool(LIST_PROJECT_SESSIONS_TOOL_NAME));
        assert!(!is_replayable_reflex_tool(READ_SESSION_SUMMARY_TOOL_NAME));
        assert!(is_replayable_reflex_tool("shell"));
    }
}
