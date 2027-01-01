use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use thiserror::Error;

pub const SERI_CODEX_CLIENT_NAME: &str = "seri-desk";
pub const SERI_CODEX_CLIENT_TITLE: &str = "Seri Desktop";

#[derive(Debug, Error)]
pub enum CodexError {
    #[error("failed to spawn Codex app-server: {0}")]
    SpawnFailed(String),
    #[error("Codex app-server transport closed: {0}")]
    TransportClosed(String),
    #[error("Codex app-server request timed out after {0}ms")]
    Timeout(u64),
    #[error("Codex app-server request cancelled")]
    Cancelled,
    #[error("Codex app-server protocol error: {0}")]
    Protocol(String),
    #[error("Codex app-server RPC error ({code}): {message}")]
    Rpc {
        code: i64,
        message: String,
        data: Option<Value>,
    },
    #[error("invalid Codex app-server input: {0}")]
    InvalidInput(String),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CodexClientInfo {
    pub name: String,
    pub title: String,
    pub version: String,
}

impl CodexClientInfo {
    pub fn seri_desktop() -> Self {
        Self {
            name: SERI_CODEX_CLIENT_NAME.to_string(),
            title: SERI_CODEX_CLIENT_TITLE.to_string(),
            version: env!("CARGO_PKG_VERSION").to_string(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CodexInitializeResult {
    pub user_agent: Option<String>,
    pub raw: Value,
}

impl CodexInitializeResult {
    pub fn from_rpc_value(value: Value) -> Self {
        let user_agent = value
            .get("userAgent")
            .or_else(|| value.get("user_agent"))
            .and_then(Value::as_str)
            .map(ToString::to_string);
        Self {
            user_agent,
            raw: value,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CodexAccountInfo {
    pub authenticated: bool,
    pub auth_type: Option<String>,
    pub email: Option<String>,
    pub plan_type: Option<String>,
    pub requires_openai_auth: bool,
}

impl CodexAccountInfo {
    pub fn from_rpc_value(value: &Value) -> Self {
        let requires_openai_auth = value
            .get("requiresOpenaiAuth")
            .or_else(|| value.get("requires_openai_auth"))
            .and_then(Value::as_bool)
            .unwrap_or(false);

        let account = value.get("account").and_then(Value::as_object);
        let Some(acct) = account else {
            return Self {
                authenticated: false,
                auth_type: None,
                email: None,
                plan_type: None,
                requires_openai_auth,
            };
        };

        let auth_type = acct
            .get("type")
            .and_then(Value::as_str)
            .map(ToString::to_string);
        let email = acct
            .get("email")
            .and_then(Value::as_str)
            .filter(|s| !s.trim().is_empty())
            .map(ToString::to_string);
        let plan_type = acct
            .get("planType")
            .or_else(|| acct.get("plan_type"))
            .or_else(|| acct.get("plan"))
            .and_then(Value::as_str)
            .filter(|s| !s.trim().is_empty())
            .map(ToString::to_string);

        Self {
            authenticated: auth_type.is_some(),
            auth_type,
            email,
            plan_type,
            requires_openai_auth,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CodexLoginStartResult {
    pub login_type: String,
    pub login_id: Option<String>,
    pub auth_url: Option<String>,
}

impl CodexLoginStartResult {
    pub fn from_rpc_value(value: &Value) -> Result<Self, CodexError> {
        let obj = value.as_object().ok_or_else(|| {
            CodexError::Protocol("account/login/start result must be an object".to_string())
        })?;
        let login_type = obj
            .get("type")
            .and_then(Value::as_str)
            .unwrap_or("chatgpt")
            .to_string();
        let login_id = obj
            .get("loginId")
            .or_else(|| obj.get("login_id"))
            .or_else(|| obj.get("pollId"))
            .and_then(Value::as_str)
            .filter(|s| !s.trim().is_empty())
            .map(ToString::to_string);
        let auth_url = obj
            .get("authUrl")
            .or_else(|| obj.get("auth_url"))
            .or_else(|| obj.get("url"))
            .and_then(Value::as_str)
            .filter(|s| !s.trim().is_empty())
            .map(ToString::to_string);
        Ok(Self {
            login_type,
            login_id,
            auth_url,
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CodexModelInfo {
    pub id: String,
    pub display_name: String,
    pub description: Option<String>,
    pub supported_reasoning_efforts: Vec<String>,
    pub default_reasoning_effort: Option<String>,
    pub is_default: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CodexModelListPage {
    pub models: Vec<CodexModelInfo>,
    pub next_cursor: Option<String>,
}

impl CodexModelListPage {
    pub fn from_rpc_value(value: &Value) -> Self {
        let next_cursor = value
            .get("nextCursor")
            .or_else(|| value.get("next_cursor"))
            .and_then(Value::as_str)
            .filter(|s| !s.trim().is_empty())
            .map(ToString::to_string);

        let items = value
            .get("data")
            .or_else(|| value.get("models"))
            .and_then(Value::as_array)
            .or_else(|| value.as_array());

        let mut models = Vec::new();
        if let Some(arr) = items {
            for entry in arr {
                let Some(obj) = entry.as_object() else {
                    continue;
                };
                if obj.get("hidden").and_then(Value::as_bool) == Some(true) {
                    continue;
                }
                let Some(id) = obj
                    .get("model")
                    .or_else(|| obj.get("id"))
                    .or_else(|| obj.get("slug"))
                    .and_then(Value::as_str)
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                else {
                    continue;
                };
                let display_name = obj
                    .get("displayName")
                    .or_else(|| obj.get("display_name"))
                    .or_else(|| obj.get("name"))
                    .and_then(Value::as_str)
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .unwrap_or(id)
                    .to_string();
                let description = obj
                    .get("description")
                    .and_then(Value::as_str)
                    .map(ToString::to_string);
                let default_reasoning_effort = obj
                    .get("defaultReasoningEffort")
                    .or_else(|| obj.get("default_reasoning_effort"))
                    .and_then(Value::as_str)
                    .filter(|s| !s.trim().is_empty())
                    .map(ToString::to_string);
                let is_default = obj
                    .get("isDefault")
                    .or_else(|| obj.get("is_default"))
                    .and_then(Value::as_bool)
                    .unwrap_or(false);

                let mut efforts = Vec::new();
                if let Some(raw_efforts) = obj
                    .get("supportedReasoningEfforts")
                    .or_else(|| obj.get("supported_reasoning_efforts"))
                    .and_then(Value::as_array)
                {
                    for e in raw_efforts {
                        let effort = e.as_str().or_else(|| {
                            e.as_object().and_then(|o| {
                                o.get("reasoningEffort")
                                    .or_else(|| o.get("effort"))
                                    .and_then(Value::as_str)
                            })
                        });
                        if let Some(raw) = effort.map(str::trim).filter(|s| !s.is_empty()) {
                            let lower = raw.to_ascii_lowercase();
                            if !efforts.contains(&lower) {
                                efforts.push(lower);
                            }
                        }
                    }
                }

                models.push(CodexModelInfo {
                    id: id.to_string(),
                    display_name,
                    description,
                    supported_reasoning_efforts: efforts,
                    default_reasoning_effort,
                    is_default,
                });
            }
        }

        Self {
            models,
            next_cursor,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CodexApprovalPolicy {
    Never,
    OnRequest,
    UnlessTrusted,
}

impl CodexApprovalPolicy {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Never => "never",
            Self::OnRequest => "on-request",
            Self::UnlessTrusted => "untrusted",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CodexSandboxMode {
    ReadOnly,
    WorkspaceWrite,
}

impl CodexSandboxMode {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::ReadOnly => "read-only",
            Self::WorkspaceWrite => "workspace-write",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CodexDynamicToolSpec {
    pub name: String,
    pub description: String,
    pub input_schema: Value,
}

impl CodexDynamicToolSpec {
    pub fn to_rpc_value(&self) -> Value {
        json!({
            "type": "function",
            "name": self.name,
            "description": self.description,
            "inputSchema": self.input_schema,
        })
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct CodexThreadStartParams {
    pub cwd: String,
    pub model: Option<String>,
    pub approval_policy: CodexApprovalPolicy,
    pub sandbox: CodexSandboxMode,
    pub ephemeral: bool,
    pub developer_instructions: Option<String>,
    pub dynamic_tools: Vec<CodexDynamicToolSpec>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CodexThreadHandle {
    pub thread_id: String,
}

impl CodexThreadHandle {
    pub fn from_rpc_value(value: &Value) -> Result<Self, CodexError> {
        let thread_id = value
            .get("thread")
            .and_then(|t| t.get("id"))
            .or_else(|| value.get("threadId"))
            .or_else(|| value.get("thread_id"))
            .or_else(|| value.get("id"))
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .ok_or_else(|| {
                CodexError::Protocol("thread/start response missing thread id".to_string())
            })?
            .to_string();
        Ok(Self { thread_id })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CodexInputBlock {
    Text { text: String },
    LocalImage { path: String },
}

impl CodexInputBlock {
    pub fn to_rpc_value(&self) -> Value {
        match self {
            Self::Text { text } => json!({ "type": "text", "text": text }),
            Self::LocalImage { path } => json!({ "type": "localImage", "path": path }),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CodexTurnStartParams {
    pub thread_id: String,
    pub input: Vec<CodexInputBlock>,
    pub model: Option<String>,
    pub effort: Option<String>,
    pub cwd: Option<String>,
    pub approval_policy: Option<CodexApprovalPolicy>,
    pub sandbox: Option<CodexSandboxMode>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CodexTurnHandle {
    pub turn_id: String,
}

impl CodexTurnHandle {
    pub fn from_rpc_value(value: &Value) -> Result<Self, CodexError> {
        let turn_id = value
            .get("turn")
            .and_then(|t| t.get("id"))
            .or_else(|| value.get("turnId"))
            .or_else(|| value.get("turn_id"))
            .or_else(|| value.get("id"))
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .ok_or_else(|| CodexError::Protocol("turn/start response missing turn id".to_string()))?
            .to_string();
        Ok(Self { turn_id })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CodexApprovalKind {
    CommandExecution,
    FileChange,
}

#[derive(Debug, Clone, PartialEq)]
pub struct CodexApprovalRequest {
    pub rpc_id: Value,
    pub kind: CodexApprovalKind,
    pub thread_id: String,
    pub turn_id: String,
    pub item_id: String,
    pub title: String,
    pub command: Option<String>,
    pub reason: Option<String>,
    pub grant_root: Option<String>,
    pub raw_params: Value,
}

impl CodexApprovalRequest {
    pub fn from_rpc_params(
        rpc_id: Value,
        kind: CodexApprovalKind,
        params: &Value,
    ) -> Result<Self, CodexError> {
        let obj = params.as_object().ok_or_else(|| {
            CodexError::Protocol("approval request params must be an object".to_string())
        })?;
        let thread_id = obj
            .get("threadId")
            .or_else(|| obj.get("thread_id"))
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        let turn_id = obj
            .get("turnId")
            .or_else(|| obj.get("turn_id"))
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        let item_id = obj
            .get("itemId")
            .or_else(|| obj.get("item_id"))
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        let command = obj
            .get("command")
            .and_then(|v| {
                v.as_str().map(ToString::to_string).or_else(|| {
                    v.as_array().map(|parts| {
                        parts
                            .iter()
                            .filter_map(Value::as_str)
                            .collect::<Vec<_>>()
                            .join(" ")
                    })
                })
            })
            .filter(|s| !s.trim().is_empty());
        let reason = obj
            .get("reason")
            .and_then(Value::as_str)
            .filter(|s| !s.trim().is_empty())
            .map(ToString::to_string);
        let grant_root = obj
            .get("grantRoot")
            .or_else(|| obj.get("grant_root"))
            .and_then(Value::as_str)
            .filter(|s| !s.trim().is_empty())
            .map(ToString::to_string);

        let title = match kind {
            CodexApprovalKind::CommandExecution => command
                .clone()
                .unwrap_or_else(|| "Run shell command".to_string()),
            CodexApprovalKind::FileChange => reason
                .clone()
                .or_else(|| {
                    grant_root
                        .as_ref()
                        .map(|r| format!("Write files under {r}"))
                })
                .unwrap_or_else(|| "Apply file changes".to_string()),
        };

        Ok(Self {
            rpc_id,
            kind,
            thread_id,
            turn_id,
            item_id,
            title,
            command,
            reason,
            grant_root,
            raw_params: params.clone(),
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CodexApprovalDecision {
    Accept,
    AcceptForSession,
    Decline,
    Cancel,
}

impl CodexApprovalDecision {
    pub fn to_rpc_result(self) -> Value {
        let decision = match self {
            Self::Accept => "accept",
            Self::AcceptForSession => "acceptForSession",
            Self::Decline => "decline",
            Self::Cancel => "cancel",
        };
        json!({ "decision": decision })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CodexPlanEntry {
    pub step: String,
    pub status: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct CodexDynamicToolCallRequest {
    pub rpc_id: Value,
    pub call_id: String,
    pub thread_id: String,
    pub turn_id: String,
    pub tool: String,
    pub arguments: Value,
}

impl CodexDynamicToolCallRequest {
    pub fn from_rpc_params(rpc_id: Value, params: &Value) -> Result<Self, CodexError> {
        let obj = params.as_object().ok_or_else(|| {
            CodexError::Protocol("item/tool/call params must be an object".to_string())
        })?;
        let call_id = obj
            .get("callId")
            .or_else(|| obj.get("call_id"))
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .ok_or_else(|| {
                CodexError::Protocol("item/tool/call params missing callId".to_string())
            })?
            .to_string();
        let thread_id = obj
            .get("threadId")
            .or_else(|| obj.get("thread_id"))
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        let turn_id = obj
            .get("turnId")
            .or_else(|| obj.get("turn_id"))
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        let tool = obj
            .get("tool")
            .or_else(|| obj.get("name"))
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .ok_or_else(|| CodexError::Protocol("item/tool/call params missing tool".to_string()))?
            .to_string();
        let arguments = obj.get("arguments").cloned().unwrap_or_else(|| json!({}));

        Ok(Self {
            rpc_id,
            call_id,
            thread_id,
            turn_id,
            tool,
            arguments,
        })
    }
}
