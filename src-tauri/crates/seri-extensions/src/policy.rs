use std::fs;
use std::io;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use seri_providers::ModelTier;
use seri_storage::fs::atomic_write;
use seri_storage::models::{NewPolicyVersionInput, PolicyVersionRecord};
use seri_storage::redact::redact_text;
use seri_storage::Database;

use crate::compactor::compute_trajectory_metrics;
use crate::error::ExtensionError;
use crate::injection_scan::scan_for_injection;
use crate::review::{normalize_lf, sha256_hex};

pub const POLICY_CHAR_CAP: usize = 2_200;
pub const POLICY_MAX_RULES: usize = 12;
const MIN_REGRESSION_SAMPLE_SESSIONS: usize = 3;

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
        let Some(active) = versions.iter().find(|v| v.active) else {
            return Ok(None);
        };
        let previous = versions.iter().find(|v| v.version < active.version);
        let session_ids = db.list_trajectory_session_ids(None, None, Some(tier.as_str()))?;
        if session_ids.len() < MIN_REGRESSION_SAMPLE_SESSIONS * 2 {
            return Ok(None);
        }

        let mut before_total = 0usize;
        let mut before_friction_sum = 0.0f64;
        let mut after_total = 0usize;
        let mut after_friction_sum = 0.0f64;

        for sid in session_ids.into_iter().take(60) {
            let events = db.list_trajectory_events(&sid)?;
            let Some(first_ts) = events.first().map(|e| e.created_at_ms) else {
                continue;
            };
            let Some(metrics) = compute_trajectory_metrics(&events) else {
                continue;
            };
            if metrics.effective_tier != tier {
                continue;
            }
            let friction_score = f64::from(
                metrics.checkpoint_reverts
                    + metrics.user_aborts
                    + metrics.repeated_error_loops
                    + metrics.permission_denials,
            );
            if first_ts >= active.promoted_at_ms {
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
}
