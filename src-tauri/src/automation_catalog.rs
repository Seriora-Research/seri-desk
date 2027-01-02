use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::time::Duration;

use chrono::{Local, Utc};
use futures_util::StreamExt;
use serde::{Deserialize, Serialize};
use seri_connectors::{
    deliver_proactive_message, BridgeRoutingPolicy, ConnectorCategory, OutboundTarget,
};
use seri_core::{ModelStreamer, ProviderModelStreamer};
use seri_extensions::{is_server_approved, McpTransportConfig};
use seri_providers::{
    ChatMessage, ContentPart, MessageRole, StallConfig, StreamChunk, StreamRequest,
    TurnExecutionOptions,
};
use seri_storage::models::{
    AutomationCapabilityGrant, AutomationDeliveryTarget, ConnectorBindingKind, ScheduleCadenceKind,
    ScheduleDeliveryReceipt, ScheduleRecord, GENERAL_PROJECT_ID,
};
use tokio_util::sync::CancellationToken;

use crate::automation::resolve_scheduled_model_route;
use crate::chat::routing::resolve_turn_target;
use crate::connectors::build_connector_context;
use crate::mode_runner::is_acp_provider_id;
use crate::state::AppState;

const LLM_DRAFT_TIMEOUT: Duration = Duration::from_secs(12);

