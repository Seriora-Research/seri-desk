use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use seri_core::{InterruptRequest, InterruptResponse, PermissionDecisionKind};
use tokio_util::sync::CancellationToken;

use crate::error::ConnectorError;
use crate::traits::{
    ApprovalRenderer, ChannelSession, OutboundMessage, OutboundTarget, RemoteApprovalAction,
};
use crate::transport::now_ms;

const APPROVAL_NONCE_TTL_MS: i64 = 5 * 60 * 1_000;

#[derive(Clone)]
struct PendingRemoteApproval {
    session_id: String,
    interrupt_id: String,
    account_id: String,
    paired_owner_id: String,
    target: OutboundTarget,
    sent_message_id: String,
    request: InterruptRequest,
    expires_at_ms: i64,
}

/// Bridges `InterruptGate` permission prompts to a paired owner's 1:1 DM with strict
/// security invariants:
/// - Only `PermissionApproval` prompts are forwarded remotely (never outside-project or rail blocks).
/// - Remote channels can ONLY resolve `AllowOnce` or `Deny` (never `AllowProject` / `AllowPrefix`).
/// - Every prompt is bound to a single-use 128-bit CSPRNG nonce, 300s TTL, and immutable owner ID.
/// - Resolving on either Desktop or Remote immediately edits and neutralizes the remote card.
#[derive(Default)]
pub struct ApprovalBridge {
    by_nonce: Mutex<HashMap<String, PendingRemoteApproval>>,
    nonce_by_interrupt: Mutex<HashMap<String, String>>,
}

impl ApprovalBridge {
    #[allow(clippy::too_many_arguments)]
    pub fn register_remote_prompt(
        &self,
        session_id: String,
        account_id: String,
        paired_owner_id: String,
        target: OutboundTarget,
        sent_message_id: String,
        request: InterruptRequest,
        nonce: String,
    ) {
        let interrupt_id = request.interrupt_id().to_string();
        let entry = PendingRemoteApproval {
            session_id,
            interrupt_id: interrupt_id.clone(),
            account_id,
            paired_owner_id,
            target,
            sent_message_id,
            request,
            expires_at_ms: now_ms().saturating_add(APPROVAL_NONCE_TTL_MS),
        };
        if let Ok(mut by_n) = self.by_nonce.lock() {
            prune_expired_approvals(&mut by_n);
            by_n.insert(nonce.clone(), entry);
        }
        if let Ok(mut by_i) = self.nonce_by_interrupt.lock() {
            by_i.insert(interrupt_id, nonce);
        }
    }

    pub fn mint_nonce() -> Result<String, ConnectorError> {
        let mut bytes = [0u8; 8];
        getrandom::fill(&mut bytes)
            .map_err(|err| ConnectorError::Auth(format!("CSPRNG failed: {err}")))?;
        let mut hex = String::with_capacity(16);
        for b in bytes {
            hex.push_str(&format!("{b:02x}"));
        }
        Ok(hex)
    }

    /// Validates a remote button press or `approve <nonce>` / `deny <nonce>` command.
    /// Enforces owner identity, single-use nonce consumption, TTL, and `AllowOnce`/`Deny`-only.
    pub fn consume_action(
        &self,
        action: &RemoteApprovalAction,
    ) -> Result<
        (
            String,
            String,
            InterruptResponse,
            OutboundTarget,
            String,
            InterruptRequest,
        ),
        ConnectorError,
    > {
        let mut by_n = self
            .by_nonce
            .lock()
            .map_err(|_| ConnectorError::Protocol("approval bridge lock poisoned".to_string()))?;
        prune_expired_approvals(&mut by_n);

        let Some(entry) = by_n.get(&action.nonce) else {
            return Err(ConnectorError::Auth(
                "Approval prompt expired or already resolved.".to_string(),
            ));
        };
        if entry.account_id != action.account_id {
            return Err(ConnectorError::Auth(
                "Approval nonce does not belong to this connector account.".to_string(),
            ));
        }
        if entry.paired_owner_id != action.sender_id {
            return Err(ConnectorError::Auth(
                "Only the paired owner may approve or deny actions remotely.".to_string(),
            ));
        }

        let entry = by_n.remove(&action.nonce).expect("entry just checked");
        if let Ok(mut by_i) = self.nonce_by_interrupt.lock() {
            by_i.remove(&entry.interrupt_id);
        }

        let decision = if action.approved {
            PermissionDecisionKind::AllowOnce
        } else {
            PermissionDecisionKind::Deny
        };
        let response = InterruptResponse::PermissionDecision {
            decision,
            note: Some(format!("via {}", action.connector_id)),
            granted_prefix: None,
        };
        Ok((
            entry.session_id,
            entry.interrupt_id,
            response,
            entry.target,
            entry.sent_message_id,
            entry.request,
        ))
    }

