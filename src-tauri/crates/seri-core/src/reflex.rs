//! Seri Reflex (System 2 -> System 1): deterministic trajectory compiler,
//! safe parameter interpolator, and assertion evaluator.

use std::collections::{BTreeMap, HashMap, HashSet};

use serde::{Deserialize, Serialize};
use serde_json::Value;
use seri_providers::{ChatMessage, ContentPart, MessageRole};
use seri_storage::models::{
    RawToolTraceRow, ReflexAssertion, ReflexAssertionKind, ReflexParam, ReflexRecord, ReflexStep,
};
use seri_storage::redact::redact_text;
use specta_typescript::Number;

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
    "terminal_send_input",
    "terminal_read",
    "terminal_list",
    "terminal_request_human",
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

const MAX_HOT_TRACE_SUGGESTIONS: usize = 8;
const MIN_HOT_TRACE_STEPS: usize = 2;
const MIN_HOT_TRACE_OCCURRENCES: u32 = 2;

#[derive(Debug, Clone)]
pub struct HotTraceSessionInput {
    pub session_id: String,
    pub session_title: String,
    pub updated_at_ms: i64,
    pub messages: Vec<ChatMessage>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ToolSequenceTrace {
    pub signature: String,
    pub step_count: u32,
    pub tool_names: Vec<String>,
    pub fallback_name: String,
}

#[derive(Debug, Clone)]
pub struct HotTraceSessionTraces {
    pub session_id: String,
    pub session_title: String,
    pub updated_at_ms: i64,
    pub traces: Vec<ToolSequenceTrace>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct ReflexSuggestion {
    pub signature: String,
    pub suggested_name: String,
    pub step_count: u32,
    pub occurrence_count: u32,
    pub tool_names: Vec<String>,
    pub sample_session_id: String,
    pub sample_session_title: String,
    #[specta(type = Number)]
    pub last_seen_ms: i64,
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

fn fnv1a_64_hex(input: &str) -> String {
    let mut hash: u64 = 0xcbf29ce484222325;
    for byte in input.as_bytes() {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x100000001b3);
    }
    format!("rx_{hash:016x}")
}

fn normalize_shell_head(command: &str) -> String {
    let mut tokens: Vec<String> = Vec::new();
    for raw in command.split_whitespace() {
        let token = raw.trim_matches(|c| c == '"' || c == '\'' || c == ';');
        if token.is_empty() {
            continue;
        }
        // Skip leading inline environment assignments (e.g. RUST_LOG=debug)
        if tokens.is_empty()
            && token.contains('=')
            && !token.starts_with('-')
            && token.split_once('=').is_some_and(|(k, _)| {
                !k.is_empty() && k.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
            })
        {
            continue;
        }
        if matches!(token, "&&" | "||" | "|" | ";") {
            break;
        }
        if !tokens.is_empty() && token.starts_with('-') {
            break;
        }
        let lowered = token.to_ascii_lowercase();
        tokens.push(lowered);
        if tokens.len() >= 2 {
            break;
        }
    }
    if tokens.is_empty() {
        "cmd".to_string()
    } else {
        tokens.join(" ")
    }
}

fn canonical_step_shape(tool_name: &str, args: &Value) -> String {
    let trimmed = tool_name.trim();
    if trimmed == "shell" || trimmed == "terminal_exec" {
        let cmd = args
            .get("command")
            .or_else(|| args.get("cmd"))
            .and_then(Value::as_str)
            .unwrap_or("");
        return format!("{trimmed}:{}", normalize_shell_head(cmd));
    }
    let Some(obj) = args.as_object() else {
        return trimmed.to_string();
    };
    let mut keys: Vec<&str> = obj
        .iter()
        .filter_map(|(k, v)| {
            let empty_str = v.as_str().is_some_and(|s| s.trim().is_empty());
            if v.is_null() || empty_str {
                None
            } else {
                Some(k.as_str())
            }
        })
        .collect();
    keys.sort_unstable();
    if keys.is_empty() {
        trimmed.to_string()
    } else {
        format!("{trimmed}({})", keys.join(","))
    }
}

pub fn compute_step_sequence_signature(steps: &[(String, Value)]) -> String {
    let canonical = steps
        .iter()
        .map(|(name, args)| canonical_step_shape(name, args))
        .collect::<Vec<_>>()
        .join(" -> ");
    fnv1a_64_hex(&canonical)
}

pub fn compute_reflex_signature(steps: &[ReflexStep]) -> Option<String> {
    let pairs: Vec<(String, Value)> = steps
        .iter()
        .filter(|s| is_replayable_reflex_tool(&s.tool_name))
        .map(|s| {
            let args = serde_json::from_str::<Value>(&s.arguments_json).unwrap_or(Value::Null);
            (s.tool_name.clone(), args)
        })
        .collect();
    if pairs.len() < MIN_HOT_TRACE_STEPS {
        return None;
    }
    Some(compute_step_sequence_signature(&pairs))
}

fn extract_turn_tool_sequences(messages: &[ChatMessage]) -> Vec<Vec<(String, Value)>> {
    let mut sequences: Vec<Vec<(String, Value)>> = Vec::new();
    let mut current_meta: HashMap<String, (String, Value)> = HashMap::new();
    let mut current_steps: Vec<(String, Value)> = Vec::new();

    for msg in messages {
        if msg.role == MessageRole::User {
            if current_steps.len() >= MIN_HOT_TRACE_STEPS {
                sequences.push(std::mem::take(&mut current_steps));
            } else {
                current_steps.clear();
            }
            current_meta.clear();
            continue;
        }
        for part in &msg.parts {
            match part {
                ContentPart::ToolCall {
                    id,
                    name,
                    arguments,
                } => {
                    current_meta.insert(id.clone(), (name.clone(), arguments.clone()));
                }
                ContentPart::ToolResult {
                    tool_call_id,
                    is_error,
                    ..
                } => {
                    let Some((name, arguments)) = current_meta.remove(tool_call_id) else {
                        continue;
                    };
                    if *is_error || !is_replayable_reflex_tool(&name) {
                        continue;
                    }
                    current_steps.push((name, arguments));
                }
                _ => {}
            }
        }
    }

    if current_steps.len() >= MIN_HOT_TRACE_STEPS {
        sequences.push(current_steps);
    }

    sequences
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
enum RawTracePartKind {
    ToolCall,
    ToolResult,
    #[serde(other)]
    Other,
}

#[derive(Deserialize)]
struct RawToolTracePart {
    #[serde(rename = "type")]
    kind: RawTracePartKind,
    #[serde(default)]
    id: Option<String>,
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    arguments: Option<Value>,
    #[serde(default)]
    tool_call_id: Option<String>,
    #[serde(default)]
    is_error: Option<bool>,
    #[serde(default)]
    text: Option<serde::de::IgnoredAny>,
    #[serde(default)]
    content: Option<serde::de::IgnoredAny>,
    #[serde(default)]
    thinking: Option<serde::de::IgnoredAny>,
}

#[derive(Deserialize)]
struct RawToolTraceMessage {
    #[serde(default)]
    parts: Vec<RawToolTracePart>,
}

fn build_tool_sequence_trace(steps: &[(String, Value)]) -> ToolSequenceTrace {
    ToolSequenceTrace {
        signature: compute_step_sequence_signature(steps),
        step_count: u32::try_from(steps.len()).unwrap_or(u32::MAX),
        tool_names: steps.iter().map(|(name, _)| name.clone()).collect(),
        fallback_name: synthesize_fallback_suggestion_name(steps),
    }
}

pub fn extract_tool_sequence_traces_from_raw(rows: &[RawToolTraceRow]) -> Vec<ToolSequenceTrace> {
    let mut traces: Vec<ToolSequenceTrace> = Vec::new();
    let mut current_meta: HashMap<String, (String, Value)> = HashMap::new();
    let mut current_steps: Vec<(String, Value)> = Vec::new();

    for row in rows {
        if row.role == "user" {
            if current_steps.len() >= MIN_HOT_TRACE_STEPS {
                traces.push(build_tool_sequence_trace(&current_steps));
            }
            current_steps.clear();
            current_meta.clear();
            continue;
        }
        if row.json.is_empty() {
            continue;
        }
        let Ok(parsed) = serde_json::from_str::<RawToolTraceMessage>(&row.json) else {
            continue;
        };
        for part in parsed.parts {
            let _ = (&part.text, &part.content, &part.thinking);
            match part.kind {
                RawTracePartKind::ToolCall => {
                    if let (Some(id), Some(name), Some(arguments)) =
                        (part.id, part.name, part.arguments)
                    {
                        current_meta.insert(id, (name, arguments));
                    }
                }
                RawTracePartKind::ToolResult => {
                    let Some(tool_call_id) = part.tool_call_id else {
                        continue;
                    };
                    let Some((name, arguments)) = current_meta.remove(&tool_call_id) else {
                        continue;
                    };
                    if part.is_error.unwrap_or(false) || !is_replayable_reflex_tool(&name) {
                        continue;
                    }
                    current_steps.push((name, arguments));
                }
                RawTracePartKind::Other => {}
            }
        }
    }

    if current_steps.len() >= MIN_HOT_TRACE_STEPS {
        traces.push(build_tool_sequence_trace(&current_steps));
    }

    traces
}

fn synthesize_fallback_suggestion_name(steps: &[(String, Value)]) -> String {
    let mut labels: Vec<String> = Vec::new();
    for (name, args) in steps.iter().take(3) {
        let label = match name.as_str() {
            "shell" => {
                let cmd = args
                    .get("command")
                    .or_else(|| args.get("cmd"))
                    .and_then(Value::as_str)
                    .unwrap_or("");
                format!("Run {}", normalize_shell_head(cmd))
            }
            "read_file" => "Read".to_string(),
            "edit" => "Edit".to_string(),
            "write_file" => "Write".to_string(),
            "grep" => "Search".to_string(),
            "glob" => "Scan files".to_string(),
            "web_fetch" => "Fetch page".to_string(),
            "web_search" => "Search web".to_string(),
            other => other.replace('_', " "),
        };
        if labels.last().map(String::as_str) != Some(label.as_str()) {
            labels.push(label);
        }
    }
    let base = labels.join(" → ");
    if base.is_empty() {
        format!("Workflow ({} steps)", steps.len())
    } else {
        redact_text(&base).text
    }
}

fn synthesize_suggestion_name_from_fallback(session_title: &str, fallback_name: &str) -> String {
    let cleaned_title = session_title.trim();
    if !cleaned_title.is_empty() && !cleaned_title.eq_ignore_ascii_case("New Conversation") {
        let truncated: String = cleaned_title.chars().take(64).collect();
        return redact_text(&truncated).text;
    }
    fallback_name.to_string()
}

/// Pure, deterministic hot-trace detector operating on pre-extracted session traces.
pub fn detect_hot_reflex_suggestions_from_traces(
    sessions: &[HotTraceSessionTraces],
    existing_reflexes: &[ReflexRecord],
    dismissed_signatures: &HashSet<String>,
) -> Vec<ReflexSuggestion> {
    let compiled_signatures: HashSet<String> = existing_reflexes
        .iter()
        .filter_map(|reflex| compute_reflex_signature(&reflex.steps))
        .collect();

    struct Bucket {
        occurrence_count: u32,
        step_count: u32,
        tool_names: Vec<String>,
        sample_session_id: String,
        sample_session_title: String,
        sample_fallback_name: String,
        last_seen_ms: i64,
    }

    let mut buckets: HashMap<String, Bucket> = HashMap::new();

    for session in sessions {
        for trace in &session.traces {
            if compiled_signatures.contains(&trace.signature)
                || dismissed_signatures.contains(&trace.signature)
            {
                continue;
            }
            match buckets.get_mut(&trace.signature) {
                Some(entry) => {
                    entry.occurrence_count = entry.occurrence_count.saturating_add(1);
                    if session.updated_at_ms >= entry.last_seen_ms {
                        entry.last_seen_ms = session.updated_at_ms;
                        entry.sample_session_id = session.session_id.clone();
                        entry.sample_session_title = session.session_title.clone();
                        entry.sample_fallback_name = trace.fallback_name.clone();
                    }
                }
                None => {
                    buckets.insert(
                        trace.signature.clone(),
                        Bucket {
                            occurrence_count: 1,
                            step_count: trace.step_count,
                            tool_names: trace.tool_names.clone(),
                            sample_session_id: session.session_id.clone(),
                            sample_session_title: session.session_title.clone(),
                            sample_fallback_name: trace.fallback_name.clone(),
                            last_seen_ms: session.updated_at_ms,
                        },
                    );
                }
            }
        }
    }

    let mut suggestions: Vec<ReflexSuggestion> = buckets
        .into_iter()
        .filter(|(_, b)| b.occurrence_count >= MIN_HOT_TRACE_OCCURRENCES)
        .map(|(signature, b)| ReflexSuggestion {
            signature,
            suggested_name: synthesize_suggestion_name_from_fallback(
                &b.sample_session_title,
                &b.sample_fallback_name,
            ),
            step_count: b.step_count,
            occurrence_count: b.occurrence_count,
            tool_names: b.tool_names,
            sample_session_id: b.sample_session_id,
            sample_session_title: redact_text(&b.sample_session_title).text,
            last_seen_ms: b.last_seen_ms,
        })
        .collect();

    suggestions.sort_by(|a, b| {
        b.occurrence_count
            .cmp(&a.occurrence_count)
            .then_with(|| b.last_seen_ms.cmp(&a.last_seen_ms))
            .then_with(|| a.signature.cmp(&b.signature))
    });
    suggestions.truncate(MAX_HOT_TRACE_SUGGESTIONS);
    suggestions
}

/// Pure, deterministic hot-trace detector: scans recent sessions/turns for
/// multi-step replayable tool sequences that succeeded >= 2 times and are not
/// already covered by an existing compiled Reflex or dismissed by the user.
pub fn detect_hot_reflex_suggestions(
    sessions: &[HotTraceSessionInput],
    existing_reflexes: &[ReflexRecord],
    dismissed_signatures: &HashSet<String>,
) -> Vec<ReflexSuggestion> {
    let traced: Vec<HotTraceSessionTraces> = sessions
        .iter()
        .map(|session| {
            let traces = extract_turn_tool_sequences(&session.messages)
                .into_iter()
                .map(|seq| build_tool_sequence_trace(&seq))
                .collect();
            HotTraceSessionTraces {
                session_id: session.session_id.clone(),
                session_title: session.session_title.clone(),
                updated_at_ms: session.updated_at_ms,
                traces,
            }
        })
        .collect();
    detect_hot_reflex_suggestions_from_traces(&traced, existing_reflexes, dismissed_signatures)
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

    fn turn_with_tools(steps: &[(&str, Value, bool)]) -> Vec<ChatMessage> {
        let mut tool_calls = Vec::new();
        let mut tool_results = Vec::new();
        for (idx, (name, args, is_err)) in steps.iter().enumerate() {
            let call_id = format!("c-{idx}");
            tool_calls.push(ContentPart::ToolCall {
                id: call_id.clone(),
                name: (*name).to_string(),
                arguments: args.clone(),
            });
            tool_results.push(ContentPart::ToolResult {
                tool_call_id: call_id,
                content: if *is_err { "boom" } else { "exit_code: 0\nok" }.to_string(),
                is_error: *is_err,
            });
        }
        vec![
            ChatMessage {
                role: MessageRole::User,
                parts: vec![ContentPart::Text {
                    text: "run workflow".to_string(),
                }],
            },
            ChatMessage {
                role: MessageRole::Assistant,
                parts: tool_calls,
            },
            ChatMessage {
                role: MessageRole::Tool,
                parts: tool_results,
            },
        ]
    }

    #[test]
    fn hot_trace_detector_surfaces_repeated_sequences_filters_non_replayable_and_deduplicates_compiled(
    ) {
        let s1 = HotTraceSessionInput {
            session_id: "sess-1".to_string(),
            session_title: "Verify Rust workspace".to_string(),
            updated_at_ms: 1_000,
            messages: turn_with_tools(&[
                ("todo", json!({"items": []}), false),
                ("read_file", json!({"path": "src/a.rs"}), false),
                ("shell", json!({"command": "cargo test --workspace"}), false),
            ]),
        };
        let s2 = HotTraceSessionInput {
            session_id: "sess-2".to_string(),
            session_title: "Check workspace tests".to_string(),
            updated_at_ms: 2_000,
            messages: turn_with_tools(&[
                ("read_file", json!({"path": "src/b.rs"}), false),
                ("shell", json!({"command": "cargo test --lib"}), false),
            ]),
        };
        // Single-step sequence and failed-step sequence must not trigger suggestions.
        let s3 = HotTraceSessionInput {
            session_id: "sess-3".to_string(),
            session_title: "Failed attempt".to_string(),
            updated_at_ms: 3_000,
            messages: turn_with_tools(&[
                ("read_file", json!({"path": "src/c.rs"}), false),
                ("shell", json!({"command": "cargo test"}), true),
            ]),
        };
        // Non-replayable-only sequence must be ignored.
        let s4 = HotTraceSessionInput {
            session_id: "sess-4".to_string(),
            session_title: "Meta only".to_string(),
            updated_at_ms: 4_000,
            messages: [
                turn_with_tools(&[
                    ("todo", json!({"items": []}), false),
                    (SPAWN_AGENT_SESSION_TOOL_NAME, json!({"name": "a"}), false),
                ]),
                turn_with_tools(&[
                    ("todo", json!({"items": []}), false),
                    (SPAWN_AGENT_SESSION_TOOL_NAME, json!({"name": "b"}), false),
                ]),
            ]
            .concat(),
        };

        let found =
            detect_hot_reflex_suggestions(&[s1.clone(), s2.clone(), s3, s4], &[], &HashSet::new());
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].occurrence_count, 2);
        assert_eq!(found[0].step_count, 2);
        assert_eq!(found[0].tool_names, vec!["read_file", "shell"]);
        assert_eq!(found[0].sample_session_id, "sess-2");
        assert_eq!(found[0].suggested_name, "Check workspace tests");
        assert_eq!(found[0].last_seen_ms, 2_000);

        // Dismissing the signature suppresses it.
        let mut dismissed = HashSet::new();
        dismissed.insert(found[0].signature.clone());
        assert!(
            detect_hot_reflex_suggestions(&[s1.clone(), s2.clone()], &[], &dismissed).is_empty()
        );

        // An already-compiled Reflex with the same normalized sequence suppresses the suggestion.
        let compiled = ReflexRecord {
            id: "rx-1".to_string(),
            project_id: "proj-1".to_string(),
            name: "Existing Reflex".to_string(),
            description: String::new(),
            source_session_id: Some("sess-1".to_string()),
            params: Vec::new(),
            steps: vec![
                ReflexStep {
                    id: "step-1".to_string(),
                    label: "Read file".to_string(),
                    tool_name: "read_file".to_string(),
                    arguments_json: r#"{"path":"src/lib.rs"}"#.to_string(),
                    assertions: Vec::new(),
                    continue_on_error: false,
                },
                ReflexStep {
                    id: "step-2".to_string(),
                    label: "Run tests".to_string(),
                    tool_name: "shell".to_string(),
                    arguments_json: r#"{"command":"cargo test --all"}"#.to_string(),
                    assertions: Vec::new(),
                    continue_on_error: false,
                },
            ],
            allow_self_heal: true,
            version: 1,
            run_count: 1,
            last_run_at_ms: None,
            last_status: None,
            created_at_ms: 1,
            updated_at_ms: 1,
        };
        assert!(detect_hot_reflex_suggestions(&[s1, s2], &[compiled], &HashSet::new()).is_empty());
    }

