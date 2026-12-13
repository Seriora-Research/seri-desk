use std::collections::{BTreeMap, HashSet};
use std::fmt;
use std::sync::OnceLock;

use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

const MAX_REDACT_PASSES: usize = 8;
const TAIL_LENGTH: usize = 4;
const WITHHELD_MARKER: &str = "[redacted:withheld]";

#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, specta::Type,
)]
#[serde(rename_all = "kebab-case")]
pub enum SecretKind {
    GithubPat,
    GithubToken,
    AwsAccessKey,
    AnthropicKey,
    SkKey,
    GroqKey,
    XaiKey,
    GoogleApiKey,
    SlackToken,
    GitlabPat,
    Jwt,
    PrivateKey,
    Bearer,
    UrlCredential,
    EnvSecret,
    Withheld,
}

impl SecretKind {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::GithubPat => "github-pat",
            Self::GithubToken => "github-token",
            Self::AwsAccessKey => "aws-access-key",
            Self::AnthropicKey => "anthropic-key",
            Self::SkKey => "sk-key",
            Self::GroqKey => "groq-key",
            Self::XaiKey => "xai-key",
            Self::GoogleApiKey => "google-api-key",
            Self::SlackToken => "slack-token",
            Self::GitlabPat => "gitlab-pat",
            Self::Jwt => "jwt",
            Self::PrivateKey => "private-key",
            Self::Bearer => "bearer",
            Self::UrlCredential => "url-credential",
            Self::EnvSecret => "env-secret",
            Self::Withheld => "withheld",
        }
    }
}

impl fmt::Display for SecretKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RedactOutcome {
    pub text: String,
    pub counts: BTreeMap<SecretKind, usize>,
}

struct SecretShape {
    kind: SecretKind,
    pattern: Regex,
    tail: bool,
    uses_capture: bool,
    accept: Option<fn(&str) -> bool>,
}

struct Hit {
    start: usize,
    end: usize,
    kind: SecretKind,
    secret: String,
    tailed: bool,
    rank: usize,
}

fn marker_regex() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r"\[redacted:[a-z0-9-]+(?::[A-Za-z0-9+/=_-]{1,8})?\]")
            .expect("valid marker regex")
    })
}

