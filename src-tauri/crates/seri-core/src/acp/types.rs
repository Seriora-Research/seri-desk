use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use thiserror::Error;

pub const ACP_PROTOCOL_VERSION: u32 = 1;
pub const SERI_ACP_CLIENT_NAME: &str = "seri-desk";

#[derive(Debug, Error)]
pub enum AcpError {
    #[error("failed to spawn ACP runtime: {0}")]
    SpawnFailed(String),
    #[error("ACP transport closed: {0}")]
    TransportClosed(String),
    #[error("ACP request timed out after {0}ms")]
    Timeout(u64),
    #[error("ACP request cancelled")]
    Cancelled,
    #[error("ACP protocol error: {0}")]
    Protocol(String),
    #[error("ACP RPC error ({code}): {message}")]
    Rpc {
        code: i64,
        message: String,
        data: Option<Value>,
    },
    #[error("invalid ACP input: {0}")]
    InvalidInput(String),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AcpClientInfo {
    pub name: String,
    pub version: String,
}

impl AcpClientInfo {
    pub fn seri_desktop() -> Self {
        Self {
            name: SERI_ACP_CLIENT_NAME.to_string(),
            version: env!("CARGO_PKG_VERSION").to_string(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AcpAgentInfo {
    pub name: String,
    #[serde(default)]
    pub version: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AcpAuthMethod {
    pub id: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub description: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AcpInitializeResult {
    pub protocol_version: u32,
    pub agent_info: Option<AcpAgentInfo>,
    pub auth_methods: Vec<AcpAuthMethod>,
    pub agent_capabilities: Value,
}

impl AcpInitializeResult {
    pub fn from_rpc_value(value: Value) -> Result<Self, AcpError> {
        let obj = value
            .as_object()
            .ok_or_else(|| AcpError::Protocol("initialize result must be an object".to_string()))?;

        let protocol_version = obj
            .get("protocolVersion")
            .and_then(Value::as_u64)
            .map(|v| v as u32)
            .unwrap_or(ACP_PROTOCOL_VERSION);

        let agent_info = obj
            .get("agentInfo")
            .and_then(|v| serde_json::from_value::<AcpAgentInfo>(v.clone()).ok());

        let auth_methods = obj
            .get("authMethods")
            .and_then(Value::as_array)
            .map(|arr| {
                arr.iter()
                    .filter_map(|item| serde_json::from_value::<AcpAuthMethod>(item.clone()).ok())
                    .collect()
            })
            .unwrap_or_default();

        let agent_capabilities = obj
            .get("agentCapabilities")
            .or_else(|| obj.get("capabilities"))
            .cloned()
            .unwrap_or_else(|| json!({}));

        Ok(Self {
            protocol_version,
            agent_info,
            auth_methods,
            agent_capabilities,
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AcpModelInfo {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub description: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AcpModeInfo {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub description: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AcpConfigOptionValue {
    pub value: String,
    pub name: String,
    #[serde(default)]
    pub description: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AcpConfigOption {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub category: Option<String>,
    #[serde(default)]
    pub current_value: Option<String>,
    #[serde(default)]
    pub options: Vec<AcpConfigOptionValue>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AcpSessionNewParams {
    pub cwd: String,
    #[serde(default)]
    pub mcp_servers: Vec<Value>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AcpSessionNewResult {
    pub session_id: String,
    pub models: Vec<AcpModelInfo>,
    pub current_model_id: Option<String>,
    pub modes: Vec<AcpModeInfo>,
    pub current_mode_id: Option<String>,
    pub config_options: Vec<AcpConfigOption>,
}

pub fn parse_config_options(raw: &Value) -> Vec<AcpConfigOption> {
    let Some(arr) = raw.as_array() else {
        return Vec::new();
    };
    arr.iter()
        .filter_map(|item| {
            let obj = item.as_object()?;
            let id = obj.get("id")?.as_str()?.trim().to_string();
            if id.is_empty() {
                return None;
            }
            let name = obj
                .get("name")
                .and_then(Value::as_str)
                .unwrap_or(&id)
                .to_string();
            let category = obj
                .get("category")
                .and_then(Value::as_str)
                .map(ToString::to_string);
            let current_value = obj
                .get("currentValue")
                .and_then(Value::as_str)
                .map(ToString::to_string);
            let mut options = Vec::new();
            if let Some(opt_arr) = obj.get("options").and_then(Value::as_array) {
                for entry in opt_arr {
                    if let Some(group_opts) = entry.get("options").and_then(Value::as_array) {
                        for nested in group_opts {
                            if let Some(parsed) = parse_config_option_value(nested) {
                                options.push(parsed);
                            }
                        }
                    } else if let Some(parsed) = parse_config_option_value(entry) {
                        options.push(parsed);
                    }
                }
            }
            Some(AcpConfigOption {
                id,
                name,
                category,
                current_value,
                options,
            })
        })
        .collect()
}

fn parse_config_option_value(item: &Value) -> Option<AcpConfigOptionValue> {
    let obj = item.as_object()?;
    let value = obj
        .get("value")
        .or_else(|| obj.get("id"))
        .and_then(Value::as_str)?
        .trim()
        .to_string();
    if value.is_empty() {
        return None;
    }
    let name = obj
        .get("name")
        .and_then(Value::as_str)
        .unwrap_or(&value)
        .to_string();
    let description = obj
        .get("description")
        .and_then(Value::as_str)
        .map(ToString::to_string);
    Some(AcpConfigOptionValue {
        value,
        name,
        description,
    })
}

impl AcpSessionNewResult {
    pub fn from_rpc_value(value: Value) -> Result<Self, AcpError> {
        let obj = value.as_object().ok_or_else(|| {
            AcpError::Protocol("session/new result must be an object".to_string())
        })?;

        let session_id = obj
            .get("sessionId")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .ok_or_else(|| AcpError::Protocol("session/new missing sessionId".to_string()))?
            .to_string();

        let config_options = obj
            .get("configOptions")
            .map(parse_config_options)
            .unwrap_or_default();

        let mut models = Vec::new();
        let mut current_model_id = None;
        if let Some(models_obj) = obj.get("models").and_then(Value::as_object) {
            current_model_id = models_obj
                .get("currentModelId")
                .and_then(Value::as_str)
                .map(ToString::to_string);
            if let Some(arr) = models_obj.get("availableModels").and_then(Value::as_array) {
                for entry in arr {
                    if let Some(m) = entry.as_object() {
                        let id = m
                            .get("modelId")
                            .or_else(|| m.get("id"))
                            .and_then(Value::as_str)
                            .map(str::trim)
                            .filter(|s| !s.is_empty());
                        if let Some(id) = id {
                            let name = m
                                .get("name")
                                .and_then(Value::as_str)
                                .unwrap_or(id)
                                .to_string();
                            let description = m
                                .get("description")
                                .and_then(Value::as_str)
                                .map(ToString::to_string);
                            models.push(AcpModelInfo {
                                id: id.to_string(),
                                name,
                                description,
                            });
                        }
                    }
                }
            }
        }

        if models.is_empty() {
            if let Some(model_opt) = config_options.iter().find(|opt| {
                opt.category.as_deref() == Some("model") || opt.id.eq_ignore_ascii_case("model")
            }) {
                if current_model_id.is_none() {
                    current_model_id = model_opt.current_value.clone();
                }
                for opt in &model_opt.options {
                    models.push(AcpModelInfo {
                        id: opt.value.clone(),
                        name: opt.name.clone(),
                        description: opt.description.clone(),
                    });
                }
            }
        }

        let mut modes = Vec::new();
        let mut current_mode_id = None;
        if let Some(modes_obj) = obj.get("modes").and_then(Value::as_object) {
            current_mode_id = modes_obj
                .get("currentModeId")
                .and_then(Value::as_str)
                .map(ToString::to_string);
            if let Some(arr) = modes_obj.get("availableModes").and_then(Value::as_array) {
                for entry in arr {
                    if let Some(m) = entry.as_object() {
                        let id = m
                            .get("id")
                            .and_then(Value::as_str)
                            .map(str::trim)
                            .filter(|s| !s.is_empty());
                        if let Some(id) = id {
                            let name = m
                                .get("name")
                                .and_then(Value::as_str)
                                .unwrap_or(id)
                                .to_string();
                            let description = m
                                .get("description")
                                .and_then(Value::as_str)
                                .map(ToString::to_string);
                            modes.push(AcpModeInfo {
                                id: id.to_string(),
                                name,
                                description,
                            });
                        }
                    }
                }
            }
        }

        if modes.is_empty() {
            if let Some(mode_opt) = config_options.iter().find(|opt| {
                opt.category.as_deref() == Some("mode") || opt.id.eq_ignore_ascii_case("mode")
            }) {
                if current_mode_id.is_none() {
                    current_mode_id = mode_opt.current_value.clone();
                }
                for opt in &mode_opt.options {
                    modes.push(AcpModeInfo {
                        id: opt.value.clone(),
                        name: opt.name.clone(),
                        description: opt.description.clone(),
                    });
                }
            }
        }

        Ok(Self {
            session_id,
            models,
            current_model_id,
            modes,
            current_mode_id,
            config_options,
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum AcpPromptBlock {
    Text {
        text: String,
    },
    Image {
        data: String,
        #[serde(rename = "mimeType")]
        mime_type: String,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AcpPromptResult {
    pub stop_reason: String,
    #[serde(default)]
    pub input_tokens: u64,
    #[serde(default)]
    pub output_tokens: u64,
}

impl AcpPromptResult {
    pub fn from_rpc_value(value: Value) -> Self {
        let stop_reason = value
            .get("stopReason")
            .and_then(Value::as_str)
            .unwrap_or("end_turn")
            .to_string();
        let usage = value.get("usage");
        let input_tokens = usage
            .and_then(|u| u.get("inputTokens"))
            .and_then(Value::as_u64)
            .unwrap_or(0);
        let output_tokens = usage
            .and_then(|u| u.get("outputTokens"))
            .and_then(Value::as_u64)
            .unwrap_or(0);
        Self {
            stop_reason,
            input_tokens,
            output_tokens,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AcpPlanEntry {
    pub content: String,
    pub status: String,
    #[serde(default)]
    pub priority: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum AcpSessionUpdate {
    AgentMessageChunk {
        text: String,
    },
    AgentThoughtChunk {
        text: String,
    },
    ToolCall {
        tool_call_id: String,
        title: String,
        kind: Option<String>,
        status: Option<String>,
        raw_input: Option<Value>,
    },
    ToolCallUpdate {
        tool_call_id: String,
        title: Option<String>,
        status: Option<String>,
        content: Option<String>,
        raw_output: Option<Value>,
        is_error: bool,
    },
    Plan {
        entries: Vec<AcpPlanEntry>,
    },
    CurrentModeUpdate {
        mode_id: String,
    },
    ConfigOptionsUpdate {
        config_options: Vec<AcpConfigOption>,
    },
    Other {
        kind: String,
        raw: Value,
    },
}

fn extract_content_text(val: &Value) -> Option<String> {
    if let Some(s) = val.as_str() {
        return Some(s.to_string());
    }
    if let Some(obj) = val.as_object() {
        if let Some(text) = obj.get("text").and_then(Value::as_str) {
            return Some(text.to_string());
        }
        if let Some(inner) = obj.get("content") {
            return extract_content_text(inner);
        }
    }
    if let Some(arr) = val.as_array() {
        let parts: Vec<String> = arr.iter().filter_map(extract_content_text).collect();
        if !parts.is_empty() {
            return Some(parts.join("\n"));
        }
    }
    None
}

impl AcpSessionUpdate {
    pub fn from_update_value(update: Value) -> Self {
        let kind = update
            .get("sessionUpdate")
            .or_else(|| update.get("type"))
            .and_then(Value::as_str)
            .unwrap_or("unknown")
            .to_string();

        match kind.as_str() {
            "agent_message_chunk" | "content" => {
                let text = update
                    .get("content")
                    .and_then(extract_content_text)
                    .or_else(|| {
                        update
                            .get("text")
                            .and_then(Value::as_str)
                            .map(ToString::to_string)
                    })
                    .unwrap_or_default();
                Self::AgentMessageChunk { text }
            }
            "agent_thought_chunk" | "thought" => {
                let text = update
                    .get("content")
                    .and_then(extract_content_text)
                    .or_else(|| {
                        update
                            .get("text")
                            .and_then(Value::as_str)
                            .map(ToString::to_string)
                    })
                    .unwrap_or_default();
                Self::AgentThoughtChunk { text }
            }
            "tool_call" => {
                let tool_call_id = update
                    .get("toolCallId")
                    .or_else(|| update.get("id"))
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string();
                let title = update
                    .get("title")
                    .or_else(|| update.get("name"))
                    .and_then(Value::as_str)
                    .unwrap_or("Tool call")
                    .to_string();
                let tool_kind = update
                    .get("kind")
                    .and_then(Value::as_str)
                    .map(ToString::to_string);
                let status = update
                    .get("status")
                    .and_then(Value::as_str)
                    .map(ToString::to_string);
                let raw_input = update.get("rawInput").cloned();
                Self::ToolCall {
                    tool_call_id,
                    title,
                    kind: tool_kind,
                    status,
                    raw_input,
                }
            }
            "tool_call_update" => {
                let tool_call_id = update
                    .get("toolCallId")
                    .or_else(|| update.get("id"))
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string();
                let title = update
                    .get("title")
                    .and_then(Value::as_str)
                    .map(ToString::to_string);
                let status = update
                    .get("status")
                    .and_then(Value::as_str)
                    .map(ToString::to_string);
                let content = update.get("content").and_then(extract_content_text);
                let raw_output = update.get("rawOutput").cloned();
                let is_error = matches!(status.as_deref(), Some("failed" | "error" | "rejected"));
                Self::ToolCallUpdate {
                    tool_call_id,
                    title,
                    status,
                    content,
                    raw_output,
                    is_error,
                }
            }
            "plan" => {
                let entries = update
                    .get("entries")
                    .and_then(Value::as_array)
                    .map(|arr| {
                        arr.iter()
                            .filter_map(|entry| {
                                let content =
                                    entry.get("content").and_then(Value::as_str)?.to_string();
                                let status = entry
                                    .get("status")
                                    .and_then(Value::as_str)
                                    .unwrap_or("pending")
                                    .to_string();
                                let priority = entry
                                    .get("priority")
                                    .and_then(Value::as_str)
                                    .map(ToString::to_string);
                                Some(AcpPlanEntry {
                                    content,
                                    status,
                                    priority,
                                })
                            })
                            .collect()
                    })
                    .unwrap_or_default();
                Self::Plan { entries }
            }
            "current_mode_update" => {
                let mode_id = update
                    .get("currentModeId")
                    .or_else(|| update.get("modeId"))
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string();
                Self::CurrentModeUpdate { mode_id }
            }
            "config_option_update" => {
                let config_options = update
                    .get("configOptions")
                    .map(parse_config_options)
                    .unwrap_or_default();
                Self::ConfigOptionsUpdate { config_options }
            }
            _ => Self::Other { kind, raw: update },
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AcpPermissionOption {
    #[serde(alias = "id")]
    pub option_id: String,
    pub name: String,
    #[serde(default)]
    pub kind: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct AcpPermissionRequest {
    pub rpc_id: Value,
    pub session_id: String,
    pub tool_call_id: Option<String>,
    pub title: String,
    pub kind: Option<String>,
    pub raw_input: Option<Value>,
    pub options: Vec<AcpPermissionOption>,
}

impl AcpPermissionRequest {
    pub fn from_rpc_params(rpc_id: Value, params: &Value) -> Result<Self, AcpError> {
        let obj = params.as_object().ok_or_else(|| {
            AcpError::Protocol("session/request_permission params must be an object".to_string())
        })?;
        let session_id = obj
            .get("sessionId")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();

        let tool_call = obj.get("toolCall").and_then(Value::as_object);
        let tool_call_id = tool_call
            .and_then(|tc| tc.get("toolCallId").or_else(|| tc.get("id")))
            .and_then(Value::as_str)
            .map(ToString::to_string);
        let title = tool_call
            .and_then(|tc| tc.get("title").or_else(|| tc.get("name")))
            .and_then(Value::as_str)
            .or_else(|| obj.get("message").and_then(Value::as_str))
            .unwrap_or("External agent requested permission")
            .to_string();
        let kind = tool_call
            .and_then(|tc| tc.get("kind"))
            .and_then(Value::as_str)
            .map(ToString::to_string);
        let raw_input = tool_call.and_then(|tc| tc.get("rawInput").cloned());

        let options = obj
            .get("options")
            .and_then(Value::as_array)
            .map(|arr| {
                arr.iter()
                    .filter_map(|item| {
                        serde_json::from_value::<AcpPermissionOption>(item.clone()).ok()
                    })
                    .collect()
            })
            .unwrap_or_default();

        Ok(Self {
            rpc_id,
            session_id,
            tool_call_id,
            title,
            kind,
            raw_input,
            options,
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AcpPermissionOutcome {
    Selected { option_id: String },
    Cancelled,
}

impl AcpPermissionOutcome {
    pub fn to_rpc_result(&self) -> Value {
        match self {
            Self::Selected { option_id } => json!({
                "outcome": {
                    "outcome": "selected",
                    "optionId": option_id,
                }
            }),
            Self::Cancelled => json!({
                "outcome": {
                    "outcome": "cancelled",
                }
            }),
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct AcpSpawnSpec {
    pub program: std::path::PathBuf,
    pub args: Vec<String>,
    pub cwd: Option<std::path::PathBuf>,
    pub env: BTreeMap<String, String>,
}

impl AcpSpawnSpec {
    pub fn new(program: impl Into<std::path::PathBuf>, args: Vec<String>) -> Self {
        Self {
            program: program.into(),
            args,
            cwd: None,
            env: BTreeMap::new(),
        }
    }
}
