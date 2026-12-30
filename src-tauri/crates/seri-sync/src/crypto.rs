use chacha20poly1305::aead::{Aead, KeyInit, Payload};
use chacha20poly1305::{XChaCha20Poly1305, XNonce};
use hkdf::Hkdf;
use sha2::Sha256;

use crate::error::SyncError;

const NONCE_LEN: usize = 24;
const MAGIC_V1: &[u8; 4] = b"SRY1";
const RECOVERY_ALPHABET: &[u8] = b"0123456789ABCDEFGHJKMNPQRSTVWXYZ"; // Crockford Base32

#[derive(Clone)]
pub struct VaultKey {
    master: [u8; 32],
}

impl std::fmt::Debug for VaultKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("VaultKey([redacted])")
    }
}

impl VaultKey {
    pub fn generate() -> Result<Self, SyncError> {
        let mut master = [0u8; 32];
        getrandom::fill(&mut master)
            .map_err(|err| SyncError::Crypto(format!("CSPRNG failure: {err}")))?;
        Ok(Self { master })
    }

    pub fn from_bytes(bytes: [u8; 32]) -> Self {
        Self { master: bytes }
    }

    pub fn to_recovery_code(&self) -> String {
        let encoded = encode_crockford_base32(&self.master);
        let mut groups = Vec::new();
        for chunk in encoded.as_bytes().chunks(4) {
            groups.push(std::str::from_utf8(chunk).unwrap_or_default());
        }
        format!("SERI-{}", groups.join("-"))
    }

    pub fn from_recovery_code(raw: &str) -> Result<Self, SyncError> {
        let stripped = raw
            .trim()
            .to_ascii_uppercase()
            .strip_prefix("SERI-")
            .unwrap_or(raw.trim())
            .chars()
            .filter(|c| !matches!(c, '-' | ' ' | '\t' | '\r' | '\n'))
            .collect::<String>();
        let bytes = decode_crockford_base32(&stripped)?;
        if bytes.len() != 32 {
            return Err(SyncError::InvalidInput(
                "Invalid recovery key length. Check that you copied the full key.".to_string(),
            ));
        }
        let mut master = [0u8; 32];
        master.copy_from_slice(&bytes);
        Ok(Self { master })
    }

    fn derive_subkey(&self, info: &[u8]) -> Result<[u8; 32], SyncError> {
        let hk = Hkdf::<Sha256>::new(Some(b"seri-sync-v1"), &self.master);
        let mut okm = [0u8; 32];
        hk.expand(info, &mut okm)
            .map_err(|_| SyncError::Crypto("HKDF expand failed".to_string()))?;
        Ok(okm)
    }

    pub fn encrypt_segment(
        &self,
        aad: &[u8],
        plaintext: &[u8],
    ) -> Result<(Vec<u8>, String), SyncError> {
        let compressed = zstd::encode_all(plaintext, 3)
            .map_err(|err| SyncError::Crypto(format!("zstd compress failed: {err}")))?;
        let key = self.derive_subkey(b"seri/segment/v1")?;
        let ciphertext = encrypt_xchacha(&key, aad, &compressed)?;
        let hash = blake3::hash(&ciphertext).to_hex().to_string();
        Ok((ciphertext, hash))
    }

    pub fn decrypt_segment(&self, aad: &[u8], ciphertext: &[u8]) -> Result<Vec<u8>, SyncError> {
        let key = self.derive_subkey(b"seri/segment/v1")?;
        let compressed = decrypt_xchacha(&key, aad, ciphertext)?;
        zstd::decode_all(compressed.as_slice())
            .map_err(|err| SyncError::Crypto(format!("zstd decompress failed: {err}")))
    }

    pub fn encrypt_blob(&self, sha256: &str, plaintext: &[u8]) -> Result<Vec<u8>, SyncError> {
        let key = self.derive_subkey(b"seri/blob/v1")?;
        let aad = format!("blob:{sha256}");
        encrypt_xchacha(&key, aad.as_bytes(), plaintext)
    }

    pub fn decrypt_blob(&self, sha256: &str, ciphertext: &[u8]) -> Result<Vec<u8>, SyncError> {
        let key = self.derive_subkey(b"seri/blob/v1")?;
        let aad = format!("blob:{sha256}");
        decrypt_xchacha(&key, aad.as_bytes(), ciphertext)
    }
}