pub const QUIET_ALERT_SENTINEL: &str = "[NO_ALERT]";
pub const QUIET_ALERT_OVERLAY: &str = "\nQuiet mode is enabled: ONLY alert the user if something genuinely needs attention or changed. If there is nothing noteworthy to report, start your final reply with `[NO_ALERT]` followed by a brief 1-line summary.";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct AutomationIntegrationAccountView {
    pub account_id: String,
    pub label: String,
    pub status: String,
    pub enabled: bool,
    pub paired_owner_chat_id: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct AutomationIntegrationCapability {
    pub connector_id: String,
    pub display_name: String,
    pub category: ConnectorCategory,
    pub summary: String,
    pub supports_read_tools: bool,
    pub supports_delivery: bool,
    pub accounts: Vec<AutomationIntegrationAccountView>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct AutomationMcpServerCapability {
    pub server_name: String,
    pub transport: String,
    pub source: String,
    pub approved: bool,
    pub enabled: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct AutomationCapabilitiesCatalog {
    pub project_id: String,
    pub integrations: Vec<AutomationIntegrationCapability>,
    pub mcp_servers: Vec<AutomationMcpServerCapability>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct AutomationDraftMissingConnection {
    pub connector_id: String,
    pub display_name: String,
    pub role: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct AutomationDraft {
    pub project_id: String,
    pub name: String,
    pub prompt: String,
    pub cadence_kind: ScheduleCadenceKind,
    pub cadence_value: String,
    pub timezone: String,
    pub human_schedule: String,
    pub allow_web_tools: bool,
    pub capability_grants: Vec<AutomationCapabilityGrant>,
    pub delivery_targets: Vec<AutomationDeliveryTarget>,
    pub notify_only_on_actionable: bool,
    pub missing_connections: Vec<AutomationDraftMissingConnection>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct AutomationPreviewResult {
    pub schedule_id: String,
    pub status: String,
    pub summary: String,
    pub error: Option<String>,
    pub was_quiet: bool,
    pub would_deliver_to: Vec<String>,
    pub session_id: Option<String>,
}

pub fn list_automation_capabilities_impl(
    state: &AppState,
    project_id: Option<&str>,
) -> Result<AutomationCapabilitiesCatalog, String> {
    let resolved_project_id = project_id
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(GENERAL_PROJECT_ID)
        .to_string();

    let accounts = state
        .db
        .list_connector_accounts()
        .map_err(|err| err.to_string())?;
    let bindings = state
        .db
        .list_connector_bindings()
        .map_err(|err| err.to_string())?;

    let mut owner_chat_by_account: HashMap<String, String> = HashMap::new();
    for binding in &bindings {
        if binding.kind == ConnectorBindingKind::Channel && binding.enabled {
            let policy = BridgeRoutingPolicy::from_json(&binding.routing_policy_json);
            if let Some(chat_id) = policy.default_chat_id() {
                owner_chat_by_account
                    .entry(binding.account_id.clone())
                    .or_insert_with(|| chat_id.to_string());
            }
        }
    }

    let mut accounts_by_connector: HashMap<String, Vec<AutomationIntegrationAccountView>> =
        HashMap::new();
    for acc in accounts {
        let paired_owner_chat_id = owner_chat_by_account.get(&acc.id).cloned();
        accounts_by_connector
            .entry(acc.connector_id.clone())
            .or_default()
            .push(AutomationIntegrationAccountView {
                account_id: acc.id,
                label: acc.label,
                status: acc.status,
                enabled: acc.enabled,
                paired_owner_chat_id,
            });
    }

    let mut integrations = Vec::new();
    for desc in state.connectors_registry.descriptors() {
        let connector = state.connectors_registry.get(&desc.id);
        let conn_accounts = accounts_by_connector.remove(&desc.id).unwrap_or_default();
        integrations.push(AutomationIntegrationCapability {
            connector_id: desc.id.clone(),
            display_name: desc.display_name.clone(),
            category: desc.category,
            summary: desc.tagline.clone(),
            supports_read_tools: connector
                .as_ref()
                .map(|c| c.as_tools().is_some())
                .unwrap_or(desc.capabilities.tools),
            supports_delivery: connector
                .as_ref()
                .map(|c| c.as_channel().is_some())
                .unwrap_or(desc.capabilities.chat_channel),
            accounts: conn_accounts,
        });
    }

    // Sort connected integrations first, then alphabetically by display name.
    integrations.sort_by(|a, b| {
        let a_conn = a.accounts.iter().any(|acc| acc.enabled);
        let b_conn = b.accounts.iter().any(|acc| acc.enabled);
        b_conn
            .cmp(&a_conn)
            .then_with(|| a.display_name.cmp(&b.display_name))
    });

    let workspace_roots: Vec<PathBuf> = state
        .db
        .get_project(&resolved_project_id)
        .ok()
        .flatten()
        .map(|p| p.roots.into_iter().map(PathBuf::from).collect())
        .unwrap_or_default();

    let plugin_extensions = state
        .plugins
        .resolve_effective_extensions(&state.db, &resolved_project_id, &workspace_roots)
        .unwrap_or_default();
    let plugin_names: std::collections::HashSet<String> = plugin_extensions
        .mcp_servers
        .iter()
        .map(|s| s.name.clone())
        .collect();

    let mut all_mcp = plugin_extensions.mcp_servers;
    crate::extensions::merge_user_mcp_servers(state, &mut all_mcp);

    let mut mcp_servers = Vec::with_capacity(all_mcp.len());
    for spec in all_mcp {
        let approved = is_server_approved(&state.db, &spec).unwrap_or(false);
        let transport = match spec.transport {
            McpTransportConfig::Stdio { .. } => "stdio",
            McpTransportConfig::Http { .. } => "http",
        };
        let source = if plugin_names.contains(&spec.name) {
            "plugin"
        } else {
            "user"
        };
        mcp_servers.push(AutomationMcpServerCapability {
            server_name: spec.name,
            transport: transport.to_string(),
            source: source.to_string(),
            approved,
            enabled: true,
        });
    }
    mcp_servers.sort_by(|a, b| a.server_name.cmp(&b.server_name));

    Ok(AutomationCapabilitiesCatalog {
        project_id: resolved_project_id,
        integrations,
        mcp_servers,
    })
}

pub fn parse_quiet_sentinel(text: &str, notify_only_on_actionable: bool) -> (bool, String) {
    let trimmed = text.trim();
    if !notify_only_on_actionable {
        return (false, trimmed.to_string());
    }
    let upper_prefix: String = trimmed
        .chars()
        .take(16)
        .collect::<String>()
        .to_ascii_uppercase();
    if upper_prefix.starts_with(QUIET_ALERT_SENTINEL) {
        let rest = trimmed[QUIET_ALERT_SENTINEL.len()..].trim();
        let cleaned = if rest.is_empty() {
            "Nothing new requiring attention.".to_string()
        } else {
            rest.to_string()
        };
        return (true, cleaned);
    }
    if upper_prefix.starts_with("NO_ALERT") {
        let rest = trimmed["NO_ALERT".len()..]
            .trim_start_matches([':', '-', ' '])
            .trim();
        let cleaned = if rest.is_empty() {
            "Nothing new requiring attention.".to_string()
        } else {
            rest.to_string()
        };
        return (true, cleaned);
    }
    (false, trimmed.to_string())
}

fn resolve_delivery_chat_id(
    state: &AppState,
    account_id: &str,
    explicit_chat_id: Option<&str>,
) -> Result<String, String> {
    if let Some(chat) = explicit_chat_id.map(str::trim).filter(|s| !s.is_empty()) {
        return Ok(chat.to_string());
    }
    let bindings = state
        .db
        .list_connector_bindings_for_account(account_id)
        .map_err(|err| err.to_string())?;
    bindings
        .into_iter()
        .filter(|b| b.kind == ConnectorBindingKind::Channel && b.enabled)
        .find_map(|b| {
            BridgeRoutingPolicy::from_json(&b.routing_policy_json)
                .default_chat_id()
                .map(ToOwned::to_owned)
        })
        .ok_or_else(|| {
            "No destination channel specified and no paired DM or channel configured yet. Pair your account in Integrations first.".to_string()
        })
}

pub fn describe_delivery_targets(
    state: &AppState,
    targets: &[AutomationDeliveryTarget],
) -> Vec<String> {
    if targets.is_empty() {
        return vec!["Seri Inbox".to_string()];
    }
    targets
        .iter()
        .map(|target| match target {
            AutomationDeliveryTarget::SeriInbox {
                desktop_notification,
            } => {
                if *desktop_notification {
                    "Seri Inbox + Desktop notification".to_string()
                } else {
                    "Seri Inbox".to_string()
                }
            }
            AutomationDeliveryTarget::ConnectorChannel {
                connector_id,
                target_label,
                ..
            } => {
                let display = state
                    .connectors_registry
                    .get(connector_id)
                    .map(|c| c.descriptor().display_name.clone())
                    .unwrap_or_else(|| connector_id.clone());
                match target_label
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                {
                    Some(lbl) => format!("{display} ({lbl})"),
                    None => format!("{display} (Direct Message)"),
                }
            }
        })
        .collect()
}

pub fn should_send_desktop_notification(schedule: &ScheduleRecord, was_quiet: bool) -> bool {
    if was_quiet {
        return false;
    }
    let inbox_target = schedule.delivery_targets.iter().find_map(|t| match t {
        AutomationDeliveryTarget::SeriInbox {
            desktop_notification,
        } => Some(*desktop_notification),
        _ => None,
    });
    inbox_target.unwrap_or(true)
}

/// Deterministic Rust post-turn DeliverySink.
/// Runs strictly outside the LLM tool sandbox with mandatory Outbound DLP and pinned destinations.
pub async fn deliver_automation_result(
    state: &AppState,
    schedule: &ScheduleRecord,
    raw_summary: &str,
    known_literals: &[String],
    dry_run_preview: bool,
    cancel: CancellationToken,
) -> (bool, String, Vec<ScheduleDeliveryReceipt>) {
    let (was_quiet, summary) =
        parse_quiet_sentinel(raw_summary, schedule.notify_only_on_actionable);
    let mut receipts = Vec::new();

    if schedule.delivery_targets.is_empty() {
        receipts.push(ScheduleDeliveryReceipt {
            target_label: "Seri Inbox".to_string(),
            connector_id: None,
            delivered: true,
            skipped_quiet: was_quiet,
            error: None,
        });
        return (was_quiet, summary, receipts);
    }

    for target in &schedule.delivery_targets {
        match target {
            AutomationDeliveryTarget::SeriInbox { .. } => {
                receipts.push(ScheduleDeliveryReceipt {
                    target_label: "Seri Inbox".to_string(),
                    connector_id: None,
                    delivered: true,
                    skipped_quiet: was_quiet,
                    error: None,
                });
            }
            AutomationDeliveryTarget::ConnectorChannel {
                account_id,
                connector_id,
                target_chat_id,
                target_label,
            } => {
                let display = state
                    .connectors_registry
                    .get(connector_id)
                    .map(|c| c.descriptor().display_name.clone())
                    .unwrap_or_else(|| connector_id.clone());
                let label = target_label
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(|l| format!("{display} · {l}"))
                    .unwrap_or_else(|| display.clone());

                if was_quiet {
                    receipts.push(ScheduleDeliveryReceipt {
                        target_label: label,
                        connector_id: Some(connector_id.clone()),
                        delivered: false,
                        skipped_quiet: true,
                        error: None,
                    });
                    continue;
                }
                if dry_run_preview {
                    receipts.push(ScheduleDeliveryReceipt {
                        target_label: format!("{label} (preview skipped)"),
                        connector_id: Some(connector_id.clone()),
                        delivered: false,
                        skipped_quiet: false,
                        error: None,
                    });
                    continue;
                }

                let delivery_result: Result<(), String> = async {
                    let connector = state
                        .connectors_registry
                        .get(connector_id)
                        .ok_or_else(|| format!("Integration '{connector_id}' is not registered."))?;
                    let adapter = connector.as_channel().ok_or_else(|| {
                        format!("Integration '{display}' does not support message delivery.")
                    })?;
                    let account = state
                        .db
                        .get_connector_account(account_id)
                        .map_err(|err| err.to_string())?
                        .ok_or_else(|| {
                            format!("Connected account for '{display}' was not found. Reconnect in Integrations.")
                        })?;
                    if !account.enabled {
                        return Err(format!("'{display}' account is disabled."));
                    }
                    let chat_id =
                        resolve_delivery_chat_id(state, &account.id, target_chat_id.as_deref())?;
                    let conn_ctx = build_connector_context(state, account);
                    let outbound_target = OutboundTarget {
                        external_chat_id: chat_id,
                        external_thread_id: None,
                        reply_to_message_id: None,
                    };
                    let body = format!("**{}**\n\n{}", schedule.name, summary);
                    deliver_proactive_message(
                        adapter,
                        &conn_ctx,
                        &outbound_target,
                        &body,
                        known_literals,
                        cancel.clone(),
                    )
                    .await
                    .map_err(|err| {
                        seri_storage::redact::redact_outbound_egress(
                            &err.to_string(),
                            known_literals,
                        )
                        .text
                    })?;
                    Ok(())
                }
                .await;

                match delivery_result {
                    Ok(()) => receipts.push(ScheduleDeliveryReceipt {
                        target_label: label,
                        connector_id: Some(connector_id.clone()),
                        delivered: true,
                        skipped_quiet: false,
                        error: None,
                    }),
                    Err(err) => receipts.push(ScheduleDeliveryReceipt {
                        target_label: label,
                        connector_id: Some(connector_id.clone()),
                        delivered: false,
                        skipped_quiet: false,
                        error: Some(err),
                    }),
                }
            }
        }
    }

    (was_quiet, summary, receipts)
}

fn parse_hour_minute_from_text(lower: &str) -> (u8, u8) {
    // Matches "9:30", "09:00", "at 8", "a las 9", "8am", "6pm", "18:30".
    let tokens: Vec<&str> = lower
        .split(|c: char| !(c.is_ascii_alphanumeric() || c == ':'))
        .filter(|s| !s.is_empty())
        .collect();

    for (idx, tok) in tokens.iter().enumerate() {
        if let Some((h_str, m_str)) = tok.split_once(':') {
            let is_pm = m_str.ends_with("pm");
            let is_am = m_str.ends_with("am");
            let m_clean = m_str.trim_end_matches("am").trim_end_matches("pm");
            if let (Ok(mut h), Ok(m)) = (h_str.parse::<u8>(), m_clean.parse::<u8>()) {
                let next_pm = tokens.get(idx + 1).is_some_and(|n| *n == "pm");
                let next_am = tokens.get(idx + 1).is_some_and(|n| *n == "am");
                if (is_pm || next_pm) && h < 12 {
                    h += 12;
                } else if (is_am || next_am) && h == 12 {
                    h = 0;
                }
                if h < 24 && m < 60 {
                    return (h, m);
                }
            }
        }
        if let Some(h_str) = tok.strip_suffix("am").or_else(|| tok.strip_suffix("pm")) {
            if let Ok(mut h) = h_str.parse::<u8>() {
                if tok.ends_with("pm") && h < 12 {
                    h += 12;
                } else if tok.ends_with("am") && h == 12 {
                    h = 0;
                }
                if h < 24 {
                    return (h, 0);
                }
            }
        }
        if matches!(*tok, "at" | "las" | "la") {
            if let Some(next) = tokens.get(idx + 1) {
                if let Ok(mut h) = next.parse::<u8>() {
                    let after_pm = tokens.get(idx + 2).is_some_and(|n| *n == "pm");
                    if after_pm && h < 12 {
                        h += 12;
                    }
                    if h < 24 {
                        return (h, 0);
                    }
                }
            }
        }
    }

    if lower.contains("noche") || lower.contains("evening") || lower.contains("night") {
        (19, 0)
    } else if lower.contains("tarde") || lower.contains("afternoon") {
        (15, 0)
    } else {
        (9, 0)
    }
}

fn format_clock_12h(hour: u8, minute: u8) -> String {
    let suffix = if hour >= 12 { "PM" } else { "AM" };
    let h12 = match hour % 12 {
        0 => 12,
        other => other,
    };
    format!("{h12}:{minute:02} {suffix}")
}

fn connector_aliases(connector_id: &str) -> &'static [&'static str] {
    match connector_id {
        "whatsapp" => &["whatsapp", "wsp", "wpp"],
        "telegram" => &["telegram", "tg"],
        "github" => &["github", "pull request", "pull requests", "prs", " pr "],
        "gitlab" => &["gitlab", "merge request", "merge requests", "mrs"],
        "google-workspace" => &[
            "gmail",
            "google calendar",
            "calendar",
            "google drive",
            "google workspace",
        ],
        "atlassian" => &["jira", "confluence", "atlassian"],
        "stripe" => &["stripe", "mrr", "pagos", "payments", "invoices", "facturas"],
        "hubspot" => &["hubspot", "crm", "deals", "leads"],
        "intercom" => &["intercom", "soporte", "support tickets"],
        "calendly" => &["calendly", "bookings", "citas"],
        "monday" => &["monday", "monday.com"],
        "todoist" => &["todoist"],
        "granola" => &[
            "granola",
            "meeting notes",
            "notas de reunión",
            "notas de reunion",
        ],
        "datadog" => &["datadog", "monitors"],
        "honeycomb" => &["honeycomb", "slo"],
        "firecrawl" => &["firecrawl", "scrape", "scraping"],
        "context7" => &["context7"],
        _ => &[],
    }
}

/// Deterministic offline fallback Automation drafter grounded in the live
/// `AutomationCapabilitiesCatalog`. Automatically scales to all registered
/// connectors + user/plugin Custom MCP servers when no LLM model is configured.
pub fn draft_automation_from_prompt_impl(
    state: &AppState,
    natural_language: &str,
    active_project_id: Option<&str>,
) -> Result<AutomationDraft, String> {
    let trimmed = natural_language.trim();
    if trimmed.is_empty() {
        return Err("Describe what you want to automate.".to_string());
    }
    let lower = format!(" {} ", trimmed.to_ascii_lowercase());
    let (hour, minute) = parse_hour_minute_from_text(&lower);
    let clock_label = format_clock_12h(hour, minute);

    let (cadence_kind, cadence_value, human_schedule) =
        if lower.contains("15 min") || lower.contains("15m") || lower.contains("cada 15") {
            (
                ScheduleCadenceKind::Interval,
                "900".to_string(),
                "Every 15 minutes".to_string(),
            )
        } else if lower.contains("30 min")
            || lower.contains("30m")
            || lower.contains("media hora")
            || lower.contains("half hour")
        {
            (
                ScheduleCadenceKind::Interval,
                "1800".to_string(),
                "Every 30 minutes".to_string(),
            )
        } else if lower.contains("cada hora")
            || lower.contains("every hour")
            || lower.contains("hourly")
            || lower.contains("por hora")
        {
            (
                ScheduleCadenceKind::Interval,
                "3600".to_string(),
                "Every hour".to_string(),
            )
        } else if lower.contains("cada 2 hora") || lower.contains("every 2 hour") {
            (
                ScheduleCadenceKind::Interval,
                "7200".to_string(),
                "Every 2 hours".to_string(),
            )
        } else if lower.contains("lunes a viernes")
            || lower.contains("weekday")
            || lower.contains("días laborales")
            || lower.contains("dias laborales")
        {
            (
                ScheduleCadenceKind::Cron,
                format!("{minute} {hour} * * 1-5"),
                format!("Weekdays at {clock_label}"),
            )
        } else if lower.contains("semanal")
            || lower.contains("weekly")
            || lower.contains("cada lunes")
            || lower.contains("every monday")
        {
            (
                ScheduleCadenceKind::Cron,
                format!("{minute} {hour} * * 1"),
                format!("Weekly on Monday at {clock_label}"),
            )
        } else if lower.contains("mensual") || lower.contains("monthly") {
            (
                ScheduleCadenceKind::Cron,
                format!("{minute} {hour} 1 * *"),
                format!("Monthly on the 1st at {clock_label}"),
            )
        } else {
            (
                ScheduleCadenceKind::Cron,
                format!("{minute} {hour} * * *"),
                format!("Every day at {clock_label}"),
            )
        };

    let wants_workspace_project = lower.contains("repo")
        || lower.contains("proyecto")
        || lower.contains("project")
        || lower.contains("todo")
        || lower.contains("código")
        || lower.contains("codigo")
        || lower.contains("codebase")
        || lower.contains("git")
        || lower.contains("archivo")
        || lower.contains("files");
    let project_id = if wants_workspace_project {
        active_project_id
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or(GENERAL_PROJECT_ID)
            .to_string()
    } else {
        GENERAL_PROJECT_ID.to_string()
    };

    let catalog = list_automation_capabilities_impl(state, Some(&project_id))?;

    let allow_web_tools = lower.contains("internet")
        || lower.contains("web")
        || lower.contains("noticias")
        || lower.contains("news")
        || lower.contains("busca")
        || lower.contains("search")
        || lower.contains("investiga")
        || lower.contains("research")
        || lower.contains("tendencias")
        || lower.contains("trends");

    let wants_delivery_verb = lower.contains("mand")
        || lower.contains("envi")
        || lower.contains("enví")
        || lower.contains("send")
        || lower.contains("notify")
        || lower.contains("avis")
        || lower.contains("alert")
        || lower.contains("message")
        || lower.contains("por ");

    let notify_only_on_actionable = lower.contains("si hay")
        || lower.contains("only if")
        || lower.contains("when something")
        || lower.contains("fall")
        || lower.contains("fail")
        || lower.contains("error")
        || lower.contains("alert")
        || lower.contains("avísame si")
        || lower.contains("avisame si")
        || lower.contains("ci ");

    let mut capability_grants = Vec::new();
    let mut delivery_targets = vec![AutomationDeliveryTarget::SeriInbox {
        desktop_notification: true,
    }];
    let mut missing_connections = Vec::new();

    for integration in &catalog.integrations {
        let id_lc = integration.connector_id.to_ascii_lowercase();
        let name_lc = integration.display_name.to_ascii_lowercase();
        let matched = lower.contains(&id_lc)
            || lower.contains(&name_lc)
            || connector_aliases(&id_lc)
                .iter()
                .any(|alias| lower.contains(alias));
        if !matched {
            continue;
        }
        let active_account = integration.accounts.iter().find(|a| a.enabled);
        let deliver_here = integration.supports_delivery && wants_delivery_verb;

        if deliver_here {
            if let Some(acc) = active_account {
                delivery_targets.push(AutomationDeliveryTarget::ConnectorChannel {
                    account_id: acc.account_id.clone(),
                    connector_id: integration.connector_id.clone(),
                    target_chat_id: acc.paired_owner_chat_id.clone(),
                    target_label: Some(acc.label.clone()),
                });
            } else {
                missing_connections.push(AutomationDraftMissingConnection {
                    connector_id: integration.connector_id.clone(),
                    display_name: integration.display_name.clone(),
                    role: "delivery".to_string(),
                });
            }
        } else if integration.supports_read_tools {
            if let Some(acc) = active_account {
                capability_grants.push(AutomationCapabilityGrant::ConnectorAccount {
                    account_id: acc.account_id.clone(),
                    connector_id: integration.connector_id.clone(),
                    read_only: true,
                });
            } else {
                missing_connections.push(AutomationDraftMissingConnection {
                    connector_id: integration.connector_id.clone(),
                    display_name: integration.display_name.clone(),
                    role: "read".to_string(),
                });
            }
        }
    }

    for mcp in &catalog.mcp_servers {
        let mcp_lc = mcp.server_name.to_ascii_lowercase();
        if mcp.approved && lower.contains(&mcp_lc) {
            capability_grants.push(AutomationCapabilityGrant::McpServer {
                server_name: mcp.server_name.clone(),
                read_only: true,
            });
        }
    }

    // Concise human title derived from the core task (stripping leading schedule clauses & delivery tail).
    let name = derive_concise_automation_title(trimmed);

    Ok(AutomationDraft {
        project_id,
        name,
        prompt: trimmed.to_string(),
        cadence_kind,
        cadence_value,
        timezone: "local".to_string(),
        human_schedule,
        allow_web_tools,
        capability_grants,
        delivery_targets,
        notify_only_on_actionable,
        missing_connections,
    })
}

const TRAILING_PUNCT: [char; 4] = [',', ':', ';', '.'];
const TOKEN_PUNCT: [char; 6] = [',', ':', ';', '.', '!', '?'];

fn strip_leading_punctuation(input: &str) -> &str {
    input.trim_start_matches(|c: char| {
        c.is_whitespace() || matches!(c, ',' | ':' | ';' | '-' | '–' | '—' | '.')
    })
}

fn is_time_token(token: &str) -> bool {
    let clean = token.trim_end_matches(TRAILING_PUNCT);
    if clean.is_empty() {
        return false;
    }
    let lowered = clean.to_lowercase();
    let core = lowered
        .strip_suffix("am")
        .or_else(|| lowered.strip_suffix("pm"))
        .or_else(|| lowered.strip_suffix("hs"))
        .or_else(|| lowered.strip_suffix("hrs"))
        .or_else(|| lowered.strip_suffix("hr"))
        .or_else(|| lowered.strip_suffix('h'))
        .unwrap_or(&lowered);
    if core.is_empty() {
        return false;
    }
    let mut parts = core.split(':');
    let Some(h) = parts.next() else {
        return false;
    };
    if h.is_empty() || h.len() > 2 || !h.chars().all(|c| c.is_ascii_digit()) {
        return false;
    }
    match parts.next() {
        None => true,
        Some(m) => parts.next().is_none() && m.len() == 2 && m.chars().all(|c| c.is_ascii_digit()),
    }
}

fn is_time_unit_token(token: &str) -> bool {
    let clean = token.trim_end_matches(TRAILING_PUNCT).to_lowercase();
    matches!(
        clean.as_str(),
        "am" | "pm"
            | "hs"
            | "h"
            | "hr"
            | "hrs"
            | "hora"
            | "horas"
            | "hour"
            | "hours"
            | "min"
            | "mins"
            | "minuto"
            | "minutos"
            | "minute"
            | "minutes"
            | "día"
            | "dia"
            | "días"
            | "dias"
            | "day"
            | "days"
            | "semana"
            | "semanas"
            | "week"
            | "weeks"
    )
}

fn strip_leading_schedule_clause(input: &str) -> Option<&str> {
    let s = strip_leading_punctuation(input);
    if s.is_empty() {
        return None;
    }
    let tokens: Vec<(usize, usize, &str)> = s
        .split_whitespace()
        .map(|w| {
            let start = w.as_ptr() as usize - s.as_ptr() as usize;
            (start, start + w.len(), w)
        })
        .collect();
    if tokens.is_empty() {
        return None;
    }
    let norm: Vec<String> = tokens
        .iter()
        .map(|(_, _, w)| w.trim_matches(TOKEN_PUNCT).to_lowercase())
        .collect();

    let take_after = |count: usize| -> Option<&str> {
        if count == 0 || count > tokens.len() {
            return None;
        }
        let end = tokens[count - 1].1;
        Some(strip_leading_punctuation(&s[end..]))
    };

    const WEEKDAYS: &[&str] = &[
        "lunes",
        "martes",
        "miércoles",
        "miercoles",
        "jueves",
        "viernes",
        "sábado",
        "sabado",
        "domingo",
        "monday",
        "mondays",
        "tuesday",
        "tuesdays",
        "wednesday",
        "wednesdays",
        "thursday",
        "thursdays",
        "friday",
        "fridays",
        "saturday",
        "saturdays",
        "sunday",
        "sundays",
    ];

    const FIXED_PREFIXES: &[&[&str]] = &[
        &["de", "lunes", "a", "viernes"],
        &["todos", "los", "días", "laborales"],
        &["todos", "los", "dias", "laborales"],
        &["todos", "los", "días"],
        &["todos", "los", "dias"],
        &["lunes", "a", "viernes"],
        &["cada", "media", "hora"],
        &["every", "half", "hour"],
        &["fines", "de", "semana"],
        &["días", "laborales"],
        &["dias", "laborales"],
        &["entre", "semana"],
        &["cada", "mañana"],
        &["cada", "manana"],
        &["cada", "tarde"],
        &["cada", "noche"],
        &["cada", "día"],
        &["cada", "dia"],
        &["cada", "hora"],
        &["cada", "semana"],
        &["cada", "mes"],
        &["por", "hora"],
        &["a", "mediodía"],
        &["a", "mediodia"],
        &["a", "medianoche"],
        &["every", "weekday"],
        &["every", "weekdays"],
        &["every", "weekend"],
        &["every", "morning"],
        &["every", "afternoon"],
        &["every", "evening"],
        &["every", "night"],
        &["every", "day"],
        &["every", "hour"],
        &["every", "week"],
        &["every", "month"],
        &["at", "noon"],
        &["at", "midnight"],
        &["por", "favor"],
        &["quiero", "que"],
        &["necesito", "que"],
        &["help", "me"],
        &["can", "you"],
        &["please"],
        &["diariamente"],
        &["semanalmente"],
        &["mensualmente"],
        &["daily"],
        &["weekly"],
        &["monthly"],
        &["hourly"],
        &["weekdays"],
        &["weekends"],
    ];

    for prefix in FIXED_PREFIXES {
        if norm.len() >= prefix.len()
            && prefix
                .iter()
                .enumerate()
                .all(|(i, expected)| norm[i] == *expected)
        {
            return take_after(prefix.len());
        }
    }

    if norm.len() >= 2
        && matches!(norm[0].as_str(), "cada" | "los" | "every" | "on")
        && WEEKDAYS.contains(&norm[1].as_str())
    {
        return take_after(2);
    }

    if norm.len() >= 2 && matches!(norm[0].as_str(), "cada" | "every") {
        let second = &norm[1];
        let is_compact_dur = (second.ends_with('m') || second.ends_with('h'))
            && second.len() >= 2
            && second[..second.len() - 1]
                .chars()
                .all(|c| c.is_ascii_digit());
        if is_compact_dur {
            return take_after(2);
        }
        if second.chars().all(|c| c.is_ascii_digit())
            && norm.len() >= 3
            && is_time_unit_token(tokens[2].2)
        {
            return take_after(3);
        }
    }

    if norm.len() >= 3
        && norm[0] == "a"
        && matches!(norm[1].as_str(), "las" | "la")
        && is_time_token(tokens[2].2)
    {
        let mut consumed = 3;
        if norm.len() >= 4 && matches!(norm[3].as_str(), "am" | "pm" | "hs" | "h" | "de") {
            if norm[3] == "de"
                && norm.len() >= 6
                && norm[4] == "la"
                && matches!(norm[5].as_str(), "mañana" | "manana" | "tarde" | "noche")
            {
                consumed = 6;
            } else if norm[3] != "de" {
                consumed = 4;
            }
        }
        return take_after(consumed);
    }

    if norm.len() >= 2 && norm[0] == "at" && is_time_token(tokens[1].2) {
        let mut consumed = 2;
        if norm.len() >= 3 && matches!(norm[2].as_str(), "am" | "pm") {
            consumed = 3;
        }
        return take_after(consumed);
    }

    None
}

fn strip_trailing_delivery_clause(input: &str) -> &str {
    const DELIVERY_MARKERS: &[&str] = &[
        " y mandame ",
        " y mándame ",
        " y mandamelas ",
        " y mándamelas ",
        " y mandamelo ",
        " y mándamelo ",
        " y enviame ",
        " y envíame ",
        " y enviar ",
        " y avisame ",
        " y avísame ",
        " y alertame ",
        " y alértame ",
        " and send ",
        " and notify ",
        " and alert ",
        " and message ",
        " and post ",
        " and dm ",
        ", send ",
        ", notify ",
        ", alert ",
        ", mandame ",
        ", mándame ",
        ", enviame ",
        ", envíame ",
        ", avisame ",
        ", avísame ",
    ];

    let lower = input.to_lowercase();
    let mut best_cut: Option<usize> = None;
    for marker in DELIVERY_MARKERS {
        if let Some(byte_idx) = lower.find(marker) {
            let char_idx = lower[..byte_idx].chars().count();
            if let Some((orig_byte, _)) = input.char_indices().nth(char_idx) {
                let prefix = input[..orig_byte].trim();
                if prefix.split_whitespace().count() >= 2 {
                    best_cut = Some(match best_cut {
                        Some(prev) => prev.min(orig_byte),
                        None => orig_byte,
                    });
                }
            }
        }
    }
    match best_cut {
        Some(idx) => input[..idx].trim_end_matches(|c: char| c.is_whitespace() || c == ','),
        None => input,
    }
}

fn is_dangling_title_stopword(word: &str) -> bool {
    let clean = word.trim_matches(TRAILING_PUNCT).to_lowercase();
    matches!(
        clean.as_str(),
        "y" | "e"
            | "o"
            | "de"
            | "del"
            | "en"
            | "a"
            | "al"
            | "con"
            | "para"
            | "por"
            | "el"
            | "la"
            | "los"
            | "las"
            | "un"
            | "una"
            | "and"
            | "or"
            | "to"
            | "for"
            | "of"
            | "in"
            | "on"
            | "at"
            | "with"
            | "from"
            | "the"
            | "an"
            | "if"
            | "si"
    )
}

pub(crate) fn derive_concise_automation_title(prompt: &str) -> String {
    let trimmed = prompt.trim();
    if trimmed.is_empty() {
        return "Untitled Automation".to_string();
    }

    let mut stripped = trimmed;
    for _ in 0..6 {
        let Some(next) = strip_leading_schedule_clause(stripped) else {
            break;
        };
        if next.split_whitespace().count() < 2 {
            break;
        }
        stripped = next;
    }

    let core = strip_trailing_delivery_clause(stripped);
    let source = if core.split_whitespace().count() >= 2 {
        core
    } else {
        trimmed
    };

    const MAX_WORDS: usize = 7;
    const MAX_CHARS: usize = 48;

    let all_words: Vec<&str> = source.split_whitespace().collect();
    let mut kept: Vec<&str> = Vec::new();
    let mut char_len = 0usize;
    let mut truncated = false;

    for (idx, word) in all_words.iter().enumerate() {
        if idx >= MAX_WORDS {
            truncated = true;
            break;
        }
        let add_len = word.chars().count() + usize::from(!kept.is_empty());
        if !kept.is_empty() && char_len + add_len > MAX_CHARS {
            truncated = true;
            break;
        }
        kept.push(word);
        char_len += add_len;
    }

    if truncated {
        while kept.len() > 2 && is_dangling_title_stopword(kept[kept.len() - 1]) {
            kept.pop();
        }
    }

    let mut title = kept.join(" ").trim_end_matches(TRAILING_PUNCT).to_string();

    if let Some(first) = title.chars().next() {
        let rest: String = title.chars().skip(1).collect();
        title = format!("{}{}", first.to_uppercase(), rest);
    }

    if truncated && !title.ends_with('…') {
        title.push('…');
    }

    title
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct LlmAutomationDraftPayload {
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    cadence_kind: Option<String>,
    #[serde(default)]
    cadence_value: Option<String>,
    #[serde(default)]
    human_schedule: Option<String>,
    #[serde(default)]
    wants_workspace_project: Option<bool>,
    #[serde(default)]
    allow_web_tools: Option<bool>,
    #[serde(default)]
    notify_only_on_actionable: Option<bool>,
    #[serde(default)]
    read_connector_ids: Vec<String>,
    #[serde(default)]
    delivery_connector_ids: Vec<String>,
    #[serde(default)]
    mcp_server_names: Vec<String>,
}

fn build_llm_drafter_system_prompt(catalog: &AutomationCapabilitiesCatalog) -> String {
    let mut integration_lines = String::new();
    for item in &catalog.integrations {
        let connected = item.accounts.iter().any(|a| a.enabled);
        integration_lines.push_str(&format!(
            "- id=\"{}\" name=\"{}\" read={} delivery={} connected={}\n",
            item.connector_id,
            item.display_name,
            item.supports_read_tools,
            item.supports_delivery,
            connected
        ));
    }

    let mut mcp_lines = String::new();
    for mcp in &catalog.mcp_servers {
        if mcp.approved && mcp.enabled {
            mcp_lines.push_str(&format!("- server_name=\"{}\"\n", mcp.server_name));
        }
    }
    if mcp_lines.is_empty() {
        mcp_lines.push_str("- (none)\n");
    }

    let now_local = Local::now().format("%Y-%m-%d %H:%M %Z").to_string();
    let now_utc = Utc::now().to_rfc3339();

    format!(
        "You are Seri Desktop's Automation Drafter. Users may write in ANY language (English, Spanish, Chinese, Japanese, Portuguese, French, German, Korean, Arabic, etc.).\n\
Return ONLY a single raw JSON object (no markdown fences, no explanation) with this exact schema:\n\
{{\n\
  \"name\": \"concise 2-6 word title in the SAME language as the user's prompt describing the core task without schedule words\",\n\
  \"cadenceKind\": \"cron\" | \"interval\" | \"once\",\n\
  \"cadenceValue\": \"5-field POSIX cron 'MIN HOUR DOM MON DOW' (DOW: 0=Sun..6=Sat, 1-5=weekdays), positive integer seconds string >= 60 for interval, or RFC3339 UTC timestamp for once\",\n\
  \"humanSchedule\": \"short human-readable schedule summary in the SAME language as the user's prompt\",\n\
  \"wantsWorkspaceProject\": false,\n\
  \"allowWebTools\": false,\n\
  \"notifyOnlyOnActionable\": false,\n\
  \"readConnectorIds\": [],\n\
  \"deliveryConnectorIds\": [],\n\
  \"mcpServerNames\": []\n\
}}\n\
Rules:\n\
- Current local time: {now_local} (UTC: {now_utc}).\n\
- Default to daily 9:00 AM ('0 9 * * *') if no schedule is specified.\n\
- Set wantsWorkspaceProject=true ONLY if the user refers to a local codebase, repository, git, project files, or TODOs.\n\
- Set allowWebTools=true if the task searches or reads the internet/web/news.\n\
- Set notifyOnlyOnActionable=true if the user asks to alert/notify only on errors, failures, changes, or issues.\n\
- Only use exact IDs from the catalogs below. Never invent connector IDs or MCP server names.\n\
- Include a connector in deliveryConnectorIds ONLY if delivery=true and the user asks to send/deliver/notify there.\n\
- Include a connector in readConnectorIds if read=true and the task reads/checks data from that app (even if connected=false).\n\
Available integrations:\n\
{integration_lines}\
Approved custom MCP servers:\n\
{mcp_lines}"
    )
}

fn extract_json_object(raw: &str) -> Option<&str> {
    let trimmed = raw.trim();
    let unfenced = if let Some(rest) = trimmed.strip_prefix("```") {
        let after_lang = rest.find('\n').map(|idx| &rest[idx + 1..]).unwrap_or(rest);
        after_lang
            .trim()
            .strip_suffix("```")
            .unwrap_or(after_lang)
            .trim()
    } else {
        trimmed
    };
    let start = unfenced.find('{')?;
    let end = unfenced.rfind('}')?;
    (end >= start).then_some(&unfenced[start..=end])
}

fn parse_llm_cadence_kind(raw: &str) -> Option<ScheduleCadenceKind> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "cron" => Some(ScheduleCadenceKind::Cron),
        "interval" => Some(ScheduleCadenceKind::Interval),
        "once" => Some(ScheduleCadenceKind::Once),
        _ => None,
    }
}

fn sanitize_llm_title(raw: Option<&str>, fallback: &str) -> String {
    let Some(candidate) = raw
        .map(|s| s.trim().trim_matches(|c| c == '"' || c == '\''))
        .map(str::trim)
        .filter(|s| !s.is_empty())
    else {
        return fallback.to_string();
    };
    let single_line: String = candidate.split_whitespace().collect::<Vec<_>>().join(" ");
    if single_line.chars().count() > 64 {
        format!(
            "{}…",
            single_line.chars().take(63).collect::<String>().trim_end()
        )
    } else {
        single_line
    }
}

pub(crate) fn validate_and_materialize_llm_draft(
    raw_llm_output: &str,
    natural_language: &str,
    active_project_id: Option<&str>,
    catalog: &AutomationCapabilitiesCatalog,
    fallback: &AutomationDraft,
) -> Result<AutomationDraft, String> {
    let json_slice = extract_json_object(raw_llm_output)
        .ok_or_else(|| "LLM drafter output did not contain a JSON object.".to_string())?;
    let parsed: LlmAutomationDraftPayload = serde_json::from_str(json_slice)
        .map_err(|err| format!("Failed to parse LLM automation draft JSON: {err}"))?;

    let (cadence_kind, cadence_value, human_schedule) = match (
        parsed
            .cadence_kind
            .as_deref()
            .and_then(parse_llm_cadence_kind),
        parsed
            .cadence_value
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty()),
    ) {
        (Some(kind), Some(value)) if seri_core::parse_cadence(kind, value).is_ok() => {
            let human = parsed
                .human_schedule
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_string)
                .unwrap_or_else(|| fallback.human_schedule.clone());
            (kind, value.to_string(), human)
        }
        _ => (
            fallback.cadence_kind,
            fallback.cadence_value.clone(),
            fallback.human_schedule.clone(),
        ),
    };

    let project_id = if parsed.wants_workspace_project.unwrap_or(false) {
        active_project_id
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or(GENERAL_PROJECT_ID)
            .to_string()
    } else {
        GENERAL_PROJECT_ID.to_string()
    };

    let by_connector_id: HashMap<String, &AutomationIntegrationCapability> = catalog
        .integrations
        .iter()
        .map(|cap| (cap.connector_id.to_ascii_lowercase(), cap))
        .collect();
    let approved_mcps: HashMap<String, &AutomationMcpServerCapability> = catalog
        .mcp_servers
        .iter()
        .filter(|m| m.approved && m.enabled)
        .map(|m| (m.server_name.to_ascii_lowercase(), m))
        .collect();

    let mut capability_grants = Vec::new();
    let mut delivery_targets = vec![AutomationDeliveryTarget::SeriInbox {
        desktop_notification: true,
    }];
    let mut missing_connections = Vec::new();
    let mut seen_read_accounts = HashSet::new();
    let mut seen_delivery_accounts = HashSet::new();
    let mut seen_missing: HashSet<(String, String)> = HashSet::new();
    let mut seen_mcps = HashSet::new();

    for raw_id in &parsed.delivery_connector_ids {
        let key = raw_id.trim().to_ascii_lowercase();
        let Some(cap) = by_connector_id.get(&key) else {
            continue;
        };
        if !cap.supports_delivery {
            continue;
        }
        if let Some(acc) = cap.accounts.iter().find(|a| a.enabled) {
            if seen_delivery_accounts.insert(acc.account_id.clone()) {
                delivery_targets.push(AutomationDeliveryTarget::ConnectorChannel {
                    account_id: acc.account_id.clone(),
                    connector_id: cap.connector_id.clone(),
                    target_chat_id: acc.paired_owner_chat_id.clone(),
                    target_label: Some(acc.label.clone()),
                });
            }
        } else if seen_missing.insert((cap.connector_id.clone(), "delivery".to_string())) {
            missing_connections.push(AutomationDraftMissingConnection {
                connector_id: cap.connector_id.clone(),
                display_name: cap.display_name.clone(),
                role: "delivery".to_string(),
            });
        }
    }

    for raw_id in &parsed.read_connector_ids {
        let key = raw_id.trim().to_ascii_lowercase();
        let Some(cap) = by_connector_id.get(&key) else {
            continue;
        };
        if !cap.supports_read_tools {
            continue;
        }
        if let Some(acc) = cap.accounts.iter().find(|a| a.enabled) {
            if seen_read_accounts.insert(acc.account_id.clone()) {
                capability_grants.push(AutomationCapabilityGrant::ConnectorAccount {
                    account_id: acc.account_id.clone(),
                    connector_id: cap.connector_id.clone(),
                    read_only: true,
                });
            }
        } else if seen_missing.insert((cap.connector_id.clone(), "read".to_string())) {
            missing_connections.push(AutomationDraftMissingConnection {
                connector_id: cap.connector_id.clone(),
                display_name: cap.display_name.clone(),
                role: "read".to_string(),
            });
        }
    }

    for raw_mcp in &parsed.mcp_server_names {
        let key = raw_mcp.trim().to_ascii_lowercase();
        let Some(mcp) = approved_mcps.get(&key) else {
            continue;
        };
        if seen_mcps.insert(mcp.server_name.clone()) {
            capability_grants.push(AutomationCapabilityGrant::McpServer {
                server_name: mcp.server_name.clone(),
                read_only: true,
            });
        }
    }

    Ok(AutomationDraft {
        project_id,
        name: sanitize_llm_title(parsed.name.as_deref(), &fallback.name),
        prompt: natural_language.trim().to_string(),
        cadence_kind,
        cadence_value,
        timezone: "local".to_string(),
        human_schedule,
        allow_web_tools: parsed.allow_web_tools.unwrap_or(fallback.allow_web_tools),
        capability_grants,
        delivery_targets,
        notify_only_on_actionable: parsed
            .notify_only_on_actionable
            .unwrap_or(fallback.notify_only_on_actionable),
        missing_connections,
    })
}

/// Multilingual LLM-first Automation Drafter with strict catalog validation and instant
/// deterministic offline fallback when no model is configured or the provider is unavailable.
pub async fn draft_automation_from_prompt_async(
    state: &AppState,
    natural_language: &str,
    active_project_id: Option<&str>,
) -> Result<AutomationDraft, String> {
    let trimmed = natural_language.trim();
    if trimmed.is_empty() {
        return Err("Describe what you want to automate.".to_string());
    }

    let fallback = draft_automation_from_prompt_impl(state, trimmed, active_project_id)?;
    let route_project = active_project_id
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(GENERAL_PROJECT_ID);

    // Reuse Seri's fail-closed route resolver (never falls back from expired subscription to API key).
    let Ok(route) = resolve_scheduled_model_route(state, route_project) else {
        return Ok(fallback);
    };
    if is_acp_provider_id(&route.provider_id) {
        return Ok(fallback);
    }

    let catalog = match list_automation_capabilities_impl(state, Some(route_project)) {
        Ok(cat) => cat,
        Err(_) => return Ok(fallback),
    };

    let cancel = CancellationToken::new();
    let target = match tokio::time::timeout(
        LLM_DRAFT_TIMEOUT,
        resolve_turn_target(
            state,
            "automation-drafter",
            &route.provider_id,
            &route.model_id,
            route.credential_kind,
            route.credential_id.as_deref(),
            &TurnExecutionOptions::default(),
            &cancel,
        ),
    )
    .await
    {
        Ok(Ok(target)) => target,
        _ => return Ok(fallback),
    };

    let system_prompt = build_llm_drafter_system_prompt(&catalog);
    let request = StreamRequest {
        provider_id: target.provider_id,
        model_id: target.model_id,
        credential_kind: target.credential_kind,
        base_url: target.base_url,
        api_key: target.api_key,
        extra_headers: target.extra_headers,
        system_prompt: Some(system_prompt),
        messages: vec![ChatMessage {
            role: MessageRole::User,
            parts: vec![ContentPart::Text {
                text: trimmed.to_string(),
            }],
        }],
        tools: Vec::new(),
        max_output_tokens: Some(target.max_output_tokens.map_or(512, |n| n.min(768))),
        temperature: Some(0.0),
        seed: None,
        reasoning_effort: None,
        capabilities: target.capabilities,
        reasoning_support: target.reasoning_support,
        openrouter: target.openrouter,
        service_tier: target.service_tier,
        ollama_num_ctx: target.ollama_num_ctx,
        openrouter_sort: target.openrouter_sort,
        stall: StallConfig::default(),
    };

    let streamer = ProviderModelStreamer::new(state.provider_client.clone(), target.adapter);
    let raw_reply = tokio::time::timeout(LLM_DRAFT_TIMEOUT, async {
        let mut stream = streamer.stream(request, cancel.clone()).await?;
        let mut collected = String::new();
        while let Some(chunk) = stream.next().await {
            match chunk? {
                StreamChunk::TextDelta(delta) => collected.push_str(&delta),
                StreamChunk::Hold | StreamChunk::ReasoningDelta(_) => {}
                _ => {}
            }
        }
        Ok::<String, seri_providers::ProviderError>(collected)
    })
    .await;

    match raw_reply {
        Ok(Ok(text)) if !text.trim().is_empty() => Ok(validate_and_materialize_llm_draft(
            &text,
            trimmed,
            active_project_id,
            &catalog,
            &fallback,
        )
        .unwrap_or(fallback)),
        _ => Ok(fallback),
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use seri_storage::models::{
        CreateConnectorAccountInput, UpsertConnectorBindingInput, GENERAL_PROJECT_ID,
    };
    use seri_storage::secrets::MemorySecretStore;
    use tempfile::tempdir;

    use super::*;

    fn test_state() -> (tempfile::TempDir, AppState) {
        let dir = tempdir().unwrap();
        let state = AppState::init_with_secrets(
            dir.path().to_path_buf(),
            Arc::new(MemorySecretStore::new()),
        )
        .unwrap();
        (dir, state)
    }

    #[test]
    fn capabilities_catalog_lists_all_builtin_connectors_and_paired_delivery_accounts() {
        let (_dir, state) = test_state();

        let tg = state
            .db
            .create_connector_account(CreateConnectorAccountInput {
                id: None,
                connector_id: "telegram".to_string(),
                label: "Personal Bot".to_string(),
                auth_kind: "bot_token".to_string(),
                secret_id: "tg-bot".to_string(),
                masked_hint: Some("1234...abcd".to_string()),
                external_identity_json: "{}".to_string(),
                config_json: "{}".to_string(),
                enabled: true,
                status: "connected".to_string(),
            })
            .unwrap();
        state
            .db
            .upsert_connector_binding(UpsertConnectorBindingInput {
                id: None,
                account_id: tg.id.clone(),
                project_id: GENERAL_PROJECT_ID.to_string(),
                kind: ConnectorBindingKind::Channel,
                enabled: true,
                external_scope_json: "{}".to_string(),
                routing_policy_json: serde_json::json!({ "ownerDmChatId": "99887766" }).to_string(),
            })
            .unwrap();

        let catalog = list_automation_capabilities_impl(&state, Some(GENERAL_PROJECT_ID)).unwrap();
        assert!(catalog.integrations.len() >= 15);
        // Connected Telegram sorts to the front and exposes its paired owner DM chat ID.
        let tg_cap = catalog
            .integrations
            .iter()
            .find(|c| c.connector_id == "telegram")
            .unwrap();
        assert!(tg_cap.supports_delivery);
        assert_eq!(tg_cap.accounts.len(), 1);
        assert_eq!(
            tg_cap.accounts[0].paired_owner_chat_id.as_deref(),
            Some("99887766")
        );
    }

    #[test]
    fn magic_drafter_parses_spanish_and_english_prompts_and_flags_missing_connections() {
        let (_dir, state) = test_state();

        let tg = state
            .db
            .create_connector_account(CreateConnectorAccountInput {
                id: None,
                connector_id: "telegram".to_string(),
                label: "My Telegram".to_string(),
                auth_kind: "bot_token".to_string(),
                secret_id: "tg-draft".to_string(),
                masked_hint: None,
                external_identity_json: "{}".to_string(),
                config_json: "{}".to_string(),
                enabled: true,
                status: "connected".to_string(),
            })
            .unwrap();

        // Spanish prompt: daily web search at 9 AM delivered to connected Telegram.
        let es_draft = draft_automation_from_prompt_impl(
            &state,
            "Cada mañana a las 9 busca noticias de IA y mándamelas por Telegram",
            None,
        )
        .unwrap();
        assert_eq!(es_draft.cadence_kind, ScheduleCadenceKind::Cron);
        assert_eq!(es_draft.cadence_value, "0 9 * * *");
        assert!(es_draft.allow_web_tools);
        assert!(es_draft.delivery_targets.iter().any(|t| matches!(
            t,
            AutomationDeliveryTarget::ConnectorChannel { account_id, connector_id, .. }
            if account_id == &tg.id && connector_id == "telegram"
        )));
        assert!(es_draft.missing_connections.is_empty());

        // English prompt referencing disconnected GitHub + Slack -> flags both as missing connections!
        let en_draft = draft_automation_from_prompt_impl(
            &state,
            "Every hour check open GitHub PRs and alert me on Slack if CI fails",
            Some(GENERAL_PROJECT_ID),
        )
        .unwrap();
        assert_eq!(en_draft.cadence_kind, ScheduleCadenceKind::Interval);
        assert_eq!(en_draft.cadence_value, "3600");
        assert!(en_draft.notify_only_on_actionable);
        assert!(en_draft
            .missing_connections
            .iter()
            .any(|m| m.connector_id == "github" && m.role == "read"));
        assert!(en_draft
            .missing_connections
            .iter()
            .any(|m| m.connector_id == "slack" && m.role == "delivery"));
        assert_eq!(es_draft.name, "Busca noticias de IA");
        assert_eq!(en_draft.name, "Check open GitHub PRs");
    }

    #[test]
    fn concise_title_strips_bilingual_schedule_clauses_and_delivery_tails() {
        assert_eq!(
            derive_concise_automation_title(
                "Cada lunes a las 9am revisá pagos fallidos en Stripe y mandame resumen por Telegram"
            ),
            "Revisá pagos fallidos en Stripe"
        );
        assert_eq!(
            derive_concise_automation_title(
                "Every weekday at 9:00 AM, check my GitHub PRs and send a summary to Telegram"
            ),
            "Check my GitHub PRs"
        );
        assert_eq!(
            derive_concise_automation_title(
                "Todos los días a las 8:30 hs, por favor revisar errores de producción en Sentry"
            ),
            "Revisar errores de producción en Sentry"
        );
        assert_eq!(
            derive_concise_automation_title(
                "De lunes a viernes a las 18:00 resumir tickets de Linear"
            ),
            "Resumir tickets de Linear"
        );
        assert_eq!(
            derive_concise_automation_title("Every 15 minutes monitor Vercel deployments"),
            "Monitor Vercel deployments"
        );
        assert_eq!(
            derive_concise_automation_title("Daily digest"),
            "Daily digest"
        );
    }

    #[test]
    fn llm_draft_validator_supports_multilingual_cjk_and_clamps_to_live_catalog() {
        let (_dir, state) = test_state();

        let stripe = state
            .db
            .create_connector_account(CreateConnectorAccountInput {
                id: None,
                connector_id: "stripe".to_string(),
                label: "Main Stripe".to_string(),
                auth_kind: "oauth".to_string(),
                secret_id: "stripe-tok".to_string(),
                masked_hint: None,
                external_identity_json: "{}".to_string(),
                config_json: "{}".to_string(),
                enabled: true,
                status: "connected".to_string(),
            })
            .unwrap();

        let catalog = list_automation_capabilities_impl(&state, Some(GENERAL_PROJECT_ID)).unwrap();
        let prompt = "每周一早上9点检查Stripe失败付款并发送到Telegram";
        let fallback = draft_automation_from_prompt_impl(&state, prompt, None).unwrap();

        let llm_json = r#"```json
{
  "name": "检查 Stripe 失败付款",
  "cadenceKind": "cron",
  "cadenceValue": "0 9 * * 1",
  "humanSchedule": "每周一上午 9:00",
  "wantsWorkspaceProject": false,
  "allowWebTools": false,
  "notifyOnlyOnActionable": true,
  "readConnectorIds": ["stripe", "hallucinated-app"],
  "deliveryConnectorIds": ["telegram", "stripe"],
  "mcpServerNames": ["unknown-mcp"]
}
```"#;

        let materialized =
            validate_and_materialize_llm_draft(llm_json, prompt, None, &catalog, &fallback)
                .unwrap();

        assert_eq!(materialized.name, "检查 Stripe 失败付款");
        assert_eq!(materialized.cadence_kind, ScheduleCadenceKind::Cron);
        assert_eq!(materialized.cadence_value, "0 9 * * 1");
        assert_eq!(materialized.human_schedule, "每周一上午 9:00");
        assert!(materialized.notify_only_on_actionable);
        // Connected Stripe -> read_only grant; hallucinated-app dropped; unknown-mcp dropped.
        assert_eq!(materialized.capability_grants.len(), 1);
        assert!(matches!(
            &materialized.capability_grants[0],
            AutomationCapabilityGrant::ConnectorAccount { account_id, connector_id, read_only: true }
            if account_id == &stripe.id && connector_id == "stripe"
        ));
        // Disconnected Telegram -> missing delivery connection; non-delivery Stripe dropped from delivery.
        assert_eq!(materialized.missing_connections.len(), 1);
        assert_eq!(materialized.missing_connections[0].connector_id, "telegram");
        assert_eq!(materialized.missing_connections[0].role, "delivery");

        // Invalid cron from LLM falls back cleanly to deterministic cadence without failing.
        let bad_cron_json = r#"{"name":"毎週火曜のレビュー","cadenceKind":"cron","cadenceValue":"not a cron","humanSchedule":"broken"}"#;
        let recovered =
            validate_and_materialize_llm_draft(bad_cron_json, prompt, None, &catalog, &fallback)
                .unwrap();
        assert_eq!(recovered.name, "毎週火曜のレビュー");
        assert_eq!(recovered.cadence_kind, fallback.cadence_kind);
        assert_eq!(recovered.cadence_value, fallback.cadence_value);
    }

    #[tokio::test]
    async fn async_drafter_falls_back_cleanly_when_no_model_is_configured() {
        let (_dir, state) = test_state();
        let draft = draft_automation_from_prompt_async(
            &state,
            "Every weekday at 9am check open GitHub PRs",
            None,
        )
        .await
        .unwrap();
        assert_eq!(draft.name, "Check open GitHub PRs");
        assert_eq!(draft.cadence_value, "0 9 * * 1-5");
    }

    #[tokio::test]
    async fn delivery_sink_suppresses_quiet_runs_and_skips_external_sends_in_preview() {
        let (_dir, state) = test_state();
        let schedule = ScheduleRecord {
            id: "sched-1".to_string(),
            project_id: GENERAL_PROJECT_ID.to_string(),
            name: "PR Watch".to_string(),
            prompt: "Check PRs".to_string(),
            trigger_kind: seri_storage::models::ScheduleTriggerKind::Cron,
            trigger_config_json: None,
            target_kind: seri_storage::models::ScheduleTargetKind::Prompt,
            reflex_id: None,
            target_session_id: None,
            reflex_params: std::collections::BTreeMap::new(),
            cadence_kind: ScheduleCadenceKind::Interval,
            cadence_value: "3600".to_string(),
            timezone: "local".to_string(),
            allow_web_tools: false,
            capability_grants: Vec::new(),
            delivery_targets: vec![
                AutomationDeliveryTarget::SeriInbox {
                    desktop_notification: true,
                },
                AutomationDeliveryTarget::ConnectorChannel {
                    account_id: "acct-tg".to_string(),
                    connector_id: "telegram".to_string(),
                    target_chat_id: Some("12345".to_string()),
                    target_label: Some("DM".to_string()),
                },
            ],
            notify_only_on_actionable: true,
            retention_days: 30,
            max_duration_seconds: 300,
            misfire_policy: seri_storage::models::ScheduleMisfirePolicy::CatchUpOnce,
            misfire_window_seconds: 43_200,
            model_provider: None,
            model_id: None,
            credential_kind: None,
            credential_id: None,
            reasoning_effort: None,
            enabled: true,
            phase: seri_storage::models::SchedulePhase::Idle,
            next_run_at_ms: None,
            last_run_at_ms: None,
            consecutive_failures: 0,
            backoff_until_ms: None,
            pause_reason: None,
            created_at_ms: 0,
            updated_at_ms: 0,
        };

        let (was_quiet, summary, receipts) = deliver_automation_result(
            &state,
            &schedule,
            "[NO_ALERT] All PR checks are green.",
            &[],
            false,
            CancellationToken::new(),
        )
        .await;
        assert!(was_quiet);
        assert_eq!(summary, "All PR checks are green.");
        assert!(!should_send_desktop_notification(&schedule, was_quiet));
        let tg_receipt = receipts
            .iter()
            .find(|r| r.connector_id.as_deref() == Some("telegram"))
            .unwrap();
        assert!(tg_receipt.skipped_quiet);
        assert!(!tg_receipt.delivered);

        // Preview mode with an actionable result must NOT hit external network.
        let (preview_quiet, preview_summary, preview_receipts) = deliver_automation_result(
            &state,
            &schedule,
            "PR #42 CI failed on Windows.",
            &[],
            true,
            CancellationToken::new(),
        )
        .await;
        assert!(!preview_quiet);
        assert_eq!(preview_summary, "PR #42 CI failed on Windows.");
        let preview_tg = preview_receipts
            .iter()
            .find(|r| r.connector_id.as_deref() == Some("telegram"))
            .unwrap();
        assert!(!preview_tg.delivered);
        assert!(preview_tg.target_label.contains("preview skipped"));
    }
}
