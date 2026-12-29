use std::collections::HashMap;
use std::sync::Mutex;

use serde::{Deserialize, Serialize};
use specta_typescript::Number;

use crate::error::ConnectorError;
use crate::transport::now_ms;

const PAIRING_TTL_MS: i64 = 5 * 60 * 1_000;
const PAIRING_ALPHABET: &[u8] = b"ABCDEFGHJKLMNPQRSTUVWXYZ23456789";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct PairingChallengeView {
    pub account_id: String,
    pub connector_id: String,
    pub code: String,
    pub deep_link_url: Option<String>,
    #[specta(type = Number)]
    pub expires_at_ms: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct PendingPairingCandidate {
    pub account_id: String,
    pub connector_id: String,
    pub external_chat_id: String,
    pub sender_id: String,
    pub sender_display_name: Option<String>,
    #[specta(type = Number)]
    pub received_at_ms: i64,
}

#[derive(Debug, Clone)]
struct ActivePairingSlot {
    challenge: PairingChallengeView,
    candidate: Option<PendingPairingCandidate>,
}

/// Manages short-lived cryptographic pairing challenges for bidirectional chat bridges.
/// Pairing always requires explicit confirmation in the local Seri Desktop UI, binding the
/// immutable platform `sender_id` (never a mutable `@username`).
#[derive(Default)]
pub struct PairingRegistry {
    slots: Mutex<HashMap<String, ActivePairingSlot>>,
}

impl PairingRegistry {
    pub fn start_pairing(
        &self,
        account_id: String,
        connector_id: String,
        deep_link_builder: impl FnOnce(&str) -> Option<String>,
    ) -> Result<PairingChallengeView, ConnectorError> {
        let code = generate_pairing_code()?;
        let deep_link_url = deep_link_builder(&code);
        let expires_at_ms = now_ms().saturating_add(PAIRING_TTL_MS);
        let challenge = PairingChallengeView {
            account_id: account_id.clone(),
            connector_id,
            code,
            deep_link_url,
            expires_at_ms,
        };
        let mut guard = self
            .slots
            .lock()
            .map_err(|_| ConnectorError::Protocol("pairing registry lock poisoned".to_string()))?;
        prune_expired(&mut guard);
        guard.insert(
            account_id,
            ActivePairingSlot {
                challenge: challenge.clone(),
                candidate: None,
            },
        );
        Ok(challenge)
    }

    pub fn has_active_pairing(&self, account_id: &str) -> bool {
        let Ok(mut guard) = self.slots.lock() else {
            return false;
        };
        prune_expired(&mut guard);
        guard.contains_key(account_id)
    }

    /// Checks whether an inbound message contains a valid active pairing code for `account_id`.
    /// If valid, records the sender as a pending candidate awaiting local Desktop confirmation.
    pub fn try_match_inbound(
        &self,
        account_id: &str,
        connector_id: &str,
        external_chat_id: &str,
        sender_id: &str,
        sender_display_name: Option<String>,
        text: &str,
    ) -> Option<PendingPairingCandidate> {
        let code_in_msg = parse_pairing_code_from_message(text)?;
        let mut guard = self.slots.lock().ok()?;
        prune_expired(&mut guard);
        let slot = guard.get_mut(account_id)?;
        if !slot.challenge.code.eq_ignore_ascii_case(&code_in_msg) {
            return None;
        }
        let candidate = PendingPairingCandidate {
            account_id: account_id.to_string(),
            connector_id: connector_id.to_string(),
            external_chat_id: external_chat_id.to_string(),
            sender_id: sender_id.to_string(),
            sender_display_name,
            received_at_ms: now_ms(),
        };
        slot.candidate = Some(candidate.clone());
        Some(candidate)
    }

    pub fn list_pending_candidates(&self) -> Vec<PendingPairingCandidate> {
        let Ok(mut guard) = self.slots.lock() else {
            return Vec::new();
        };
        prune_expired(&mut guard);
        guard
            .values()
            .filter_map(|slot| slot.candidate.clone())
            .collect()
    }

    pub fn take_candidate(
        &self,
        account_id: &str,
        expected_sender_id: &str,
    ) -> Option<PendingPairingCandidate> {
        let mut guard = self.slots.lock().ok()?;
        prune_expired(&mut guard);
        let matches = guard
            .get(account_id)
            .and_then(|s| s.candidate.as_ref())
            .is_some_and(|cand| cand.sender_id == expected_sender_id);
        if !matches {
            return None;
        }
        guard.remove(account_id).and_then(|s| s.candidate)
    }

    pub fn cancel_pairing(&self, account_id: &str) {
        if let Ok(mut guard) = self.slots.lock() {
            guard.remove(account_id);
        }
    }
}

fn prune_expired(map: &mut HashMap<String, ActivePairingSlot>) {
    let now = now_ms();
    map.retain(|_, slot| slot.challenge.expires_at_ms > now);
}

fn generate_pairing_code() -> Result<String, ConnectorError> {
    let mut raw = [0u8; 6];
    getrandom::fill(&mut raw)
        .map_err(|err| ConnectorError::Auth(format!("CSPRNG failed: {err}")))?;
    let code: String = raw
        .iter()
        .map(|b| PAIRING_ALPHABET[usize::from(*b) % PAIRING_ALPHABET.len()] as char)
        .collect();
    Ok(code)
}

/// Extracts pairing code from `/start seri_<CODE>`, `/pair <CODE>`, or bare `<CODE>` DM.
pub fn parse_pairing_code_from_message(text: &str) -> Option<String> {
    let trimmed = text.trim();
    if let Some(rest) = trimmed
        .strip_prefix("/start")
        .or_else(|| trimmed.strip_prefix("/START"))
    {
        let arg = rest.trim();
        let code = arg
            .strip_prefix("seri_")
            .or_else(|| arg.strip_prefix("SERI_"))
            .unwrap_or(arg)
            .trim();
        return is_valid_code(code).then(|| code.to_ascii_uppercase());
    }
    if let Some(rest) = trimmed
        .strip_prefix("/pair")
        .or_else(|| trimmed.strip_prefix("/PAIR"))
    {
        let code = rest.trim();
        return is_valid_code(code).then(|| code.to_ascii_uppercase());
    }
    None
}

fn is_valid_code(s: &str) -> bool {
    s.len() == 6 && s.bytes().all(|b| b.is_ascii_alphanumeric())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pairing_parses_deep_link_and_requires_local_confirmation() {
        let reg = PairingRegistry::default();
        let challenge = reg
            .start_pairing("acc-1".into(), "telegram".into(), |code| {
                Some(format!("https://t.me/my_seri_bot?start=seri_{code}"))
            })
            .unwrap();
        assert_eq!(challenge.code.len(), 6);
        assert!(challenge
            .deep_link_url
            .as_deref()
            .unwrap()
            .contains(&challenge.code));

        // Wrong code does not match.
        assert!(reg
            .try_match_inbound(
                "acc-1",
                "telegram",
                "chat-9",
                "1948271",
                Some("Lionel".into()),
                "/start seri_ZZZZZZ"
            )
            .is_none());

        // Matching deep-link records candidate awaiting local Desktop confirmation.
        let cand = reg
            .try_match_inbound(
                "acc-1",
                "telegram",
                "chat-9",
                "1948271",
                Some("Lionel".into()),
                &format!("/start seri_{}", challenge.code),
            )
            .unwrap();
        assert_eq!(cand.sender_id, "1948271");
        assert_eq!(reg.list_pending_candidates().len(), 1);

        // Confirming consumes the challenge atomically.
        let confirmed = reg.take_candidate("acc-1", "1948271").unwrap();
        assert_eq!(confirmed.external_chat_id, "chat-9");
        assert!(reg.list_pending_candidates().is_empty());
    }
}
