//! Scalable registry of official external agent runtimes (ACP stdio, Codex App-Server,
//! Claude Code CLI stream-json, and user-defined Custom ACP Agents).
//!
//! Adding a new official subscription CLI registers one descriptor here so discovery, lazy
//! lifecycle, model caching, routing, and Settings UI stay data-driven without scattered
//! vendor conditionals.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::process::is_blocked_child_env_key;

pub const ANTIGRAVITY_RUNTIME_ID: &str = "antigravity";
pub const ANTIGRAVITY_PROVIDER_ID: &str = "antigravity-acp";

pub const GROK_BUILD_RUNTIME_ID: &str = "grok-build";
pub const GROK_BUILD_PROVIDER_ID: &str = "grok-acp";

pub const CODEX_RUNTIME_ID: &str = "codex";
pub const CODEX_PROVIDER_ID: &str = "codex-app-server";

pub const GEMINI_CLI_RUNTIME_ID: &str = "gemini-cli";
pub const GEMINI_CLI_PROVIDER_ID: &str = "gemini-acp";

pub const KIRO_RUNTIME_ID: &str = "kiro";
pub const KIRO_PROVIDER_ID: &str = "kiro-acp";

pub const QWEN_CODE_RUNTIME_ID: &str = "qwen-code";
pub const QWEN_CODE_PROVIDER_ID: &str = "qwen-acp";

pub const OPENCODE_RUNTIME_ID: &str = "opencode";
pub const OPENCODE_PROVIDER_ID: &str = "opencode-acp";

pub const CLAUDE_CLI_RUNTIME_ID: &str = "claude-cli";
pub const CLAUDE_CLI_PROVIDER_ID: &str = "claude-cli";

pub const CUSTOM_ACP_PREFIX: &str = "custom-acp:";

const MAX_CUSTOM_DISPLAY_NAME_CHARS: usize = 48;
const MAX_CUSTOM_SLUG_CHARS: usize = 32;
const MAX_CUSTOM_ARGS: usize = 32;

const FORBIDDEN_CUSTOM_SHELL_COMMANDS: &[&str] = &[
    "sh",
    "bash",
    "zsh",
    "dash",
    "fish",
    "csh",
    "tcsh",
    "ksh",
    "cmd",
    "cmd.exe",
    "powershell",
    "powershell.exe",
    "pwsh",
    "pwsh.exe",
    "wsl",
    "wsl.exe",
];

const FORBIDDEN_ISOLATION_ENV_VARS: &[&str] = &[
    "PATH",
    "PATHEXT",
    "HOME",
    "USERPROFILE",
    "COMSPEC",
    "SYSTEMROOT",
    "WINDIR",
    "TMP",
    "TEMP",
    "TMPDIR",
    "SHELL",
    "ANTHROPIC_API_KEY",
    "OPENAI_API_KEY",
    "GEMINI_API_KEY",
    "GOOGLE_API_KEY",
    "XAI_API_KEY",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "kebab-case")]
pub enum ExternalRuntimeProtocol {
    AcpStdio,
    CodexAppServer,
    ClaudeStreamJson,
}

