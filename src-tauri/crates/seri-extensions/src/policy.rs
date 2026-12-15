use std::collections::HashMap;
use std::fs;
use std::io;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use serde_json::Value;
use seri_providers::ModelTier;
use seri_storage::fs::atomic_write;
use seri_storage::models::{
    NewPolicyVersionInput, PolicyVersionRecord, PolicyWindowAggregate, TrajectoryEventRecord,
};
use seri_storage::redact::redact_text;
use seri_storage::Database;
use specta_typescript::Number;

use crate::compactor::DeterministicTrajectoryMetrics;
use crate::error::ExtensionError;
use crate::injection_scan::scan_for_injection;
use crate::review::{normalize_lf, sha256_hex};

pub const POLICY_CHAR_CAP: usize = 2_200;
pub const POLICY_MAX_RULES: usize = 12;
const MIN_REGRESSION_SAMPLE_SESSIONS: usize = 3;
const MIN_VERIFICATION_ACTIVE_TURNS: u32 = 3;
const MIN_VERIFICATION_PREV_TURNS: u32 = 1;
const REGRESSION_ERROR_RATE_DELTA_THRESHOLD: f64 = 0.10;
const REGRESSION_RETRIES_PER_TURN_DELTA_THRESHOLD: f64 = 0.5;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct PolicyHealthMetrics {
    pub version: u32,
    pub turn_count: u32,
    pub tool_call_count: u32,
    pub tool_error_count: u32,
    pub tool_error_rate: f64,
    pub retry_count: u32,
    #[specta(type = Number)]
    pub avg_tokens: u64,
    #[specta(type = Number)]
    pub total_tokens: u64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct PolicyVerificationSummary {
    pub active_metrics: Option<PolicyHealthMetrics>,
    pub previous_metrics: Option<PolicyHealthMetrics>,
    pub delta_error_rate: Option<f64>,
    pub regression_flagged: bool,
    pub regression_reason: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PolicyRule {
    pub rule: String,
    pub evidence: Vec<String>,
    pub signal: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct PolicyRegressionStatus {
    pub regressed: bool,
    pub sessions_before: u32,
    pub sessions_after: u32,
    pub friction_rate_before: f64,
    pub friction_rate_after: f64,
    pub previous_version: Option<u32>,
    pub summary: String,
}

pub fn policy_scope_for_tier(tier: ModelTier) -> String {
    format!("policy-{}", tier.as_str())
}

pub fn parse_policy_scope_tier(scope: &str) -> Option<ModelTier> {
    let suffix = scope.trim().strip_prefix("policy-")?;
    ModelTier::parse(suffix)
}

pub fn count_policy_rules(raw: &str) -> usize {
    normalize_lf(raw)
        .lines()
        .filter(|line| {
            let trimmed = line.trim_start();
            trimmed.starts_with("- ") || trimmed.starts_with("* ")
        })
        .count()
}

pub fn parse_policy_rules(raw: &str) -> Vec<PolicyRule> {
    let normalized = normalize_lf(raw);
    let mut rules: Vec<PolicyRule> = Vec::new();
    let mut current: Option<PolicyRule> = None;

    for line in normalized.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        if let Some(rest) = trimmed
            .strip_prefix("- ")
            .or_else(|| trimmed.strip_prefix("* "))
        {
            if let Some(prev) = current.take() {
                rules.push(prev);
            }
            let cleaned = rest
                .trim()
                .strip_prefix("Rule:")
                .map(str::trim)
                .unwrap_or_else(|| rest.trim());
            current = Some(PolicyRule {
                rule: cleaned.to_string(),
                evidence: Vec::new(),
                signal: String::new(),
            });
            continue;
        }
        if let Some(active) = current.as_mut() {
            if let Some(ev) = trimmed.strip_prefix("evidence:") {
                active.evidence = ev
                    .trim()
                    .trim_start_matches('[')
                    .trim_end_matches(']')
                    .split(',')
                    .map(|s| s.trim().trim_matches('"').trim_matches('\'').to_string())
                    .filter(|s| !s.is_empty())
                    .collect();
            } else if let Some(sig) = trimmed.strip_prefix("signal:") {
                active.signal = sig.trim().to_string();
            }
        }
    }
    if let Some(last) = current {
        rules.push(last);
    }
    rules
}

pub fn render_policy_rules(rules: &[PolicyRule]) -> String {
    if rules.is_empty() {
        return String::new();
    }
    let mut blocks = Vec::with_capacity(rules.len());
    for item in rules {
        let mut block = format!("- {}", item.rule.trim());
        if !item.evidence.is_empty() {
            block.push_str(&format!("\n  evidence: [{}]", item.evidence.join(", ")));
        }
        if !item.signal.trim().is_empty() {
            block.push_str(&format!("\n  signal: {}", item.signal.trim()));
        }
        blocks.push(block);
    }
    let mut out = blocks.join("\n");
    out.push('\n');
    out
}

pub fn validate_policy_content(raw: &str) -> Result<String, ExtensionError> {
    let normalized = normalize_lf(raw);
    let trimmed = normalized.trim();
    if trimmed.is_empty() {
        return Ok(String::new());
    }
    scan_for_injection(trimmed)?;
    let redacted = redact_text(trimmed).text;
    let char_count = redacted.chars().count();
    if char_count > POLICY_CHAR_CAP {
        return Err(ExtensionError::InvalidInput(format!(
            "POLICY.md exceeds the {POLICY_CHAR_CAP}-character hard cap ({char_count} chars); consolidate or remove older rules first."
        )));
    }
    let rule_count = count_policy_rules(&redacted);
    if rule_count > POLICY_MAX_RULES {
        return Err(ExtensionError::InvalidInput(format!(
            "POLICY.md exceeds the {POLICY_MAX_RULES}-rule hard cap ({rule_count} rules); consolidate or remove older rules first."
        )));
    }
    Ok(format!("{redacted}\n"))
}

pub fn render_policy_for_prompt(raw: &str) -> Option<String> {
    let rules = parse_policy_rules(raw);
    if rules.is_empty() {
        let fallback = normalize_lf(raw);
        let trimmed = fallback.trim();
        if trimmed.is_empty() {
            return None;
        }
        return Some(trimmed.to_string());
    }
    let lines: Vec<String> = rules
        .into_iter()
        .filter(|r| !r.rule.trim().is_empty())
        .map(|r| format!("- {}", r.rule.trim()))
        .collect();
    if lines.is_empty() {
        None
    } else {
        Some(lines.join("\n"))
    }
}

#[derive(Debug, Clone)]
pub struct PolicyStore {
    root_dir: PathBuf,
}

impl PolicyStore {
    pub fn from_policies_dir(root_dir: PathBuf) -> Self {
        Self { root_dir }
    }

    pub fn path_for(&self, tier: ModelTier) -> PathBuf {
        self.root_dir.join(tier.as_str()).join("POLICY.md")
    }

    pub fn read_active(&self, tier: ModelTier) -> Result<String, ExtensionError> {
        let path = self.path_for(tier);
        match fs::read_to_string(&path) {
            Ok(raw) => Ok(normalize_lf(&raw)),
            Err(err) if err.kind() == io::ErrorKind::NotFound => Ok(String::new()),
            Err(err) => Err(ExtensionError::Io(err)),
        }
    }

    pub fn read_active_for_prompt(&self, tier: ModelTier) -> Option<String> {
        let raw = self.read_active(tier).ok()?;
        if scan_for_injection(&raw).is_err() {
            return None;
        }
        render_policy_for_prompt(&raw)
    }

    pub fn save_version(
        &self,
        db: &Database,
        tier: ModelTier,
        raw_content: &str,
        note: Option<&str>,
    ) -> Result<PolicyVersionRecord, ExtensionError> {
        let validated = validate_policy_content(raw_content)?;
        let path = self.path_for(tier);
        atomic_write(&path, validated.as_bytes())?;
        let sha256 = sha256_hex(validated.as_bytes());
        let record = db.insert_policy_version(NewPolicyVersionInput {
            tier: tier.as_str().to_string(),
            sha256,
            content: validated,
            note: note.map(ToOwned::to_owned),
        })?;
        Ok(record)
    }

    pub fn rollback_to_version(
        &self,
        db: &Database,
        tier: ModelTier,
        version: u32,
    ) -> Result<PolicyVersionRecord, ExtensionError> {
        let target = db
            .get_policy_version(tier.as_str(), version)?
            .ok_or_else(|| {
                ExtensionError::NotFound(format!(
                    "policy version v{version} for tier '{}'",
                    tier.as_str()
                ))
            })?;
        let validated = validate_policy_content(&target.content)?;
        let path = self.path_for(tier);
        atomic_write(&path, validated.as_bytes())?;
        let activated = db.set_active_policy_version(tier.as_str(), version)?;
        Ok(activated)
    }

    pub fn compute_regression_status(
        &self,
        db: &Database,
        tier: ModelTier,
    ) -> Result<Option<PolicyRegressionStatus>, ExtensionError> {
        let versions = db.list_policy_versions(tier.as_str(), 10)?;
        self.compute_regression_status_with_versions(db, tier, &versions)
    }

    pub fn compute_regression_status_with_versions(
        &self,
        db: &Database,
        tier: ModelTier,
        versions: &[PolicyVersionRecord],
    ) -> Result<Option<PolicyRegressionStatus>, ExtensionError> {
        let Some(active) = versions.iter().find(|v| v.active) else {
            return Ok(None);
        };
        let previous = versions.iter().find(|v| v.version < active.version);
        let session_ids = db.list_trajectory_session_ids(None, None, Some(tier.as_str()))?;
        if session_ids.len() < MIN_REGRESSION_SAMPLE_SESSIONS * 2 {
            return Ok(None);
        }

        let sample_ids: Vec<String> = session_ids.into_iter().take(60).collect();
        let summaries = db.list_session_regression_summaries(&sample_ids)?;

        struct ResolvedSession {
            session_id: String,
            first_event_ms: i64,
            base_friction: u32,
            needs_loop_scan: bool,
        }

        let mut resolved = Vec::with_capacity(summaries.len());
        let mut loop_scan_ids = Vec::new();

        for row in summaries {
            let fresh_compaction = row
                .compaction_last_event_seq
                .filter(|seq| *seq >= row.max_event_seq)
                .and(row.compaction_metrics_json.as_deref())
                .and_then(|raw| serde_json::from_str::<DeterministicTrajectoryMetrics>(raw).ok());

            if let Some(metrics) = fresh_compaction {
                if metrics.effective_tier != tier {
                    continue;
                }
                let friction = metrics.checkpoint_reverts
                    + metrics.user_aborts
                    + metrics.repeated_error_loops
                    + metrics.permission_denials;
                resolved.push(ResolvedSession {
                    session_id: row.session_id,
                    first_event_ms: row.first_event_ms,
                    base_friction: friction,
                    needs_loop_scan: false,
                });
                continue;
            }

            let effective_tier = row
                .parent_tiers
                .iter()
                .filter_map(|t| ModelTier::parse(t))
                .min()
                .unwrap_or(ModelTier::Standard);
            if effective_tier != tier {
                continue;
            }

            let needs_loop_scan = row.tool_error_count >= 2;
            if needs_loop_scan {
                loop_scan_ids.push(row.session_id.clone());
            }
            resolved.push(ResolvedSession {
                session_id: row.session_id,
                first_event_ms: row.first_event_ms,
                base_friction: row.checkpoint_reverts + row.user_aborts + row.permission_denials,
                needs_loop_scan,
            });
        }

        let mut repeated_loops_by_session: HashMap<String, u32> = HashMap::new();
        if !loop_scan_ids.is_empty() {
            let outcomes = db.list_session_tool_result_outcomes(&loop_scan_ids)?;
            let mut cur_session: Option<String> = None;
            let mut consecutive_error_tool: Option<(String, u32)> = None;
            let mut loops = 0u32;

            for (sid, tool_name, is_error) in outcomes {
                if cur_session.as_deref() != Some(sid.as_str()) {
                    if let Some(prev_sid) = cur_session.replace(sid) {
                        if loops > 0 {
                            repeated_loops_by_session.insert(prev_sid, loops);
                        }
                    }
                    consecutive_error_tool = None;
                    loops = 0;
                }
                if is_error {
                    match &mut consecutive_error_tool {
                        Some((prev_name, streak)) if *prev_name == tool_name => {
                            *streak += 1;
                            if *streak == 2 {
                                loops += 1;
                            }
                        }
                        _ => {
                            consecutive_error_tool = Some((tool_name, 1));
                        }
                    }
                } else {
                    consecutive_error_tool = None;
                }
            }
            if let Some(last_sid) = cur_session {
                if loops > 0 {
                    repeated_loops_by_session.insert(last_sid, loops);
                }
            }
        }

        let mut before_total = 0usize;
        let mut before_friction_sum = 0.0f64;
        let mut after_total = 0usize;
        let mut after_friction_sum = 0.0f64;

        for item in resolved {
            let extra_loops = if item.needs_loop_scan {
                repeated_loops_by_session
                    .get(&item.session_id)
                    .copied()
                    .unwrap_or(0)
            } else {
                0
            };
            let friction_score = f64::from(item.base_friction + extra_loops);
            if item.first_event_ms >= active.promoted_at_ms {
                after_total += 1;
                after_friction_sum += friction_score;
            } else {
                before_total += 1;
                before_friction_sum += friction_score;
            }
        }

        if before_total < MIN_REGRESSION_SAMPLE_SESSIONS
            || after_total < MIN_REGRESSION_SAMPLE_SESSIONS
        {
            return Ok(None);
        }

        let rate_before = before_friction_sum / (before_total as f64);
        let rate_after = after_friction_sum / (after_total as f64);
        let regressed = rate_after > (rate_before * 1.35 + 0.15);
        let summary = if regressed {
            format!(
                "Friction rose from {rate_before:.2} to {rate_after:.2} incidents/session after v{} ({after_total} sessions). Consider rolling back.",
                active.version
            )
        } else {
            format!(
                "Stable after v{}: {rate_after:.2} vs {rate_before:.2} friction incidents/session ({after_total} recent sessions).",
                active.version
            )
        };

        Ok(Some(PolicyRegressionStatus {
            regressed,
            sessions_before: u32::try_from(before_total).unwrap_or(u32::MAX),
            sessions_after: u32::try_from(after_total).unwrap_or(u32::MAX),
            friction_rate_before: rate_before,
            friction_rate_after: rate_after,
            previous_version: previous.map(|p| p.version),
            summary,
        }))
    }

    pub fn compute_policy_verification(
        &self,
        db: &Database,
        tier: ModelTier,
    ) -> Result<Option<PolicyVerificationSummary>, ExtensionError> {
        let versions = db.list_policy_versions(tier.as_str(), 50)?;
        self.compute_policy_verification_with_versions(db, tier, &versions)
    }

    pub fn compute_policy_verification_with_versions(
        &self,
        db: &Database,
        tier: ModelTier,
        versions: &[PolicyVersionRecord],
    ) -> Result<Option<PolicyVerificationSummary>, ExtensionError> {
        if versions.is_empty() {
            return Ok(None);
        }
        let mut chronological: Vec<&PolicyVersionRecord> = versions.iter().collect();
        chronological.sort_by(|a, b| {
            a.promoted_at_ms
                .cmp(&b.promoted_at_ms)
                .then_with(|| a.version.cmp(&b.version))
        });

        let Some(active_idx) = chronological.iter().position(|v| v.active) else {
            return Ok(None);
        };
        let active_ver = chronological[active_idx];
        let active_start = active_ver.promoted_at_ms;
        let active_end = chronological
            .get(active_idx + 1)
            .map(|next| next.promoted_at_ms);

        let active_agg =
            db.aggregate_policy_window_metrics(tier.as_str(), active_start, active_end)?;
        let active_metrics = policy_health_from_aggregate(active_ver.version, active_agg);

        let previous_metrics = if active_idx > 0 {
            let prev_ver = chronological[active_idx - 1];
            let prev_agg = db.aggregate_policy_window_metrics(
                tier.as_str(),
                prev_ver.promoted_at_ms,
                Some(active_start),
            )?;
            Some(policy_health_from_aggregate(prev_ver.version, prev_agg))
        } else {
            None
        };

        Ok(Some(finalize_policy_verification(
            active_metrics,
            previous_metrics,
        )))
    }
}

fn policy_health_from_aggregate(version: u32, agg: PolicyWindowAggregate) -> PolicyHealthMetrics {
    let total_tokens = if agg.usage_event_count > 0 {
        agg.usage_tokens
    } else {
        agg.done_tokens
    };
    let denom = agg.tool_call_count.max(agg.tool_result_count);
    let tool_error_rate = if denom > 0 {
        (f64::from(agg.tool_error_count) / f64::from(denom)).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let avg_tokens = if agg.turn_count > 0 {
        total_tokens / u64::from(agg.turn_count)
    } else {
        0
    };

    PolicyHealthMetrics {
        version,
        turn_count: agg.turn_count,
        tool_call_count: agg.tool_call_count,
        tool_error_count: agg.tool_error_count,
        tool_error_rate,
        retry_count: agg.retry_count,
        avg_tokens,
        total_tokens,
    }
}

pub fn compute_policy_health_metrics(
    version: u32,
    events: &[TrajectoryEventRecord],
) -> PolicyHealthMetrics {
    let mut turn_count = 0u32;
    let mut tool_call_count = 0u32;
    let mut tool_result_count = 0u32;
    let mut tool_error_count = 0u32;
    let mut retry_count = 0u32;
    let mut usage_tokens = 0u64;
    let mut usage_event_count = 0u32;
    let mut done_tokens = 0u64;

    for ev in events {
        if ev.actor != "parent" {
            continue;
        }
        let payload: Value =
            serde_json::from_str(&ev.payload_json).unwrap_or(Value::Object(Default::default()));
        match ev.kind.as_str() {
            "turn_start" => {
                turn_count = turn_count.saturating_add(1);
            }
            "tool_call" => {
                tool_call_count = tool_call_count.saturating_add(1);
            }
            "tool_result" => {
                tool_result_count = tool_result_count.saturating_add(1);
                let is_error = payload
                    .get("result")
                    .and_then(|r| r.get("isError"))
                    .and_then(Value::as_bool)
                    .unwrap_or(false);
                if is_error {
                    tool_error_count = tool_error_count.saturating_add(1);
                }
            }
            "retry" => {
                retry_count = retry_count.saturating_add(1);
            }
            "usage" => {
                usage_event_count = usage_event_count.saturating_add(1);
                let input = payload
                    .get("inputTokens")
                    .and_then(Value::as_u64)
                    .unwrap_or(0);
                let output = payload
                    .get("outputTokens")
                    .and_then(Value::as_u64)
                    .unwrap_or(0);
                usage_tokens = usage_tokens.saturating_add(input.saturating_add(output));
            }
            "done" => {
                let input = payload
                    .get("inputTokens")
                    .and_then(Value::as_u64)
                    .unwrap_or(0);
                let output = payload
                    .get("outputTokens")
                    .and_then(Value::as_u64)
                    .unwrap_or(0);
                done_tokens = done_tokens.saturating_add(input.saturating_add(output));
            }
            _ => {}
        }
    }

    let total_tokens = if usage_event_count > 0 {
        usage_tokens
    } else {
        done_tokens
    };
    let denom = tool_call_count.max(tool_result_count);
    let tool_error_rate = if denom > 0 {
        (f64::from(tool_error_count) / f64::from(denom)).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let avg_tokens = if turn_count > 0 {
        total_tokens / u64::from(turn_count)
    } else {
        0
    };

    PolicyHealthMetrics {
        version,
        turn_count,
        tool_call_count,
        tool_error_count,
        tool_error_rate,
        retry_count,
        avg_tokens,
        total_tokens,
    }
}

pub fn evaluate_policy_verification(
    versions: &[PolicyVersionRecord],
    events: &[TrajectoryEventRecord],
) -> Option<PolicyVerificationSummary> {
    let mut chronological: Vec<&PolicyVersionRecord> = versions.iter().collect();
    chronological.sort_by(|a, b| {
        a.promoted_at_ms
            .cmp(&b.promoted_at_ms)
            .then_with(|| a.version.cmp(&b.version))
    });

    let active_idx = chronological.iter().position(|v| v.active)?;
    let active_ver = chronological[active_idx];
    let active_start = active_ver.promoted_at_ms;
    let active_end = chronological
        .get(active_idx + 1)
        .map(|next| next.promoted_at_ms)
        .unwrap_or(i64::MAX);

    let active_events: Vec<TrajectoryEventRecord> = events
        .iter()
        .filter(|e| e.created_at_ms >= active_start && e.created_at_ms < active_end)
        .cloned()
        .collect();
    let active_metrics = compute_policy_health_metrics(active_ver.version, &active_events);

    let previous_metrics = if active_idx > 0 {
        let prev_ver = chronological[active_idx - 1];
        let prev_start = prev_ver.promoted_at_ms;
        let prev_end = active_start;
        let prev_events: Vec<TrajectoryEventRecord> = events
            .iter()
            .filter(|e| e.created_at_ms >= prev_start && e.created_at_ms < prev_end)
            .cloned()
            .collect();
        Some(compute_policy_health_metrics(
            prev_ver.version,
            &prev_events,
        ))
    } else {
        None
    };

    Some(finalize_policy_verification(
        active_metrics,
        previous_metrics,
    ))
}

fn finalize_policy_verification(
    active_metrics: PolicyHealthMetrics,
    previous_metrics: Option<PolicyHealthMetrics>,
) -> PolicyVerificationSummary {
    let delta_error_rate = previous_metrics
        .as_ref()
        .filter(|prev| prev.turn_count > 0 && active_metrics.turn_count > 0)
        .map(|prev| active_metrics.tool_error_rate - prev.tool_error_rate);

    let mut regression_flagged = false;
    let mut reasons: Vec<String> = Vec::new();
    if let Some(ref prev) = previous_metrics {
        if active_metrics.turn_count >= MIN_VERIFICATION_ACTIVE_TURNS
            && prev.turn_count >= MIN_VERIFICATION_PREV_TURNS
        {
            let err_delta = active_metrics.tool_error_rate - prev.tool_error_rate;
            if err_delta >= REGRESSION_ERROR_RATE_DELTA_THRESHOLD {
                regression_flagged = true;
                reasons.push(format!(
                    "Tool error rate rose from {:.1}% (v{}) to {:.1}% (v{}) across {} turns (+{:.1} pp)",
                    prev.tool_error_rate * 100.0,
                    prev.version,
                    active_metrics.tool_error_rate * 100.0,
                    active_metrics.version,
                    active_metrics.turn_count,
                    err_delta * 100.0,
                ));
            }
            let prev_retries_per_turn = f64::from(prev.retry_count) / f64::from(prev.turn_count);
            let active_retries_per_turn =
                f64::from(active_metrics.retry_count) / f64::from(active_metrics.turn_count);
            let retry_delta = active_retries_per_turn - prev_retries_per_turn;
            if retry_delta >= REGRESSION_RETRIES_PER_TURN_DELTA_THRESHOLD {
                regression_flagged = true;
                reasons.push(format!(
                    "Retries per turn rose from {:.2} (v{}) to {:.2} (v{}) (+{:.2}/turn)",
                    prev_retries_per_turn,
                    prev.version,
                    active_retries_per_turn,
                    active_metrics.version,
                    retry_delta,
                ));
            }
        }
    }

    let regression_reason = if reasons.is_empty() {
        None
    } else {
        Some(format!("{}.", reasons.join("; ")))
    };

    PolicyVerificationSummary {
        active_metrics: Some(active_metrics),
        previous_metrics,
        delta_error_rate,
        regression_flagged,
        regression_reason,
    }
}

#[cfg(test)]
mod tests {
    use tempfile::tempdir;

    use super::*;

    #[test]
    fn policy_store_enforces_cap_strips_provenance_for_prompt_and_supports_rollback() {
        let dir = tempdir().unwrap();
        let db = Database::open_in_memory().unwrap();
        let store = PolicyStore::from_policies_dir(dir.path().join("policies"));

        let v1_rules = vec![PolicyRule {
            rule: "Do not read full large files to locate a symbol; instead use grep first and read only the matching range. (Except: files under 150 lines.)".to_string(),
            evidence: vec!["s1".to_string(), "s2".to_string()],
            signal: "4 duplicate reads across 2 sessions".to_string(),
        }];
        let v1_md = render_policy_rules(&v1_rules);
        let v1 = store
            .save_version(&db, ModelTier::Frontier, &v1_md, Some("Initial policy"))
            .unwrap();
        assert_eq!(v1.version, 1);
        assert!(v1.active);

        let prompt_view = store.read_active_for_prompt(ModelTier::Frontier).unwrap();
        assert!(prompt_view.contains("Do not read full large files"));
        assert!(
            !prompt_view.contains("evidence:"),
            "prompt must strip provenance metadata"
        );

        let v2_md = format!(
            "{v1_md}- Do not retry a failing edit blind; instead re-read the target lines first. (Except: trivial typo in new_string.)\n  evidence: [s3, s4]\n  signal: 3 edit near-miss loops\n"
        );
        let v2 = store
            .save_version(&db, ModelTier::Frontier, &v2_md, Some("Add edit recovery"))
            .unwrap();
        assert_eq!(v2.version, 2);

        let rolled = store
            .rollback_to_version(&db, ModelTier::Frontier, 1)
            .unwrap();
        assert_eq!(rolled.version, 1);
        assert!(rolled.active);
        assert_eq!(store.read_active(ModelTier::Frontier).unwrap(), v1.content);

        // Hard cap overflow must error.
        let oversized =
            "- Do not repeat wasteful calls; instead inspect first. (Except: forced.)\n".repeat(40);
        assert!(store
            .save_version(&db, ModelTier::Frontier, &oversized, None)
            .is_err());
    }

    fn make_policy_version(version: u32, active: bool, promoted_at_ms: i64) -> PolicyVersionRecord {
        PolicyVersionRecord {
            id: format!("pv-{version}"),
            tier: "frontier".to_string(),
            version,
            sha256: format!("sha-{version}"),
            content: format!("- Rule v{version}\n"),
            note: Some(format!("v{version}")),
            active,
            promoted_at_ms,
        }
    }

    fn make_traj_event(
        seq: u32,
        kind: &str,
        payload_json: &str,
        created_at_ms: i64,
    ) -> TrajectoryEventRecord {
        TrajectoryEventRecord {
            id: i64::from(seq),
            v: 1,
            session_id: "sess-1".to_string(),
            project_id: "proj-1".to_string(),
            seq,
            kind: kind.to_string(),
            actor: "parent".to_string(),
            provider_id: Some("anthropic".to_string()),
            model_id: Some("claude-opus".to_string()),
            model_tier: Some("frontier".to_string()),
            credential_kind: Some("api-key".to_string()),
            payload_json: payload_json.to_string(),
            created_at_ms,
        }
    }

    #[test]
    fn policy_verification_partitions_version_windows_and_flags_error_rate_regression() {
        let versions = vec![
            make_policy_version(2, true, 2_000),
            make_policy_version(1, false, 1_000),
        ];
        let events = vec![
            // v1 window [1000, 2000): 2 turns, 4 tool calls, 0 errors, 400 tokens total (200 avg)
            make_traj_event(1, "turn_start", "{}", 1_100),
            make_traj_event(2, "tool_call", r#"{"name":"read_file"}"#, 1_110),
            make_traj_event(
                3,
                "tool_result",
                r#"{"name":"read_file","result":{"isError":false}}"#,
                1_120,
            ),
            make_traj_event(4, "tool_call", r#"{"name":"edit"}"#, 1_130),
            make_traj_event(
                5,
                "tool_result",
                r#"{"name":"edit","result":{"isError":false}}"#,
                1_140,
            ),
            make_traj_event(
                6,
                "usage",
                r#"{"inputTokens":120,"outputTokens":80}"#,
                1_150,
            ),
            make_traj_event(7, "turn_start", "{}", 1_500),
            make_traj_event(8, "tool_call", r#"{"name":"read_file"}"#, 1_510),
            make_traj_event(
                9,
                "tool_result",
                r#"{"name":"read_file","result":{"isError":false}}"#,
                1_520,
            ),
            make_traj_event(10, "tool_call", r#"{"name":"shell"}"#, 1_530),
            make_traj_event(
                11,
                "tool_result",
                r#"{"name":"shell","result":{"isError":false}}"#,
                1_540,
            ),
            make_traj_event(
                12,
                "usage",
                r#"{"inputTokens":150,"outputTokens":50}"#,
                1_550,
            ),
            // v2 window [2000, inf): 3 turns, 4 tool calls, 1 error (25%), 1 retry, 900 tokens (300 avg)
            make_traj_event(13, "turn_start", "{}", 2_100),
            make_traj_event(14, "tool_call", r#"{"name":"edit"}"#, 2_110),
            make_traj_event(
                15,
                "tool_result",
                r#"{"name":"edit","result":{"isError":true}}"#,
                2_120,
            ),
            make_traj_event(
                16,
                "usage",
                r#"{"inputTokens":200,"outputTokens":100}"#,
                2_130,
            ),
            make_traj_event(17, "turn_start", "{}", 2_200),
            make_traj_event(18, "tool_call", r#"{"name":"read_file"}"#, 2_210),
            make_traj_event(
                19,
                "tool_result",
                r#"{"name":"read_file","result":{"isError":false}}"#,
                2_220,
            ),
            make_traj_event(
                20,
                "usage",
                r#"{"inputTokens":200,"outputTokens":100}"#,
                2_230,
            ),
            make_traj_event(21, "turn_start", "{}", 2_300),
            make_traj_event(22, "tool_call", r#"{"name":"read_file"}"#, 2_310),
            make_traj_event(
                23,
                "tool_result",
                r#"{"name":"read_file","result":{"isError":false}}"#,
                2_320,
            ),
            make_traj_event(24, "tool_call", r#"{"name":"shell"}"#, 2_330),
            make_traj_event(
                25,
                "tool_result",
                r#"{"name":"shell","result":{"isError":false}}"#,
                2_340,
            ),
            make_traj_event(26, "retry", r#"{"reason":"timeout"}"#, 2_350),
            make_traj_event(
                27,
                "usage",
                r#"{"inputTokens":200,"outputTokens":100}"#,
                2_360,
            ),
        ];

        let summary = evaluate_policy_verification(&versions, &events).unwrap();
        let active = summary.active_metrics.unwrap();
        let prev = summary.previous_metrics.unwrap();
        assert_eq!(prev.version, 1);
        assert_eq!(prev.turn_count, 2);
        assert_eq!(prev.tool_error_count, 0);
        assert_eq!(prev.total_tokens, 400);
        assert_eq!(prev.avg_tokens, 200);

        assert_eq!(active.version, 2);
        assert_eq!(active.turn_count, 3);
        assert_eq!(active.tool_error_count, 1);
        assert!((active.tool_error_rate - 0.25).abs() < 1e-6);
        assert_eq!(active.retry_count, 1);
        assert_eq!(active.total_tokens, 900);
        assert_eq!(active.avg_tokens, 300);

        assert!((summary.delta_error_rate.unwrap() - 0.25).abs() < 1e-6);
        assert!(summary.regression_flagged);
        assert!(summary
            .regression_reason
            .as_deref()
            .unwrap()
            .contains("Tool error rate rose from 0.0% (v1) to 25.0% (v2)"));
    }

    #[test]
    fn policy_verification_does_not_flag_when_active_turns_below_threshold_and_flags_retry_spike() {
        let versions = vec![
            make_policy_version(2, true, 2_000),
            make_policy_version(1, false, 1_000),
        ];
        // Only 2 active turns -> should NOT flag regression even with 100% tool error rate.
        let low_sample = vec![
            make_traj_event(1, "turn_start", "{}", 1_100),
            make_traj_event(2, "turn_start", "{}", 2_100),
            make_traj_event(3, "tool_call", r#"{"name":"edit"}"#, 2_110),
            make_traj_event(
                4,
                "tool_result",
                r#"{"name":"edit","result":{"isError":true}}"#,
                2_120,
            ),
            make_traj_event(5, "turn_start", "{}", 2_200),
        ];
        let low_summary = evaluate_policy_verification(&versions, &low_sample).unwrap();
        assert!(!low_summary.regression_flagged);
        assert!(low_summary.regression_reason.is_none());

        // 3 active turns with 2 retries (0.67/turn vs 0.00/turn) -> MUST flag retry regression.
        let retry_spike = vec![
            make_traj_event(1, "turn_start", "{}", 1_100),
            make_traj_event(2, "turn_start", "{}", 2_100),
            make_traj_event(3, "retry", r#"{"reason":"r1"}"#, 2_110),
            make_traj_event(4, "turn_start", "{}", 2_200),
            make_traj_event(5, "retry", r#"{"reason":"r2"}"#, 2_210),
            make_traj_event(6, "turn_start", "{}", 2_300),
        ];
        let retry_summary = evaluate_policy_verification(&versions, &retry_spike).unwrap();
        assert!(retry_summary.regression_flagged);
        assert!(retry_summary
            .regression_reason
            .as_deref()
            .unwrap()
            .contains("Retries per turn rose"));
    }

    #[test]
    fn sql_policy_verification_matches_in_memory_evaluator_exactly() {
        use seri_storage::models::{
            CreateProjectInput, CreateSessionInput, NewTrajectoryEventInput,
        };

        let dir = tempdir().unwrap();
        let db = Database::open_in_memory().unwrap();
        let store = PolicyStore::from_policies_dir(dir.path().join("policies"));

        let proj = db
            .create_project(CreateProjectInput {
                name: "Verify SQL".to_string(),
                roots: Vec::new(),
            })
            .unwrap();
        let sess = db
            .create_session(CreateSessionInput {
                project_id: proj.id.clone(),
                title: Some("S1".to_string()),
            })
            .unwrap();

        let v1 = store
            .save_version(&db, ModelTier::Frontier, "- Rule v1\n", Some("v1"))
            .unwrap();
        let v2 = store
            .save_version(&db, ModelTier::Frontier, "- Rule v2\n", Some("v2"))
            .unwrap();
        let versions = vec![
            PolicyVersionRecord {
                promoted_at_ms: 2_000,
                ..v2
            },
            PolicyVersionRecord {
                promoted_at_ms: 1_000,
                ..v1
            },
        ];

        let seed = [
            // v1 window [1000, 2000): uses done-token fallback (no usage events) + subagent ignored
            ("turn_start", "parent", "{}", 1_100),
            ("tool_call", "parent", r#"{"name":"read_file"}"#, 1_110),
            (
                "tool_result",
                "parent",
                r#"{"name":"read_file","result":{"isError":false}}"#,
                1_120,
            ),
            (
                "done",
                "parent",
                r#"{"inputTokens":300,"outputTokens":100}"#,
                1_130,
            ),
            ("turn_start", "subagent", "{}", 1_140),
            // v2 window [2000, inf): usage events override done tokens + 1 error + 1 retry
            ("turn_start", "parent", "{}", 2_100),
            ("tool_call", "parent", r#"{"name":"edit"}"#, 2_110),
            (
                "tool_result",
                "parent",
                r#"{"name":"edit","result":{"isError":true}}"#,
                2_120,
            ),
            (
                "usage",
                "parent",
                r#"{"inputTokens":200,"outputTokens":50}"#,
                2_130,
            ),
            ("turn_start", "parent", "{}", 2_200),
            ("retry", "parent", r#"{"reason":"timeout"}"#, 2_210),
            (
                "usage",
                "parent",
                r#"{"inputTokens":150,"outputTokens":100}"#,
                2_220,
            ),
            ("turn_start", "parent", "{}", 2_300),
            (
                "done",
                "parent",
                r#"{"inputTokens":9999,"outputTokens":9999}"#,
                2_310,
            ),
        ];

        let batch: Vec<NewTrajectoryEventInput> = seed
            .iter()
            .map(|(kind, actor, payload, ts)| NewTrajectoryEventInput {
                v: 1,
                session_id: sess.id.clone(),
                project_id: proj.id.clone(),
                kind: (*kind).to_string(),
                actor: (*actor).to_string(),
                provider_id: Some("openai".to_string()),
                model_id: Some("gpt-5".to_string()),
                model_tier: Some("frontier".to_string()),
                credential_kind: Some("api_key".to_string()),
                payload_json: (*payload).to_string(),
                created_at_ms: Some(*ts),
            })
            .collect();
        db.insert_trajectory_events_batch(&batch).unwrap();

        let events = db
            .list_trajectory_events_for_tier("frontier", Some(1_000))
            .unwrap();
        let expected = evaluate_policy_verification(&versions, &events);
        let actual = store
            .compute_policy_verification_with_versions(&db, ModelTier::Frontier, &versions)
            .unwrap();
        assert_eq!(actual, expected);
    }
}