fn secret_shapes() -> &'static [SecretShape] {
    static SHAPES: OnceLock<Vec<SecretShape>> = OnceLock::new();
    SHAPES.get_or_init(|| {
        vec![
            SecretShape {
                kind: SecretKind::GithubPat,
                pattern: Regex::new(r"\b(?:ghp_[A-Za-z0-9]{20,}|github_pat_[A-Za-z0-9_]{20,})")
                    .expect("valid github-pat regex"),
                tail: true,
                uses_capture: false,
                accept: None,
            },
            SecretShape {
                kind: SecretKind::GithubToken,
                pattern: Regex::new(r"\bgh[ousr]_[A-Za-z0-9]{20,}")
                    .expect("valid github-token regex"),
                tail: true,
                uses_capture: false,
                accept: None,
            },
            SecretShape {
                kind: SecretKind::AwsAccessKey,
                pattern: Regex::new(r"\b(?:AKIA|ASIA)[0-9A-Z]{16}\b")
                    .expect("valid aws-access-key regex"),
                tail: true,
                uses_capture: false,
                accept: None,
            },
            SecretShape {
                kind: SecretKind::AnthropicKey,
                pattern: Regex::new(r"\bsk-ant-[A-Za-z0-9_-]{20,}")
                    .expect("valid anthropic-key regex"),
                tail: true,
                uses_capture: false,
                accept: None,
            },
            SecretShape {
                kind: SecretKind::SkKey,
                pattern: Regex::new(r"\bsk-[A-Za-z0-9_-]{20,}").expect("valid sk-key regex"),
                tail: true,
                uses_capture: false,
                accept: Some(has_letter_and_digit),
            },
            SecretShape {
                kind: SecretKind::GroqKey,
                pattern: Regex::new(r"\bgsk_[A-Za-z0-9]{20,}").expect("valid groq-key regex"),
                tail: true,
                uses_capture: false,
                accept: None,
            },
            SecretShape {
                kind: SecretKind::XaiKey,
                pattern: Regex::new(r"\bxai-[A-Za-z0-9]{20,}").expect("valid xai-key regex"),
                tail: true,
                uses_capture: false,
                accept: None,
            },
            SecretShape {
                kind: SecretKind::GoogleApiKey,
                pattern: Regex::new(r"\bAIza[0-9A-Za-z_-]{35}")
                    .expect("valid google-api-key regex"),
                tail: true,
                uses_capture: false,
                accept: None,
            },
            SecretShape {
                kind: SecretKind::SlackToken,
                pattern: Regex::new(r"\bxox[baprs]-[A-Za-z0-9-]{20,}")
                    .expect("valid slack-token regex"),
                tail: true,
                uses_capture: false,
                accept: None,
            },
            SecretShape {
                kind: SecretKind::GitlabPat,
                pattern: Regex::new(r"\bglpat-[A-Za-z0-9_-]{20,}")
                    .expect("valid gitlab-pat regex"),
                tail: true,
                uses_capture: false,
                accept: None,
            },
            SecretShape {
                kind: SecretKind::Jwt,
                pattern: Regex::new(r"\beyJ[A-Za-z0-9_-]{8,}\.[A-Za-z0-9_-]{8,}\.[A-Za-z0-9_-]{8,}")
                    .expect("valid jwt regex"),
                tail: false,
                uses_capture: false,
                accept: None,
            },
            SecretShape {
                kind: SecretKind::PrivateKey,
                pattern: Regex::new(
                    r"(?s)-----BEGIN (?:[A-Z0-9]+ )*PRIVATE KEY-----.*?(?:-----END (?:[A-Z0-9]+ )*PRIVATE KEY-----|$)",
                )
                .expect("valid private-key regex"),
                tail: false,
                uses_capture: false,
                accept: None,
            },
            SecretShape {
                kind: SecretKind::Bearer,
                pattern: Regex::new(r"\b[Bb]earer\s+([A-Za-z0-9._~+/-]{20,}=*)")
                    .expect("valid bearer regex"),
                tail: false,
                uses_capture: true,
                accept: None,
            },
            SecretShape {
                kind: SecretKind::UrlCredential,
                pattern: Regex::new(r"\b[A-Za-z][A-Za-z0-9+.-]*://[^\s:/@]+:([^\s/@]+)@")
                    .expect("valid url-credential regex"),
                tail: false,
                uses_capture: true,
                accept: Some(is_literal_value),
            },
            SecretShape {
                kind: SecretKind::EnvSecret,
                pattern: Regex::new(
                    r#"(?m)(?:^|\s)[A-Z0-9_]*(?:SECRET|TOKEN|PASSWORD|KEY)[A-Za-z0-9_]*=(?:"([^"\n]+)"|'([^'\n]+)'|([^\s"']\S*))"#,
                )
                .expect("valid env-secret regex"),
                tail: false,
                uses_capture: true,
                accept: Some(is_literal_value),
            },
        ]
    })
}

fn has_letter_and_digit(value: &str) -> bool {
    value.bytes().any(|b| b.is_ascii_alphabetic()) && value.bytes().any(|b| b.is_ascii_digit())
}

fn is_literal_value(value: &str) -> bool {
    if value.len() < 8 {
        return false;
    }
    if !has_letter_and_digit(value) {
        return false;
    }
    if value.starts_with(['$', '%', '<', '/', '~', '.']) {
        return false;
    }
    if value.contains("://") {
        return false;
    }
    true
}

fn marker_spans(text: &str) -> Vec<(usize, usize)> {
    marker_regex()
        .find_iter(text)
        .map(|m| (m.start(), m.end()))
        .collect()
}

fn overlaps(start: usize, end: usize, spans: &[(usize, usize)]) -> bool {
    spans
        .iter()
        .any(|&(span_start, span_end)| start < span_end && end > span_start)
}

fn tail_of(value: &str) -> String {
    let alnum: Vec<char> = value
        .chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .collect();
    let start = alnum.len().saturating_sub(TAIL_LENGTH);
    alnum[start..].iter().collect()
}