impl ExternalRuntimeProtocol {
    pub const fn badge_label(self) -> &'static str {
        match self {
            Self::AcpStdio => "ACP",
            Self::CodexAppServer => "App Server",
            Self::ClaudeStreamJson => "Claude CLI",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, specta::Type)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum ProfileIsolationMode {
    /// Official CLI isolates auth and state via an environment variable pointing to a profile dir
    /// (for example `CODEX_HOME`, `GROK_HOME`, `GEMINI_CLI_HOME`, or `CLAUDE_CONFIG_DIR`),
    /// enabling simultaneous Personal/Work accounts.
    EnvHomeDir { env_var: &'static str },
    /// Official CLI stores its active login in a single machine-wide credential slot (for example
    /// `agy` or `kiro-cli` in the OS keyring), so only one account can be active per machine.
    SingleMachineAccount,
}

impl ProfileIsolationMode {
    pub const fn supports_multiple_accounts(self) -> bool {
        matches!(self, Self::EnvHomeDir { .. })
    }

    pub const fn env_var(self) -> Option<&'static str> {
        match self {
            Self::EnvHomeDir { env_var } => Some(env_var),
            Self::SingleMachineAccount => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OwnedProfileIsolationMode {
    EnvHomeDir { env_var: String },
    SingleMachineAccount,
}

impl OwnedProfileIsolationMode {
    pub fn supports_multiple_accounts(&self) -> bool {
        matches!(self, Self::EnvHomeDir { .. })
    }

    pub fn env_var(&self) -> Option<&str> {
        match self {
            Self::EnvHomeDir { env_var } => Some(env_var.as_str()),
            Self::SingleMachineAccount => None,
        }
    }
}

impl From<ProfileIsolationMode> for OwnedProfileIsolationMode {
    fn from(value: ProfileIsolationMode) -> Self {
        match value {
            ProfileIsolationMode::EnvHomeDir { env_var } => Self::EnvHomeDir {
                env_var: env_var.to_string(),
            },
            ProfileIsolationMode::SingleMachineAccount => Self::SingleMachineAccount,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ExternalRuntimeDescriptor {
    pub id: &'static str,
    pub provider_id: &'static str,
    pub display_name: &'static str,
    pub vendor_name: &'static str,
    pub protocol: ExternalRuntimeProtocol,
    pub profile_isolation: ProfileIsolationMode,
    pub binary_names: &'static [&'static str],
    pub spawn_args: &'static [&'static str],
    pub fallback_spawn_args: Option<&'static [&'static str]>,
    pub version_args: &'static [&'static str],
    pub login_cli_command: &'static str,
    pub install_hint: &'static str,
    pub docs_url: &'static str,
    pub legal_notice: Option<&'static str>,
    pub setting_binary_path_key: &'static str,
    pub setting_models_cache_key: &'static str,
    pub supports_reasoning_effort: bool,
    pub default_context_window: u32,
    pub default_max_output_tokens: u32,
}

impl ExternalRuntimeDescriptor {
    pub fn isolated_profile_dir(&self, data_dir: &Path, account_id: &str) -> Option<PathBuf> {
        self.profile_isolation.env_var()?;
        isolated_profile_dir_for_runtime(data_dir, self.id, account_id)
    }

    pub fn to_owned_descriptor(&self) -> OwnedExternalRuntimeDescriptor {
        OwnedExternalRuntimeDescriptor {
            id: self.id.to_string(),
            provider_id: self.provider_id.to_string(),
            display_name: self.display_name.to_string(),
            vendor_name: self.vendor_name.to_string(),
            protocol: self.protocol,
            profile_isolation: self.profile_isolation.into(),
            binary_names: self.binary_names.iter().map(|s| (*s).to_string()).collect(),
            spawn_args: self.spawn_args.iter().map(|s| (*s).to_string()).collect(),
            fallback_spawn_args: self
                .fallback_spawn_args
                .map(|args| args.iter().map(|s| (*s).to_string()).collect()),
            version_args: self.version_args.iter().map(|s| (*s).to_string()).collect(),
            login_cli_command: self.login_cli_command.to_string(),
            install_hint: self.install_hint.to_string(),
            docs_url: self.docs_url.to_string(),
            legal_notice: self.legal_notice.map(ToString::to_string),
            setting_binary_path_key: self.setting_binary_path_key.to_string(),
            setting_models_cache_key: self.setting_models_cache_key.to_string(),
            supports_reasoning_effort: self.supports_reasoning_effort,
            default_context_window: self.default_context_window,
            default_max_output_tokens: self.default_max_output_tokens,
            is_custom: false,
            custom_command: None,
        }
    }
}

/// Unified owned runtime descriptor covering both built-in official CLIs and user-defined
/// Custom ACP Agents (`custom-acp:<slug>`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OwnedExternalRuntimeDescriptor {
    pub id: String,
    pub provider_id: String,
    pub display_name: String,
    pub vendor_name: String,
    pub protocol: ExternalRuntimeProtocol,
    pub profile_isolation: OwnedProfileIsolationMode,
    pub binary_names: Vec<String>,
    pub spawn_args: Vec<String>,
    pub fallback_spawn_args: Option<Vec<String>>,
    pub version_args: Vec<String>,
    pub login_cli_command: String,
    pub install_hint: String,
    pub docs_url: String,
    pub legal_notice: Option<String>,
    pub setting_binary_path_key: String,
    pub setting_models_cache_key: String,
    pub supports_reasoning_effort: bool,
    pub default_context_window: u32,
    pub default_max_output_tokens: u32,
    pub is_custom: bool,
    pub custom_command: Option<String>,
}

impl OwnedExternalRuntimeDescriptor {
    pub fn isolated_profile_dir(&self, data_dir: &Path, account_id: &str) -> Option<PathBuf> {
        self.profile_isolation.env_var()?;
        isolated_profile_dir_for_runtime(data_dir, &self.id, account_id)
    }
}

fn isolated_profile_dir_for_runtime(
    data_dir: &Path,
    runtime_id: &str,
    account_id: &str,
) -> Option<PathBuf> {
    let sanitized_account: String = account_id
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_'))
        .collect();
    if sanitized_account.is_empty() {
        return None;
    }

    // Replace `:` (e.g. `custom-acp:goose`) so paths remain legal on Windows filesystems.
    let base = data_dir.join("runtime-profiles");
    if let Some(slug) = runtime_id.strip_prefix(CUSTOM_ACP_PREFIX) {
        let sanitized_slug: String = slug
            .chars()
            .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_'))
            .collect();
        if sanitized_slug.is_empty() {
            return None;
        }
        Some(
            base.join("custom-acp")
                .join(sanitized_slug)
                .join(sanitized_account),
        )
    } else {
        let sanitized_runtime: String = runtime_id
            .chars()
            .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_'))
            .collect();
        if sanitized_runtime.is_empty() {
            return None;
        }
        Some(base.join(sanitized_runtime).join(sanitized_account))
    }
}

/// Persisted user-defined Custom ACP Agent configuration (`external_runtimes.custom_acp.v1`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CustomAcpAgentRecord {
    pub slug: String,
    pub display_name: String,
    pub command: String,
    pub args: Vec<String>,
    pub isolation_env_var: Option<String>,
    pub created_at_ms: i64,
}

impl CustomAcpAgentRecord {
    pub fn runtime_id(&self) -> String {
        format!("{CUSTOM_ACP_PREFIX}{}", self.slug)
    }

