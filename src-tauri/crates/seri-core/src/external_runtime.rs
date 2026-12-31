//! Scalable registry of official external agent runtimes (ACP stdio and Codex App-Server).
//!
//! Adding a new official subscription CLI (ACP or dedicated JSON-RPC server) registers one
//! descriptor here so discovery, lazy lifecycle, model caching, routing, and Settings UI
//! stay data-driven without scattered vendor conditionals.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

pub const ANTIGRAVITY_RUNTIME_ID: &str = "antigravity";
pub const ANTIGRAVITY_PROVIDER_ID: &str = "antigravity-acp";

pub const GROK_BUILD_RUNTIME_ID: &str = "grok-build";
pub const GROK_BUILD_PROVIDER_ID: &str = "grok-acp";

pub const CODEX_RUNTIME_ID: &str = "codex";
pub const CODEX_PROVIDER_ID: &str = "codex-app-server";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "kebab-case")]
pub enum ExternalRuntimeProtocol {
    AcpStdio,
    CodexAppServer,
}

impl ExternalRuntimeProtocol {
    pub const fn badge_label(self) -> &'static str {
        match self {
            Self::AcpStdio => "ACP",
            Self::CodexAppServer => "App Server",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, specta::Type)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum ProfileIsolationMode {
    /// Official CLI isolates auth and state via an environment variable pointing to a profile dir
    /// (for example `CODEX_HOME` or `GROK_HOME`), enabling simultaneous Personal/Work accounts.
    EnvHomeDir { env_var: &'static str },
    /// Official CLI stores its active login in a single machine-wide credential slot (for example
    /// `agy` in the OS keyring), so only one account can be active per machine.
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
    pub version_args: &'static [&'static str],
    pub login_cli_command: &'static str,
    pub install_hint: &'static str,
    pub docs_url: &'static str,
    pub setting_binary_path_key: &'static str,
    pub setting_models_cache_key: &'static str,
    pub supports_reasoning_effort: bool,
    pub default_context_window: u32,
    pub default_max_output_tokens: u32,
}

impl ExternalRuntimeDescriptor {
    pub fn isolated_profile_dir(&self, data_dir: &Path, account_id: &str) -> Option<PathBuf> {
        self.profile_isolation.env_var()?;
        let sanitized: String = account_id
            .chars()
            .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_'))
            .collect();
        if sanitized.is_empty() {
            return None;
        }
        Some(
            data_dir
                .join("runtime-profiles")
                .join(self.id)
                .join(sanitized),
        )
    }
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
        version_args: &["--version"],
        login_cli_command: "agy acp --login",
        install_hint: "Install Google Antigravity CLI (`agy`) and sign in with `agy acp --login`, or set a custom binary path.",
        docs_url: "https://antigravity.google/docs/cli/acp/",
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
        version_args: &["--version"],
        login_cli_command: "grok login",
        install_hint: "Install the official Grok Build CLI (`grok`) and sign in with `grok login`, or set a custom binary path.",
        docs_url: "https://grok.com/docs/cli",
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
        version_args: &["--version"],
        login_cli_command: "codex login",
        install_hint: "Install the official OpenAI Codex CLI (`npm i -g @openai/codex`) and sign in with ChatGPT, or set a custom binary path.",
        docs_url: "https://developers.openai.com/codex/cli/",
        setting_binary_path_key: "runtime.codex.binary_path",
        setting_models_cache_key: "runtime.codex.models_cache",
        supports_reasoning_effort: true,
        default_context_window: 272_000,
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
    }

    #[test]
    fn lookup_resolves_antigravity_grok_and_codex() {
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
        assert!(!is_external_runtime_provider("openrouter"));
    }

    #[test]
    fn profile_isolation_matches_cli_capabilities() {
        let codex = find_external_runtime_by_id(CODEX_RUNTIME_ID).expect("codex");
        let grok = find_external_runtime_by_id(GROK_BUILD_RUNTIME_ID).expect("grok");
        let agy = find_external_runtime_by_id(ANTIGRAVITY_RUNTIME_ID).expect("agy");

        assert!(codex.profile_isolation.supports_multiple_accounts());
        assert_eq!(codex.profile_isolation.env_var(), Some("CODEX_HOME"));
        assert!(grok.profile_isolation.supports_multiple_accounts());
        assert_eq!(grok.profile_isolation.env_var(), Some("GROK_HOME"));
        assert!(!agy.profile_isolation.supports_multiple_accounts());
        assert_eq!(agy.profile_isolation.env_var(), None);

        let dir = codex
            .isolated_profile_dir(Path::new("/seri-data"), "work_01")
            .expect("isolated dir");
        assert!(dir.ends_with(Path::new("runtime-profiles/codex/work_01")));
        assert!(agy
            .isolated_profile_dir(Path::new("/seri-data"), "work_01")
            .is_none());
    }
}