fn marker_for(kind: SecretKind, secret: &str, tailed: bool) -> String {
    if !tailed {
        return format!("[redacted:{kind}]");
    }
    let tail = tail_of(secret);
    if tail.is_empty() {
        format!("[redacted:{kind}]")
    } else {
        format!("[redacted:{kind}:{tail}]")
    }
}

fn collect_hits(text: &str, protected: &[(usize, usize)]) -> Vec<Hit> {
    let mut hits = Vec::new();
    for (rank, shape) in secret_shapes().iter().enumerate() {
        if shape.uses_capture {
            for captures in shape.pattern.captures_iter(text) {
                let Some(matched) = captures.iter().skip(1).flatten().next() else {
                    continue;
                };
                maybe_push_hit(
                    &mut hits,
                    shape,
                    rank,
                    matched.start(),
                    matched.end(),
                    matched.as_str(),
                    protected,
                );
            }
        } else {
            for matched in shape.pattern.find_iter(text) {
                maybe_push_hit(
                    &mut hits,
                    shape,
                    rank,
                    matched.start(),
                    matched.end(),
                    matched.as_str(),
                    protected,
                );
            }
        }
    }
    hits
}

fn maybe_push_hit(
    hits: &mut Vec<Hit>,
    shape: &SecretShape,
    rank: usize,
    start: usize,
    end: usize,
    secret: &str,
    protected: &[(usize, usize)],
) {
    if end <= start {
        return;
    }
    if let Some(accept) = shape.accept {
        if !accept(secret) {
            return;
        }
    }
    if overlaps(start, end, protected) {
        return;
    }
    hits.push(Hit {
        start,
        end,
        kind: shape.kind,
        secret: secret.to_string(),
        tailed: shape.tail,
        rank,
    });
}

fn merge_hits(mut hits: Vec<Hit>) -> Vec<Hit> {
    hits.sort_by(|a, b| {
        a.start
            .cmp(&b.start)
            .then_with(|| a.rank.cmp(&b.rank))
            .then_with(|| b.end.cmp(&a.end))
    });
    let mut kept: Vec<Hit> = Vec::with_capacity(hits.len());
    for hit in hits {
        if kept.last().is_some_and(|chosen| hit.start < chosen.end) {
            continue;
        }
        kept.push(hit);
    }
    kept
}

pub fn redact_text(input: &str) -> RedactOutcome {
    let mut counts: BTreeMap<SecretKind, usize> = BTreeMap::new();
    let mut current = input.to_string();

    for _ in 0..MAX_REDACT_PASSES {
        let protected = marker_spans(&current);
        let hits = merge_hits(collect_hits(&current, &protected));
        if hits.is_empty() {
            break;
        }

        let mut rebuilt = String::with_capacity(current.len());
        let mut cursor = 0;
        for hit in hits {
            rebuilt.push_str(&current[cursor..hit.start]);
            rebuilt.push_str(&marker_for(hit.kind, &hit.secret, hit.tailed));
            *counts.entry(hit.kind).or_insert(0) += 1;
            cursor = hit.end;
        }
        rebuilt.push_str(&current[cursor..]);

        if rebuilt == current {
            break;
        }
        current = rebuilt;
    }

    RedactOutcome {
        text: current,
        counts,
    }
}

pub fn scan_text(input: &str) -> BTreeMap<SecretKind, usize> {
    redact_text(input).counts
}