fn encrypt_xchacha(key: &[u8; 32], aad: &[u8], plaintext: &[u8]) -> Result<Vec<u8>, SyncError> {
    let cipher = XChaCha20Poly1305::new(key.into());
    let mut nonce_bytes = [0u8; NONCE_LEN];
    getrandom::fill(&mut nonce_bytes)
        .map_err(|err| SyncError::Crypto(format!("CSPRNG nonce failed: {err}")))?;
    let nonce = XNonce::from_slice(&nonce_bytes);
    let body = cipher
        .encrypt(
            nonce,
            Payload {
                msg: plaintext,
                aad,
            },
        )
        .map_err(|_| SyncError::Crypto("AEAD encryption failed".to_string()))?;
    let mut out = Vec::with_capacity(MAGIC_V1.len() + NONCE_LEN + body.len());
    out.extend_from_slice(MAGIC_V1);
    out.extend_from_slice(&nonce_bytes);
    out.extend_from_slice(&body);
    Ok(out)
}

fn decrypt_xchacha(key: &[u8; 32], aad: &[u8], ciphertext: &[u8]) -> Result<Vec<u8>, SyncError> {
    if ciphertext.len() <= MAGIC_V1.len() + NONCE_LEN {
        return Err(SyncError::Crypto("ciphertext too short".to_string()));
    }
    if &ciphertext[..MAGIC_V1.len()] != MAGIC_V1 {
        return Err(SyncError::Crypto("unknown ciphertext format".to_string()));
    }
    let nonce = XNonce::from_slice(&ciphertext[MAGIC_V1.len()..MAGIC_V1.len() + NONCE_LEN]);
    let body = &ciphertext[MAGIC_V1.len() + NONCE_LEN..];
    let cipher = XChaCha20Poly1305::new(key.into());
    cipher
        .decrypt(nonce, Payload { msg: body, aad })
        .map_err(|_| {
            SyncError::Crypto("Decryption failed: wrong recovery key or tampered data.".to_string())
        })
}

fn encode_crockford_base32(bytes: &[u8]) -> String {
    let mut out = String::new();
    let mut buffer: u32 = 0;
    let mut bits: u8 = 0;
    for &byte in bytes {
        buffer = (buffer << 8) | u32::from(byte);
        bits += 8;
        while bits >= 5 {
            bits -= 5;
            let idx = ((buffer >> bits) & 0x1f) as usize;
            out.push(RECOVERY_ALPHABET[idx] as char);
        }
    }
    if bits > 0 {
        let idx = ((buffer << (5 - bits)) & 0x1f) as usize;
        out.push(RECOVERY_ALPHABET[idx] as char);
    }
    out
}

fn decode_crockford_base32(input: &str) -> Result<Vec<u8>, SyncError> {
    let mut out = Vec::with_capacity((input.len() * 5) / 8);
    let mut buffer: u32 = 0;
    let mut bits: u8 = 0;
    for ch in input.chars() {
        let val: u32 = match ch {
            '0' | 'O' | 'o' => 0,
            '1' | 'I' | 'i' | 'L' | 'l' => 1,
            '2'..='9' => (ch as u32) - ('0' as u32),
            'A'..='H' => (ch as u32) - ('A' as u32) + 10,
            'J'..='K' => (ch as u32) - ('J' as u32) + 18,
            'M'..='N' => (ch as u32) - ('M' as u32) + 20,
            'P'..='T' => (ch as u32) - ('P' as u32) + 22,
            'V'..='Z' => (ch as u32) - ('V' as u32) + 27,
            _ => {
                return Err(SyncError::InvalidInput(format!(
                    "Invalid character '{ch}' in recovery key."
                )))
            }
        };
        buffer = (buffer << 5) | val;
        bits += 5;
        if bits >= 8 {
            bits -= 8;
            out.push(((buffer >> bits) & 0xff) as u8);
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vault_key_roundtrips_recovery_code_and_rejects_tampering() {
        let key = VaultKey::generate().unwrap();
        let code = key.to_recovery_code();
        assert!(code.starts_with("SERI-"));
        let restored = VaultKey::from_recovery_code(&code).unwrap();

        let aad = b"vault-1|dev-a|1|v1";
        let plaintext = b"hello local-first encrypted segment";
        let (mut ct, _hash) = key.encrypt_segment(aad, plaintext).unwrap();
        assert_eq!(restored.decrypt_segment(aad, &ct).unwrap(), plaintext);

        // Wrong AAD fails.
        assert!(restored
            .decrypt_segment(b"vault-1|dev-a|2|v1", &ct)
            .is_err());

        // Wrong key fails.
        let other = VaultKey::generate().unwrap();
        assert!(other.decrypt_segment(aad, &ct).is_err());

        // Tampered byte fails.
        let last = ct.len() - 1;
        ct[last] ^= 0x01;
        assert!(restored.decrypt_segment(aad, &ct).is_err());
    }
}
