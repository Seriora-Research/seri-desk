use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

use qrcode::QrCode;
use serde::{Deserialize, Serialize};
use seri_storage::models::{NewPairedDeviceInput, PairedDeviceRole};
use sha2::{Digest, Sha256};
use specta_typescript::Number;
use uuid::Uuid;

use crate::error::RemoteError;

pub const PAIRING_TTL_MS: i64 = 5 * 60 * 1_000;
const APPROVED_POLL_GRACE_MS: i64 = 2 * 60 * 1_000;
const MAX_PENDING_PAIRINGS: usize = 8;
const CODE_ALPHABET: &[u8] = b"ABCDEFGHJKLMNPQRSTUVWXYZ23456789";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct RemotePairingChallenge {
    pub pair_url: String,
    pub confirmation_code: String,
    pub qr_svg: String,
    #[specta(type = Number)]
    pub expires_at_ms: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct PendingRemoteDevice {
    pub request_id: String,
    pub device_name: String,
    pub platform: String,
    pub confirmation_code: String,
    #[specta(type = Number)]
    pub requested_at_ms: i64,
    #[specta(type = Number)]
    pub expires_at_ms: i64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PairingPollOutcome {
    Pending,
    Approved {
        device_id: String,
        device_name: String,
        device_token: String,
        host_name: String,
    },
    Rejected,
    Expired,
}

#[derive(Clone)]
struct ActivePairingSlot {
    pair_token: String,
    challenge: RemotePairingChallenge,
}

#[derive(Clone)]
struct PendingSlot {
    pair_token: String,
    view: PendingRemoteDevice,
    outcome: PendingSlotState,
}

#[derive(Clone)]
enum PendingSlotState {
    Waiting,
    Approved {
        device_id: String,
        device_name: String,
        device_token: String,
        host_name: String,
        approved_at_ms: i64,
    },
    Rejected {
        rejected_at_ms: i64,
    },
}

#[derive(Default)]
pub struct RemotePairingManager {
    inner: Mutex<PairingState>,
}

#[derive(Default)]
struct PairingState {
    active: Option<ActivePairingSlot>,
    requests: HashMap<String, PendingSlot>,
}

impl RemotePairingManager {
    pub fn start_pairing(&self, base_url: &str) -> Result<RemotePairingChallenge, RemoteError> {
        let pair_token = generate_hex_secret(16)?;
        let confirmation_code = generate_confirmation_code()?;
        let trimmed_base = base_url.trim().trim_end_matches('/');
        let pair_url = format!("{trimmed_base}/?pair={pair_token}");
        let qr_svg = render_qr_svg(&pair_url)?;
        let expires_at_ms = now_ms().saturating_add(PAIRING_TTL_MS);

        let challenge = RemotePairingChallenge {
            pair_url,
            confirmation_code,
            qr_svg,
            expires_at_ms,
        };

        let mut guard = self
            .inner
            .lock()
            .map_err(|_| RemoteError::Protocol("pairing lock poisoned".to_string()))?;
        prune_expired(&mut guard);
        guard.active = Some(ActivePairingSlot {
            pair_token,
            challenge: challenge.clone(),
        });
        Ok(challenge)
    }

    pub fn active_challenge(&self) -> Option<RemotePairingChallenge> {
        let mut guard = self.inner.lock().ok()?;
        prune_expired(&mut guard);
        guard.active.as_ref().map(|slot| slot.challenge.clone())
    }

    pub fn cancel_pairing(&self) {
        if let Ok(mut guard) = self.inner.lock() {
            guard.active = None;
            guard
                .requests
                .retain(|_, slot| !matches!(slot.outcome, PendingSlotState::Waiting));
        }
    }

    pub fn submit_request(
        &self,
        pair_token: &str,
        device_name: &str,
        platform: &str,
    ) -> Result<PendingRemoteDevice, RemoteError> {
        let mut guard = self
            .inner
            .lock()
            .map_err(|_| RemoteError::Protocol("pairing lock poisoned".to_string()))?;
        prune_expired(&mut guard);

        let Some(active) = guard.active.clone() else {
            return Err(RemoteError::Unauthorized(
                "Pairing code has expired. Scan a fresh QR code from your computer.".to_string(),
            ));
        };
        if !constant_time_eq(active.pair_token.as_bytes(), pair_token.trim().as_bytes()) {
            return Err(RemoteError::Unauthorized(
                "Invalid pairing code. Scan the QR code again.".to_string(),
            ));
        }

        let waiting_count = guard
            .requests
            .values()
            .filter(|slot| matches!(slot.outcome, PendingSlotState::Waiting))
            .count();
        if waiting_count >= MAX_PENDING_PAIRINGS {
            return Err(RemoteError::Forbidden(
                "Too many pending pairing requests. Approve or dismiss one on your computer first."
                    .to_string(),
            ));
        }

        let now = now_ms();
        let request_id = Uuid::new_v4().to_string();
        let clean_name = sanitize_name(device_name, "Mobile device");
        let clean_platform = sanitize_name(platform, "mobile");

        let view = PendingRemoteDevice {
            request_id: request_id.clone(),
            device_name: clean_name,
            platform: clean_platform,
            confirmation_code: active.challenge.confirmation_code,
            requested_at_ms: now,
            expires_at_ms: active.challenge.expires_at_ms,
        };

        guard.requests.insert(
            request_id,
            PendingSlot {
                pair_token: active.pair_token,
                view: view.clone(),
                outcome: PendingSlotState::Waiting,
            },
        );
        Ok(view)
    }

    pub fn list_pending(&self) -> Vec<PendingRemoteDevice> {
        let Ok(mut guard) = self.inner.lock() else {
            return Vec::new();
        };
        prune_expired(&mut guard);
        let mut items: Vec<PendingRemoteDevice> = guard
            .requests
            .values()
            .filter(|slot| matches!(slot.outcome, PendingSlotState::Waiting))
            .map(|slot| slot.view.clone())
            .collect();
        items.sort_by_key(|item| item.requested_at_ms);
        items
    }

    pub fn approve_request(
        &self,
        request_id: &str,
        override_name: Option<&str>,
        host_name: &str,
    ) -> Result<NewPairedDeviceInput, RemoteError> {
        let mut guard = self
            .inner
            .lock()
            .map_err(|_| RemoteError::Protocol("pairing lock poisoned".to_string()))?;
        prune_expired(&mut guard);

        let slot = guard.requests.get_mut(request_id.trim()).ok_or_else(|| {
            RemoteError::NotFound("Pairing request expired or not found.".to_string())
        })?;

        if !matches!(slot.outcome, PendingSlotState::Waiting) {
            return Err(RemoteError::Protocol(
                "Pairing request has already been handled.".to_string(),
            ));
        }

        let device_token = generate_device_token()?;
        let token_hash = hash_device_token(&device_token);
        let device_id = Uuid::new_v4().to_string();
        let final_name = override_name
            .map(|raw| sanitize_name(raw, &slot.view.device_name))
            .unwrap_or_else(|| slot.view.device_name.clone());
        let platform = slot.view.platform.clone();

        slot.view.device_name = final_name.clone();
        slot.outcome = PendingSlotState::Approved {
            device_id: device_id.clone(),
            device_name: final_name.clone(),
            device_token,
            host_name: host_name.to_string(),
            approved_at_ms: now_ms(),
        };

        // Consume active QR challenge after approval so each QR code pairs one device cleanly.
        guard.active = None;

        Ok(NewPairedDeviceInput {
            id: Some(device_id),
            name: final_name,
            platform,
            role: PairedDeviceRole::Companion,
            token_hash,
        })
    }

    pub fn reject_request(&self, request_id: &str) -> bool {
        let Ok(mut guard) = self.inner.lock() else {
            return false;
        };
        prune_expired(&mut guard);
        let Some(slot) = guard.requests.get_mut(request_id.trim()) else {
            return false;
        };
        if !matches!(slot.outcome, PendingSlotState::Waiting) {
            return false;
        }
        slot.outcome = PendingSlotState::Rejected {
            rejected_at_ms: now_ms(),
        };
        true
    }

    pub fn poll_request(&self, request_id: &str, pair_token: &str) -> PairingPollOutcome {
        let Ok(mut guard) = self.inner.lock() else {
            return PairingPollOutcome::Expired;
        };
        prune_expired(&mut guard);

        let key = request_id.trim();
        let Some(slot) = guard.requests.get(key) else {
            return PairingPollOutcome::Expired;
        };
        if !constant_time_eq(slot.pair_token.as_bytes(), pair_token.trim().as_bytes()) {
            return PairingPollOutcome::Expired;
        }

        match &slot.outcome {
            PendingSlotState::Waiting => PairingPollOutcome::Pending,
            PendingSlotState::Approved { .. } => {
                if let Some(removed) = guard.requests.remove(key) {
                    if let PendingSlotState::Approved {
                        device_id,
                        device_name,
                        device_token,
                        host_name,
                        ..
                    } = removed.outcome
                    {
                        return PairingPollOutcome::Approved {
                            device_id,
                            device_name,
                            device_token,
                            host_name,
                        };
                    }
                }
                PairingPollOutcome::Expired
            }
            PendingSlotState::Rejected { .. } => {
                guard.requests.remove(key);
                PairingPollOutcome::Rejected
            }
        }
    }
}

fn prune_expired(state: &mut PairingState) {
    let now = now_ms();
    if let Some(active) = state.active.as_ref() {
        if active.challenge.expires_at_ms <= now {
            state.active = None;
        }
    }
    state.requests.retain(|_, slot| match slot.outcome {
        PendingSlotState::Waiting => slot.view.expires_at_ms > now,
        PendingSlotState::Approved { approved_at_ms, .. } => {
            approved_at_ms.saturating_add(APPROVED_POLL_GRACE_MS) > now
        }
        PendingSlotState::Rejected { rejected_at_ms } => {
            rejected_at_ms.saturating_add(APPROVED_POLL_GRACE_MS) > now
        }
    });
}

fn sanitize_name(raw: &str, fallback: &str) -> String {
    let cleaned: String = raw
        .trim()
        .chars()
        .filter(|ch| !ch.is_control())
        .take(64)
        .collect();
    if cleaned.is_empty() {
        fallback.to_string()
    } else {
        cleaned
    }
}

pub fn generate_device_token() -> Result<String, RemoteError> {
    let hex = generate_hex_secret(32)?;
    Ok(format!("seri_dev_{hex}"))
}

pub fn hash_device_token(token: &str) -> String {
    let digest = Sha256::digest(token.trim().as_bytes());
    let mut out = String::with_capacity(64);
    for b in digest {
        use std::fmt::Write;
        let _ = write!(&mut out, "{b:02x}");
    }
    out
}

pub fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0u8;
    for (x, y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

fn generate_hex_secret(num_bytes: usize) -> Result<String, RemoteError> {
    let mut buf = vec![0u8; num_bytes];
    getrandom::fill(&mut buf)
        .map_err(|err| RemoteError::Protocol(format!("CSPRNG failed: {err}")))?;
    let mut out = String::with_capacity(num_bytes * 2);
    for b in buf {
        use std::fmt::Write;
        let _ = write!(&mut out, "{b:02x}");
    }
    Ok(out)
}

fn generate_confirmation_code() -> Result<String, RemoteError> {
    let mut buf = [0u8; 6];
    getrandom::fill(&mut buf)
        .map_err(|err| RemoteError::Protocol(format!("CSPRNG failed: {err}")))?;
    let mut chars = String::with_capacity(7);
    for (idx, byte) in buf.iter().enumerate() {
        if idx == 3 {
            chars.push('-');
        }
        let ch = CODE_ALPHABET[(*byte as usize) % CODE_ALPHABET.len()] as char;
        chars.push(ch);
    }
    Ok(chars)
}

pub fn render_qr_svg(content: &str) -> Result<String, RemoteError> {
    let code = QrCode::new(content.as_bytes())
        .map_err(|err| RemoteError::Protocol(format!("QR generation failed: {err}")))?;
    let width = code.width();
    let quiet = 2usize;
    let total = width + quiet * 2;
    let mut path = String::new();

    for y in 0..width {
        for x in 0..width {
            if code[(x, y)] == qrcode::Color::Dark {
                use std::fmt::Write;
                let _ = write!(&mut path, "M{} {}h1v1h-1z", x + quiet, y + quiet);
            }
        }
    }

    Ok(format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 {total} {total}\" shape-rendering=\"crispEdges\" role=\"img\" aria-label=\"Pairing QR code\"><path fill=\"currentColor\" d=\"{path}\"/></svg>"
    ))
}

pub(crate) fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pairing_lifecycle_consumes_token_once_and_rejects_wrong_pair_token() {
        let mgr = RemotePairingManager::default();
        let challenge = mgr.start_pairing("http://192.168.1.20:47892").unwrap();
        assert!(challenge.qr_svg.contains("<svg"));
        assert_eq!(challenge.confirmation_code.len(), 7);
        let pair_token = challenge
            .pair_url
            .split("?pair=")
            .nth(1)
            .unwrap()
            .to_string();

        assert!(mgr.submit_request("wrong-token", "iPhone", "iOS").is_err());

        let pending = mgr
            .submit_request(&pair_token, "Lionel iPhone", "iOS")
            .unwrap();
        assert_eq!(pending.confirmation_code, challenge.confirmation_code);
        assert_eq!(mgr.list_pending().len(), 1);
        assert_eq!(
            mgr.poll_request(&pending.request_id, &pair_token),
            PairingPollOutcome::Pending
        );

        let db_input = mgr
            .approve_request(&pending.request_id, None, "Workstation")
            .unwrap();
        assert_eq!(db_input.name, "Lionel iPhone");
        assert!(mgr.active_challenge().is_none());

        // Wrong pair_token cannot steal approved device token.
        assert_eq!(
            mgr.poll_request(&pending.request_id, "wrong-token"),
            PairingPollOutcome::Expired
        );

        // Correct pair_token retrieves the device token exactly once.
        match mgr.poll_request(&pending.request_id, &pair_token) {
            PairingPollOutcome::Approved {
                device_token,
                host_name,
                ..
            } => {
                assert!(device_token.starts_with("seri_dev_"));
                assert_eq!(hash_device_token(&device_token), db_input.token_hash);
                assert_eq!(host_name, "Workstation");
            }
            other => panic!("expected Approved, got {other:?}"),
        }

        // Second poll sees Expired (one-time delivery).
        assert_eq!(
            mgr.poll_request(&pending.request_id, &pair_token),
            PairingPollOutcome::Expired
        );
    }
}
