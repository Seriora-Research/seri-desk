use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs;
use std::future::Future;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::sync::Arc;

use futures_util::future::join_all;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use seri_providers::{
    aggregate_costs, ChatMessage, ContentPart, CostReport, MessageRole, ModelPricing,
    ReasoningEffort, StreamRequest, TokenUsage, ToolDefinition,
};
use tokio::sync::Mutex as AsyncMutex;
use tokio_util::sync::CancellationToken;

use crate::compaction::SummaryGenerator;
use crate::coordinator::{
    LIST_PROJECT_SESSIONS_TOOL_NAME, READ_SESSION_SUMMARY_TOOL_NAME,
    SEND_SESSION_MESSAGE_TOOL_NAME, SPAWN_AGENT_SESSION_TOOL_NAME,
};
use crate::error::CoreError;
use crate::events::{DenialKind, DoneReason, TurnEvent};
use crate::history::ConversationArchive;
use crate::loop_engine::{
    run_ephemeral_loop, ModelStreamer, ToolCallContext, ToolExecutionOutcome, ToolExecutor,
    ToolUsageRollup, TurnConfig, TurnContext,
};
use crate::plan::{ASK_USER_TOOL_NAME, SUBMIT_PLAN_TOOL_NAME};
use crate::todo::TODO_TOOL_NAME;

pub const DISPATCH_SUBAGENTS_TOOL_NAME: &str = "dispatch_subagents";
pub const MAX_TASKS_PER_DISPATCH: usize = 3;
pub const MAX_CHILD_ITERATIONS: u32 = 25;

pub const BUILTIN_EXPLORE_ROLE: &str = "explore";
pub const BUILTIN_PLAN_ROLE: &str = "plan";

pub const READ_ONLY_BUILTIN_TOOLS: &[&str] = &[
    "read_file",
    "read_artifact",
    "grep",
    "glob",
    "lsp",
    "bg_status",
    "bg_wait",
    "terminal_list",
    "terminal_read",
    "terminal_wait",
];
pub const KNOWN_WORKSPACE_TOOLS: &[&str] = &[
    "read_file",
    "read_artifact",
    "write_file",
    "edit",
    "grep",
    "glob",
    "lsp",
    "lsp_diagnostics",
    "lsp_definition",
    "lsp_references",
    "lsp_hover",
    "shell",
    "bg_start",
    "bg_status",
    "bg_wait",
    "bg_stop",
    "terminal_open",
    "terminal_exec",
    "terminal_send_input",
    "terminal_read",
    "terminal_wait",
    "terminal_signal",
    "terminal_list",
    "terminal_request_human",
    "web_fetch",
    "web_search",
    "browser_open",
    "browser_snapshot",
    "browser_click",
    "browser_click_point",
    "browser_type",
    "browser_press_key",
    "browser_select",
    "browser_wait",
    "browser_scroll",
    "browser_screenshot",
    "browser_request_human",
    "browser_close",
];
pub const FORBIDDEN_CHILD_TOOLS: &[&str] = &[
    DISPATCH_SUBAGENTS_TOOL_NAME,
    TODO_TOOL_NAME,
    ASK_USER_TOOL_NAME,
    SUBMIT_PLAN_TOOL_NAME,
    SPAWN_AGENT_SESSION_TOOL_NAME,
    SEND_SESSION_MESSAGE_TOOL_NAME,
    LIST_PROJECT_SESSIONS_TOOL_NAME,
    READ_SESSION_SUMMARY_TOOL_NAME,
];
pub const RESERVED_AGENT_NAMES: &[&str] = &[
    BUILTIN_EXPLORE_ROLE,
    BUILTIN_PLAN_ROLE,
    "help",
    "clear",
    "compact",
    "fork",
    "undo",
    "rewind",
    "settings",
    "model",
    "status",
    "quit",
    "exit",
];

