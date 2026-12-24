use std::collections::{HashMap, HashSet};
use std::path::Path;

use serde::Deserialize;

use crate::error::VoiceError;

/// Standard Whisper language token codes (`<|en|>`, `<|es|>`, ...).
pub const WHISPER_LANGUAGE_CODES: &[&str] = &[
    "en", "zh", "de", "es", "ru", "ko", "fr", "ja", "pt", "tr", "pl", "ca", "nl", "ar", "sv", "it",
    "id", "hi", "fi", "vi", "he", "uk", "el", "ms", "cs", "ro", "da", "hu", "ta", "no", "th", "ur",
    "hr", "bg", "lt", "la", "mi", "ml", "cy", "sk", "te", "fa", "lv", "bn", "sr", "az", "sl", "kn",
    "et", "mk", "br", "eu", "is", "hy", "ne", "mn", "bs", "kk", "sq", "sw", "gl", "mr", "pa", "si",
    "km", "sn", "yo", "so", "af", "oc", "ka", "be", "tg", "sd", "gu", "am", "yi", "lo", "uz", "fo",
    "ht", "ps", "tk", "nn", "mt", "sa", "lb", "my", "bo", "tl", "mg", "as", "tt", "haw", "ln",
    "ha", "ba", "jw", "su", "yue",
];

#[derive(Debug, Deserialize)]
struct HfTokenizerJson {
    model: HfTokenizerModel,
    #[serde(default)]
    added_tokens: Vec<HfAddedToken>,
}

#[derive(Debug, Deserialize)]
struct HfTokenizerModel {
    vocab: HashMap<String, u32>,
    #[serde(default)]
    merges: Vec<MergeEntry>,
}

#[derive(Debug, Deserialize)]
#[serde(untagged)]
enum MergeEntry {
    PairStr(String),
    PairTuple(String, String),
}

#[derive(Debug, Deserialize)]
struct HfAddedToken {
    id: u32,
    content: String,
    #[serde(default)]
    special: bool,
}

#[derive(Debug, Clone)]
pub struct WhisperTokenizer {
    id_to_token: HashMap<u32, String>,
    token_to_id: HashMap<String, u32>,
    special_ids: HashSet<u32>,
    merges: HashMap<(String, String), usize>,
    byte_to_unicode: [char; 256],
    unicode_to_byte: HashMap<char, u8>,
}

impl WhisperTokenizer {
    pub fn from_file(path: &Path) -> Result<Self, VoiceError> {
        let raw = std::fs::read_to_string(path).map_err(|err| {
            VoiceError::internal(format!(
                "Failed to read Whisper tokenizer '{}': {err}",
                path.display()
            ))
        })?;
        Self::from_json_str(&raw)
    }

    pub fn from_json_str(json: &str) -> Result<Self, VoiceError> {
        let parsed: HfTokenizerJson = serde_json::from_str(json).map_err(|err| {
            VoiceError::internal(format!("Invalid Whisper tokenizer JSON: {err}"))
        })?;

        let mut id_to_token =
            HashMap::with_capacity(parsed.model.vocab.len() + parsed.added_tokens.len());
        let mut token_to_id =
            HashMap::with_capacity(parsed.model.vocab.len() + parsed.added_tokens.len());
        let mut special_ids = HashSet::new();

        for (token, id) in parsed.model.vocab {
            if is_bracketed_special(&token) {
                special_ids.insert(id);
            }
            id_to_token.insert(id, token.clone());
            token_to_id.insert(token, id);
        }

        for added in parsed.added_tokens {
            if added.special || is_bracketed_special(&added.content) {
                special_ids.insert(added.id);
            }
            id_to_token.insert(added.id, added.content.clone());
            token_to_id.insert(added.content, added.id);
        }

        let mut merges = HashMap::with_capacity(parsed.model.merges.len());
        for (rank, entry) in parsed.model.merges.into_iter().enumerate() {
            match entry {
                MergeEntry::PairStr(line) => {
                    if let Some((a, b)) = line.split_once(' ') {
                        merges.insert((a.to_string(), b.to_string()), rank);
                    }
                }
                MergeEntry::PairTuple(a, b) => {
                    merges.insert((a, b), rank);
                }
            }
        }

        let (byte_to_unicode, unicode_to_byte) = build_gpt2_byte_tables();

        Ok(Self {
            id_to_token,
            token_to_id,
            special_ids,
            merges,
            byte_to_unicode,
            unicode_to_byte,
        })
    }

