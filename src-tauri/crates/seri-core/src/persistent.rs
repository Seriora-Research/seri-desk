//! Durable Persistent Mode primitives (`seri-core::persistent`):
//! synthetic `<persistent_clock>`, pinned `WorkingLedger` formatting, hard budget checks,
//! stagnation detection + pivot directives, and Self-Audit critic response parsing.

use serde::{Deserialize, Serialize};
use seri_storage::models::{PersistentAuditVerdict, PersistentHypothesisRecord, WorkingLedger};

pub const DEFAULT_PERSISTENT_DEADLINE_SECS: u64 = 3_600;
pub const MAX_PERSISTENT_DEADLINE_SECS: u64 = 24 * 3_600;
pub const MIN_PERSISTENT_DEADLINE_SECS: u64 = 60;
pub const DEFAULT_PERSISTENT_MAX_CYCLES: u32 = 12;
pub const MAX_PERSISTENT_CYCLES: u32 = 64;
pub const STAGNATION_PIVOT_THRESHOLD: u32 = 2;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PersistentClockSnapshot {
    pub cycle: u32,
    pub max_cycles: u32,
    pub elapsed_secs: u64,
    pub deadline_secs: u64,
    pub tokens_used: u64,
    pub token_budget: Option<u64>,
    pub cost_usd: Option<f64>,
    pub cost_budget_usd: Option<f64>,
    pub consecutive_no_progress: u32,
}

impl PersistentClockSnapshot {
    pub fn remaining_secs(&self) -> u64 {
        self.deadline_secs.saturating_sub(self.elapsed_secs)
    }

    pub fn deadline_label(&self) -> String {
        format_duration_compact(self.deadline_secs)
    }

    pub fn elapsed_label(&self) -> String {
        format_duration_compact(self.elapsed_secs)
    }