const MAX_DESCRIPTION_LENGTH: usize = 500;
const CANCELLED_SUMMARY: &str = "cancelled before it produced a summary";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "kebab-case")]
pub enum SubagentStatus {
    Started,
    Succeeded,
    Failed,
    Cancelled,
    NotRun,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentDefinition {
    pub name: String,
    pub description: String,
    pub system_prompt: String,
    pub allowed_tools: Option<Vec<String>>,
    pub readonly: bool,
    pub model_override: Option<String>,
    pub provider_override: Option<String>,
    pub effort_override: Option<ReasoningEffort>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RoleRouteOverride {
    pub provider_id: Option<String>,
    pub model_id: Option<String>,
    pub effort: Option<ReasoningEffort>,
}

pub type RoleRouteTable = HashMap<String, RoleRouteOverride>;

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TaskRouteRequest {
    pub provider_id: Option<String>,
    pub model_id: Option<String>,
    pub effort: Option<ReasoningEffort>,
}

pub struct ResolvedChildRoute {
    pub base_request: StreamRequest,
    pub streamer: Arc<dyn ModelStreamer>,
    pub pricing: Option<ModelPricing>,
    pub context_window: u32,
    pub max_output_tokens: Option<u32>,
    pub inherited: bool,
}

pub trait SubagentRouteResolver: Send + Sync {
    fn resolve(
        &self,
        role: &str,
        requested: &RoleRouteOverride,
        parent_request: &StreamRequest,
    ) -> Result<ResolvedChildRoute, CoreError>;
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AgentMarkdownOutcome {
    Loaded {
        agent: AgentDefinition,
        warnings: Vec<String>,
    },
    Skipped {
        warning: String,
    },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SubagentTaskRow {
    pub id: String,
    pub role: String,
    pub goal: String,
    pub status: SubagentStatus,
    pub summary: String,
    pub model: Option<String>,
    pub provider: Option<String>,
    pub inherited: bool,
    pub tool_calls_made: u32,
    pub usage: TokenUsage,
    pub cost: CostReport,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DispatchSubagentsResult {
    pub results: Vec<SubagentTaskRow>,
    pub total_usage: TokenUsage,
    pub total_cost: CostReport,
}

impl DispatchSubagentsResult {
    pub fn into_tool_outcome(self) -> ToolExecutionOutcome {
        let output = serde_json::to_string(&self).unwrap_or_else(|_| "{}".to_string());
        let succeeded = self
            .results
            .iter()
            .filter(|r| r.status == SubagentStatus::Succeeded)
            .count();
        let preview = format!(
            "Dispatched {} subagent task(s): {} succeeded",
            self.results.len(),
            succeeded
        );
        ToolExecutionOutcome::OkWithUsage {
            output,
            output_preview: preview,
            rollup: Box::new(ToolUsageRollup {
                usage: self.total_usage,
                cost: self.total_cost,
            }),
        }
    }
}

#[derive(Debug, Clone)]
pub struct AgentRegistry {
    agents: BTreeMap<String, AgentDefinition>,
}

impl Default for AgentRegistry {
    fn default() -> Self {
        Self::with_builtins()
    }
}

impl AgentRegistry {
    pub fn with_builtins() -> Self {
        let mut agents = BTreeMap::new();
        let explore = builtin_explore_agent();
        let plan = builtin_plan_agent();
        agents.insert(explore.name.clone(), explore);
        agents.insert(plan.name.clone(), plan);
        Self { agents }
    }

    pub fn register(&mut self, def: AgentDefinition) -> Result<(), CoreError> {
        let name = def.name.trim().to_ascii_lowercase();
        if !is_valid_agent_name(&name) {
            return Err(CoreError::InvalidState(format!(
                "invalid agent name '{name}' (must match [a-z0-9][a-z0-9-]*)"
            )));
        }
        if is_reserved_agent_name(&name) {
            return Err(CoreError::InvalidState(format!(
                "agent name '{name}' is reserved"
            )));
        }
        self.agents
            .insert(name.clone(), AgentDefinition { name, ..def });
        Ok(())
    }

    pub fn load_from_workspace(&mut self, workspace_roots: &[PathBuf]) -> Vec<String> {
        let (loaded, mut warnings) = load_workspace_agents(workspace_roots);
        for agent in loaded {
            if let Err(err) = self.register(agent) {
                warnings.push(err.to_string());
            }
        }
        warnings
    }

    pub fn get(&self, name: &str) -> Option<&AgentDefinition> {
        self.agents.get(name)
    }

    pub fn names(&self) -> Vec<&str> {
        self.agents.keys().map(String::as_str).collect()
    }

    pub fn all(&self) -> impl Iterator<Item = &AgentDefinition> {
        self.agents.values()
    }
}

pub fn builtin_explore_agent() -> AgentDefinition {
    AgentDefinition {
        name: BUILTIN_EXPLORE_ROLE.to_string(),
        description: "Read-only exploration specialist for finding files, tracing symbols, and gathering grounded facts across a workspace.".to_string(),
        system_prompt: "You are a read-only exploration subagent. Inspect files and directories with read-only tools and return a concise, grounded summary with exact file paths and line numbers. Never attempt modifications or ask the user questions.".to_string(),
        allowed_tools: Some(
            READ_ONLY_BUILTIN_TOOLS
                .iter()
                .map(|s| (*s).to_string())
                .collect(),
        ),
        readonly: true,
        model_override: None,
        provider_override: None,
        effort_override: None,
    }
}

pub fn builtin_plan_agent() -> AgentDefinition {
    AgentDefinition {
        name: BUILTIN_PLAN_ROLE.to_string(),
        description: "Read-only planning specialist for analyzing constraints, trade-offs, and drafting concrete step-by-step plans.".to_string(),
        system_prompt: "You are a read-only planning subagent. Inspect the relevant files, constraints, and edge cases, then return a clear, actionable plan with concrete steps, risks, and verification checks.".to_string(),
        allowed_tools: Some(
            READ_ONLY_BUILTIN_TOOLS
                .iter()
                .map(|s| (*s).to_string())
                .collect(),
        ),
        readonly: true,
        model_override: None,
        provider_override: None,
        effort_override: None,
    }
}

pub fn is_valid_agent_name(name: &str) -> bool {
    let mut chars = name.chars();
    let Some(first) = chars.next() else {
        return false;
    };
    if !(first.is_ascii_lowercase() || first.is_ascii_digit()) {
        return false;
    }
    chars.all(|ch| ch.is_ascii_lowercase() || ch.is_ascii_digit() || ch == '-')
}

pub fn is_reserved_agent_name(name: &str) -> bool {
    RESERVED_AGENT_NAMES.contains(&name)
}

pub fn is_forbidden_child_tool(name: &str) -> bool {
    FORBIDDEN_CHILD_TOOLS.contains(&name)
}

pub fn agent_is_readonly(agent: &AgentDefinition, parent_tools: &dyn ToolExecutor) -> bool {
    if agent.readonly {
        return true;
    }
    match &agent.allowed_tools {
        Some(allowed) => {
            !allowed.is_empty() && allowed.iter().all(|t| parent_tools.is_read_only(t))
        }
        None => parent_tools
            .definitions()
            .iter()
            .filter(|d| !is_forbidden_child_tool(&d.name))
            .all(|d| parent_tools.is_read_only(&d.name)),
    }
}

pub fn parse_agent_markdown(file_path: &Path, raw_text: &str) -> AgentMarkdownOutcome {
    let path_display = file_path.display().to_string();
    let text = raw_text.strip_prefix('\u{feff}').unwrap_or(raw_text);

    let Some((frontmatter_str, body_str)) = extract_frontmatter(text) else {
        return AgentMarkdownOutcome::Skipped {
            warning: format!(
                "agent file {path_display} was skipped: missing YAML frontmatter block"
            ),
        };
    };

    let fields = match parse_simple_yaml_mapping(frontmatter_str) {
        Ok(map) => map,
        Err(reason) => {
            return AgentMarkdownOutcome::Skipped {
                warning: format!(
                    "agent file {path_display} was skipped: invalid YAML frontmatter ({reason})"
                ),
            };
        }
    };

    let mut warnings = Vec::new();

    let fallback_stem = file_path.file_stem().and_then(|s| s.to_str()).unwrap_or("");
    let name = fields
        .get("name")
        .and_then(YamlValue::as_non_empty_str)
        .unwrap_or(fallback_stem)
        .to_ascii_lowercase();

    if !is_valid_agent_name(&name) {
        return AgentMarkdownOutcome::Skipped {
            warning: format!(
                "agent file {path_display} was skipped: \"{name}\" is not a valid agent name (lowercase letters, digits, and '-')"
            ),
        };
    }
    if is_reserved_agent_name(&name) {
        return AgentMarkdownOutcome::Skipped {
            warning: format!(
                "agent file {path_display} was skipped: \"{name}\" is reserved by a built-in agent or command"
            ),
        };
    }

    let explicit_readonly = match fields.get("readonly") {
        None => None,
        Some(YamlValue::Scalar(s)) if s.eq_ignore_ascii_case("true") => Some(true),
        Some(YamlValue::Scalar(s)) if s.eq_ignore_ascii_case("false") => Some(false),
        Some(_) => {
            warnings.push(format!(
                "agent file {path_display}: invalid `readonly` value; defaulting to false"
            ));
            Some(false)
        }
    };

    let (allowed_tools, inferred_readonly) = match fields.get("tools") {
        None => {
            if explicit_readonly == Some(true) {
                (
                    Some(
                        READ_ONLY_BUILTIN_TOOLS
                            .iter()
                            .map(|s| (*s).to_string())
                            .collect(),
                    ),
                    true,
                )
            } else {
                (None, false)
            }
        }
        Some(raw_tools) => {
            let raw_entries = yaml_value_to_tool_entries(raw_tools);
            let mut granted = Vec::new();
            for entry in raw_entries {
                let lower = entry.to_ascii_lowercase();
                if is_forbidden_child_tool(&lower) {
                    warnings.push(format!(
                        "agent file {path_display}: \"{entry}\" is forbidden for subagents and was dropped"
                    ));
                    continue;
                }
                let Some(canonical) = canonicalize_tool_alias(&lower) else {
                    warnings.push(format!(
                        "agent file {path_display}: unknown tool \"{entry}\" was dropped"
                    ));
                    continue;
                };
                if explicit_readonly == Some(true) && !READ_ONLY_BUILTIN_TOOLS.contains(&canonical)
                {
                    warnings.push(format!(
                        "agent file {path_display}: mutating tool \"{canonical}\" dropped because readonly is true"
                    ));
                    continue;
                }
                if !granted
                    .iter()
                    .any(|existing: &String| existing == canonical)
                {
                    granted.push(canonical.to_string());
                }
            }
            if granted.is_empty() {
                return AgentMarkdownOutcome::Skipped {
                    warning: format!(
                        "agent file {path_display} was skipped: `tools` list contained no permitted tools"
                    ),
                };
            }
            let all_readonly = granted
                .iter()
                .all(|tool| READ_ONLY_BUILTIN_TOOLS.contains(&tool.as_str()));
            (Some(granted), all_readonly)
        }
    };

    let readonly = explicit_readonly.unwrap_or(inferred_readonly);

    let mut provider_override = fields
        .get("provider")
        .and_then(YamlValue::as_non_empty_str)
        .map(|s| s.to_ascii_lowercase());
    let mut model_override: Option<String> = None;
    let mut bracket_effort: Option<String> = None;

    if let Some(raw_model) = fields.get("model").and_then(YamlValue::as_non_empty_str) {
        let (model_part, parsed_effort) = split_model_bracket_effort(raw_model);
        bracket_effort = parsed_effort;
        let trimmed = model_part.trim();
        if !trimmed.is_empty() && !trimmed.eq_ignore_ascii_case("inherit") {
            if provider_override.is_none() {
                if let Some((prefix, rest)) = trimmed.split_once('/') {
                    if !prefix.is_empty() && !rest.is_empty() {
                        provider_override = Some(prefix.to_ascii_lowercase());
                        model_override = Some(rest.to_string());
                    } else {
                        model_override = Some(trimmed.to_string());
                    }
                } else {
                    model_override = Some(trimmed.to_string());
                }
            } else {
                model_override = Some(trimmed.to_string());
            }
        }
    }

    let raw_effort = bracket_effort
        .as_deref()
        .or_else(|| fields.get("effort").and_then(YamlValue::as_non_empty_str));
    let effort_override = match raw_effort {
        None => None,
        Some(raw) => match parse_reasoning_effort(raw) {
            Some(effort) => Some(effort),
            None => {
                warnings.push(format!(
                    "agent file {path_display}: unrecognized effort \"{raw}\" was ignored"
                ));
                None
            }
        },
    };

    let mut description = fields
        .get("description")
        .and_then(YamlValue::as_non_empty_str)
        .unwrap_or("")
        .to_string();
    if description.is_empty() {
        warnings.push(format!(
            "agent file {path_display}: missing description; model will not see a summary"
        ));
    } else if description.chars().count() > MAX_DESCRIPTION_LENGTH {
        warnings.push(format!(
            "agent file {path_display}: description exceeded {MAX_DESCRIPTION_LENGTH} characters and was truncated"
        ));
        description = description.chars().take(MAX_DESCRIPTION_LENGTH).collect();
    }

    let body = body_str.trim();
    let system_prompt = if !body.is_empty() {
        body.to_string()
    } else {
        description.clone()
    };

    AgentMarkdownOutcome::Loaded {
        agent: AgentDefinition {
            name,
            description,
            system_prompt,
            allowed_tools,
            readonly,
            model_override,
            provider_override,
            effort_override,
        },
        warnings,
    }
}

pub fn load_workspace_agents(workspace_roots: &[PathBuf]) -> (Vec<AgentDefinition>, Vec<String>) {
    let mut loaded = Vec::new();
    let mut warnings = Vec::new();
    let mut seen_dirs = HashSet::new();

    for root in workspace_roots {
        let agents_dir = root.join(".seri").join("agents");
        if !agents_dir.is_dir() {
            continue;
        }
        let canonical = fs::canonicalize(&agents_dir).unwrap_or_else(|_| agents_dir.clone());
        if !seen_dirs.insert(canonical) {
            continue;
        }

        let Ok(entries) = fs::read_dir(&agents_dir) else {
            warnings.push(format!(
                "failed to read agents directory {}",
                agents_dir.display()
            ));
            continue;
        };

        let mut md_paths: Vec<PathBuf> = entries
            .filter_map(Result::ok)
            .map(|e| e.path())
            .filter(|p| {
                p.is_file()
                    && p.extension()
                        .and_then(|ext| ext.to_str())
                        .is_some_and(|ext| ext.eq_ignore_ascii_case("md"))
            })
            .collect();
        md_paths.sort();

        for path in md_paths {
            match fs::read_to_string(&path) {
                Ok(text) => match parse_agent_markdown(&path, &text) {
                    AgentMarkdownOutcome::Loaded {
                        agent,
                        warnings: file_warnings,
                    } => {
                        warnings.extend(file_warnings);
                        loaded.push(agent);
                    }
                    AgentMarkdownOutcome::Skipped { warning } => warnings.push(warning),
                },
                Err(err) => warnings.push(format!(
                    "agent file {} could not be read: {err}",
                    path.display()
                )),
            }
        }
    }

    (loaded, warnings)
}

pub fn resolve_role_override(
    role: &str,
    agent: &AgentDefinition,
    role_table: &RoleRouteTable,
    task: Option<&TaskRouteRequest>,
) -> RoleRouteOverride {
    let table_entry = role_table.get(role);

    let (provider_id, model_id) = if let Some(req) = task.filter(|r| {
        non_empty_opt(r.model_id.as_deref()).is_some()
            || non_empty_opt(r.provider_id.as_deref()).is_some()
    }) {
        (
            non_empty_opt(req.provider_id.as_deref())
                .or_else(|| non_empty_opt(agent.provider_override.as_deref()))
                .or_else(|| table_entry.and_then(|t| non_empty_opt(t.provider_id.as_deref()))),
            non_empty_opt(req.model_id.as_deref())
                .or_else(|| non_empty_opt(agent.model_override.as_deref()))
                .or_else(|| table_entry.and_then(|t| non_empty_opt(t.model_id.as_deref()))),
        )
    } else if non_empty_opt(agent.model_override.as_deref()).is_some()
        || non_empty_opt(agent.provider_override.as_deref()).is_some()
    {
        (
            non_empty_opt(agent.provider_override.as_deref())
                .or_else(|| table_entry.and_then(|t| non_empty_opt(t.provider_id.as_deref()))),
            non_empty_opt(agent.model_override.as_deref())
                .or_else(|| table_entry.and_then(|t| non_empty_opt(t.model_id.as_deref()))),
        )
    } else if let Some(entry) = table_entry {
        (
            non_empty_opt(entry.provider_id.as_deref()),
            non_empty_opt(entry.model_id.as_deref()),
        )
    } else {
        (None, None)
    };

    let effort = task
        .and_then(|r| r.effort)
        .or(agent.effort_override)
        .or_else(|| table_entry.and_then(|t| t.effort));

    RoleRouteOverride {
        provider_id,
        model_id,
        effort,
    }
}

pub fn dispatch_subagents_tool_definition(registry: &AgentRegistry) -> ToolDefinition {
    let roles: Vec<&str> = registry
        .all()
        .filter(|a| !a.description.is_empty())
        .map(|a| a.name.as_str())
        .collect();
    let roster: String = registry
        .all()
        .filter(|a| !a.description.is_empty())
        .map(|a| {
            let mode = if a.readonly {
                "read-only"
            } else {
                "read-write"
            };
            format!("- `{}` ({mode}): {}", a.name, a.description)
        })
        .collect::<Vec<_>>()
        .join("\n");

    let description = format!(
        "Run up to {MAX_TASKS_PER_DISPATCH} subagent tasks per call on isolated goals. Read-only roles run concurrently; mutating roles run serially. Subagents cannot spawn nested subagents (1-level nesting cap) and run up to {MAX_CHILD_ITERATIONS} iterations each. Tasks beyond {MAX_TASKS_PER_DISPATCH} return status \"not-run\".\nAvailable roles:\n{roster}"
    );

    ToolDefinition {
        name: DISPATCH_SUBAGENTS_TOOL_NAME.to_string(),
        description,
        parameters: json!({
            "type": "object",
            "properties": {
                "tasks": {
                    "type": "array",
                    "minItems": 1,
                    "description": format!("Ordered list of subagent tasks (up to {MAX_TASKS_PER_DISPATCH} execute per call)."),
                    "items": {
                        "type": "object",
                        "properties": {
                            "role": {
                                "type": "string",
                                "enum": roles,
                                "description": "Subagent role name."
                            },
                            "goal": {
                                "type": "string",
                                "description": "Self-contained goal for the subagent to accomplish."
                            },
                            "provider": {
                                "type": "string",
                                "description": "Optional provider override for this child task."
                            },
                            "model": {
                                "type": "string",
                                "description": "Optional model override for this child task."
                            },
                            "effort": {
                                "type": "string",
                                "enum": ["off", "low", "medium", "high", "max"],
                                "description": "Optional reasoning effort override for this child task."
                            }
                        },
                        "required": ["role", "goal"],
                        "additionalProperties": false
                    }
                }
            },
            "required": ["tasks"],
            "additionalProperties": false
        }),
    }
}

pub struct SubagentDispatchContext {
    pub project_id: String,
    pub session_id: String,
    pub workspace_roots: Vec<PathBuf>,
    pub tool_call_id: String,
    pub parent_request: StreamRequest,
    pub parent_config: TurnConfig,
    pub parent_streamer: Arc<dyn ModelStreamer>,
    pub summarizer: Arc<dyn SummaryGenerator>,
    pub parent_tools: Arc<dyn ToolExecutor>,
    pub registry: Arc<AgentRegistry>,
    pub role_routes: RoleRouteTable,
    pub route_resolver: Option<Arc<dyn SubagentRouteResolver>>,
    pub max_child_iterations: Option<u32>,
    pub on_event: Option<Arc<dyn Fn(TurnEvent) + Send + Sync>>,
}

#[derive(Debug, Clone)]
struct ParsedDispatchTask {
    role: String,
    goal: String,
    route_request: TaskRouteRequest,
}

fn parse_dispatch_tasks(args: &Value) -> Result<Vec<ParsedDispatchTask>, CoreError> {
    let Some(obj) = args.as_object() else {
        return Err(CoreError::InvalidState(
            "dispatch_subagents arguments must be a JSON object".to_string(),
        ));
    };
    let Some(raw_tasks) = obj.get("tasks").and_then(Value::as_array) else {
        return Err(CoreError::InvalidState(
            "dispatch_subagents requires a non-empty `tasks` array".to_string(),
        ));
    };
    if raw_tasks.is_empty() {
        return Err(CoreError::InvalidState(
            "dispatch_subagents requires at least one task".to_string(),
        ));
    }

    let mut tasks = Vec::with_capacity(raw_tasks.len());
    for (index, raw) in raw_tasks.iter().enumerate() {
        let Some(task_obj) = raw.as_object() else {
            return Err(CoreError::InvalidState(format!(
                "tasks[{index}] must be a JSON object"
            )));
        };
        let role = task_obj
            .get("role")
            .and_then(Value::as_str)
            .map(str::trim)
            .unwrap_or("")
            .to_ascii_lowercase();
        if role.is_empty() {
            return Err(CoreError::InvalidState(format!(
                "tasks[{index}].role must not be empty"
            )));
        }
        let goal = task_obj
            .get("goal")
            .and_then(Value::as_str)
            .map(str::trim)
            .unwrap_or("");
        if goal.is_empty() {
            return Err(CoreError::InvalidState(format!(
                "tasks[{index}].goal must not be empty"
            )));
        }
        let provider_id = task_obj
            .get("provider")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(|s| s.to_ascii_lowercase());
        let model_id = task_obj
            .get("model")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(ToOwned::to_owned);
        let effort = task_obj
            .get("effort")
            .and_then(Value::as_str)
            .and_then(parse_reasoning_effort);

        tasks.push(ParsedDispatchTask {
            role,
            goal: goal.to_string(),
            route_request: TaskRouteRequest {
                provider_id,
                model_id,
                effort,
            },
        });
    }

    Ok(tasks)
}

pub struct ChildToolExecutor {
    inner: Arc<dyn ToolExecutor>,
    allowed_tools: Option<HashSet<String>>,
    readonly: bool,
}

impl ChildToolExecutor {
    pub fn new(inner: Arc<dyn ToolExecutor>, agent: &AgentDefinition) -> Self {
        let allowed_tools = agent
            .allowed_tools
            .as_ref()
            .map(|list| list.iter().cloned().collect());
        Self {
            inner,
            allowed_tools,
            readonly: agent.readonly,
        }
    }

    fn is_tool_permitted(&self, name: &str) -> bool {
        if is_forbidden_child_tool(name) {
            return false;
        }
        if let Some(allowed) = &self.allowed_tools {
            if !allowed.contains(name) {
                return false;
            }
        }
        !self.readonly || self.inner.is_read_only(name)
    }
}

impl ToolExecutor for ChildToolExecutor {
    fn definitions(&self) -> Vec<ToolDefinition> {
        self.inner
            .definitions()
            .into_iter()
            .filter(|def| self.is_tool_permitted(&def.name))
            .collect()
    }

    fn definitions_version(&self) -> u64 {
        self.inner.definitions_version()
    }

    fn is_read_only(&self, name: &str) -> bool {
        self.is_tool_permitted(name) && self.inner.is_read_only(name)
    }

    fn execute<'a>(
        &'a self,
        name: &'a str,
        arguments: &'a Value,
        ctx: ToolCallContext,
        cancel: CancellationToken,
    ) -> Pin<Box<dyn Future<Output = ToolExecutionOutcome> + Send + 'a>> {
        if !self.is_tool_permitted(name) {
            let reason = if is_forbidden_child_tool(name) {
                format!("Tool \"{name}\" is forbidden inside a subagent (1-level nesting cap).")
            } else if self.readonly && !self.inner.is_read_only(name) {
                format!("Tool \"{name}\" is blocked for read-only subagent.")
            } else {
                format!("Tool \"{name}\" is not permitted for this subagent role.")
            };
            return Box::pin(async move {
                ToolExecutionOutcome::Denied {
                    kind: DenialKind::Blocked,
                    reason,
                    is_destructive: false,
                    withhold_arguments: false,
                }
            });
        }
        self.inner.execute(name, arguments, ctx, cancel)
    }
}

pub async fn execute_dispatch_subagents(
    ctx: &SubagentDispatchContext,
    args: &Value,
    cancel: CancellationToken,
) -> Result<DispatchSubagentsResult, CoreError> {
    let tasks = parse_dispatch_tasks(args)?;
    let write_mutex = Arc::new(AsyncMutex::new(()));

    let futures: Vec<_> = tasks
        .into_iter()
        .enumerate()
        .map(|(index, task)| {
            let subagent_id = format!("{}:{index}", ctx.tool_call_id);
            let write_mutex = Arc::clone(&write_mutex);
            let child_cancel = cancel.child_token();

            async move {
                if index >= MAX_TASKS_PER_DISPATCH {
                    let summary = format!(
                        "not run: this dispatch already used its {MAX_TASKS_PER_DISPATCH}-task limit; re-dispatch this task on its own"
                    );
                    let row = not_run_row(subagent_id, &task, summary);
                    emit_subagent_row(ctx.on_event.as_ref(), &row);
                    return row;
                }

                let Some(agent) = ctx.registry.get(&task.role).cloned() else {
                    let summary = format!(
                        "not run: no agent named \"{}\" is registered in this session",
                        task.role
                    );
                    let row = not_run_row(subagent_id, &task, summary);
                    emit_subagent_row(ctx.on_event.as_ref(), &row);
                    return row;
                };

                let is_readonly = agent_is_readonly(&agent, ctx.parent_tools.as_ref());
                if is_readonly {
                    run_single_subagent(ctx, subagent_id, &agent, &task, child_cancel).await
                } else {
                    let _write_guard = tokio::select! {
                        biased;
                        () = child_cancel.cancelled() => {
                            let row = cancelled_before_start_row(subagent_id, &agent, &task, &ctx.parent_request);
                            emit_subagent_row(ctx.on_event.as_ref(), &row);
                            return row;
                        }
                        guard = write_mutex.lock() => guard,
                    };
                    run_single_subagent(ctx, subagent_id, &agent, &task, child_cancel).await
                }
            }
        })
        .collect();

    let results = join_all(futures).await;

    let mut total_usage = TokenUsage::default();
    let mut costs = Vec::new();
    for row in &results {
        if row.status != SubagentStatus::NotRun {
            total_usage = add_usage(total_usage, row.usage);
            costs.push(row.cost.clone());
        }
    }
    let total_cost = aggregate_costs(&costs);

    Ok(DispatchSubagentsResult {
        results,
        total_usage,
        total_cost,
    })
}

async fn run_single_subagent(
    ctx: &SubagentDispatchContext,
    subagent_id: String,
    agent: &AgentDefinition,
    task: &ParsedDispatchTask,
    cancel: CancellationToken,
) -> SubagentTaskRow {
    let route = resolve_child_route(ctx, agent, &task.route_request);
    let provider = route.base_request.provider_id.clone();
    let model = route.base_request.model_id.clone();
    let inherited = route.inherited;

    emit_event(
        ctx.on_event.as_ref(),
        TurnEvent::SubagentEvent {
            subagent_id: subagent_id.clone(),
            role: agent.name.clone(),
            status: SubagentStatus::Started,
            summary: task.goal.clone(),
            usage: TokenUsage::default(),
            cost: aggregate_costs(&[]),
        },
    );

    let mut child_request = route.base_request;
    child_request.system_prompt = Some(compose_child_system_prompt(
        ctx.parent_request.system_prompt.as_deref(),
        agent,
    ));

    let max_iterations = ctx
        .max_child_iterations
        .unwrap_or(MAX_CHILD_ITERATIONS)
        .clamp(1, MAX_CHILD_ITERATIONS);

    let child_config = TurnConfig {
        max_iterations,
        compaction_threshold: ctx.parent_config.compaction_threshold,
        preserve_recent_tokens: ctx.parent_config.preserve_recent_tokens,
        context_window: route.context_window,
        max_output_tokens: route.max_output_tokens,
        max_duration: ctx.parent_config.max_duration,
        pricing: route.pricing,
        max_consecutive_denials: ctx.parent_config.max_consecutive_denials,
        max_transient_retries: ctx.parent_config.max_transient_retries,
        transient_retry_base_ms: ctx.parent_config.transient_retry_base_ms,
        doom_loop_threshold: ctx.parent_config.doom_loop_threshold,
        enable_completion_ratchet: ctx.parent_config.enable_completion_ratchet,
    };

    let child_ctx = TurnContext {
        project_id: ctx.project_id.clone(),
        session_id: format!("{}::subagent::{subagent_id}", ctx.session_id),
        workspace_roots: ctx.workspace_roots.clone(),
        base_request: child_request,
        config: child_config,
        compaction_hold: None,
        steering: None,
    };

    let mut archive = ConversationArchive::default();
    archive.push(ChatMessage {
        role: MessageRole::User,
        parts: vec![ContentPart::Text {
            text: task.goal.clone(),
        }],
    });

    let child_tools = ChildToolExecutor::new(Arc::clone(&ctx.parent_tools), agent);
    let mut segment = String::new();
    let mut tool_calls_made: u32 = 0;
    let mut denied_count: u32 = 0;
    let mut last_error: Option<String> = None;

    let loop_result = run_ephemeral_loop(
        child_ctx,
        &mut archive,
        route.streamer.as_ref(),
        ctx.summarizer.as_ref(),
        &child_tools,
        cancel.clone(),
        |ev| match ev {
            TurnEvent::TextDelta { text } => segment.push_str(&text),
            TurnEvent::ToolCall { .. } => {
                segment.clear();
                tool_calls_made = tool_calls_made.saturating_add(1);
            }
            TurnEvent::PermissionDenied { .. } => {
                denied_count = denied_count.saturating_add(1);
            }
            TurnEvent::Error { message } => {
                last_error = Some(message);
            }
            _ => {}
        },
    )
    .await;

    let row = match loop_result {
        Ok(outcome) => {
            let trimmed = segment.trim();
            let (status, summary) = match outcome.reason {
                DoneReason::Aborted | DoneReason::TimedOut => (
                    SubagentStatus::Cancelled,
                    if trimmed.is_empty() {
                        CANCELLED_SUMMARY.to_string()
                    } else {
                        trimmed.to_string()
                    },
                ),
                DoneReason::ModelRefusal => (
                    SubagentStatus::Failed,
                    if trimmed.is_empty() {
                        "the model refused".to_string()
                    } else {
                        trimmed.to_string()
                    },
                ),
                DoneReason::RepeatedDenials | DoneReason::DestructiveDenied => (
                    SubagentStatus::Failed,
                    if trimmed.is_empty() {
                        format!("tool calls were denied ({denied_count} denied)")
                    } else {
                        trimmed.to_string()
                    },
                ),
                DoneReason::MaxIterations => (
                    SubagentStatus::Failed,
                    if trimmed.is_empty() {
                        "stopped at the iteration cap without a summary".to_string()
                    } else {
                        format!("{trimmed} [stopped at the iteration cap]")
                    },
                ),
                DoneReason::NoToolCall | DoneReason::PlanSubmitted => (
                    SubagentStatus::Succeeded,
                    if trimmed.is_empty() {
                        last_error.unwrap_or_else(|| "produced no summary".to_string())
                    } else {
                        trimmed.to_string()
                    },
                ),
            };

            SubagentTaskRow {
                id: subagent_id,
                role: agent.name.clone(),
                goal: task.goal.clone(),
                status,
                summary,
                model: Some(model),
                provider: Some(provider),
                inherited,
                tool_calls_made,
                usage: outcome.total_usage,
                cost: outcome.total_cost,
            }
        }
        Err(err) => {
            let status = if cancel.is_cancelled() || matches!(err, CoreError::Cancelled) {
                SubagentStatus::Cancelled
            } else {
                SubagentStatus::Failed
            };
            let summary = if status == SubagentStatus::Cancelled {
                CANCELLED_SUMMARY.to_string()
            } else {
                err.to_string()
            };
            SubagentTaskRow {
                id: subagent_id,
                role: agent.name.clone(),
                goal: task.goal.clone(),
                status,
                summary,
                model: Some(model),
                provider: Some(provider),
                inherited,
                tool_calls_made,
                usage: TokenUsage::default(),
                cost: aggregate_costs(&[]),
            }
        }
    };

    emit_subagent_row(ctx.on_event.as_ref(), &row);
    row
}

fn resolve_child_route(
    ctx: &SubagentDispatchContext,
    agent: &AgentDefinition,
    task_request: &TaskRouteRequest,
) -> ResolvedChildRoute {
    let requested = resolve_role_override(&agent.name, agent, &ctx.role_routes, Some(task_request));
    let wants_route_change = requested.provider_id.is_some() || requested.model_id.is_some();

    if wants_route_change {
        if let Some(resolver) = &ctx.route_resolver {
            match resolver.resolve(&agent.name, &requested, &ctx.parent_request) {
                Ok(mut resolved) => {
                    if let Some(effort) = requested.effort {
                        resolved.base_request.reasoning_effort = Some(effort);
                    }
                    return resolved;
                }
                Err(err) => {
                    emit_event(
                        ctx.on_event.as_ref(),
                        TurnEvent::Warning {
                            message: format!(
                                "Subagent role '{}' route override failed ({err}); falling back to parent model route.",
                                agent.name
                            ),
                        },
                    );
                }
            }
        } else {
            emit_event(
                ctx.on_event.as_ref(),
                TurnEvent::Warning {
                    message: format!(
                        "Subagent role '{}' requested a model override without a route resolver; falling back to parent model route.",
                        agent.name
                    ),
                },
            );
        }
    }

    let mut inherited_request = ctx.parent_request.clone();
    if let Some(effort) = requested.effort {
        inherited_request.reasoning_effort = Some(effort);
    }

    ResolvedChildRoute {
        base_request: inherited_request,
        streamer: Arc::clone(&ctx.parent_streamer),
        pricing: ctx.parent_config.pricing.clone(),
        context_window: ctx.parent_config.context_window,
        max_output_tokens: ctx.parent_config.max_output_tokens,
        inherited: true,
    }
}

fn strip_parent_interactive_overlays(parent_system: &str) -> String {
    let mut kept = Vec::new();
    for section in parent_system.split("\n\n") {
        let trimmed = section.trim();
        if trimmed.is_empty() {
            continue;
        }
        if trimmed.starts_with("# Asking the user")
            || trimmed.starts_with("# Plan Mode (Read-Only)")
            || trimmed.starts_with("# Planning & Checklists")
            || trimmed.starts_with("# Multi-session")
            || trimmed.starts_with("# Subagent")
        {
            continue;
        }
        kept.push(trimmed);
    }
    kept.join("\n\n")
}

fn compose_child_system_prompt(parent_system: Option<&str>, agent: &AgentDefinition) -> String {
    let tools_note = match agent.allowed_tools.as_deref() {
        Some(tools) if !tools.is_empty() => {
            format!("\nAllowed tools for this role: {}.", tools.join(", "))
        }
        _ => String::new(),
    };
    let readonly_note = if agent.readonly {
        " You are strictly read-only: do not attempt file writes, edits, or mutating commands."
    } else {
        ""
    };
    let forbidden_list = FORBIDDEN_CHILD_TOOLS
        .iter()
        .map(|name| format!("`{name}`"))
        .collect::<Vec<_>>()
        .join(", ");
    let role_block = format!(
        "# Subagent Role: {}\n{}{}\n\nYou are running as an autonomous child subagent. Do not attempt to call any of these unavailable parent-only tools: {forbidden_list}.{} Return your final answer concisely as your sole deliverable to the parent agent.",
        agent.name,
        agent.system_prompt.trim(),
        tools_note,
        readonly_note
    );
    match parent_system
        .map(strip_parent_interactive_overlays)
        .filter(|s| !s.is_empty())
    {
        Some(parent) => format!("{parent}\n\n{role_block}"),
        None => role_block,
    }
}

fn not_run_row(id: String, task: &ParsedDispatchTask, summary: String) -> SubagentTaskRow {
    SubagentTaskRow {
        id,
        role: task.role.clone(),
        goal: task.goal.clone(),
        status: SubagentStatus::NotRun,
        summary,
        model: None,
        provider: None,
        inherited: false,
        tool_calls_made: 0,
        usage: TokenUsage::default(),
        cost: aggregate_costs(&[]),
    }
}

fn cancelled_before_start_row(
    id: String,
    agent: &AgentDefinition,
    task: &ParsedDispatchTask,
    parent_request: &StreamRequest,
) -> SubagentTaskRow {
    SubagentTaskRow {
        id,
        role: agent.name.clone(),
        goal: task.goal.clone(),
        status: SubagentStatus::Cancelled,
        summary: CANCELLED_SUMMARY.to_string(),
        model: Some(parent_request.model_id.clone()),
        provider: Some(parent_request.provider_id.clone()),
        inherited: true,
        tool_calls_made: 0,
        usage: TokenUsage::default(),
        cost: aggregate_costs(&[]),
    }
}

fn emit_subagent_row(sink: Option<&Arc<dyn Fn(TurnEvent) + Send + Sync>>, row: &SubagentTaskRow) {
    emit_event(
        sink,
        TurnEvent::SubagentEvent {
            subagent_id: row.id.clone(),
            role: row.role.clone(),
            status: row.status,
            summary: row.summary.clone(),
            usage: row.usage,
            cost: row.cost.clone(),
        },
    );
}

fn emit_event(sink: Option<&Arc<dyn Fn(TurnEvent) + Send + Sync>>, event: TurnEvent) {
    if let Some(cb) = sink {
        cb(event);
    }
}

fn add_usage(a: TokenUsage, b: TokenUsage) -> TokenUsage {
    TokenUsage {
        input_tokens: a.input_tokens.saturating_add(b.input_tokens),
        output_tokens: a.output_tokens.saturating_add(b.output_tokens),
        cache_read_tokens: a.cache_read_tokens.saturating_add(b.cache_read_tokens),
        cache_write_tokens: a.cache_write_tokens.saturating_add(b.cache_write_tokens),
    }
}

fn non_empty_opt(value: Option<&str>) -> Option<String> {
    value
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToOwned::to_owned)
}

fn parse_reasoning_effort(raw: &str) -> Option<ReasoningEffort> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "off" => Some(ReasoningEffort::Off),
        "low" => Some(ReasoningEffort::Low),
        "medium" => Some(ReasoningEffort::Medium),
        "high" => Some(ReasoningEffort::High),
        "max" => Some(ReasoningEffort::Max),
        _ => None,
    }
}