    pub fn token_id(&self, token: &str) -> Option<u32> {
        self.token_to_id.get(token).copied()
    }

    pub fn is_special(&self, id: u32) -> bool {
        self.special_ids.contains(&id)
    }

    pub fn language_tokens(&self) -> Vec<(String, u32)> {
        let mut out = Vec::new();
        for &code in WHISPER_LANGUAGE_CODES {
            let tag = format!("<|{code}|>");
            if let Some(id) = self.token_id(&tag) {
                out.push((code.to_string(), id));
            }
        }
        out
    }

    pub fn language_token_id(&self, language: &str) -> Option<(String, u32)> {
        let normalized = language.trim().to_ascii_lowercase();
        if normalized.is_empty() || normalized == "auto" {
            return None;
        }
        let primary = normalized.split(['-', '_']).next().unwrap_or(&normalized);
        let tag = format!("<|{primary}|>");
        self.token_id(&tag).map(|id| (primary.to_string(), id))
    }

    pub fn decode(&self, token_ids: &[u32], skip_special_tokens: bool) -> String {
        let mut raw_bytes = Vec::with_capacity(token_ids.len() * 4);
        let mut utf8_scratch = [0u8; 4];

        for &id in token_ids {
            if skip_special_tokens && self.special_ids.contains(&id) {
                continue;
            }
            let Some(piece) = self.id_to_token.get(&id) else {
                continue;
            };
            if skip_special_tokens && is_bracketed_special(piece) {
                continue;
            }
            for ch in piece.chars() {
                if let Some(&byte) = self.unicode_to_byte.get(&ch) {
                    raw_bytes.push(byte);
                } else {
                    raw_bytes.extend_from_slice(ch.encode_utf8(&mut utf8_scratch).as_bytes());
                }
            }
        }

        String::from_utf8_lossy(&raw_bytes).into_owned()
    }

    pub fn encode_prompt(&self, text: &str, max_tokens: usize) -> Vec<u32> {
        if text.trim().is_empty() || max_tokens == 0 {
            return Vec::new();
        }
        let encoded_chars: String = text
            .as_bytes()
            .iter()
            .map(|&b| self.byte_to_unicode[b as usize])
            .collect();

        let mut symbols: Vec<String> = encoded_chars.chars().map(|c| c.to_string()).collect();

        if !self.merges.is_empty() {
            while symbols.len() >= 2 {
                let mut best_rank = usize::MAX;
                let mut best_idx = None;
                for idx in 0..symbols.len() - 1 {
                    let key = (symbols[idx].clone(), symbols[idx + 1].clone());
                    if let Some(&rank) = self.merges.get(&key) {
                        if rank < best_rank {
                            best_rank = rank;
                            best_idx = Some(idx);
                        }
                    }
                }
                let Some(idx) = best_idx else {
                    break;
                };
                let merged = format!("{}{}", symbols[idx], symbols[idx + 1]);
                symbols.splice(idx..=idx + 1, [merged]);
            }
        }

        let mut ids = Vec::with_capacity(symbols.len().min(max_tokens));
        for sym in symbols {
            if ids.len() >= max_tokens {
                break;
            }
            if let Some(id) = self.token_to_id.get(&sym).copied() {
                ids.push(id);
            } else {
                for ch in sym.chars() {
                    if ids.len() >= max_tokens {
                        break;
                    }
                    let single = ch.to_string();
                    if let Some(id) = self.token_to_id.get(&single).copied() {
                        ids.push(id);
                    }
                }
            }
        }
        ids
    }
}

fn is_bracketed_special(token: &str) -> bool {
    token.starts_with("<|") && token.ends_with("|>") && token.len() >= 5
}