    pub fn remaining_label(&self) -> String {
        format_duration_compact(self.remaining_secs())
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum BudgetStopReason {
    DeadlineReached {
        elapsed_secs: u64,
        deadline_secs: u64,
    },
    MaxCyclesReached {
        cycle: u32,
        max_cycles: u32,
    },
    TokenBudgetReached {
        tokens_used: u64,
        token_budget: u64,
    },
    CostBudgetReached {
        cost_usd: f64,
        cost_budget_usd: f64,
    },
}

impl BudgetStopReason {
    pub fn message(&self) -> String {
        match self {
            Self::DeadlineReached {
                elapsed_secs,
                deadline_secs,
            } => format!(
                "Time budget reached ({} elapsed / {} limit).",
                format_duration_compact(*elapsed_secs),
                format_duration_compact(*deadline_secs)
            ),
            Self::MaxCyclesReached { cycle, max_cycles } => {
                format!("Cycle limit reached ({cycle}/{max_cycles} cycles).")
            }
            Self::TokenBudgetReached {
                tokens_used,
                token_budget,
            } => format!("Token budget reached ({tokens_used} / {token_budget} tokens)."),
            Self::CostBudgetReached {
                cost_usd,
                cost_budget_usd,
            } => format!("Cost budget reached (${cost_usd:.3} / ${cost_budget_usd:.2})."),
        }
    }
}

pub fn check_persistent_budget(clock: &PersistentClockSnapshot) -> Option<BudgetStopReason> {
    if clock.elapsed_secs >= clock.deadline_secs {
        return Some(BudgetStopReason::DeadlineReached {
            elapsed_secs: clock.elapsed_secs,
            deadline_secs: clock.deadline_secs,
        });
    }
    if clock.cycle >= clock.max_cycles {
        return Some(BudgetStopReason::MaxCyclesReached {
            cycle: clock.cycle,
            max_cycles: clock.max_cycles,
        });
    }
    if let Some(budget) = clock.token_budget {
        if budget > 0 && clock.tokens_used >= budget {
            return Some(BudgetStopReason::TokenBudgetReached {
                tokens_used: clock.tokens_used,
                token_budget: budget,
            });
        }
    }
    if let (Some(cost), Some(limit)) = (clock.cost_usd, clock.cost_budget_usd) {
        if limit > 0.0 && cost >= limit {
            return Some(BudgetStopReason::CostBudgetReached {
                cost_usd: cost,
                cost_budget_usd: limit,
            });
        }
    }
    None
}

pub fn format_duration_compact(secs: u64) -> String {
    if secs < 60 {
        return format!("{secs}s");
    }
    let hours = secs / 3_600;
    let mins = (secs % 3_600) / 60;
    if hours > 0 {
        if mins > 0 {
            format!("{hours}h {mins}m")
        } else {
            format!("{hours}h")
        }
    } else {
        format!("{mins}m")
    }
}

pub fn format_persistent_clock_block(clock: &PersistentClockSnapshot) -> String {
    let mut lines = vec![
        "<persistent_clock>".to_string(),
        format!("cycle: {}/{}", clock.cycle + 1, clock.max_cycles),
        format!(
            "elapsed: {} | remaining: {} | deadline: {}",
            clock.elapsed_label(),
            clock.remaining_label(),
            clock.deadline_label()
        ),
    ];
    if let Some(budget) = clock.token_budget {
        lines.push(format!("tokens: {} / {}", clock.tokens_used, budget));
    } else if clock.tokens_used > 0 {
        lines.push(format!("tokens_used: {}", clock.tokens_used));
    }
    if let (Some(cost), Some(limit)) = (clock.cost_usd, clock.cost_budget_usd) {
        lines.push(format!("cost_usd: ${cost:.3} / ${limit:.2}"));
    }
    if clock.consecutive_no_progress > 0 {
        lines.push(format!(
            "stagnation_cycles: {}/{}",
            clock.consecutive_no_progress, STAGNATION_PIVOT_THRESHOLD
        ));
    }
    lines.push("</persistent_clock>".to_string());
    lines.join("\n")
}

pub fn format_working_ledger_block(ledger: &WorkingLedger) -> String {
    let mut out = String::from("<working_ledger>\n");
    out.push_str(&format!("Goal: {}\n", ledger.goal.trim()));
    if !ledger.done_criteria.is_empty() {
        out.push_str("Done Criteria:\n");
        for item in &ledger.done_criteria {
            out.push_str(&format!("- {item}\n"));
        }
    }
    if !ledger.verified_facts.is_empty() {
        out.push_str("Verified Facts:\n");
        for fact in ledger.verified_facts.iter().rev().take(10).rev() {
            out.push_str(&format!("- {fact}\n"));
        }
    }
    if !ledger.hypotheses_tried.is_empty() {
        out.push_str("Hypotheses Tried:\n");
        for hyp in ledger.hypotheses_tried.iter().rev().take(8).rev() {
            out.push_str(&format!(
                "- [Cycle {}] {} -> {} ({})\n",
                hyp.cycle, hyp.approach, hyp.outcome, hyp.evidence
            ));
        }
    }
    if let Some(verify) = ledger.last_verify_summary.as_deref() {
        out.push_str(&format!("Last Verification: {verify}\n"));
    }
    if let Some(next) = ledger.next_plan.as_deref() {
        out.push_str(&format!("Next Plan: {next}\n"));
    }
    out.push_str("</working_ledger>");
    out
}

pub fn build_persistent_cycle_overlay(
    clock: &PersistentClockSnapshot,
    ledger: &WorkingLedger,
    force_pivot: bool,
    steer_note: Option<&str>,
    is_overlay_cow: bool,
) -> String {
    let mut out = String::from("\n\n## Persistent Autonomous Execution Mode\n");
    out.push_str(
        "You are operating in Seri's multi-cycle Persistent Mode (inspired by long-horizon autonomous reasoning).\n\
         - Work methodically: investigate deeply, test hypotheses, check edge cases, and verify every claim against real files/tests.\n\
         - Consult <persistent_clock> to pace yourself and <working_ledger> so you never repeat failed approaches.\n",
    );
    if is_overlay_cow {
        out.push_str(
            "- Your file edits run inside an isolated Copy-on-Write workspace overlay until the user confirms Apply.\n",
        );
    }
    out.push('\n');
    out.push_str(&format_persistent_clock_block(clock));
    out.push('\n');
    out.push_str(&format_working_ledger_block(ledger));

    if force_pivot {
        out.push_str(
            "\n\n<stagnation_pivot>\n\
             The last two cycles did not measurably improve verification or diff progress.\n\
             DO NOT retry the same approach. Step back, question your core assumption, inspect the root cause from a different angle, and try a materially different strategy.\n\
             </stagnation_pivot>",
        );
    }

    if let Some(note) = steer_note.map(str::trim).filter(|s| !s.is_empty()) {
        out.push_str(&format!(
            "\n\n<user_steering_note>\n{note}\n</user_steering_note>"
        ));
    }

    out.push_str(
        "\n\nEnd this cycle with a crisp summary of: (1) what you changed or verified, (2) concrete evidence, and (3) whether all Done Criteria are now satisfied or what remains for the next cycle.",
    );
    out
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CycleProgressMetrics {
    pub prev_verify_passed: Option<bool>,
    pub next_verify_passed: Option<bool>,
    pub prev_lsp_errors: Option<u32>,
    pub next_lsp_errors: Option<u32>,
    pub files_changed_delta: bool,
}

/// Returns `(next_stagnation_count, should_force_pivot)`.
pub fn evaluate_stagnation(current_stagnation: u32, metrics: &CycleProgressMetrics) -> (u32, bool) {
    let verify_improved =
        metrics.prev_verify_passed != Some(true) && metrics.next_verify_passed == Some(true);
    let lsp_improved = match (metrics.prev_lsp_errors, metrics.next_lsp_errors) {
        (Some(prev), Some(next)) => next < prev,
        _ => false,
    };
    let made_progress = verify_improved || lsp_improved || metrics.files_changed_delta;
    if made_progress {
        (0, false)
    } else {
        let next = current_stagnation.saturating_add(1);
        (next, next >= STAGNATION_PIVOT_THRESHOLD)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PersistentAuditDecision {
    pub verdict: PersistentAuditVerdict,
    pub reason: String,
    #[serde(default)]
    pub approach_summary: String,
    #[serde(default)]
    pub verified_facts: Vec<String>,
    #[serde(default)]
    pub next_plan: Option<String>,
}

pub const PERSISTENT_SELF_AUDIT_SYSTEM_PROMPT: &str = "\
You are Seri's Persistent Mode Self-Audit Critic.
You evaluate whether a completed autonomous work cycle truly satisfies the user's Goal and Done Criteria based ONLY on concrete evidence (diffs, objective verify results, LSP errors, cycle summary).
Respond ONLY with strict raw JSON (no markdown fences):
{\"verdict\":\"done|continue|pivot|ask-human\",\"reason\":\"concise evidence-backed justification\",\"approachSummary\":\"1-sentence summary of what this cycle attempted\",\"verifiedFacts\":[\"concrete fact with file/symbol\"],\"nextPlan\":\"concrete next step if not done, or null\"}
Rules:
- NEVER return \"done\" if objective verification failed (verifyPassed=false) or new LSP errors remain unresolved.
- Return \"pivot\" if the cycle repeated an already-failed approach or made no measurable progress.
- Return \"ask-human\" ONLY when blocked on an ambiguous product decision or missing external credential/access that cannot be inferred from the workspace.";

pub fn parse_self_audit_response(raw: &str) -> Result<PersistentAuditDecision, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err("Self-audit critic returned an empty response.".to_string());
    }
    let slice = extract_json_object(trimmed).unwrap_or(trimmed);

    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct RawAudit {
        verdict: String,
        #[serde(default)]
        reason: String,
        #[serde(default)]
        approach_summary: String,
        #[serde(default)]
        verified_facts: Vec<String>,
        #[serde(default)]
        next_plan: Option<String>,
    }

    let parsed: RawAudit = serde_json::from_str(slice)
        .map_err(|err| format!("Self-audit critic returned invalid JSON: {err}"))?;
    let verdict = match parsed.verdict.trim().to_ascii_lowercase().as_str() {
        "done" | "complete" | "completed" => PersistentAuditVerdict::Done,
        "continue" | "retry" | "more" => PersistentAuditVerdict::Continue,
        "pivot" | "change-strategy" => PersistentAuditVerdict::Pivot,
        "ask-human" | "ask_human" | "blocked" => PersistentAuditVerdict::AskHuman,
        other => {
            return Err(format!("Unsupported self-audit verdict '{other}'."));
        }
    };
    let reason = if parsed.reason.trim().is_empty() {
        "Evaluated cycle against goal criteria.".to_string()
    } else {
        parsed.reason.trim().to_string()
    };

    Ok(PersistentAuditDecision {
        verdict,
        reason,
        approach_summary: parsed.approach_summary.trim().to_string(),
        verified_facts: parsed
            .verified_facts
            .into_iter()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .take(8)
            .collect(),
        next_plan: parsed
            .next_plan
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty()),
    })
}

pub fn apply_audit_to_ledger(
    ledger: &mut WorkingLedger,
    cycle_index: u32,
    decision: &PersistentAuditDecision,
    verify_summary: Option<String>,
) {
    for fact in &decision.verified_facts {
        if !ledger
            .verified_facts
            .iter()
            .any(|existing| existing == fact)
        {
            ledger.verified_facts.push(fact.clone());
        }
    }
    if ledger.verified_facts.len() > 24 {
        let drop_n = ledger.verified_facts.len() - 24;
        ledger.verified_facts.drain(0..drop_n);
    }
    let approach = if decision.approach_summary.is_empty() {
        format!("Cycle {cycle_index} iteration")
    } else {
        decision.approach_summary.clone()
    };
    ledger.hypotheses_tried.push(PersistentHypothesisRecord {
        cycle: cycle_index,
        approach,
        outcome: decision.verdict.as_str().to_string(),
        evidence: decision.reason.clone(),
    });
    if ledger.hypotheses_tried.len() > 20 {
        let drop_n = ledger.hypotheses_tried.len() - 20;
        ledger.hypotheses_tried.drain(0..drop_n);
    }
    if let Some(vs) = verify_summary {
        ledger.last_verify_summary = Some(vs);
    }
    ledger.next_plan = decision.next_plan.clone();
}

fn extract_json_object(raw: &str) -> Option<&str> {
    let trimmed = raw.trim();
    if let Some(fenced) = trimmed
        .strip_prefix("```json")
        .or_else(|| trimmed.strip_prefix("```"))
        .map(str::trim)
        .and_then(|s| s.strip_suffix("```"))
        .map(str::trim)
    {
        if fenced.starts_with('{') && fenced.ends_with('}') {
            return Some(fenced);
        }
    }
    let start = raw.find('{')?;
    let mut depth = 0usize;
    let mut in_string = false;
    let mut escaped = false;
    for (offset, ch) in raw[start..].char_indices() {
        if in_string {
            if escaped {
                escaped = false;
            } else if ch == '\\' {
                escaped = true;
            } else if ch == '"' {
                in_string = false;
            }
            continue;
        }
        match ch {
            '"' => in_string = true,
            '{' => depth += 1,
            '}' => {
                depth = depth.saturating_sub(1);
                if depth == 0 {
                    return Some(&raw[start..=start + offset]);
                }
            }
            _ => {}
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clock_budget_checks_enforce_deadline_cycles_tokens_and_cost() {
        let base = PersistentClockSnapshot {
            cycle: 2,
            max_cycles: 10,
            elapsed_secs: 900,
            deadline_secs: 3_600,
            tokens_used: 50_000,
            token_budget: Some(200_000),
            cost_usd: Some(0.45),
            cost_budget_usd: Some(2.0),
            consecutive_no_progress: 0,
        };
        assert!(check_persistent_budget(&base).is_none());

        let mut timed_out = base.clone();
        timed_out.elapsed_secs = 3_600;
        assert!(matches!(
            check_persistent_budget(&timed_out),
            Some(BudgetStopReason::DeadlineReached { .. })
        ));

        let mut max_cycles = base.clone();
        max_cycles.cycle = 10;
        assert!(matches!(
            check_persistent_budget(&max_cycles),
            Some(BudgetStopReason::MaxCyclesReached { .. })
        ));

        let mut over_tokens = base.clone();
        over_tokens.tokens_used = 200_000;
        assert!(matches!(
            check_persistent_budget(&over_tokens),
            Some(BudgetStopReason::TokenBudgetReached { .. })
        ));

        let mut over_cost = base;
        over_cost.cost_usd = Some(2.01);
        assert!(matches!(
            check_persistent_budget(&over_cost),
            Some(BudgetStopReason::CostBudgetReached { .. })
        ));
    }

    #[test]
    fn stagnation_triggers_pivot_after_two_flat_cycles_and_resets_on_progress() {
        let flat = CycleProgressMetrics {
            prev_verify_passed: Some(false),
            next_verify_passed: Some(false),
            prev_lsp_errors: Some(3),
            next_lsp_errors: Some(3),
            files_changed_delta: false,
        };
        let (s1, p1) = evaluate_stagnation(0, &flat);
        assert_eq!((s1, p1), (1, false));
        let (s2, p2) = evaluate_stagnation(s1, &flat);
        assert_eq!((s2, p2), (2, true));

        let improved = CycleProgressMetrics {
            prev_verify_passed: Some(false),
            next_verify_passed: Some(true),
            prev_lsp_errors: Some(3),
            next_lsp_errors: Some(0),
            files_changed_delta: true,
        };
        assert_eq!(evaluate_stagnation(s2, &improved), (0, false));
    }

    #[test]
    fn self_audit_parser_and_ledger_overlay_roundtrip_cleanly() {
        let raw = "```json\n{\"verdict\":\"pivot\",\"reason\":\"Tests still fail on timeout\",\"approachSummary\":\"Increased retry delay\",\"verifiedFacts\":[\"auth.rs:42 holds lock across await\"],\"nextPlan\":\"Release mutex before HTTP call\"}\n```";
        let decision = parse_self_audit_response(raw).expect("parse audit JSON");
        assert_eq!(decision.verdict, PersistentAuditVerdict::Pivot);
        assert_eq!(decision.verified_facts.len(), 1);

        let mut ledger = WorkingLedger {
            goal: "Fix OAuth refresh deadlock".to_string(),
            done_criteria: vec!["cargo test passes".to_string()],
            ..Default::default()
        };
        apply_audit_to_ledger(&mut ledger, 2, &decision, Some("exit 101".to_string()));
        assert_eq!(ledger.hypotheses_tried.len(), 1);
        assert_eq!(ledger.last_verify_summary.as_deref(), Some("exit 101"));

        let clock = PersistentClockSnapshot {
            cycle: 2,
            max_cycles: 12,
            elapsed_secs: 600,
            deadline_secs: 3_600,
            tokens_used: 12_000,
            token_budget: None,
            cost_usd: None,
            cost_budget_usd: None,
            consecutive_no_progress: 2,
        };
        let overlay = build_persistent_cycle_overlay(
            &clock,
            &ledger,
            true,
            Some("Focus on single-flight lock"),
            true,
        );
        assert!(overlay.contains("<persistent_clock>"));
        assert!(overlay.contains("<working_ledger>"));
        assert!(overlay.contains("<stagnation_pivot>"));
        assert!(overlay.contains("Focus on single-flight lock"));
    }
}
