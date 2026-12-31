//! Plugins, MCP clients, skills, rules, memory, and hooks for Seri.

pub mod archivist;
pub mod compactor;
pub mod error;
pub mod evolver;
pub(crate) mod frontmatter;
pub mod github;
pub mod hooks;
pub mod injection_scan;
pub mod mcp;
pub mod memory;
pub mod plugins;
pub mod policy;
pub mod review;
pub mod rules;
pub mod skills;

pub use archivist::{
    memory_write_tool_definition, run_archivist_pass, run_memory_consolidation_pass,
    should_trigger_archivist, skill_write_tool_definition, truncate_transcript,
    ArchivistApprovalMode, ArchivistConfig, ArchivistDirectMemoryWrite, ArchivistModelContext,
    ArchivistModelRoute, ArchivistRunReport, ArchivistStagedItem, ArchivistToolExecutor,
    ArchivistTrigger, ARCHIVIST_NEAR_COMPACTION_FRACTION, ARCHIVIST_SYSTEM_PROMPT,
    CONSOLIDATE_MEMORY_SYSTEM_PROMPT, DEFAULT_ARCHIVIST_MAX_ITERATIONS,
    DEFAULT_ARCHIVIST_TOOL_THRESHOLD, MAX_ARCHIVIST_TRANSCRIPT_CHARS, MEMORY_WRITE_TOOL_NAME,
    SKILL_WRITE_TOOL_NAME,
};
pub use compactor::{
    build_compactor_digest, compact_pending_trajectories,
    compact_pending_trajectories_with_progress, compact_session_trajectory,
    compute_trajectory_metrics, decode_compaction_record, parse_compactor_narrative,
    render_compacted_trajectory_for_evolver, validate_narrative_safety, CompactedTrajectory,
    CompactionBatchReport, CompactionNarrative, DeterministicTrajectoryMetrics, FrictionMoment,
    COMPACTION_SCHEMA_VERSION, COMPACTOR_SYSTEM_PROMPT,
};
pub use error::ExtensionError;
pub use evolver::{
    apply_evolver_operations, parse_evolver_response, preview_evolve_run, run_evolver_pass,
    run_evolver_pass_with_progress, EvolverOperation, EvolverResponse, PolicyEvolvePreview,
    PolicyEvolveProgress, PolicyEvolveReport, PolicyEvolveStage, EVOLVER_SYSTEM_PROMPT,
    MAX_COMPACTIONS_PER_EVOLVE, MIN_SESSIONS_FOR_EVOLVE,
};
pub use github::{
    download_github_tarball, extract_github_tarball, parse_github_plugin_source,
    GitHubPluginSource, MAX_GITHUB_TARBALL_BYTES,
};
pub use hooks::{
    compute_hooks_manifest, discover_hook_dirs, find_hooks_config_path, load_hooks_config,
    normalize_dir_key, parse_hooks_yaml, validate_hook_script_path, DiscoveredHooksDir,
    HookDecision, HookEvent, HookFileChangeKind, HookFileReviewEntry, HookRule, HookRunner,
    HookVerificationCache, HooksConfig, HooksManifest, HooksSource, HooksTrustManager,
    HooksTrustStatus, HooksTrustStatusView, DEFAULT_HOOK_TIMEOUT_MS, HOOKS_CONFIG_FILENAMES,
    HOOK_VETO_EXIT_CODE, MAX_HOOK_TIMEOUT_MS, MIN_HOOK_TIMEOUT_MS,
};
pub use injection_scan::{
    load_sanitized_agents_md, scan_context_file_for_injection, scan_for_injection,
    strip_invisible_unicode, InjectionCategory, InjectionHit,
};
pub use mcp::{
    approve_mcp_server, approve_stdio_server, cache_server_catalog, canonical_json_string,
    compute_server_identity, compute_tool_fingerprint, compute_tool_fingerprint_with_ui,
    expand_env_refs, filter_valid_mcp_grants, is_mcp_app_mime_type, is_server_approved,
    is_stdio_approved, is_valid_mcp_server_name, is_valid_mcp_ui_uri, mcp_grant_key, mcp_tool_name,
    mcp_tools_to_definitions, parse_mcp_grant_key, parse_mcp_servers_file,
    parse_mcp_servers_file_with_env, parse_tool_ui_meta, parse_ui_resource_meta, redact_mcp_text,
    requires_explicit_server_approval, sync_server_trust, verify_tool_fingerprint, McpClient,
    McpEndpoint, McpOAuthConfig, McpServerSpec, McpServersParseResult, McpToolCallResult,
    McpToolDescriptor, McpToolUiMeta, McpToolVisibility, McpTransportConfig, McpUiCsp,
    McpUiPermissions, McpUiResource, McpUiResourceMeta, DEFAULT_MCP_TIMEOUT,
    MAX_MCP_UI_RESOURCE_BYTES, MCP_APP_EXTENSION_ID, MCP_APP_MIME_TYPE, MCP_PROTOCOL_VERSION,
    MCP_TOOL_PREFIX, TOOL_FINGERPRINT_HEX_LEN,
};
pub use memory::{
    compute_operation, format_archivist_memory, format_memory_tier, LoadedMemories, MemoryDocument,
    MemoryEntry, MemoryOperation, MemoryScope, MemoryStore, GLOBAL_MEMORY_CAP, PROJECT_MEMORY_CAP,
    USER_MEMORY_CAP,
};
pub use plugins::{
    load_and_validate_manifest, project_scope_key, validate_plugin_id, EffectiveExtensions,
    PluginManager, PluginManifest, PluginProvides, PluginSummary, GLOBAL_SCOPE_KEY,
    PLUGIN_MANIFEST_FILENAME,
};
pub use policy::{
    compute_policy_health_metrics, count_policy_rules, evaluate_policy_verification,
    parse_policy_rules, parse_policy_scope_tier, policy_scope_for_tier, render_policy_for_prompt,
    render_policy_rules, validate_policy_content, PolicyHealthMetrics, PolicyRegressionStatus,
    PolicyRule, PolicyStore, PolicyVerificationSummary, POLICY_CHAR_CAP, POLICY_MAX_RULES,
};
pub use review::{
    approve_proposal, connector_action_target_path, format_reflex_steps_canonical,
    hash_file_on_disk, list_pending_views, normalize_lf, parse_reflex_target_id,
    read_file_normalized, reflex_target_path, reject_proposal, sha256_hex, ReviewInbox,
    ReviewProposalView, StagedConnectorActionPayload, CONNECTOR_ACTION_TARGET_PREFIX,
    CONNECTOR_ACTION_TTL_MS, REFLEX_TARGET_PREFIX,
};
pub use rules::{
    discover_rules, normalize_posix_relative_path, parse_rule_mdc, render_always_rules_tier,
    RuleDiscoveryResult, RuleEntry, RuleInjector, RuleTrigger, RULE_MARKER_OPEN,
};
pub use skills::{
    discover_skills, format_skill_markdown, is_reserved_skill_name, is_valid_skill_name,
    model_invocable_skills, parse_skill_markdown, render_skill_invocation, render_skills_tier,
    skill_tool_definition, stage_skill_proposal, substitute_skill_args, SkillDiscoveryResult,
    SkillEntry, MAX_SKILL_BODY_CHARS, MAX_SKILL_DESCRIPTION_CHARS, SKILL_FILENAME, SKILL_TOOL_NAME,
};