pub fn build_gpt2_byte_tables() -> ([char; 256], HashMap<char, u8>) {
    let mut direct = [false; 256];
    for b in b'!'..=b'~' {
        direct[b as usize] = true;
    }
    for b in 0xA1u8..=0xACu8 {
        direct[b as usize] = true;
    }
    for b in 0xAEu8..=0xFFu8 {
        direct[b as usize] = true;
    }

    let mut byte_to_unicode = ['\0'; 256];
    let mut unicode_to_byte = HashMap::with_capacity(256);
    let mut next_codepoint: u32 = 256;

    for byte in 0u16..=255u16 {
        let b = byte as u8;
        let ch = if direct[b as usize] {
            char::from(b)
        } else {
            let mapped = char::from_u32(next_codepoint).expect("valid GPT-2 BPE codepoint");
            next_codepoint += 1;
            mapped
        };
        byte_to_unicode[b as usize] = ch;
        unicode_to_byte.insert(ch, b);
    }

    (byte_to_unicode, unicode_to_byte)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn encode_bytes_to_bpe_str(bytes: &[u8]) -> String {
        let (table, _) = build_gpt2_byte_tables();
        bytes.iter().map(|&b| table[b as usize]).collect()
    }

    #[test]
    fn gpt2_byte_tables_are_bijective_and_match_space_newline() {
        let (b2u, u2b) = build_gpt2_byte_tables();
        assert_eq!(u2b.len(), 256);
        assert_eq!(b2u[b' ' as usize], '\u{0120}'); // 'Ġ'
        assert_eq!(b2u[b'\n' as usize], '\u{010A}'); // 'Ċ'
        for b in 0u8..=255u8 {
            assert_eq!(u2b.get(&b2u[b as usize]), Some(&b));
        }
    }

    #[test]
    fn decodes_spanish_utf8_accents_and_english_code_tokens_skipping_specials() {
        let spanish_phrase = "¡Hola! ¿Cómo estás? Niño, canción, árbol, pingüino, acción.";
        let spanish_bytes = spanish_phrase.as_bytes();
        // Deliberately split a multi-byte UTF-8 sequence across two BPE tokens
        // (e.g., splitting inside 'ó' or 'ñ') to prove byte-level reassembly works.
        let split_at = spanish_phrase.find('ñ').unwrap() + 1;
        let part1 = encode_bytes_to_bpe_str(&spanish_bytes[..split_at]);
        let part2 = encode_bytes_to_bpe_str(&spanish_bytes[split_at..]);
        let code_token = encode_bytes_to_bpe_str(b" fn main() -> Result<(), Error>");

        let tokenizer_json = serde_json::json!({
            "model": {
                "vocab": {
                    part1: 10,
                    part2: 11,
                    code_token: 12
                },
                "merges": []
            },
            "added_tokens": [
                { "id": 50257, "content": "<|endoftext|>", "special": true },
                { "id": 50258, "content": "<|startoftranscript|>", "special": true },
                { "id": 50262, "content": "<|es|>", "special": true },
                { "id": 50359, "content": "<|transcribe|>", "special": true },
                { "id": 50363, "content": "<|notimestamps|>", "special": true }
            ]
        })
        .to_string();

        let tok = WhisperTokenizer::from_json_str(&tokenizer_json).unwrap();
        assert_eq!(tok.token_id("<|startoftranscript|>"), Some(50258));
        assert_eq!(
            tok.language_token_id("es-AR"),
            Some(("es".to_string(), 50262))
        );
        assert!(tok.is_special(50257));
        assert!(!tok.is_special(10));

        let decoded = tok.decode(&[50258, 50262, 50359, 50363, 10, 11, 12, 50257], true);
        assert_eq!(
            decoded,
            "¡Hola! ¿Cómo estás? Niño, canción, árbol, pingüino, acción. fn main() -> Result<(), Error>"
        );
    }

    #[test]
    fn encodes_prompt_using_bpe_merges_and_respects_max_tokens() {
        let tokenizer_json = serde_json::json!({
            "model": {
                "vocab": {
                    "R": 1,
                    "u": 2,
                    "s": 3,
                    "t": 4,
                    "Ru": 5,
                    "st": 6,
                    "Rust": 7
                },
                "merges": [
                    "R u",
                    "s t",
                    "Ru st"
                ]
            },
            "added_tokens": []
        })
        .to_string();

        let tok = WhisperTokenizer::from_json_str(&tokenizer_json).unwrap();
        assert_eq!(tok.encode_prompt("Rust", 16), vec![7]);
        assert_eq!(tok.encode_prompt("Rust", 0), Vec::<u32>::new());
    }
}