fn canonicalize_tool_alias(lower: &str) -> Option<&'static str> {
    match lower {
        "read" | "read_file" => Some("read_file"),
        "write" | "write_file" => Some("write_file"),
        "edit" => Some("edit"),
        "grep" => Some("grep"),
        "glob" => Some("glob"),
        "shell" | "bash" | "powershell" => Some("shell"),
        "web_fetch" => Some("web_fetch"),
        "web_search" => Some("web_search"),
        _ => KNOWN_WORKSPACE_TOOLS.iter().copied().find(|&t| t == lower),
    }
}

fn split_model_bracket_effort(raw: &str) -> (&str, Option<String>) {
    let trimmed = raw.trim();
    let Some(open) = trimmed.rfind('[') else {
        return (trimmed, None);
    };
    let Some(rest) = trimmed.get(open + 1..) else {
        return (trimmed, None);
    };
    let Some(inner) = rest.strip_suffix(']') else {
        return (trimmed, None);
    };

    let mut effort = None;
    for pair in inner.split(',') {
        if let Some((k, v)) = pair.split_once('=') {
            if k.trim().eq_ignore_ascii_case("effort") {
                let val = v.trim();
                if !val.is_empty() {
                    effort = Some(val.to_string());
                }
            }
        }
    }
    (&trimmed[..open], effort)
}