#[cfg(test)]
mod specta_tests {
    use std::borrow::Cow;

    use seri_storage::models::{
        CreateScheduleInput, HooksTrustRecord, McpTrustRecord, PluginStateRecord, ScheduleRecord,
        ScheduleRunRecord, UpdateScheduleInput, UpsertHooksTrustInput, UpsertMcpTrustInput,
        UpsertPluginStateInput,
    };
    use specta::{datatype::DataType, Format, FormatError, Types};
    use specta_typescript::Typescript;

    use super::{
        HookEvent, HookFileChangeKind, HookFileReviewEntry, HooksSource, HooksTrustStatus,
        HooksTrustStatusView, McpOAuthConfig, McpToolDescriptor, McpToolUiMeta, McpToolVisibility,
        McpUiCsp, McpUiPermissions, McpUiResource, McpUiResourceMeta, PluginManifest,
        PluginProvides, PluginSummary,
    };

    struct PassthroughFormat;

    impl Format for PassthroughFormat {
        fn map_types(&'_ self, types: &Types) -> Result<Cow<'_, Types>, FormatError> {
            Ok(Cow::Owned(types.clone()))
        }

        fn map_type(
            &'_ self,
            _types: &Types,
            dt: &DataType,
        ) -> Result<Cow<'_, DataType>, FormatError> {
            Ok(Cow::Owned(dt.clone()))
        }
    }

    #[test]
    fn mcp_and_plugin_types_export_cleanly_with_specta() {
        let types = Types::default()
            .register::<PluginStateRecord>()
            .register::<UpsertPluginStateInput>()
            .register::<McpTrustRecord>()
            .register::<UpsertMcpTrustInput>()
            .register::<McpOAuthConfig>()
            .register::<McpToolVisibility>()
            .register::<McpToolUiMeta>()
            .register::<McpUiCsp>()
            .register::<McpUiPermissions>()
            .register::<McpUiResourceMeta>()
            .register::<McpUiResource>()
            .register::<McpToolDescriptor>()
            .register::<PluginProvides>()
            .register::<PluginManifest>()
            .register::<PluginSummary>()
            .register::<ScheduleRecord>()
            .register::<CreateScheduleInput>()
            .register::<UpdateScheduleInput>()
            .register::<ScheduleRunRecord>()
            .register::<HooksTrustRecord>()
            .register::<UpsertHooksTrustInput>()
            .register::<HookEvent>()
            .register::<HooksSource>()
            .register::<HooksTrustStatus>()
            .register::<HookFileChangeKind>()
            .register::<HookFileReviewEntry>()
            .register::<HooksTrustStatusView>();

        let exported = Typescript::default()
            .export(&types, PassthroughFormat)
            .unwrap();
        assert!(exported.contains("PluginStateRecord"));
        assert!(exported.contains("McpTrustRecord"));
        assert!(exported.contains("McpToolDescriptor"));
        assert!(exported.contains("PluginSummary"));
        assert!(exported.contains("ScheduleRecord"));
        assert!(exported.contains("ScheduleRunRecord"));
        assert!(exported.contains("HooksTrustRecord"));
        assert!(exported.contains("HooksTrustStatusView"));
    }
}