    #[test]
    fn raw_trace_extraction_matches_full_message_detection_exactly() {
        let s1 = HotTraceSessionInput {
            session_id: "sess-a".to_string(),
            session_title: "New Conversation".to_string(),
            updated_at_ms: 1_000,
            messages: [
                turn_with_tools(&[
                    ("glob", json!({"pattern": "**/*.rs"}), false),
                    ("shell", json!({"command": "cargo test --workspace"}), false),
                ]),
                turn_with_tools(&[
                    ("read_file", json!({"path": "Cargo.toml"}), false),
                    ("shell", json!({"command": "cargo clippy"}), true),
                ]),
            ]
            .concat(),
        };
        let s2 = HotTraceSessionInput {
            session_id: "sess-b".to_string(),
            session_title: "New Conversation".to_string(),
            updated_at_ms: 2_000,
            messages: turn_with_tools(&[
                ("glob", json!({"pattern": "src/**/*.ts"}), false),
                ("shell", json!({"command": "cargo test"}), false),
            ]),
        };

        let expected =
            detect_hot_reflex_suggestions(&[s1.clone(), s2.clone()], &[], &HashSet::new());

        let to_raw_traces = |input: &HotTraceSessionInput| -> HotTraceSessionTraces {
            let rows: Vec<RawToolTraceRow> = input
                .messages
                .iter()
                .enumerate()
                .map(|(seq, msg)| {
                    let role = match msg.role {
                        MessageRole::System => "system",
                        MessageRole::User => "user",
                        MessageRole::Assistant => "assistant",
                        MessageRole::Tool => "tool",
                    };
                    RawToolTraceRow {
                        session_id: input.session_id.clone(),
                        seq: seq as i64,
                        role: role.to_string(),
                        json: if role == "user" {
                            String::new()
                        } else {
                            serde_json::to_string(msg).unwrap()
                        },
                    }
                })
                .collect();
            HotTraceSessionTraces {
                session_id: input.session_id.clone(),
                session_title: input.session_title.clone(),
                updated_at_ms: input.updated_at_ms,
                traces: extract_tool_sequence_traces_from_raw(&rows),
            }
        };

        let actual = detect_hot_reflex_suggestions_from_traces(
            &[to_raw_traces(&s1), to_raw_traces(&s2)],
            &[],
            &HashSet::new(),
        );
        assert_eq!(actual, expected);
        assert_eq!(actual.len(), 1);
        assert_eq!(actual[0].occurrence_count, 2);
    }
}