#[derive(Debug, Clone)]
enum YamlValue {
    Scalar(String),
    List(Vec<String>),
}

impl YamlValue {
    fn as_non_empty_str(&self) -> Option<&str> {
        match self {
            Self::Scalar(s) => {
                let trimmed = s.trim();
                if trimmed.is_empty() {
                    None
                } else {
                    Some(trimmed)
                }
            }
            Self::List(_) => None,
        }
    }
}

fn yaml_value_to_tool_entries(value: &YamlValue) -> Vec<String> {
    match value {
        YamlValue::List(items) => items
            .iter()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .collect(),
        YamlValue::Scalar(s) => s
            .split(',')
            .map(|part| unquote_yaml(part.trim()))
            .filter(|part| !part.is_empty())
            .collect(),
    }
}

fn extract_frontmatter(text: &str) -> Option<(&str, &str)> {
    let first_line_end = text.find('\n')?;
    let first_line = text[..first_line_end].trim_end_matches('\r');
    if first_line.trim_end_matches([' ', '\t']) != "---" {
        return None;
    }

    let rest = &text[first_line_end + 1..];
    let mut offset = 0usize;
    for line in rest.split_inclusive('\n') {
        let bare = line.trim_end_matches(['\r', '\n']);
        if bare.trim_end_matches([' ', '\t']) == "---" {
            let front = &rest[..offset];
            let body = &rest[offset + line.len()..];
            return Some((front, body));
        }
        offset += line.len();
    }

    let tail = &rest[offset..];
    if tail.trim_end_matches([' ', '\t', '\r']) == "---" {
        return Some((&rest[..offset], ""));
    }

    None
}

