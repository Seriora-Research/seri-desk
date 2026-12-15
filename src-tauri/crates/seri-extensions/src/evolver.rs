use std::collections::{BTreeSet, HashSet};

use serde::{Deserialize, Serialize};
use seri_core::{SummaryGenerator, SummaryRequest};
use seri_providers::{ModelTier, TokenUsage};
use seri_storage::models::{NewReviewProposalInput, ReviewProposalKind};
use seri_storage::Database;
use tokio_util::sync::CancellationToken;

use crate::compactor::{
    compact_pending_trajectories_with_progress, decode_compaction_record,
    render_compacted_trajectory_for_evolver, CompactedTrajectory,
};
use crate::error::ExtensionError;
use crate::injection_scan::scan_for_injection;
use crate::policy::{
    parse_policy_rules, policy_scope_for_tier, render_policy_rules, validate_policy_content,
    PolicyRule, PolicyStore, POLICY_CHAR_CAP, POLICY_MAX_RULES,
};
use crate::review::{hash_file_on_disk, ReviewInbox};

pub const MIN_SESSIONS_FOR_EVOLVE: usize = 2;
pub const MAX_COMPACTIONS_PER_EVOLVE: u32 = 40;
const CHARS_PER_TOKEN_ESTIMATE: u64 = 4;

pub const EVOLVER_SYSTEM_PROMPT: &str = r#"You are the Seri Harness Evolver. You read compacted records of many past Seri Desktop assistant sessions and propose targeted diff edits to POLICY.md — a small, global file of harness-behavior rules loaded into the system prompt of future sessions for the target executor model tier.

Seri Desktop is a local-first personal desktop assistant (PC diagnostics, files, research, images, automation, and software engineering).

POLICY.MD IS FOR
- Concrete behavioral rules about how the agent uses Seri's own harness tools (`read_file`, `grep`, `glob`, `edit`, `write_file`, `shell`, `web_fetch`, `web_search`, `subagents`, retries, error recovery, and OS/shell habits) derived from recurring patterns visible across >= 2 sessions.

POLICY.MD IS STRICTLY NOT FOR
- Facts, commands, build scripts, paths, or conventions of any specific repository, language, or framework (`cargo`, `pnpm`, `pytest`, project folders — those belong in project MEMORY.md or AGENTS.md).
- Personal user preferences (language, tone, name — those belong in USER.md).
- Reusable multi-step task recipes (those belong in Skills).
- Generic aspirational advice or universal discipline ("write clean code", "be thorough", "double-check your work").
- Re-estimating or contradicting numbers from the deterministic frontmatter.

RULES FOR EVERY LINE YOU PROPOSE
1. Use the exact guardrail + concrete alternative + boundary shape:
   "Do not <concrete failing tool/harness action>; instead <direct concrete alternative>. (Except: <when NOT to apply>)"
2. Cite at least TWO distinct `session_id` values copied verbatim from the provided compactions.
3. Cite the deterministic telemetry `signal` from the frontmatter (reverts, near-miss edit loops, duplicate reads, denials, aborts, error loops).
4. Default to NO CHANGES (`"operations": []`) unless a real recurring cross-session harness pattern exists.
5. Respect the hard cap: at most 12 rules and 2,200 characters total. To add a rule near the cap, remove or replace a weaker rule in the same pass.