pub fn contains_secret(input: &str) -> bool {
    !scan_text(input).is_empty()
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum LeafMode {
    Pattern,
    Withhold,
}

fn merge_counts(target: &mut BTreeMap<SecretKind, usize>, addition: BTreeMap<SecretKind, usize>) {
    for (kind, count) in addition {
        if count > 0 {
            *target.entry(kind).or_insert(0) += count;
        }
    }
}

fn is_image_node(map: &Map<String, Value>) -> bool {
    map.get("mediaType")
        .or_else(|| map.get("media_type"))
        .or_else(|| map.get("mime"))
        .and_then(Value::as_str)
        .is_some_and(|media| media.starts_with("image/"))
}

fn is_artifact_node(map: &Map<String, Value>) -> bool {
    map.get("type").and_then(Value::as_str) == Some("artifact")
        && map.get("id").and_then(Value::as_str).is_some()
        && map.get("bytes").and_then(Value::as_u64).is_some()
        && (map.get("path").and_then(Value::as_str).is_some()
            || map.get("sha256").and_then(Value::as_str).is_some())
}

fn is_withheld_tool_call(map: &Map<String, Value>, withheld_ids: &HashSet<String>) -> bool {
    if withheld_ids.is_empty() {
        return false;
    }
    let Some(part_type) = map.get("type").and_then(Value::as_str) else {
        return false;
    };
    if part_type != "tool-call" && part_type != "toolCall" {
        return false;
    }
    map.get("toolCallId")
        .or_else(|| map.get("tool_call_id"))
        .or_else(|| map.get("id"))
        .and_then(Value::as_str)
        .is_some_and(|id| withheld_ids.contains(id))
}

fn redact_value(
    value: &Value,
    withheld_ids: &HashSet<String>,
    mode: LeafMode,
) -> (Value, BTreeMap<SecretKind, usize>) {
    match value {
        Value::String(text) => match mode {
            LeafMode::Pattern => {
                let outcome = redact_text(text);
                (Value::String(outcome.text), outcome.counts)
            }
            LeafMode::Withhold => {
                if text == WITHHELD_MARKER {
                    (Value::String(text.clone()), BTreeMap::new())
                } else {
                    (
                        Value::String(WITHHELD_MARKER.to_string()),
                        BTreeMap::from([(SecretKind::Withheld, 1)]),
                    )
                }
            }
        },
        Value::Array(items) => {
            let mut counts = BTreeMap::new();
            let mut next = Vec::with_capacity(items.len());
            for item in items {
                let (mapped, item_counts) = redact_value(item, withheld_ids, mode);
                merge_counts(&mut counts, item_counts);
                next.push(mapped);
            }
            (Value::Array(next), counts)
        }
        Value::Object(map) => {
            let skip_binary_fields = is_image_node(map) || is_artifact_node(map);
            let withhold_call = is_withheld_tool_call(map, withheld_ids);
            let mut counts = BTreeMap::new();
            let mut next = Map::with_capacity(map.len());
            for (key, entry) in map {
                if skip_binary_fields
                    && matches!(
                        key.as_str(),
                        "data" | "base64" | "base64_data" | "base64Data" | "sha256" | "url"
                    )
                {
                    next.insert(key.clone(), entry.clone());
                    continue;
                }
                let child_mode = if mode == LeafMode::Withhold
                    || (withhold_call && (key == "input" || key == "args" || key == "arguments"))
                {
                    LeafMode::Withhold
                } else {
                    LeafMode::Pattern
                };
                let (mapped, entry_counts) = redact_value(entry, withheld_ids, child_mode);
                merge_counts(&mut counts, entry_counts);
                next.insert(key.clone(), mapped);
            }
            (Value::Object(next), counts)
        }
        Value::Null | Value::Bool(_) | Value::Number(_) => (value.clone(), BTreeMap::new()),
    }
}

pub fn redact_json(
    value: &Value,
    withheld_tool_call_ids: &HashSet<String>,
) -> (Value, BTreeMap<SecretKind, usize>) {
    redact_value(value, withheld_tool_call_ids, LeafMode::Pattern)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn redacts_all_fifteen_text_secret_kinds_with_expected_markers_and_tails() {
        let cases: &[(&str, &str, SecretKind, &str)] = &[
            (
                "github-pat-classic",
                "token ghp_1234567890abcdefghijWXYZ done",
                SecretKind::GithubPat,
                "token [redacted:github-pat:WXYZ] done",
            ),
            (
                "github-pat-fine-grained",
                "token github_pat_1234567890_abcdefghij9876 done",
                SecretKind::GithubPat,
                "token [redacted:github-pat:9876] done",
            ),
            (
                "github-token",
                "token gho_1234567890abcdefghijABCD done",
                SecretKind::GithubToken,
                "token [redacted:github-token:ABCD] done",
            ),
            (
                "aws-access-key",
                "aws AKIAIOSFODNN7EXAMPLE end",
                SecretKind::AwsAccessKey,
                "aws [redacted:aws-access-key:MPLE] end",
            ),
            (
                "anthropic-key",
                "key sk-ant-api03-1234567890abcdefghij4321 end",
                SecretKind::AnthropicKey,
                "key [redacted:anthropic-key:4321] end",
            ),
            (
                "openai-sk-proj-key",
                "key sk-proj-1234567890abcdefghij7890 end",
                SecretKind::SkKey,
                "key [redacted:sk-key:7890] end",
            ),
            (
                "generic-sk-key",
                "key sk-abcdef1234567890abcdef1234 end",
                SecretKind::SkKey,
                "key [redacted:sk-key:1234] end",
            ),
            (
                "groq-key",
                "key gsk_1234567890abcdefghij5678 end",
                SecretKind::GroqKey,
                "key [redacted:groq-key:5678] end",
            ),
            (
                "xai-key",
                "key xai-1234567890abcdefghij9012 end",
                SecretKind::XaiKey,
                "key [redacted:xai-key:9012] end",
            ),
            (
                "google-api-key",
                "key AIzaSyA1234567890abcdefghij123456789012 end",
                SecretKind::GoogleApiKey,
                "key [redacted:google-api-key:9012] end",
            ),
            (
                "slack-token",
                "slack xoxb-1234567890-1234567890-abcdef1234 end",
                SecretKind::SlackToken,
                "slack [redacted:slack-token:1234] end",
            ),
            (
                "gitlab-pat",
                "gl glpat-1234567890abcdefghij_56_78 end",
                SecretKind::GitlabPat,
                "gl [redacted:gitlab-pat:5678] end",
            ),
            (
                "jwt",
                "jwt eyJhbGciOiJIUzI1NiJ9.eyJzdWIiOiIxMjM0NTY3OCJ9.SflKxwRJSMeKKF2QT4fwpMeJf36POk6yJV_adQssw5c end",
                SecretKind::Jwt,
                "jwt [redacted:jwt] end",
            ),
            (
                "private-key",
                "before\n-----BEGIN RSA PRIVATE KEY-----\nMIIEpAIBAAKCAQEAtest\n-----END RSA PRIVATE KEY-----\nafter",
                SecretKind::PrivateKey,
                "before\n[redacted:private-key]\nafter",
            ),
            (
                "bearer",
                "Authorization: Bearer abcdef1234567890abcdef123456==",
                SecretKind::Bearer,
                "Authorization: Bearer [redacted:bearer]",
            ),
            (
                "url-credential",
                "postgres://admin:SuperSecretPass99@db.internal:5432/seri",
                SecretKind::UrlCredential,
                "postgres://admin:[redacted:url-credential]@db.internal:5432/seri",
            ),
            (
                "env-secret-unquoted",
                "DATABASE_PASSWORD=mySecretPass1234",
                SecretKind::EnvSecret,
                "DATABASE_PASSWORD=[redacted:env-secret]",
            ),
            (
                "env-secret-double-quoted",
                r#"export SERVICE_TOKEN="tok_value_987654321""#,
                SecretKind::EnvSecret,
                r#"export SERVICE_TOKEN="[redacted:env-secret]""#,
            ),
            (
                "env-secret-single-quoted",
                "APP_SECRET='single_quoted_12345'",
                SecretKind::EnvSecret,
                "APP_SECRET='[redacted:env-secret]'",
            ),
        ];

        for &(label, input, expected_kind, expected_text) in cases {
            let outcome = redact_text(input);
            assert_eq!(outcome.text, expected_text, "mismatch for {label}");
            assert_eq!(
                outcome.counts,
                BTreeMap::from([(expected_kind, 1)]),
                "counts mismatch for {label}"
            );
            assert!(contains_secret(input), "contains_secret false for {label}");
            assert_eq!(scan_text(input), outcome.counts);
        }
    }

    #[test]
    fn preserves_rank_priority_and_handles_overlapping_and_multiple_secrets() {
        let input = concat!(
            "Authorization: Bearer sk-ant-api03-1234567890abcdefghij9999\n",
            "OPENAI_API_KEY=\"sk-proj-1234567890abcdefghij8888\"\n",
            "URL=https://user:passWord1234@example.com/?k=gsk_1234567890abcdefghij7777"
        );

        let outcome = redact_text(input);

        assert_eq!(
            outcome.text,
            concat!(
                "Authorization: Bearer [redacted:anthropic-key:9999]\n",
                "OPENAI_API_KEY=\"[redacted:sk-key:8888]\"\n",
                "URL=https://user:[redacted:url-credential]@example.com/?k=[redacted:groq-key:7777]"
            )
        );
        assert_eq!(
            outcome.counts,
            BTreeMap::from([
                (SecretKind::AnthropicKey, 1),
                (SecretKind::SkKey, 1),
                (SecretKind::GroqKey, 1),
                (SecretKind::UrlCredential, 1),
            ])
        );
    }

    #[test]
    fn is_idempotent_on_already_redacted_text() {
        let input =
            "OPENAI_API_KEY=sk-proj-1234567890abcdefghij1234 Bearer token1234567890abcdef123456";
        let first = redact_text(input);
        assert!(!first.counts.is_empty());

        let second = redact_text(&first.text);
        assert_eq!(second.text, first.text);
        assert!(second.counts.is_empty());
        assert!(!contains_secret(&first.text));
    }

    #[test]
    fn filters_non_literal_env_placeholders_and_non_secret_sk_strings() {
        let benign = concat!(
            "API_KEY=$OPENAI_API_KEY\n",
            "API_TOKEN=%SECRET_ENV_VAR%\n",
            "PASSWORD=<replace-me-123>\n",
            "SECRET_KEY=/etc/seri/key12345\n",
            "TOKEN=~/secrets/token123\n",
            "KEY=./local/key12345\n",
            "TOKEN=https://example.com/12345678\n",
            "API_KEY=short12\n",
            "API_KEY=onlylettersnodigits\n",
            "not a secret: sk-onlyletterswithoutanydigitsatall\n"
        );

        let outcome = redact_text(benign);
        assert_eq!(outcome.text, benign);
        assert!(outcome.counts.is_empty());
        assert!(!contains_secret(benign));
    }

    #[test]
    fn redact_json_skips_artifacts_and_images_and_withholds_denied_tool_call_args() {
        let payload = json!({
            "role": "assistant",
            "content": [
                {
                    "type": "text",
                    "text": "Using xai-1234567890abcdefghij5555"
                },
                {
                    "type": "tool-call",
                    "toolCallId": "call-denied",
                    "toolName": "shell",
                    "input": {
                        "command": "curl -H 'x: secret'",
                        "timeoutMs": 5000,
                        "args": ["--flag", "plain-value"]
                    }
                },
                {
                    "type": "tool-call",
                    "toolCallId": "call-denied-args-key",
                    "toolName": "write_file",
                    "args": {
                        "path": "/tmp/a.txt",
                        "content": "sensitive content"
                    }
                },
                {
                    "type": "tool-call",
                    "toolCallId": "call-approved",
                    "toolName": "shell",
                    "input": {
                        "command": "echo ghp_1234567890abcdefghij1111"
                    }
                },
                {
                    "type": "artifact",
                    "id": "art-1",
                    "bytes": 128,
                    "path": "artifacts/s1/ghp_1234567890abcdefghij2222.png"
                },
                {
                    "type": "artifact",
                    "id": "art-2",
                    "bytes": 256,
                    "sha256": "deadbeef",
                    "mime": "application/octet-stream",
                    "note": "xai-1234567890abcdefghij3333"
                },
                {
                    "kind": "image",
                    "mime": "image/png",
                    "data": "ghp_1234567890abcdefghij4444"
                }
            ]
        });

        let withheld = HashSet::from([
            "call-denied".to_string(),
            "call-denied-args-key".to_string(),
        ]);

        let (redacted, counts) = redact_json(&payload, &withheld);

        assert_eq!(
            redacted["content"][0]["text"],
            "Using [redacted:xai-key:5555]"
        );
        assert_eq!(
            redacted["content"][1]["input"],
            json!({
                "command": "[redacted:withheld]",
                "timeoutMs": 5000,
                "args": ["[redacted:withheld]", "[redacted:withheld]"]
            })
        );
        assert_eq!(
            redacted["content"][2]["args"],
            json!({
                "path": "[redacted:withheld]",
                "content": "[redacted:withheld]"
            })
        );
        assert_eq!(
            redacted["content"][3]["input"]["command"],
            "echo [redacted:github-pat:1111]"
        );
        assert_eq!(
            redacted["content"][4]["path"],
            "artifacts/s1/[redacted:github-pat:2222].png"
        );
        assert_eq!(redacted["content"][5]["sha256"], "deadbeef");
        assert_eq!(redacted["content"][5]["note"], "[redacted:xai-key:3333]");
        assert_eq!(redacted["content"][6], payload["content"][6]);

        assert_eq!(
            counts,
            BTreeMap::from([
                (SecretKind::GithubPat, 2),
                (SecretKind::XaiKey, 2),
                (SecretKind::Withheld, 5),
            ])
        );

        let (second, second_counts) = redact_json(&redacted, &withheld);
        assert_eq!(second, redacted);
        assert!(second_counts.is_empty());
    }

    #[test]
    fn redacts_unclosed_pem_block_and_ignores_non_literal_url_passwords() {
        let unclosed_pem = "prefix\n-----BEGIN PRIVATE KEY-----\nMIIEvQIBADANBgkqhkiG9w0BAQ";
        let outcome = redact_text(unclosed_pem);
        assert_eq!(outcome.text, "prefix\n[redacted:private-key]");
        assert_eq!(
            outcome.counts,
            BTreeMap::from([(SecretKind::PrivateKey, 1)])
        );

        let benign_urls = "https://user:$ENV_PASS123@example.com https://user:short1@example.com";
        let benign_out = redact_text(benign_urls);
        assert_eq!(benign_out.text, benign_urls);
        assert!(benign_out.counts.is_empty());
    }

    #[test]
    fn secret_kind_serializes_as_kebab_case() {
        assert_eq!(
            serde_json::to_string(&SecretKind::GithubPat).unwrap(),
            "\"github-pat\""
        );
        assert_eq!(
            serde_json::to_string(&SecretKind::Withheld).unwrap(),
            "\"withheld\""
        );
        let parsed: SecretKind = serde_json::from_str("\"url-credential\"").unwrap();
        assert_eq!(parsed, SecretKind::UrlCredential);
    }

    #[test]
    fn redact_json_withholds_camel_case_tool_call_arguments_and_skips_snake_case_image() {
        let payload = json!({
            "role": "assistant",
            "parts": [
                {
                    "type": "toolCall",
                    "id": "call-1",
                    "name": "write_file",
                    "arguments": {
                        "path": "/secret/file.env",
                        "content": "sensitive value"
                    }
                },
                {
                    "type": "image",
                    "media_type": "image/png",
                    "base64_data": "ghp_1234567890abcdefghij9999"
                }
            ]
        });
        let withheld = HashSet::from(["call-1".to_string()]);
        let (redacted, counts) = redact_json(&payload, &withheld);
        assert_eq!(
            redacted["parts"][0]["arguments"],
            json!({
                "path": "[redacted:withheld]",
                "content": "[redacted:withheld]"
            })
        );
        assert_eq!(redacted["parts"][1], payload["parts"][1]);
        assert_eq!(counts, BTreeMap::from([(SecretKind::Withheld, 2)]));
    }

    #[test]
    fn redacts_sibling_fields_inside_image_and_artifact_nodes_while_preserving_binary_payloads() {
        let input = json!({
            "type": "image",
            "mediaType": "image/png",
            "base64_data": "ghp_1234567890abcdefghijWXYZ",
            "caption": "Token leaked: ghp_1234567890abcdefghijWXYZ"
        });
        let (out, counts) = redact_json(&input, &HashSet::new());
        assert_eq!(out["base64_data"], "ghp_1234567890abcdefghijWXYZ");
        assert_eq!(out["caption"], "Token leaked: [redacted:github-pat:WXYZ]");
        assert_eq!(counts.get(&SecretKind::GithubPat), Some(&1));
    }
}