fn parse_simple_yaml_mapping(front: &str) -> Result<HashMap<String, YamlValue>, String> {
    let mut map: HashMap<String, YamlValue> = HashMap::new();
    let mut active_list_key: Option<String> = None;

    for (line_idx, raw_line) in front.lines().enumerate() {
        let line = raw_line.trim_end_matches('\r');
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }

        let is_indented = line.starts_with(' ') || line.starts_with('\t');
        if let Some(item) = trimmed.strip_prefix('-') {
            let item_after_dash = item;
            if item_after_dash.is_empty() || item_after_dash.starts_with([' ', '\t']) {
                let Some(key) = active_list_key.as_ref() else {
                    return Err(format!(
                        "line {}: frontmatter must be a key-value mapping, not a list",
                        line_idx + 1
                    ));
                };
                let cleaned = unquote_yaml(item_after_dash.trim());
                if let Some(YamlValue::List(items)) = map.get_mut(key) {
                    if !cleaned.is_empty() {
                        items.push(cleaned);
                    }
                }
                continue;
            }
        }
        if is_indented {
            return Err(format!("line {}: unexpected indentation", line_idx + 1));
        }

        let Some((raw_key, raw_val)) = trimmed.split_once(':') else {
            return Err(format!("line {}: expected `key: value`", line_idx + 1));
        };
        let key = raw_key.trim().to_ascii_lowercase();
        if key.is_empty() {
            return Err(format!("line {}: empty key", line_idx + 1));
        }
        let val = raw_val.trim();

        if val.is_empty() {
            map.insert(key.clone(), YamlValue::List(Vec::new()));
            active_list_key = Some(key);
        } else if val.starts_with('[') && val.ends_with(']') {
            let inner = &val[1..val.len() - 1];
            let items: Vec<String> = inner
                .split(',')
                .map(|part| unquote_yaml(part.trim()))
                .filter(|part| !part.is_empty())
                .collect();
            map.insert(key, YamlValue::List(items));
            active_list_key = None;
        } else {
            map.insert(key, YamlValue::Scalar(unquote_yaml(val)));
            active_list_key = None;
        }
    }

    Ok(map)
}