    pub fn validate_and_build(
        display_name: &str,
        command: &str,
        args: &[String],
        isolation_env_var: Option<&str>,
        created_at_ms: i64,
    ) -> Result<Self, String> {
        let name = display_name.trim();
        if name.is_empty() {
            return Err("Custom ACP agent name cannot be empty.".to_string());
        }
        if name.chars().count() > MAX_CUSTOM_DISPLAY_NAME_CHARS {
            return Err(format!(
                "Custom ACP agent name must be {MAX_CUSTOM_DISPLAY_NAME_CHARS} characters or fewer."
            ));
        }
        if name.chars().any(char::is_control) {
            return Err("Custom ACP agent name cannot contain control characters.".to_string());
        }

        let slug = derive_custom_acp_slug(name)?;

        let cmd = validate_custom_acp_command(command)?;
        let validated_args = validate_custom_acp_args(args)?;
        let env_var = match isolation_env_var.map(str::trim).filter(|s| !s.is_empty()) {
            Some(raw) => Some(validate_isolation_env_var(raw)?),
            None => None,
        };

        Ok(Self {
            slug,
            display_name: name.to_string(),
            command: cmd,
            args: validated_args,
            isolation_env_var: env_var,
            created_at_ms,
        })
    }

    pub fn to_owned_descriptor(&self) -> OwnedExternalRuntimeDescriptor {
        let runtime_id = self.runtime_id();
        let profile_isolation = match &self.isolation_env_var {
            Some(env_var) => OwnedProfileIsolationMode::EnvHomeDir {
                env_var: env_var.clone(),
            },
            None => OwnedProfileIsolationMode::SingleMachineAccount,
        };
        let mut login_cmd = self.command.clone();
        if !self.args.is_empty() {
            login_cmd.push(' ');
            login_cmd.push_str(&self.args.join(" "));
        }
        OwnedExternalRuntimeDescriptor {
            id: runtime_id.clone(),
            provider_id: runtime_id,
            display_name: self.display_name.clone(),
            vendor_name: "Custom ACP".to_string(),
            protocol: ExternalRuntimeProtocol::AcpStdio,
            profile_isolation,
            binary_names: vec![self.command.clone()],
            spawn_args: self.args.clone(),
            fallback_spawn_args: None,
            version_args: vec!["--version".to_string()],
            login_cli_command: login_cmd,
            install_hint: format!(
                "Ensure `{}` is installed and responds to the ACP `initialize` handshake over stdio.",
                self.command
            ),
            docs_url: "https://agentclientprotocol.com/".to_string(),
            legal_notice: None,
            setting_binary_path_key: format!("acp.custom.{}.binary_path", self.slug),
            setting_models_cache_key: format!("acp.custom.{}.models_cache", self.slug),
            supports_reasoning_effort: false,
            default_context_window: 200_000,
            default_max_output_tokens: 32_768,
            is_custom: true,
            custom_command: Some(self.command.clone()),
        }
    }
}

pub fn derive_custom_acp_slug(display_name: &str) -> Result<String, String> {
    let mut slug = String::new();
    let mut last_dash = false;
    for ch in display_name.trim().chars() {
        if ch.is_ascii_alphanumeric() {
            slug.push(ch.to_ascii_lowercase());
            last_dash = false;
        } else if !slug.is_empty() && !last_dash {
            slug.push('-');
            last_dash = true;
        }
    }
    let slug = slug.trim_matches('-').to_string();
    let slug: String = slug.chars().take(MAX_CUSTOM_SLUG_CHARS).collect();
    let slug = slug.trim_end_matches('-').to_string();
    if slug.len() < 2 {
        return Err(
            "Custom ACP agent name must contain at least 2 ASCII letters or digits.".to_string(),
        );
    }
    if BUILTIN_EXTERNAL_RUNTIMES
        .iter()
        .any(|rt| rt.id.eq_ignore_ascii_case(&slug) || rt.provider_id.eq_ignore_ascii_case(&slug))
    {
        return Err(format!(
            "Name '{display_name}' collides with a built-in runtime ID."
        ));
    }
    Ok(slug)
}

pub fn validate_custom_acp_command(raw: &str) -> Result<String, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err("Custom ACP command cannot be empty.".to_string());
    }
    if trimmed.chars().any(char::is_control) {
        return Err("Custom ACP command cannot contain control characters.".to_string());
    }
    if trimmed.contains('\0') {
        return Err("Custom ACP command contains a NUL byte.".to_string());
    }
    let path = Path::new(trimmed);
    let file_name = path
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or(trimmed)
        .to_ascii_lowercase();
    if FORBIDDEN_CUSTOM_SHELL_COMMANDS.contains(&file_name.as_str()) {
        return Err(format!(
            "Shell wrappers ('{file_name}') are not allowed as a Custom ACP command. Specify the agent executable directly with explicit arguments."
        ));
    }
    if !path.is_absolute()
        && trimmed
            .chars()
            .any(|c| matches!(c, '|' | '&' | ';' | '>' | '<' | '`' | '$'))
    {
        return Err(
            "Custom ACP command must be a single executable path or binary name without shell operators."
                .to_string(),
        );
    }
    Ok(trimmed.to_string())
}

