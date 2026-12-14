//! Extensible Execution Modes Registry (`ExecutionModeRegistry`) and unified live progress contract.
//!
//! Inaugurated with `/arena` (Phase 13) and designed so future slash modes (`/swarm`,
//! `/persistent`, `/redteam`, etc.) register cleanly without duplicating loop or UI plumbing.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use specta_typescript::Number;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "kebab-case")]
pub enum IsolationLevel {
    /// Zero-copy concurrent reads on the active workspace (0 ms, 0 MB).
    SharedReadOnly,
    /// Copy-on-Write in-memory/temp file overlay per lane + warm VerifySlot (default for code).
    #[serde(alias = "git-worktree")]
    OverlayCow,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct ExecutionModeSpec {
    pub id: String,
    pub slash_command: String,
    pub title: String,
    pub description: String,
    pub default_isolation: IsolationLevel,
    pub supports_multi_model: bool,
    pub supports_verification: bool,
    pub max_lanes: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "kebab-case")]
pub enum ModeLaneState {
    Pending,
    Running,
    Verifying,
    Succeeded,
    Failed,
    Cancelled,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct ModeLaneStatus {
    pub lane_id: String,
    pub label: String,
    pub provider_id: String,
    pub model_id: String,
    pub status: ModeLaneState,
    pub current_activity: String,
    pub files_touched: u32,
    pub added_lines: u32,
    pub removed_lines: u32,
    pub verify_passed: Option<bool>,
    pub lsp_errors: Option<u32>,
    #[specta(type = Number)]
    pub elapsed_ms: u64,
    #[specta(type = Number)]
    pub input_tokens: u64,
    #[specta(type = Number)]
    pub output_tokens: u64,
    pub cost_usd: Option<f64>,
    pub preview_text: String,
    pub error: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct ModeProgressEvent {
    pub mode_id: String,
    pub run_id: String,
    pub phase: String,
    pub isolation: IsolationLevel,
    pub lanes: Vec<ModeLaneStatus>,
    pub summary: Option<String>,
}

#[derive(Debug, Clone, Default)]
pub struct ExecutionModeRegistry {
    modes: BTreeMap<String, ExecutionModeSpec>,
}

impl ExecutionModeRegistry {
    pub fn new() -> Self {
        Self {
            modes: BTreeMap::new(),
        }
    }

    pub fn with_builtins() -> Self {
        let mut reg = Self::new();
        reg.register(ExecutionModeSpec {
            id: "arena".to_string(),
            slash_command: "/arena".to_string(),
            title: "Multi-Model Arena".to_string(),
            description: "Race 2–3 models in isolated overlays, verify objectively, and apply or graft the best parts.".to_string(),
            default_isolation: IsolationLevel::OverlayCow,
            supports_multi_model: true,
            supports_verification: true,
            max_lanes: 3,
        });
        reg.register(ExecutionModeSpec {
            id: "persistent".to_string(),
            slash_command: "/persistent".to_string(),
            title: "Persistent Goal".to_string(),
            description: "Iterate autonomously across verified cycles until Done Criteria are met (up to 24h).".to_string(),
            default_isolation: IsolationLevel::OverlayCow,
            supports_multi_model: false,
            supports_verification: true,
            max_lanes: 1,
        });
        reg.register(ExecutionModeSpec {
            id: "swarm".to_string(),
            slash_command: "/swarm".to_string(),
            title: "Agent Swarm".to_string(),
            description: "Decompose a complex task into 2–5 coordinated parallel workers sharing progress over the mailbox.".to_string(),
            default_isolation: IsolationLevel::OverlayCow,
            supports_multi_model: true,
            supports_verification: true,
            max_lanes: 5,
        });
        reg
    }

    pub fn register(&mut self, spec: ExecutionModeSpec) {
        self.modes.insert(spec.id.clone(), spec);
    }

    pub fn get(&self, id: &str) -> Option<&ExecutionModeSpec> {
        self.modes.get(id)
    }

    pub fn find_by_slash(&self, command: &str) -> Option<&ExecutionModeSpec> {
        let normalized = command.trim().to_ascii_lowercase();
        self.modes
            .values()
            .find(|spec| spec.slash_command.eq_ignore_ascii_case(&normalized))
    }

    pub fn list(&self) -> Vec<ExecutionModeSpec> {
        self.modes.values().cloned().collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn registry_includes_arena_and_accepts_future_modes_cleanly() {
        let mut reg = ExecutionModeRegistry::with_builtins();
        assert!(reg.get("arena").is_some());
        assert!(reg.get("persistent").is_some());
        assert_eq!(
            reg.find_by_slash("/arena").map(|m| m.id.as_str()),
            Some("arena")
        );
        assert_eq!(
            reg.find_by_slash("/persistent").map(|m| m.id.as_str()),
            Some("persistent")
        );
        assert_eq!(
            reg.find_by_slash("/swarm").map(|m| m.id.as_str()),
            Some("swarm")
        );

        reg.register(ExecutionModeSpec {
            id: "redteam".to_string(),
            slash_command: "/redteam".to_string(),
            title: "Red Team".to_string(),
            description: "Coordinate N parallel agents across subtasks.".to_string(),
            default_isolation: IsolationLevel::OverlayCow,
            supports_multi_model: true,
            supports_verification: true,
            max_lanes: 6,
        });

        assert_eq!(reg.list().len(), 4);
        assert!(reg.find_by_slash("/swarm").is_some());
        assert!(reg.find_by_slash("/persistent").is_some());
        assert!(reg.find_by_slash("/redteam").is_some());
    }

    #[test]
    fn legacy_git_worktree_isolation_deserializes_to_overlay_cow() {
        let parsed: IsolationLevel = serde_json::from_str("\"git-worktree\"").unwrap();
        assert_eq!(parsed, IsolationLevel::OverlayCow);
    }
}