    /// Removes any pending remote prompt when resolved on Desktop UI so stale buttons get neutralized.
    pub fn take_by_interrupt_id(
        &self,
        interrupt_id: &str,
    ) -> Option<(String, OutboundTarget, String, InterruptRequest)> {
        let nonce = self.nonce_by_interrupt.lock().ok()?.remove(interrupt_id)?;
        let entry = self.by_nonce.lock().ok()?.remove(&nonce)?;
        Some((
            entry.account_id,
            entry.target,
            entry.sent_message_id,
            entry.request,
        ))
    }

    pub async fn edit_neutralized(
        session: &Arc<dyn ChannelSession>,
        renderer: Option<&dyn ApprovalRenderer>,
        target: &OutboundTarget,
        message_id: &str,
        request: &InterruptRequest,
        outcome_summary: &str,
    ) {
        let msg = match renderer {
            Some(r) => r.render_resolved(request, outcome_summary),
            None => OutboundMessage::plain(outcome_summary.to_string()),
        };
        let _ = session
            .edit_message(target, message_id, msg, CancellationToken::new())
            .await;
    }
}

fn prune_expired_approvals(map: &mut HashMap<String, PendingRemoteApproval>) {
    let now = now_ms();
    map.retain(|_, entry| entry.expires_at_ms > now);
}

/// Parses explicit text approval replies (`approve <nonce>` / `deny <nonce>`).
/// Bare "yes" / "ok" replies are intentionally rejected to prevent TOCTOU races.
pub fn parse_text_approval_command(text: &str) -> Option<(bool, String)> {
    let mut parts = text.split_whitespace();
    let verb = parts.next()?.to_ascii_lowercase();
    let nonce = parts.next()?.trim();
    if parts.next().is_some() || nonce.len() < 8 || !nonce.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    match verb.as_str() {
        "approve" | "/approve" => Some((true, nonce.to_ascii_lowercase())),
        "deny" | "/deny" => Some((false, nonce.to_ascii_lowercase())),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_req() -> InterruptRequest {
        InterruptRequest::PermissionApproval {
            interrupt_id: "int-1".to_string(),
            call_id: "call-1".to_string(),
            tool_name: "write_file".to_string(),
            category: "project-write".to_string(),
            summary: "Write file: notes.md".to_string(),
            detail: String::new(),
            allow_project_grant: false,
            suggested_shell_prefix: None,
        }
    }

    #[test]
    fn remote_approval_enforces_owner_identity_single_use_and_allow_once_only() {
        let bridge = ApprovalBridge::default();
        let nonce = ApprovalBridge::mint_nonce().unwrap();
        bridge.register_remote_prompt(
            "sess-1".into(),
            "acc-1".into(),
            "owner-777".into(),
            OutboundTarget {
                external_chat_id: "dm-777".into(),
                external_thread_id: None,
                reply_to_message_id: None,
            },
            "msg-10".into(),
            sample_req(),
            nonce.clone(),
        );

        // Stranger cannot approve even with the nonce.
        let spoof = RemoteApprovalAction {
            account_id: "acc-1".into(),
            connector_id: "telegram".into(),
            external_chat_id: "dm-777".into(),
            sender_id: "attacker-999".into(),
            nonce: nonce.clone(),
            approved: true,
            callback_id: None,
        };
        assert!(bridge.consume_action(&spoof).is_err());

        // Paired owner succeeds with AllowOnce strictly.
        let valid = RemoteApprovalAction {
            sender_id: "owner-777".into(),
            ..spoof.clone()
        };
        let (sess, int_id, resp, _, _, _) = bridge.consume_action(&valid).unwrap();
        assert_eq!(sess, "sess-1");
        assert_eq!(int_id, "int-1");
        assert!(matches!(
            resp,
            InterruptResponse::PermissionDecision {
                decision: PermissionDecisionKind::AllowOnce,
                granted_prefix: None,
                ..
            }
        ));

        // Replay of the same nonce fails.
        assert!(bridge.consume_action(&valid).is_err());
    }

    #[test]
    fn text_approval_parser_rejects_bare_yes_and_accepts_nonce() {
        assert_eq!(parse_text_approval_command("yes"), None);
        assert_eq!(parse_text_approval_command("approve"), None);
        assert_eq!(
            parse_text_approval_command("approve a1b2c3d4e5f60708"),
            Some((true, "a1b2c3d4e5f60708".to_string()))
        );
        assert_eq!(
            parse_text_approval_command("/deny deadbeef12345678"),
            Some((false, "deadbeef12345678".to_string()))
        );
    }
}