Output ONLY valid JSON matching this schema (no markdown fences, no prose outside JSON):
{
  "summary": "<1 concise sentence summarizing the proposed diff, or 'No recurring harness patterns found'>",
  "operations": [
    {
      "op": "add",
      "rule": "Do not ...; instead .... (Except: ...)",
      "evidence": ["<session_id_1>", "<session_id_2>"],
      "signal": "<deterministic telemetry supporting this rule>"
    },
    {
      "op": "replace",
      "match": "<unique substring of existing rule to replace>",
      "rule": "Do not ...; instead .... (Except: ...)",
      "evidence": ["<session_id_1>", "<session_id_2>"],
      "signal": "<deterministic telemetry supporting this rule>"
    },
    {
      "op": "remove",
      "match": "<unique substring of existing rule to remove>",
      "reason": "<why this rule is obsolete or superseded>"
    }
  ]
}"#;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "lowercase")]
pub enum EvolverOperation {
    Add {
        rule: String,
        #[serde(default)]
        evidence: Vec<String>,
        #[serde(default)]
        signal: String,
    },
    Replace {
        #[serde(rename = "match")]
        match_substring: String,
        rule: String,
        #[serde(default)]
        evidence: Vec<String>,
        #[serde(default)]
        signal: String,
    },
    Remove {
        #[serde(rename = "match")]
        match_substring: String,
        #[serde(default)]
        reason: String,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EvolverResponse {
    #[serde(default)]
    pub summary: String,
    #[serde(default)]
    pub operations: Vec<EvolverOperation>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct PolicyEvolvePreview {
    pub target_tier: ModelTier,
    pub analyzer_tier: ModelTier,
    pub weak_analyzer_warning: Option<String>,
    pub eligible_compacted_sessions: u32,
    pub pending_uncompacted_sessions: u32,
    pub distinct_projects: u32,
    pub estimated_input_tokens: u32,
    pub estimated_output_tokens: u32,
    pub estimated_cost_usd: Option<f64>,
    pub can_run: bool,
    pub blocked_reason: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "kebab-case")]
pub enum PolicyEvolveStage {
    Compacting,
    Filtering,
    Analyzing,
    Validating,
    Done,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct PolicyEvolveProgress {
    pub stage: PolicyEvolveStage,
    pub current: u32,
    pub total: u32,
    pub percent: u32,
    pub message: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct PolicyEvolveReport {
    pub target_tier: ModelTier,
    pub sessions_analyzed: u32,
    pub newly_compacted_llm: u32,
    pub newly_compacted_trivial: u32,
    pub operations_accepted: u32,
    pub operations_dropped: u32,
    pub staged_proposal_id: Option<String>,
    pub summary: String,
    pub usage: TokenUsage,
}

fn eligible_source_tiers_for(target: ModelTier) -> Vec<&'static str> {
    ModelTier::ALL
        .into_iter()
        .filter(|src| src.is_eligible_source_for(target))
        .map(ModelTier::as_str)
        .collect()
}

pub fn preview_evolve_run(
    db: &Database,
    target_tier: ModelTier,
    analyzer_tier: ModelTier,
    input_usd_per_mtok: Option<f64>,
    output_usd_per_mtok: Option<f64>,
) -> Result<PolicyEvolvePreview, ExtensionError> {
    let allowed_tiers = eligible_source_tiers_for(target_tier);
    let compactions =
        db.list_trajectory_compactions(Some(&allowed_tiers), MAX_COMPACTIONS_PER_EVOLVE)?;
    let uncompacted = db.list_uncompacted_trajectory_sessions(None, MAX_COMPACTIONS_PER_EVOLVE)?;

    let mut project_ids: BTreeSet<String> =
        compactions.iter().map(|c| c.project_id.clone()).collect();
    let uncompacted_ids: Vec<String> = uncompacted.iter().map(|c| c.session_id.clone()).collect();
    let tiers_by_session = db.list_session_parent_tiers(&uncompacted_ids)?;
    let mut eligible_uncompacted = 0u32;
    for candidate in &uncompacted {
        let effective_tier = tiers_by_session
            .get(&candidate.session_id)
            .and_then(|tiers| tiers.iter().filter_map(|t| ModelTier::parse(t)).min())
            .unwrap_or(ModelTier::Standard);
        if effective_tier.is_eligible_source_for(target_tier) {
            eligible_uncompacted += 1;
            project_ids.insert(candidate.project_id.clone());
        }
    }

    let eligible_compacted = u32::try_from(compactions.len()).unwrap_or(u32::MAX);
    let total_eligible = eligible_compacted.saturating_add(eligible_uncompacted);
    let estimated_input_tokens = 1_200u32
        .saturating_add(eligible_uncompacted.saturating_mul(1_800))
        .saturating_add(total_eligible.saturating_mul(320));
    let estimated_output_tokens = 900u32.saturating_add(eligible_uncompacted.saturating_mul(250));

    let estimated_cost_usd = match (input_usd_per_mtok, output_usd_per_mtok) {
        (Some(in_rate), Some(out_rate)) => Some(
            (f64::from(estimated_input_tokens) / 1_000_000.0) * in_rate
                + (f64::from(estimated_output_tokens) / 1_000_000.0) * out_rate,
        ),
        _ => None,
    };

    let weak_analyzer_warning = if analyzer_tier < ModelTier::Frontier {
        Some(format!(
            "Selected analyzer is in the '{}' tier. Frontier models produce much cleaner harness policies; smaller or fast models often generate noisy rules.",
            analyzer_tier.as_str()
        ))
    } else {
        None
    };

    let (can_run, blocked_reason) = if (total_eligible as usize) < MIN_SESSIONS_FOR_EVOLVE {
        (
            false,
            Some(format!(
                "Need at least {MIN_SESSIONS_FOR_EVOLVE} recorded sessions at tier '{}' or higher (currently {total_eligible}).",
                target_tier.as_str()
            )),
        )
    } else {
        (true, None)
    };

    Ok(PolicyEvolvePreview {
        target_tier,
        analyzer_tier,
        weak_analyzer_warning,
        eligible_compacted_sessions: eligible_compacted,
        pending_uncompacted_sessions: eligible_uncompacted,
        distinct_projects: u32::try_from(project_ids.len()).unwrap_or(u32::MAX),
        estimated_input_tokens,
        estimated_output_tokens,
        estimated_cost_usd,
        can_run,
        blocked_reason,
    })
}

pub fn parse_evolver_response(raw_output: &str) -> Result<EvolverResponse, ExtensionError> {
    let trimmed = raw_output.trim();
    let unwrapped = trimmed
        .strip_prefix("```json")
        .or_else(|| trimmed.strip_prefix("```"))
        .map(|rest| rest.trim().strip_suffix("```").unwrap_or(rest).trim())
        .unwrap_or(trimmed);

    let json_slice = match (unwrapped.find('{'), unwrapped.rfind('}')) {
        (Some(start), Some(end)) if end >= start => &unwrapped[start..=end],
        _ => {
            return Err(ExtensionError::InvalidInput(
                "evolver output did not contain a JSON object".to_string(),
            ))
        }
    };

    serde_json::from_str::<EvolverResponse>(json_slice)
        .map_err(|err| ExtensionError::InvalidInput(format!("invalid evolver JSON: {err}")))
}

fn rule_has_valid_shape(rule: &str) -> bool {
    let trimmed = rule.trim();
    if trimmed.len() < 24 || trimmed.len() > 360 {
        return false;
    }
    let lower = trimmed.to_ascii_lowercase();
    let has_alternative = lower.contains("instead") || lower.contains("->") || lower.contains(';');
    let has_boundary = lower.contains("except:") || lower.contains("when not");
    has_alternative && has_boundary
}

fn sanitize_evidence(evidence: &[String], valid_session_ids: &HashSet<String>) -> Vec<String> {
    let mut seen = BTreeSet::new();
    let mut kept = Vec::new();
    for raw in evidence {
        let trimmed = raw.trim();
        if valid_session_ids.contains(trimmed) && seen.insert(trimmed.to_string()) {
            kept.push(trimmed.to_string());
        }
    }
    kept
}

pub fn apply_evolver_operations(
    current_raw: &str,
    operations: &[EvolverOperation],
    valid_session_ids: &HashSet<String>,
) -> Result<(String, usize, usize), ExtensionError> {
    let mut rules = parse_policy_rules(current_raw);
    let mut accepted = 0usize;
    let mut dropped = 0usize;

    for op in operations {
        match op {
            EvolverOperation::Remove {
                match_substring, ..
            } => {
                let needle = match_substring.trim().to_ascii_lowercase();
                if needle.is_empty() {
                    dropped += 1;
                    continue;
                }
                let before = rules.len();
                rules.retain(|r| !r.rule.to_ascii_lowercase().contains(&needle));
                if rules.len() < before {
                    accepted += 1;
                } else {
                    dropped += 1;
                }
            }
            EvolverOperation::Replace {
                match_substring,
                rule,
                evidence,
                signal,
            } => {
                let needle = match_substring.trim().to_ascii_lowercase();
                let cleaned_evidence = sanitize_evidence(evidence, valid_session_ids);
                if needle.is_empty()
                    || cleaned_evidence.len() < MIN_SESSIONS_FOR_EVOLVE
                    || signal.trim().is_empty()
                    || !rule_has_valid_shape(rule)
                    || scan_for_injection(rule).is_err()
                    || scan_for_injection(signal).is_err()
                {
                    dropped += 1;
                    continue;
                }
                if let Some(slot) = rules
                    .iter_mut()
                    .find(|r| r.rule.to_ascii_lowercase().contains(&needle))
                {
                    *slot = PolicyRule {
                        rule: rule.trim().to_string(),
                        evidence: cleaned_evidence,
                        signal: signal.trim().to_string(),
                    };
                    accepted += 1;
                } else {
                    dropped += 1;
                }
            }
            EvolverOperation::Add {
                rule,
                evidence,
                signal,
            } => {
                let cleaned_evidence = sanitize_evidence(evidence, valid_session_ids);
                if cleaned_evidence.len() < MIN_SESSIONS_FOR_EVOLVE
                    || signal.trim().is_empty()
                    || !rule_has_valid_shape(rule)
                    || scan_for_injection(rule).is_err()
                    || scan_for_injection(signal).is_err()
                {
                    dropped += 1;
                    continue;
                }
                let normalized_new = rule.trim().to_ascii_lowercase();
                let duplicate = rules
                    .iter()
                    .any(|existing| existing.rule.trim().to_ascii_lowercase() == normalized_new);
                if duplicate {
                    dropped += 1;
                    continue;
                }
                rules.push(PolicyRule {
                    rule: rule.trim().to_string(),
                    evidence: cleaned_evidence,
                    signal: signal.trim().to_string(),
                });
                accepted += 1;
            }
        }
    }

    if accepted == 0 {
        return Ok((current_raw.to_string(), 0, dropped));
    }

    let rendered = render_policy_rules(&rules);
    let validated = validate_policy_content(&rendered)?;
    Ok((validated, accepted, dropped))
}

fn build_evolver_user_prompt(
    target_tier: ModelTier,
    current_policy: &str,
    compactions: &[CompactedTrajectory],
) -> String {
    let mut out = String::new();
    out.push_str(&format!(
        "Target executor tier: {}\nHard budget: max {POLICY_MAX_RULES} rules, max {POLICY_CHAR_CAP} characters.\n\n",
        target_tier.as_str()
    ));
    out.push_str("## Current POLICY.md\n");
    if current_policy.trim().is_empty() {
        out.push_str("(empty — no rules promoted yet)\n\n");
    } else {
        out.push_str(current_policy);
        if !current_policy.ends_with('\n') {
            out.push('\n');
        }
        out.push('\n');
    }

    out.push_str(&format!(
        "## Compacted trajectories ({} sessions)\n",
        compactions.len()
    ));
    let mut budget_chars = 60_000usize;
    for item in compactions {
        let rendered = render_compacted_trajectory_for_evolver(item);
        if rendered.len() > budget_chars {
            break;
        }
        budget_chars -= rendered.len();
        out.push_str(&rendered);
        out.push('\n');
    }
    let _ = CHARS_PER_TOKEN_ESTIMATE;
    out
}

pub async fn run_evolver_pass(
    db: &Database,
    policy_store: &PolicyStore,
    inbox: &ReviewInbox,
    target_tier: ModelTier,
    compactor_summarizer: &dyn SummaryGenerator,
    evolver_summarizer: &dyn SummaryGenerator,
    cancel: CancellationToken,
) -> Result<PolicyEvolveReport, ExtensionError> {
    run_evolver_pass_with_progress(
        db,
        policy_store,
        inbox,
        target_tier,
        compactor_summarizer,
        evolver_summarizer,
        cancel,
        &|_| {},
    )
    .await
}

#[allow(clippy::too_many_arguments)]
pub async fn run_evolver_pass_with_progress(
    db: &Database,
    policy_store: &PolicyStore,
    inbox: &ReviewInbox,
    target_tier: ModelTier,
    compactor_summarizer: &dyn SummaryGenerator,
    evolver_summarizer: &dyn SummaryGenerator,
    cancel: CancellationToken,
    on_progress: &(dyn Fn(PolicyEvolveProgress) + Send + Sync),
) -> Result<PolicyEvolveReport, ExtensionError> {
    on_progress(PolicyEvolveProgress {
        stage: PolicyEvolveStage::Compacting,
        current: 0,
        total: 0,
        percent: 5,
        message: "Checking uncompacted session trajectories...".to_string(),
    });

    let compact_report = compact_pending_trajectories_with_progress(
        db,
        compactor_summarizer,
        None,
        MAX_COMPACTIONS_PER_EVOLVE,
        cancel.clone(),
        &|current, total, _session_id| {
            let pct = (current.saturating_sub(1) * 50)
                .checked_div(total)
                .map_or(55, |v| 5 + v.min(50));
            on_progress(PolicyEvolveProgress {
                stage: PolicyEvolveStage::Compacting,
                current: u32::try_from(current).unwrap_or(u32::MAX),
                total: u32::try_from(total).unwrap_or(u32::MAX),
                percent: u32::try_from(pct).unwrap_or(55),
                message: format!("Compacting session {current} of {total}..."),
            });
        },
    )
    .await?;

    on_progress(PolicyEvolveProgress {
        stage: PolicyEvolveStage::Filtering,
        current: 0,
        total: 0,
        percent: 60,
        message: format!(
            "Selecting eligible '{}' trajectories...",
            target_tier.as_str()
        ),
    });

    let allowed_tiers = eligible_source_tiers_for(target_tier);
    let records =
        db.list_trajectory_compactions(Some(&allowed_tiers), MAX_COMPACTIONS_PER_EVOLVE)?;
    let mut compactions = Vec::new();
    let mut valid_session_ids = HashSet::new();

    for record in records {
        if let Ok(decoded) = decode_compaction_record(&record) {
            if decoded
                .metrics
                .effective_tier
                .is_eligible_source_for(target_tier)
            {
                valid_session_ids.insert(decoded.metrics.session_id.clone());
                compactions.push(decoded);
            }
        }
    }

    // Prioritize sessions with friction signals first while keeping recent smooth sessions for contrast.
    compactions.sort_by(|a, b| {
        b.metrics
            .has_friction_signal
            .cmp(&a.metrics.has_friction_signal)
            .then_with(|| b.metrics.tool_calls_total.cmp(&a.metrics.tool_calls_total))
    });

    let sessions_analyzed = u32::try_from(compactions.len()).unwrap_or(u32::MAX);
    if compactions.len() < MIN_SESSIONS_FOR_EVOLVE {
        on_progress(PolicyEvolveProgress {
            stage: PolicyEvolveStage::Done,
            current: sessions_analyzed,
            total: sessions_analyzed,
            percent: 100,
            message: "Not enough eligible sessions.".to_string(),
        });
        return Ok(PolicyEvolveReport {
            target_tier,
            sessions_analyzed,
            newly_compacted_llm: u32::try_from(compact_report.compacted_with_llm).unwrap_or(u32::MAX),
            newly_compacted_trivial: u32::try_from(compact_report.compacted_trivial)
                .unwrap_or(u32::MAX),
            operations_accepted: 0,
            operations_dropped: 0,
            staged_proposal_id: None,
            summary: format!(
                "Need at least {MIN_SESSIONS_FOR_EVOLVE} eligible sessions for tier '{}' (found {sessions_analyzed}).",
                target_tier.as_str()
            ),
            usage: compact_report.usage,
        });
    }

    on_progress(PolicyEvolveProgress {
        stage: PolicyEvolveStage::Analyzing,
        current: sessions_analyzed,
        total: sessions_analyzed,
        percent: 72,
        message: format!(
            "Analyzing recurring harness patterns across {sessions_analyzed} sessions..."
        ),
    });

    let current_policy = policy_store.read_active(target_tier)?;
    let user_prompt = build_evolver_user_prompt(target_tier, &current_policy, &compactions);
    let reply = evolver_summarizer
        .generate(
            SummaryRequest {
                system_prompt: EVOLVER_SYSTEM_PROMPT.to_string(),
                user_prompt,
            },
            cancel,
        )
        .await
        .map_err(|err| ExtensionError::InvalidInput(format!("evolver LLM failed: {err}")))?;

    on_progress(PolicyEvolveProgress {
        stage: PolicyEvolveStage::Validating,
        current: sessions_analyzed,
        total: sessions_analyzed,
        percent: 90,
        message: "Validating evidence, rule shape, and safety checks...".to_string(),
    });

    let mut total_usage = compact_report.usage;
    total_usage.input_tokens = total_usage
        .input_tokens
        .saturating_add(reply.usage.input_tokens);
    total_usage.output_tokens = total_usage
        .output_tokens
        .saturating_add(reply.usage.output_tokens);
    total_usage.cache_read_tokens = total_usage
        .cache_read_tokens
        .saturating_add(reply.usage.cache_read_tokens);
    total_usage.cache_write_tokens = total_usage
        .cache_write_tokens
        .saturating_add(reply.usage.cache_write_tokens);

    let parsed = parse_evolver_response(&reply.text)?;
    let (next_content, accepted, dropped) =
        apply_evolver_operations(&current_policy, &parsed.operations, &valid_session_ids)?;

    if accepted == 0 || next_content.trim() == current_policy.trim() {
        let summary = if parsed.summary.trim().is_empty() {
            "No recurring harness patterns met the evidence bar.".to_string()
        } else if dropped > 0 {
            format!(
                "{} ({dropped} proposed rule(s) dropped for missing evidence, boundary, or safety checks.)",
                parsed.summary.trim()
            )
        } else {
            parsed.summary.trim().to_string()
        };
        on_progress(PolicyEvolveProgress {
            stage: PolicyEvolveStage::Done,
            current: sessions_analyzed,
            total: sessions_analyzed,
            percent: 100,
            message: "Analysis complete — no new rules met the evidence bar.".to_string(),
        });
        return Ok(PolicyEvolveReport {
            target_tier,
            sessions_analyzed,
            newly_compacted_llm: u32::try_from(compact_report.compacted_with_llm)
                .unwrap_or(u32::MAX),
            newly_compacted_trivial: u32::try_from(compact_report.compacted_trivial)
                .unwrap_or(u32::MAX),
            operations_accepted: 0,
            operations_dropped: u32::try_from(dropped).unwrap_or(u32::MAX),
            staged_proposal_id: None,
            summary,
            usage: total_usage,
        });
    }

    let target_path = policy_store.path_for(target_tier);
    let base_sha256 = hash_file_on_disk(&target_path)?;
    let title = if parsed.summary.trim().is_empty() {
        format!(
            "Update {} harness policy ({accepted} change(s) from {sessions_analyzed} sessions)",
            target_tier.as_str()
        )
    } else {
        format!(
            "Update {} policy: {}",
            target_tier.as_str(),
            parsed.summary.trim().chars().take(120).collect::<String>()
        )
    };

    let staged = inbox.stage(NewReviewProposalInput {
        kind: ReviewProposalKind::Policy,
        scope: policy_scope_for_tier(target_tier),
        project_id: None,
        target_path: target_path.to_string_lossy().into_owned(),
        title,
        proposed_content: next_content,
        base_sha256,
    })?;

    on_progress(PolicyEvolveProgress {
        stage: PolicyEvolveStage::Done,
        current: sessions_analyzed,
        total: sessions_analyzed,
        percent: 100,
        message: format!("Staged {accepted} policy update(s) in Pending Review."),
    });

    Ok(PolicyEvolveReport {
        target_tier,
        sessions_analyzed,
        newly_compacted_llm: u32::try_from(compact_report.compacted_with_llm).unwrap_or(u32::MAX),
        newly_compacted_trivial: u32::try_from(compact_report.compacted_trivial)
            .unwrap_or(u32::MAX),
        operations_accepted: u32::try_from(accepted).unwrap_or(u32::MAX),
        operations_dropped: u32::try_from(dropped).unwrap_or(u32::MAX),
        staged_proposal_id: Some(staged.id),
        summary: if parsed.summary.trim().is_empty() {
            format!("Staged {accepted} policy update(s) in Pending Review.")
        } else {
            parsed.summary.trim().to_string()
        },
        usage: total_usage,
    })
}

#[cfg(test)]
mod tests {
    use std::future::Future;
    use std::pin::Pin;

    use serde_json::json;
    use seri_core::{CoreError, SummaryReply};
    use seri_storage::models::{
        CreateProjectInput, CreateSessionInput, UpsertTrajectoryCompactionInput,
    };
    use tempfile::tempdir;

    use super::*;
    use crate::compactor::{CompactionNarrative, DeterministicTrajectoryMetrics};

    struct StaticGenerator(String);

    impl SummaryGenerator for StaticGenerator {
        fn generate<'a>(
            &'a self,
            _request: SummaryRequest,
            _cancel: CancellationToken,
        ) -> Pin<Box<dyn Future<Output = Result<SummaryReply, CoreError>> + Send + 'a>> {
            let text = self.0.clone();
            Box::pin(async move {
                Ok(SummaryReply {
                    text,
                    reasoned: false,
                    usage: TokenUsage {
                        input_tokens: 300,
                        output_tokens: 90,
                        cache_read_tokens: 0,
                        cache_write_tokens: 0,
                    },
                    actual_cost_usd: None,
                    served_provider: None,
                })
            })
        }
    }

    fn seed_compaction(db: &Database, session_id: &str, project_id: &str, tier: ModelTier) {
        let metrics = DeterministicTrajectoryMetrics {
            session_id: session_id.to_string(),
            project_id: project_id.to_string(),
            last_event_seq: 5,
            event_count: 5,
            turn_count: 1,
            duration_ms: 1_200,
            models_used: vec!["claude-opus-4-6".to_string()],
            providers_used: vec!["anthropic".to_string()],
            primary_model_id: Some("claude-opus-4-6".to_string()),
            primary_provider_id: Some("anthropic".to_string()),
            tiers_observed: vec![tier.as_str().to_string()],
            effective_tier: tier,
            tier_mixed: false,
            tool_calls_total: 4,
            tool_calls_by_name: Default::default(),
            tool_errors_total: 2,
            tool_errors_by_name: Default::default(),
            duplicate_reads: 0,
            repeated_error_loops: 1,
            edit_ok: 1,
            edit_near_miss: 2,
            edit_ambiguous: 0,
            edit_other_error: 0,
            checkpoint_reverts: 1,
            permission_denials: 0,
            user_aborts: 0,
            model_refusals: 0,
            max_iterations_hits: 0,
            retries: 0,
            compactions: 0,
            forks: 0,
            subagent_runs: 0,
            subagent_failures: 0,
            input_tokens: 500,
            output_tokens: 150,
            cache_read_tokens: 0,
            total_cost_usd: 0.01,
            has_actual_cost: true,
            has_friction_signal: true,
        };
        let narrative = CompactionNarrative {
            task_kind: "coding".to_string(),
            summary: "Retried failing edit twice before re-reading.".to_string(),
            friction_moments: Vec::new(),
            effective_patterns: Vec::new(),
        };
        db.upsert_trajectory_compaction(UpsertTrajectoryCompactionInput {
            session_id: session_id.to_string(),
            project_id: project_id.to_string(),
            schema_version: 1,
            last_event_seq: 5,
            primary_model_id: Some("claude-opus-4-6".to_string()),
            primary_provider_id: Some("anthropic".to_string()),
            effective_tier: tier.as_str().to_string(),
            tier_mixed: false,
            metrics_json: serde_json::to_string(&metrics).unwrap(),
            narrative_json: serde_json::to_string(&narrative).unwrap(),
        })
        .unwrap();
    }

    #[test]
    fn mechanical_enforcement_drops_unproven_or_unbounded_rules() {
        let valid: HashSet<String> = ["s1".to_string(), "s2".to_string()].into_iter().collect();
        let ops = vec![
            // Valid rule -> accepted
            EvolverOperation::Add {
                rule: "Do not retry a failed edit blind; instead re-read the surrounding 40 lines first. (Except: single-character typo in new_string.)".to_string(),
                evidence: vec!["s1".to_string(), "s2".to_string()],
                signal: "3 edit near-miss loops".to_string(),
            },
            // Only 1 valid session -> dropped
            EvolverOperation::Add {
                rule: "Do not scan whole repos with read_file; instead use grep first. (Except: small single-file folder.)".to_string(),
                evidence: vec!["s1".to_string(), "fake-id".to_string()],
                signal: "2 duplicate reads".to_string(),
            },
            // Missing Except: boundary -> dropped
            EvolverOperation::Add {
                rule: "Do not run shell blindly; instead check files first.".to_string(),
                evidence: vec!["s1".to_string(), "s2".to_string()],
                signal: "2 shell errors".to_string(),
            },
        ];

        let (rendered, accepted, dropped) = apply_evolver_operations("", &ops, &valid).unwrap();
        assert_eq!(accepted, 1);
        assert_eq!(dropped, 2);
        assert!(rendered.contains("Do not retry a failed edit blind"));
        assert!(rendered.contains("evidence: [s1, s2]"));
    }

    #[tokio::test]
    async fn evolver_never_promotes_weaker_tier_and_stages_in_review_inbox() {
        let dir = tempdir().unwrap();
        let db = Database::open_in_memory().unwrap();
        let store = PolicyStore::from_policies_dir(dir.path().join("policies"));
        let inbox = ReviewInbox::new(db.clone());
        let proj = db
            .create_project(CreateProjectInput {
                name: "Demo".to_string(),
                roots: Vec::new(),
            })
            .unwrap();
        let s1 = db
            .create_session(CreateSessionInput {
                project_id: proj.id.clone(),
                title: Some("F1".to_string()),
            })
            .unwrap();
        let s2 = db
            .create_session(CreateSessionInput {
                project_id: proj.id.clone(),
                title: Some("F2".to_string()),
            })
            .unwrap();
        let weak = db
            .create_session(CreateSessionInput {
                project_id: proj.id.clone(),
                title: Some("Weak".to_string()),
            })
            .unwrap();

        seed_compaction(&db, &s1.id, &proj.id, ModelTier::Frontier);
        seed_compaction(&db, &s2.id, &proj.id, ModelTier::Frontier);
        seed_compaction(&db, &weak.id, &proj.id, ModelTier::LocalSmall);

        let evolver_json = json!({
            "summary": "Require targeted re-read after edit near-miss",
            "operations": [
                {
                    "op": "add",
                    "rule": "Do not retry a failing edit blind; instead re-read the exact target lines with read_file first. (Except: typo in new_string.)",
                    "evidence": [s1.id, s2.id],
                    "signal": "4 edit near-miss failures across 2 sessions"
                },
                {
                    "op": "add",
                    "rule": "Do not cite weak tier sessions; instead use same-tier evidence. (Except: never.)",
                    "evidence": [weak.id, s1.id],
                    "signal": "weak tier leak attempt"
                }
            ]
        })
        .to_string();

        let noop_compactor = StaticGenerator("{}".to_string());
        let evolver = StaticGenerator(evolver_json);

        let report = run_evolver_pass(
            &db,
            &store,
            &inbox,
            ModelTier::Frontier,
            &noop_compactor,
            &evolver,
            CancellationToken::new(),
        )
        .await
        .unwrap();

        assert_eq!(
            report.sessions_analyzed, 2,
            "local-small session must be excluded from frontier"
        );
        assert_eq!(report.operations_accepted, 1);
        assert_eq!(
            report.operations_dropped, 1,
            "rule relying on weak-tier session must be dropped"
        );
        assert!(report.staged_proposal_id.is_some());
        assert!(
            store.read_active(ModelTier::Frontier).unwrap().is_empty(),
            "evolver must NEVER write POLICY.md directly without human approval"
        );

        let pending = inbox.list_pending_views().unwrap();
        assert_eq!(pending.len(), 1);
        assert_eq!(pending[0].proposal.kind, ReviewProposalKind::Policy);
        assert_eq!(pending[0].proposal.scope, "policy-frontier");
    }
}