pub fn validate_custom_acp_args(raw_args: &[String]) -> Result<Vec<String>, String> {
    if raw_args.len() > MAX_CUSTOM_ARGS {
        return Err(format!(
            "Custom ACP agent supports at most {MAX_CUSTOM_ARGS} arguments."
        ));
    }
    let mut out = Vec::with_capacity(raw_args.len());
    for arg in raw_args {
        let trimmed = arg.trim();
        if trimmed.is_empty() {
            continue;
        }
        if trimmed.chars().any(char::is_control) || trimmed.contains('\0') {
            return Err("Custom ACP arguments cannot contain control characters.".to_string());
        }
        out.push(trimmed.to_string());
    }
    Ok(out)
}

pub fn validate_isolation_env_var(raw: &str) -> Result<String, String> {
    let trimmed = raw.trim();
    if trimmed.len() < 2 || trimmed.len() > 64 {
        return Err(
            "Isolation environment variable must be between 2 and 64 characters.".to_string(),
        );
    }
    let mut chars = trimmed.chars();
    let Some(first) = chars.next() else {
        return Err("Isolation environment variable cannot be empty.".to_string());
    };
    if !first.is_ascii_uppercase()
        || !chars.all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '_')
    {
        return Err(
            "Isolation environment variable must be UPPER_SNAKE_CASE (for example GOOSE_HOME)."
                .to_string(),
        );
    }
    if is_blocked_child_env_key(trimmed)
        || FORBIDDEN_ISOLATION_ENV_VARS
            .iter()
            .any(|v| v.eq_ignore_ascii_case(trimmed))
    {
        return Err(format!(
            "Environment variable '{trimmed}' cannot be used for profile isolation."
        ));
    }
    Ok(trimmed.to_string())
}