fn unquote_yaml(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.len() >= 2
        && ((trimmed.starts_with('"') && trimmed.ends_with('"'))
            || (trimmed.starts_with('\'') && trimmed.ends_with('\'')))
    {
        trimmed[1..trimmed.len() - 1].to_string()
    } else {
        trimmed.to_string()
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Mutex;
    use std::time::Duration;

    use futures_util::stream;
    use seri_providers::{
        CostStatus, CredentialKind, FinishReason, ProviderCapabilities, ProviderError,
        ReasoningSupport, ReasoningWireFormat, StallConfig, StreamChunk,
    };
    use seri_storage::models::{CreateSessionInput, GENERAL_PROJECT_ID};
    use seri_storage::Database;
    use tempfile::tempdir;

    use super::*;
    use crate::compaction::{SummaryReply, SummaryRequest};
    use crate::loop_engine::{run_turn, ProviderChunkStream, SessionTurnRegistry, StreamFuture};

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

    fn base_stream_request() -> StreamRequest {
        StreamRequest {
            provider_id: "openai".to_string(),
            model_id: "gpt-5".to_string(),
            credential_kind: CredentialKind::ApiKey,
            base_url: "https://api.openai.com/v1".to_string(),
            api_key: Some("test-key".to_string()),
            extra_headers: BTreeMap::new(),
            system_prompt: Some("Parent system prompt".to_string()),
            messages: Vec::new(),
            tools: Vec::new(),
            max_output_tokens: Some(4096),
            temperature: None,
            seed: None,
            reasoning_effort: Some(ReasoningEffort::Medium),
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
        }
    }

    fn test_pricing() -> ModelPricing {
        ModelPricing {
            input_per_million_usd: 2.0,
            output_per_million_usd: 10.0,
            cache_read_per_million_usd: None,
            cache_write_per_million_usd: None,
        }
    }

    #[test]
    fn parse_agent_markdown_handles_frontmatter_bom_crlf_tools_and_rejects_reserved_names() {
        let valid_md = "\u{feff}---\r\nname: reviewer\r\ndescription: \"Code review specialist\"\r\nreadonly: true\r\ntools:\r\n  - read\r\n  - grep\r\n  - write_file\r\n  - dispatch_subagents\r\nmodel: anthropic/claude-sonnet-4-5[effort=high]\r\n---\r\nInspect diffs carefully and report bugs.\r\n";

        let outcome = parse_agent_markdown(Path::new(".seri/agents/reviewer.md"), valid_md);
        let AgentMarkdownOutcome::Loaded { agent, warnings } = outcome else {
            panic!("expected loaded agent, got {outcome:?}");
        };
        assert_eq!(agent.name, "reviewer");
        assert_eq!(agent.description, "Code review specialist");
        assert!(agent.readonly);
        assert_eq!(
            agent.allowed_tools,
            Some(vec!["read_file".to_string(), "grep".to_string()])
        );
        assert_eq!(agent.provider_override.as_deref(), Some("anthropic"));
        assert_eq!(agent.model_override.as_deref(), Some("claude-sonnet-4-5"));
        assert_eq!(agent.effort_override, Some(ReasoningEffort::High));
        assert_eq!(
            agent.system_prompt,
            "Inspect diffs carefully and report bugs."
        );
        assert_eq!(warnings.len(), 2);

        // Reserved built-in names must be skipped
        let reserved_md = "---\nname: explore\ndescription: Shadow explore\n---\nBody";
        assert!(matches!(
            parse_agent_markdown(Path::new(".seri/agents/explore.md"), reserved_md),
            AgentMarkdownOutcome::Skipped { .. }
        ));

        // Missing frontmatter skipped
        assert!(matches!(
            parse_agent_markdown(Path::new(".seri/agents/bad.md"), "No frontmatter here"),
            AgentMarkdownOutcome::Skipped { .. }
        ));

        // Workspace loader reads .seri/agents/*.md cleanly
        let dir = tempdir().unwrap();
        let agents_dir = dir.path().join(".seri").join("agents");
        fs::create_dir_all(&agents_dir).unwrap();
        fs::write(
            agents_dir.join("coder.md"),
            "---\ndescription: Implements edits\ntools: [read_file, edit, write_file]\n---\nMake clean edits.",
        )
        .unwrap();

        let mut registry = AgentRegistry::with_builtins();
        let warnings = registry.load_from_workspace(&[dir.path().to_path_buf()]);
        assert!(warnings.is_empty());
        let coder = registry.get("coder").unwrap();
        assert!(!coder.readonly);
        assert_eq!(
            coder.allowed_tools,
            Some(vec![
                "read_file".to_string(),
                "edit".to_string(),
                "write_file".to_string()
            ])
        );
    }

    #[test]
    fn resolve_role_override_follows_task_frontmatter_table_parent_precedence() {
        let mut agent = builtin_explore_agent();
        let mut table = RoleRouteTable::new();
        table.insert(
            "explore".to_string(),
            RoleRouteOverride {
                provider_id: Some("google".to_string()),
                model_id: Some("gemini-2.5-flash".to_string()),
                effort: Some(ReasoningEffort::Low),
            },
        );

        // Role table wins over parent when neither agent nor task specifies override
        let from_table = resolve_role_override("explore", &agent, &table, None);
        assert_eq!(from_table.provider_id.as_deref(), Some("google"));
        assert_eq!(from_table.model_id.as_deref(), Some("gemini-2.5-flash"));
        assert_eq!(from_table.effort, Some(ReasoningEffort::Low));

        // Agent frontmatter wins over role table
        agent.provider_override = Some("anthropic".to_string());
        agent.model_override = Some("claude-haiku-4-5".to_string());
        agent.effort_override = Some(ReasoningEffort::Medium);
        let from_agent = resolve_role_override("explore", &agent, &table, None);
        assert_eq!(from_agent.provider_id.as_deref(), Some("anthropic"));
        assert_eq!(from_agent.model_id.as_deref(), Some("claude-haiku-4-5"));
        assert_eq!(from_agent.effort, Some(ReasoningEffort::Medium));

        // Task override wins over agent frontmatter and role table
        let from_task = resolve_role_override(
            "explore",
            &agent,
            &table,
            Some(&TaskRouteRequest {
                provider_id: Some("openai".to_string()),
                model_id: Some("gpt-5-mini".to_string()),
                effort: Some(ReasoningEffort::High),
            }),
        );
        assert_eq!(from_task.provider_id.as_deref(), Some("openai"));
        assert_eq!(from_task.model_id.as_deref(), Some("gpt-5-mini"));
        assert_eq!(from_task.effort, Some(ReasoningEffort::High));
    }

    struct ConcurrencyTrackingStreamer {
        delay_ms: u64,
        active: Arc<AtomicUsize>,
        max_active: Arc<AtomicUsize>,
        seen_tool_names: Arc<Mutex<Vec<Vec<String>>>>,
        usage: TokenUsage,
    }

    impl ModelStreamer for ConcurrencyTrackingStreamer {
        fn stream<'a>(
            &'a self,
            request: StreamRequest,
            _cancel: CancellationToken,
        ) -> StreamFuture<'a> {
            Box::pin(async move {
                let tool_names: Vec<String> =
                    request.tools.iter().map(|t| t.name.clone()).collect();
                self.seen_tool_names.lock().unwrap().push(tool_names);

                let current = self.active.fetch_add(1, Ordering::SeqCst) + 1;
                self.max_active.fetch_max(current, Ordering::SeqCst);
                tokio::time::sleep(Duration::from_millis(self.delay_ms)).await;
                self.active.fetch_sub(1, Ordering::SeqCst);

                let goal = request
                    .messages
                    .first()
                    .and_then(|m| match m.parts.first() {
                        Some(ContentPart::Text { text }) => Some(text.clone()),
                        _ => None,
                    })
                    .unwrap_or_default();

                let chunks: Vec<Result<StreamChunk, ProviderError>> = vec![
                    Ok(StreamChunk::TextDelta(format!("done: {goal}"))),
                    Ok(StreamChunk::Usage {
                        usage: self.usage,
                        actual_cost_usd: None,
                        served_provider: Some(request.provider_id),
                    }),
                    Ok(StreamChunk::Done {
                        finish_reason: FinishReason::Stop,
                    }),
                ];
                let s: ProviderChunkStream = Box::pin(stream::iter(chunks));
                Ok(s)
            })
        }
    }

    struct MockParentTools;

    impl ToolExecutor for MockParentTools {
        fn definitions(&self) -> Vec<ToolDefinition> {
            [
                "read_file",
                "grep",
                "write_file",
                DISPATCH_SUBAGENTS_TOOL_NAME,
                TODO_TOOL_NAME,
                ASK_USER_TOOL_NAME,
                SUBMIT_PLAN_TOOL_NAME,
            ]
            .into_iter()
            .map(|name| ToolDefinition {
                name: name.to_string(),
                description: name.to_string(),
                parameters: json!({ "type": "object" }),
            })
            .collect()
        }

        fn is_read_only(&self, name: &str) -> bool {
            matches!(name, "read_file" | "grep" | "glob")
        }

        fn execute<'a>(
            &'a self,
            name: &'a str,
            _arguments: &'a Value,
            _ctx: ToolCallContext,
            _cancel: CancellationToken,
        ) -> Pin<Box<dyn Future<Output = ToolExecutionOutcome> + Send + 'a>> {
            let output = format!("executed {name}");
            Box::pin(async move {
                ToolExecutionOutcome::Ok {
                    output_preview: output.clone(),
                    output,
                }
            })
        }
    }

    #[tokio::test]
    async fn dispatch_enforces_three_task_cap_one_level_nesting_and_parallel_reads() {
        let active = Arc::new(AtomicUsize::new(0));
        let max_active = Arc::new(AtomicUsize::new(0));
        let seen_tool_names = Arc::new(Mutex::new(Vec::new()));
        let streamer = Arc::new(ConcurrencyTrackingStreamer {
            delay_ms: 60,
            active: Arc::clone(&active),
            max_active: Arc::clone(&max_active),
            seen_tool_names: Arc::clone(&seen_tool_names),
            usage: TokenUsage {
                input_tokens: 100,
                output_tokens: 50,
                cache_read_tokens: 0,
                cache_write_tokens: 0,
            },
        });

        let events = Arc::new(Mutex::new(Vec::new()));
        let events_sink = Arc::clone(&events);

        let ctx = SubagentDispatchContext {
            project_id: GENERAL_PROJECT_ID.to_string(),
            session_id: "sess-parallel".to_string(),
            workspace_roots: Vec::new(),
            tool_call_id: "call-42".to_string(),
            parent_request: base_stream_request(),
            parent_config: TurnConfig {
                pricing: Some(test_pricing()),
                ..TurnConfig::default()
            },
            parent_streamer: streamer,
            summarizer: Arc::new(NoopSummaryGenerator),
            parent_tools: Arc::new(MockParentTools),
            registry: Arc::new(AgentRegistry::with_builtins()),
            role_routes: RoleRouteTable::new(),
            route_resolver: None,
            max_child_iterations: None,
            on_event: Some(Arc::new(move |ev| {
                events_sink.lock().unwrap().push(ev);
            })),
        };

        let result = execute_dispatch_subagents(
            &ctx,
            &json!({
                "tasks": [
                    { "role": "explore", "goal": "Inspect crate A" },
                    { "role": "explore", "goal": "Inspect crate B" },
                    { "role": "plan", "goal": "Outline plan C" },
                    { "role": "explore", "goal": "Overflow task 4" }
                ]
            }),
            CancellationToken::new(),
        )
        .await
        .unwrap();

        assert_eq!(result.results.len(), 4);
        assert_eq!(result.results[0].status, SubagentStatus::Succeeded);
        assert_eq!(result.results[1].status, SubagentStatus::Succeeded);
        assert_eq!(result.results[2].status, SubagentStatus::Succeeded);
        assert_eq!(result.results[3].status, SubagentStatus::NotRun);
        assert!(result.results[3].summary.contains("3-task limit"));

        // Read-only children ran concurrently!
        assert!(
            max_active.load(Ordering::SeqCst) >= 2,
            "expected concurrent read-only subagents, max_active was {}",
            max_active.load(Ordering::SeqCst)
        );

        // Strict 1-level nesting: none of the forbidden tools were exposed to children!
        for defs in seen_tool_names.lock().unwrap().iter() {
            for forbidden in FORBIDDEN_CHILD_TOOLS {
                assert!(
                    !defs.iter().any(|t| t == forbidden),
                    "forbidden tool {forbidden} leaked to child: {defs:?}"
                );
            }
            assert!(!defs.iter().any(|t| t == "write_file"));
        }

        // Usage and cost rolled up across the 3 executed children
        assert_eq!(result.total_usage.input_tokens, 300);
        assert_eq!(result.total_usage.output_tokens, 150);
        assert_eq!(result.total_cost.status, CostStatus::Estimated);
        assert!(result.total_cost.amount_usd.unwrap() > 0.0);

        // ChildToolExecutor also blocks forbidden tools on direct execute()
        let child_exec =
            ChildToolExecutor::new(Arc::new(MockParentTools), &builtin_explore_agent());
        let blocked = child_exec
            .execute(
                DISPATCH_SUBAGENTS_TOOL_NAME,
                &json!({}),
                ToolCallContext {
                    project_id: GENERAL_PROJECT_ID.to_string(),
                    session_id: "s".to_string(),
                    workspace_roots: Vec::new(),
                    tool_call_id: "c".to_string(),
                },
                CancellationToken::new(),
            )
            .await;
        assert!(matches!(
            blocked,
            ToolExecutionOutcome::Denied {
                kind: DenialKind::Blocked,
                ..
            }
        ));

        // SubagentEvent emitted for started + terminal states
        let recorded = events.lock().unwrap();
        let subagent_events: Vec<_> = recorded
            .iter()
            .filter(|e| matches!(e, TurnEvent::SubagentEvent { .. }))
            .collect();
        assert_eq!(subagent_events.len(), 7); // 3 started + 3 succeeded + 1 not-run
    }

    #[tokio::test]
    async fn mutating_subagents_serialize_through_async_mutex() {
        let active = Arc::new(AtomicUsize::new(0));
        let max_active = Arc::new(AtomicUsize::new(0));
        let seen_tool_names = Arc::new(Mutex::new(Vec::new()));
        let streamer = Arc::new(ConcurrencyTrackingStreamer {
            delay_ms: 50,
            active: Arc::clone(&active),
            max_active: Arc::clone(&max_active),
            seen_tool_names: Arc::clone(&seen_tool_names),
            usage: TokenUsage {
                input_tokens: 40,
                output_tokens: 20,
                cache_read_tokens: 0,
                cache_write_tokens: 0,
            },
        });

        let mut registry = AgentRegistry::with_builtins();
        registry
            .register(AgentDefinition {
                name: "writer".to_string(),
                description: "Edits files".to_string(),
                system_prompt: "Apply edits safely.".to_string(),
                allowed_tools: Some(vec!["read_file".to_string(), "write_file".to_string()]),
                readonly: false,
                model_override: None,
                provider_override: None,
                effort_override: None,
            })
            .unwrap();

        let ctx = SubagentDispatchContext {
            project_id: GENERAL_PROJECT_ID.to_string(),
            session_id: "sess-serial".to_string(),
            workspace_roots: Vec::new(),
            tool_call_id: "call-serial".to_string(),
            parent_request: base_stream_request(),
            parent_config: TurnConfig::default(),
            parent_streamer: streamer,
            summarizer: Arc::new(NoopSummaryGenerator),
            parent_tools: Arc::new(MockParentTools),
            registry: Arc::new(registry),
            role_routes: RoleRouteTable::new(),
            route_resolver: None,
            max_child_iterations: None,
            on_event: None,
        };

        let result = execute_dispatch_subagents(
            &ctx,
            &json!({
                "tasks": [
                    { "role": "writer", "goal": "Edit file A" },
                    { "role": "writer", "goal": "Edit file B" },
                    { "role": "writer", "goal": "Edit file C" }
                ]
            }),
            CancellationToken::new(),
        )
        .await
        .unwrap();

        assert_eq!(result.results.len(), 3);
        assert!(result
            .results
            .iter()
            .all(|r| r.status == SubagentStatus::Succeeded));
        assert_eq!(
            max_active.load(Ordering::SeqCst),
            1,
            "mutating subagents must never overlap"
        );
    }

    struct FailingRouteResolver;

    impl SubagentRouteResolver for FailingRouteResolver {
        fn resolve(
            &self,
            role: &str,
            _requested: &RoleRouteOverride,
            _parent_request: &StreamRequest,
        ) -> Result<ResolvedChildRoute, CoreError> {
            Err(CoreError::InvalidState(format!(
                "missing API key for override on role '{role}'"
            )))
        }
    }

    #[tokio::test]
    async fn route_override_failure_gracefully_falls_back_to_parent_route_with_warning() {
        let streamer = Arc::new(ConcurrencyTrackingStreamer {
            delay_ms: 5,
            active: Arc::new(AtomicUsize::new(0)),
            max_active: Arc::new(AtomicUsize::new(0)),
            seen_tool_names: Arc::new(Mutex::new(Vec::new())),
            usage: TokenUsage {
                input_tokens: 25,
                output_tokens: 15,
                cache_read_tokens: 0,
                cache_write_tokens: 0,
            },
        });

        let events = Arc::new(Mutex::new(Vec::new()));
        let events_sink = Arc::clone(&events);

        let mut role_routes = RoleRouteTable::new();
        role_routes.insert(
            "explore".to_string(),
            RoleRouteOverride {
                provider_id: Some("anthropic".to_string()),
                model_id: Some("claude-sonnet-4-5".to_string()),
                effort: Some(ReasoningEffort::Low),
            },
        );

        let ctx = SubagentDispatchContext {
            project_id: GENERAL_PROJECT_ID.to_string(),
            session_id: "sess-fallback".to_string(),
            workspace_roots: Vec::new(),
            tool_call_id: "call-fb".to_string(),
            parent_request: base_stream_request(),
            parent_config: TurnConfig::default(),
            parent_streamer: streamer,
            summarizer: Arc::new(NoopSummaryGenerator),
            parent_tools: Arc::new(MockParentTools),
            registry: Arc::new(AgentRegistry::with_builtins()),
            role_routes,
            route_resolver: Some(Arc::new(FailingRouteResolver)),
            max_child_iterations: None,
            on_event: Some(Arc::new(move |ev| {
                events_sink.lock().unwrap().push(ev);
            })),
        };

        let result = execute_dispatch_subagents(
            &ctx,
            &json!({ "tasks": [{ "role": "explore", "goal": "Inspect repo" }] }),
            CancellationToken::new(),
        )
        .await
        .unwrap();

        assert_eq!(result.results.len(), 1);
        assert_eq!(result.results[0].status, SubagentStatus::Succeeded);
        assert!(result.results[0].inherited);
        assert_eq!(result.results[0].provider.as_deref(), Some("openai"));
        assert_eq!(result.results[0].model.as_deref(), Some("gpt-5"));

        let warnings: Vec<_> = events
            .lock()
            .unwrap()
            .iter()
            .filter(|ev| matches!(ev, TurnEvent::Warning { .. }))
            .cloned()
            .collect();
        assert_eq!(warnings.len(), 1);
    }

    struct ParentDispatchTurnStreamer {
        step: AtomicUsize,
    }

    impl ModelStreamer for ParentDispatchTurnStreamer {
        fn stream<'a>(
            &'a self,
            _request: StreamRequest,
            _cancel: CancellationToken,
        ) -> StreamFuture<'a> {
            let step = self.step.fetch_add(1, Ordering::SeqCst);
            Box::pin(async move {
                let chunks: Vec<Result<StreamChunk, ProviderError>> = if step == 0 {
                    vec![
                        Ok(StreamChunk::ToolCallComplete {
                            id: "call-sub".to_string(),
                            name: DISPATCH_SUBAGENTS_TOOL_NAME.to_string(),
                            arguments: json!({
                                "tasks": [
                                    { "role": "explore", "goal": "Check storage" },
                                    { "role": "plan", "goal": "Draft steps" }
                                ]
                            }),
                        }),
                        Ok(StreamChunk::Usage {
                            usage: TokenUsage {
                                input_tokens: 100,
                                output_tokens: 20,
                                cache_read_tokens: 0,
                                cache_write_tokens: 0,
                            },
                            actual_cost_usd: None,
                            served_provider: Some("openai".to_string()),
                        }),
                        Ok(StreamChunk::Done {
                            finish_reason: FinishReason::ToolCalls,
                        }),
                    ]
                } else {
                    vec![
                        Ok(StreamChunk::TextDelta(
                            "All subagents finished.".to_string(),
                        )),
                        Ok(StreamChunk::Usage {
                            usage: TokenUsage {
                                input_tokens: 200,
                                output_tokens: 30,
                                cache_read_tokens: 0,
                                cache_write_tokens: 0,
                            },
                            actual_cost_usd: None,
                            served_provider: Some("openai".to_string()),
                        }),
                        Ok(StreamChunk::Done {
                            finish_reason: FinishReason::Stop,
                        }),
                    ]
                };
                let s: ProviderChunkStream = Box::pin(stream::iter(chunks));
                Ok(s)
            })
        }
    }

    struct DispatchingParentExecutor {
        child_streamer: Arc<dyn ModelStreamer>,
        registry: Arc<AgentRegistry>,
        parent_request: StreamRequest,
        parent_config: TurnConfig,
    }

    impl ToolExecutor for DispatchingParentExecutor {
        fn definitions(&self) -> Vec<ToolDefinition> {
            vec![dispatch_subagents_tool_definition(&self.registry)]
        }

        fn is_read_only(&self, _name: &str) -> bool {
            false
        }

        fn execute<'a>(
            &'a self,
            name: &'a str,
            arguments: &'a Value,
            ctx: ToolCallContext,
            cancel: CancellationToken,
        ) -> Pin<Box<dyn Future<Output = ToolExecutionOutcome> + Send + 'a>> {
            Box::pin(async move {
                if name != DISPATCH_SUBAGENTS_TOOL_NAME {
                    return ToolExecutionOutcome::Error {
                        message: format!("unexpected tool {name}"),
                    };
                }
                let dispatch_ctx = SubagentDispatchContext {
                    project_id: ctx.project_id,
                    session_id: ctx.session_id,
                    workspace_roots: ctx.workspace_roots,
                    tool_call_id: ctx.tool_call_id,
                    parent_request: self.parent_request.clone(),
                    parent_config: self.parent_config.clone(),
                    parent_streamer: Arc::clone(&self.child_streamer),
                    summarizer: Arc::new(NoopSummaryGenerator),
                    parent_tools: Arc::new(MockParentTools),
                    registry: Arc::clone(&self.registry),
                    role_routes: RoleRouteTable::new(),
                    route_resolver: None,
                    max_child_iterations: None,
                    on_event: None,
                };
                match execute_dispatch_subagents(&dispatch_ctx, arguments, cancel).await {
                    Ok(res) => res.into_tool_outcome(),
                    Err(err) => ToolExecutionOutcome::Error {
                        message: err.to_string(),
                    },
                }
            })
        }
    }

    #[tokio::test]
    async fn parent_turn_rolls_up_child_usage_and_cost() {
        let db = Database::open_in_memory().unwrap();
        let session = db
            .create_session(CreateSessionInput {
                project_id: GENERAL_PROJECT_ID.to_string(),
                title: Some("Rollup test".to_string()),
            })
            .unwrap();

        let parent_request = base_stream_request();
        let parent_config = TurnConfig {
            pricing: Some(test_pricing()),
            ..TurnConfig::default()
        };
        let child_streamer = Arc::new(ConcurrencyTrackingStreamer {
            delay_ms: 5,
            active: Arc::new(AtomicUsize::new(0)),
            max_active: Arc::new(AtomicUsize::new(0)),
            seen_tool_names: Arc::new(Mutex::new(Vec::new())),
            usage: TokenUsage {
                input_tokens: 500,
                output_tokens: 100,
                cache_read_tokens: 0,
                cache_write_tokens: 0,
            },
        });
        let executor = DispatchingParentExecutor {
            child_streamer,
            registry: Arc::new(AgentRegistry::with_builtins()),
            parent_request: parent_request.clone(),
            parent_config: parent_config.clone(),
        };

        let mut archive = ConversationArchive::default();
        archive.push(ChatMessage {
            role: MessageRole::User,
            parts: vec![ContentPart::Text {
                text: "Explore and plan".to_string(),
            }],
        });

        let turn_ctx = TurnContext {
            project_id: GENERAL_PROJECT_ID.to_string(),
            session_id: session.id.clone(),
            workspace_roots: Vec::new(),
            base_request: parent_request,
            config: parent_config,
            compaction_hold: None,
            steering: None,
        };

        let outcome = run_turn(
            turn_ctx,
            &mut archive,
            &db,
            &SessionTurnRegistry::new(),
            &ParentDispatchTurnStreamer {
                step: AtomicUsize::new(0),
            },
            &NoopSummaryGenerator,
            &executor,
            CancellationToken::new(),
            |_| {},
        )
        .await
        .unwrap();

        assert_eq!(outcome.reason, DoneReason::NoToolCall);
        // Parent step 1 (100/20) + 2 children (2 * 500/100) + parent step 2 (200/30) = 1300 / 250
        assert_eq!(outcome.total_usage.input_tokens, 1300);
        assert_eq!(outcome.total_usage.output_tokens, 250);
        assert_eq!(outcome.total_cost.status, CostStatus::Estimated);
        let expected_usd = (1300.0 * 2.0 + 250.0 * 10.0) / 1_000_000.0;
        assert!((outcome.total_cost.amount_usd.unwrap() - expected_usd).abs() < 1e-9);
    }

    struct LoopingToolCallStreamer {
        calls: Arc<AtomicUsize>,
    }

    impl ModelStreamer for LoopingToolCallStreamer {
        fn stream<'a>(
            &'a self,
            _request: StreamRequest,
            _cancel: CancellationToken,
        ) -> StreamFuture<'a> {
            let n = self.calls.fetch_add(1, Ordering::SeqCst);
            Box::pin(async move {
                let chunks: Vec<Result<StreamChunk, ProviderError>> = vec![
                    Ok(StreamChunk::ToolCallComplete {
                        id: format!("loop-call-{n}"),
                        name: "read_file".to_string(),
                        arguments: json!({ "path": format!("Cargo-{n}.toml") }),
                    }),
                    Ok(StreamChunk::Usage {
                        usage: TokenUsage {
                            input_tokens: 10,
                            output_tokens: 5,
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

    #[tokio::test]
    async fn child_subagent_is_clamped_to_max_child_iterations_cap() {
        let calls = Arc::new(AtomicUsize::new(0));
        let streamer = Arc::new(LoopingToolCallStreamer {
            calls: Arc::clone(&calls),
        });

        let ctx = SubagentDispatchContext {
            project_id: GENERAL_PROJECT_ID.to_string(),
            session_id: "sess-cap".to_string(),
            workspace_roots: Vec::new(),
            tool_call_id: "call-cap".to_string(),
            parent_request: base_stream_request(),
            parent_config: TurnConfig::default(),
            parent_streamer: streamer,
            summarizer: Arc::new(NoopSummaryGenerator),
            parent_tools: Arc::new(MockParentTools),
            registry: Arc::new(AgentRegistry::with_builtins()),
            role_routes: RoleRouteTable::new(),
            route_resolver: None,
            max_child_iterations: Some(100),
            on_event: None,
        };

        let result = execute_dispatch_subagents(
            &ctx,
            &json!({ "tasks": [{ "role": "explore", "goal": "Loop forever" }] }),
            CancellationToken::new(),
        )
        .await
        .unwrap();

        assert_eq!(calls.load(Ordering::SeqCst), MAX_CHILD_ITERATIONS as usize);
        assert_eq!(result.results[0].tool_calls_made, MAX_CHILD_ITERATIONS);
        assert_eq!(result.results[0].status, SubagentStatus::Failed);
        assert!(result.results[0].summary.contains("iteration cap"));
    }

    #[test]
    fn compose_child_system_prompt_strips_parent_interactive_overlays_and_lists_role_tools() {
        let parent = "# Runtime context\n- Platform: Windows\n\n# Asking the user\nUse `ask_user` when needed.\n\n# Plan Mode (Read-Only)\nCall `submit_plan`.";
        let explore = builtin_explore_agent();
        let composed = compose_child_system_prompt(Some(parent), &explore);
        assert!(composed.contains("# Runtime context"));
        assert!(!composed.contains("# Asking the user"));
        assert!(!composed.contains("# Plan Mode (Read-Only)"));
        assert!(composed.contains(&format!(
            "Allowed tools for this role: {}.",
            READ_ONLY_BUILTIN_TOOLS.join(", ")
        )));
        for forbidden in FORBIDDEN_CHILD_TOOLS {
            assert!(
                composed.contains(forbidden),
                "expected forbidden tool '{forbidden}' to be listed"
            );
        }
        assert!(composed.contains("strictly read-only"));
    }
}