pub fn is_valid_custom_acp_id(id: &str) -> bool {
    let Some(slug) = id.trim().strip_prefix(CUSTOM_ACP_PREFIX) else {
        return false;
    };
    slug.len() >= 2
        && slug.len() <= MAX_CUSTOM_SLUG_CHARS
        && !slug.starts_with('-')
        && !slug.ends_with('-')
        && slug
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
}

pub const BUILTIN_EXTERNAL_RUNTIMES: &[ExternalRuntimeDescriptor] = &[
    ExternalRuntimeDescriptor {
        id: ANTIGRAVITY_RUNTIME_ID,
        provider_id: ANTIGRAVITY_PROVIDER_ID,
        display_name: "Google Antigravity",
        vendor_name: "Google",
        protocol: ExternalRuntimeProtocol::AcpStdio,
        profile_isolation: ProfileIsolationMode::SingleMachineAccount,
        binary_names: &["agy"],
        spawn_args: &["acp"],
        fallback_spawn_args: None,
        version_args: &["--version"],
        login_cli_command: "agy acp --login",
        install_hint: "Install Google Antigravity CLI (`agy`) and sign in with `agy acp --login`, or set a custom binary path.",
        docs_url: "https://antigravity.google/docs/cli/acp/",
        legal_notice: None,
        setting_binary_path_key: "acp.antigravity.binary_path",
        setting_models_cache_key: "acp.antigravity.models_cache",
        supports_reasoning_effort: false,
        default_context_window: 1_000_000,
        default_max_output_tokens: 65_536,
    },
    ExternalRuntimeDescriptor {
        id: GROK_BUILD_RUNTIME_ID,
        provider_id: GROK_BUILD_PROVIDER_ID,
        display_name: "Grok Build",
        vendor_name: "xAI",
        protocol: ExternalRuntimeProtocol::AcpStdio,
        profile_isolation: ProfileIsolationMode::EnvHomeDir {
            env_var: "GROK_HOME",
        },
        binary_names: &["grok", "cursor-agent", "agent"],
        spawn_args: &["agent", "stdio"],
        fallback_spawn_args: None,
        version_args: &["--version"],
        login_cli_command: "grok login",
        install_hint: "Install the official Grok Build CLI (`grok`) and sign in with `grok login`, or set a custom binary path.",
        docs_url: "https://grok.com/docs/cli",
        legal_notice: None,
        setting_binary_path_key: "acp.grok-build.binary_path",
        setting_models_cache_key: "acp.grok-build.models_cache",
        supports_reasoning_effort: false,
        default_context_window: 256_000,
        default_max_output_tokens: 32_768,
    },
    ExternalRuntimeDescriptor {
        id: CODEX_RUNTIME_ID,
        provider_id: CODEX_PROVIDER_ID,
        display_name: "ChatGPT (Codex)",
        vendor_name: "OpenAI",
        protocol: ExternalRuntimeProtocol::CodexAppServer,
        profile_isolation: ProfileIsolationMode::EnvHomeDir {
            env_var: "CODEX_HOME",
        },
        binary_names: &["codex"],
        spawn_args: &["app-server"],
        fallback_spawn_args: None,
        version_args: &["--version"],
        login_cli_command: "codex login",
        install_hint: "Install the official OpenAI Codex CLI (`npm i -g @openai/codex`) and sign in with ChatGPT, or set a custom binary path.",
        docs_url: "https://developers.openai.com/codex/cli/",
        legal_notice: None,
        setting_binary_path_key: "runtime.codex.binary_path",
        setting_models_cache_key: "runtime.codex.models_cache",
        supports_reasoning_effort: true,
        default_context_window: 272_000,
        default_max_output_tokens: 32_768,
    },
    ExternalRuntimeDescriptor {
        id: GEMINI_CLI_RUNTIME_ID,
        provider_id: GEMINI_CLI_PROVIDER_ID,
        display_name: "Google Gemini CLI",
        vendor_name: "Google",
        protocol: ExternalRuntimeProtocol::AcpStdio,
        profile_isolation: ProfileIsolationMode::EnvHomeDir {
            env_var: "GEMINI_CLI_HOME",
        },
        binary_names: &["gemini"],
        spawn_args: &["--acp"],
        fallback_spawn_args: None,
        version_args: &["--version"],
        login_cli_command: "gemini",
        install_hint: "Install the official Google Gemini CLI (`npm i -g @google/gemini-cli`) and sign in with your Google account, or set a custom binary path.",
        docs_url: "https://github.com/google-gemini/gemini-cli",
        legal_notice: None,
        setting_binary_path_key: "acp.gemini-cli.binary_path",
        setting_models_cache_key: "acp.gemini-cli.models_cache",
        supports_reasoning_effort: false,
        default_context_window: 1_000_000,
        default_max_output_tokens: 65_536,
    },
    ExternalRuntimeDescriptor {
        id: KIRO_RUNTIME_ID,
        provider_id: KIRO_PROVIDER_ID,
        display_name: "AWS Kiro CLI",
        vendor_name: "AWS",
        protocol: ExternalRuntimeProtocol::AcpStdio,
        profile_isolation: ProfileIsolationMode::SingleMachineAccount,
        binary_names: &["kiro-cli"],
        spawn_args: &["acp"],
        fallback_spawn_args: None,
        version_args: &["--version"],
        login_cli_command: "kiro-cli login",
        install_hint: "Install the official AWS Kiro CLI (`kiro-cli`) and sign in with `kiro-cli login`, or set a custom binary path.",
        docs_url: "https://kiro.dev/docs/cli/acp/",
        legal_notice: None,
        setting_binary_path_key: "acp.kiro.binary_path",
        setting_models_cache_key: "acp.kiro.models_cache",
        supports_reasoning_effort: false,
        default_context_window: 200_000,
        default_max_output_tokens: 32_768,
    },
    ExternalRuntimeDescriptor {
        id: QWEN_CODE_RUNTIME_ID,
        provider_id: QWEN_CODE_PROVIDER_ID,
        display_name: "Qwen Code",
        vendor_name: "Alibaba",
        protocol: ExternalRuntimeProtocol::AcpStdio,
        profile_isolation: ProfileIsolationMode::EnvHomeDir {
            env_var: "QWEN_HOME",
        },
        binary_names: &["qwen"],
        spawn_args: &["--acp"],
        fallback_spawn_args: Some(&["--experimental-acp"]),
        version_args: &["--version"],
        login_cli_command: "qwen",
        install_hint: "Install the official Qwen Code CLI (`npm i -g @qwen-code/qwen-code`) and sign in with Qwen OAuth, or set a custom binary path.",
        docs_url: "https://github.com/QwenLM/qwen-code",
        legal_notice: None,
        setting_binary_path_key: "acp.qwen-code.binary_path",
        setting_models_cache_key: "acp.qwen-code.models_cache",
        supports_reasoning_effort: false,
        default_context_window: 256_000,
        default_max_output_tokens: 32_768,
    },
    ExternalRuntimeDescriptor {
        id: OPENCODE_RUNTIME_ID,
        provider_id: OPENCODE_PROVIDER_ID,
        display_name: "OpenCode",
        vendor_name: "OpenCode",
        protocol: ExternalRuntimeProtocol::AcpStdio,
        profile_isolation: ProfileIsolationMode::EnvHomeDir {
            env_var: "OPENCODE_CONFIG_DIR",
        },
        binary_names: &["opencode"],
        spawn_args: &["acp"],
        fallback_spawn_args: None,
        version_args: &["--version"],
        login_cli_command: "opencode auth login",
        install_hint: "Install the official OpenCode CLI (`opencode`) and configure your providers inside OpenCode, or set a custom binary path.",
        docs_url: "https://opencode.ai/docs/acp/",
        legal_notice: None,
        setting_binary_path_key: "acp.opencode.binary_path",
        setting_models_cache_key: "acp.opencode.models_cache",
        supports_reasoning_effort: false,
        default_context_window: 256_000,
        default_max_output_tokens: 32_768,
    },
    ExternalRuntimeDescriptor {
        id: CLAUDE_CLI_RUNTIME_ID,
        provider_id: CLAUDE_CLI_PROVIDER_ID,
        display_name: "Claude Code (CLI)",
        vendor_name: "Anthropic",
        protocol: ExternalRuntimeProtocol::ClaudeStreamJson,
        profile_isolation: ProfileIsolationMode::EnvHomeDir {
            env_var: "CLAUDE_CONFIG_DIR",
        },
        binary_names: &["claude"],
        spawn_args: &[
            "--input-format",
            "stream-json",
            "--output-format",
            "stream-json",
            "--verbose",
            "--include-partial-messages",
            "--permission-prompt-tool",
            "stdio",
        ],
        fallback_spawn_args: None,
        version_args: &["--version"],
        login_cli_command: "claude auth status",
        install_hint: "Install the official Claude Code CLI (`claude`) and authenticate with an Anthropic API key, Amazon Bedrock, Google Vertex AI, Microsoft Foundry, or Enterprise credentials.",
        docs_url: "https://code.claude.com/docs/en/legal-and-compliance",
        legal_notice: Some("Commercial / API / Bedrock / Vertex / Foundry / Enterprise only — consumer Claude Pro/Max OAuth is blocked in third-party apps per Anthropic Terms of Service."),
        setting_binary_path_key: "runtime.claude-cli.binary_path",
        setting_models_cache_key: "runtime.claude-cli.models_cache",
        supports_reasoning_effort: false,
        default_context_window: 200_000,
        default_max_output_tokens: 32_768,
    },
];

pub fn find_external_runtime_by_id(id: &str) -> Option<&'static ExternalRuntimeDescriptor> {
    let trimmed = id.trim();
    BUILTIN_EXTERNAL_RUNTIMES
        .iter()
        .find(|rt| rt.id.eq_ignore_ascii_case(trimmed))
}

pub fn find_external_runtime_by_provider_id(
    provider_id: &str,
) -> Option<&'static ExternalRuntimeDescriptor> {
    let trimmed = provider_id.trim();
    BUILTIN_EXTERNAL_RUNTIMES
        .iter()
        .find(|rt| rt.provider_id.eq_ignore_ascii_case(trimmed))
}

pub fn is_external_runtime_provider(provider_id: &str) -> bool {
    find_external_runtime_by_provider_id(provider_id).is_some()
        || is_valid_custom_acp_id(provider_id)
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use super::*;

    #[test]
    fn builtin_external_runtimes_have_unique_ids_providers_and_setting_keys() {
        let mut ids = HashSet::new();
        let mut providers = HashSet::new();
        let mut bin_keys = HashSet::new();
        let mut cache_keys = HashSet::new();

        for rt in BUILTIN_EXTERNAL_RUNTIMES {
            assert!(ids.insert(rt.id), "duplicate runtime id: {}", rt.id);
            assert!(
                providers.insert(rt.provider_id),
                "duplicate provider id: {}",
                rt.provider_id
            );
            assert!(
                bin_keys.insert(rt.setting_binary_path_key),
                "duplicate binary path key: {}",
                rt.setting_binary_path_key
            );
            assert!(
                cache_keys.insert(rt.setting_models_cache_key),
                "duplicate models cache key: {}",
                rt.setting_models_cache_key
            );
            assert!(!rt.binary_names.is_empty());
            assert!(!rt.spawn_args.is_empty());
        }
        assert_eq!(BUILTIN_EXTERNAL_RUNTIMES.len(), 8);
    }

    #[test]
    fn lookup_resolves_all_phase20_runtimes_and_custom_acp() {
        assert_eq!(
            find_external_runtime_by_provider_id("antigravity-acp").map(|r| r.protocol),
            Some(ExternalRuntimeProtocol::AcpStdio)
        );
        assert_eq!(
            find_external_runtime_by_provider_id("grok-acp").map(|r| r.protocol),
            Some(ExternalRuntimeProtocol::AcpStdio)
        );
        assert_eq!(
            find_external_runtime_by_provider_id("codex-app-server").map(|r| r.protocol),
            Some(ExternalRuntimeProtocol::CodexAppServer)
        );
        assert_eq!(
            find_external_runtime_by_provider_id("gemini-acp").map(|r| r.protocol),
            Some(ExternalRuntimeProtocol::AcpStdio)
        );
        assert_eq!(
            find_external_runtime_by_provider_id("kiro-acp").map(|r| r.protocol),
            Some(ExternalRuntimeProtocol::AcpStdio)
        );
        assert_eq!(
            find_external_runtime_by_provider_id("qwen-acp").map(|r| r.protocol),
            Some(ExternalRuntimeProtocol::AcpStdio)
        );
        assert_eq!(
            find_external_runtime_by_provider_id("opencode-acp").map(|r| r.protocol),
            Some(ExternalRuntimeProtocol::AcpStdio)
        );
        assert_eq!(
            find_external_runtime_by_provider_id("claude-cli").map(|r| r.protocol),
            Some(ExternalRuntimeProtocol::ClaudeStreamJson)
        );
        assert!(is_external_runtime_provider("custom-acp:goose"));
        assert!(!is_external_runtime_provider("custom-acp:../bad"));
        assert!(!is_external_runtime_provider("openrouter"));
    }

    #[test]
    fn profile_isolation_matches_cli_capabilities() {
        let codex = find_external_runtime_by_id(CODEX_RUNTIME_ID).expect("codex");
        let grok = find_external_runtime_by_id(GROK_BUILD_RUNTIME_ID).expect("grok");
        let agy = find_external_runtime_by_id(ANTIGRAVITY_RUNTIME_ID).expect("agy");
        let gemini = find_external_runtime_by_id(GEMINI_CLI_RUNTIME_ID).expect("gemini");
        let kiro = find_external_runtime_by_id(KIRO_RUNTIME_ID).expect("kiro");
        let qwen = find_external_runtime_by_id(QWEN_CODE_RUNTIME_ID).expect("qwen");
        let opencode = find_external_runtime_by_id(OPENCODE_RUNTIME_ID).expect("opencode");
        let claude = find_external_runtime_by_id(CLAUDE_CLI_RUNTIME_ID).expect("claude");

        assert_eq!(codex.profile_isolation.env_var(), Some("CODEX_HOME"));
        assert_eq!(grok.profile_isolation.env_var(), Some("GROK_HOME"));
        assert_eq!(agy.profile_isolation.env_var(), None);
        assert_eq!(gemini.profile_isolation.env_var(), Some("GEMINI_CLI_HOME"));
        assert_eq!(kiro.profile_isolation.env_var(), None);
        assert_eq!(qwen.profile_isolation.env_var(), Some("QWEN_HOME"));
        assert_eq!(
            opencode.profile_isolation.env_var(),
            Some("OPENCODE_CONFIG_DIR")
        );
        assert_eq!(
            claude.profile_isolation.env_var(),
            Some("CLAUDE_CONFIG_DIR")
        );

        let dir = codex
            .isolated_profile_dir(Path::new("/seri-data"), "work_01")
            .expect("isolated dir");
        assert!(dir.ends_with(Path::new("runtime-profiles/codex/work_01")));
        assert!(agy
            .isolated_profile_dir(Path::new("/seri-data"), "work_01")
            .is_none());
    }

    #[test]
    fn custom_acp_validation_blocks_shell_wrappers_and_dangerous_env_vars() {
        assert!(CustomAcpAgentRecord::validate_and_build(
            "Bad Shell",
            "bash",
            &["-c".to_string(), "echo hi".to_string()],
            None,
            100,
        )
        .is_err());

        assert!(CustomAcpAgentRecord::validate_and_build(
            "Bad Cmd",
            "cmd.exe",
            &["/C".to_string(), "dir".to_string()],
            None,
            100,
        )
        .is_err());

        assert!(CustomAcpAgentRecord::validate_and_build(
            "Bad Env",
            "goose",
            &["acp".to_string()],
            Some("LD_PRELOAD"),
            100,
        )
        .is_err());

        assert!(CustomAcpAgentRecord::validate_and_build(
            "Bad Path Env",
            "goose",
            &["acp".to_string()],
            Some("PATH"),
            100,
        )
        .is_err());

        let ok = CustomAcpAgentRecord::validate_and_build(
            "Goose Local",
            "goose",
            &["acp".to_string()],
            Some("GOOSE_HOME"),
            100,
        )
        .expect("valid custom acp");
        assert_eq!(ok.slug, "goose-local");
        assert_eq!(ok.runtime_id(), "custom-acp:goose-local");

        let owned = ok.to_owned_descriptor();
        assert!(owned.is_custom);
        let dir = owned
            .isolated_profile_dir(Path::new("/seri-data"), "work_1")
            .expect("custom isolated dir");
        assert!(dir.ends_with(Path::new("runtime-profiles/custom-acp/goose-local/work_1")));
    }
}
