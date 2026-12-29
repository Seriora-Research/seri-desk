use std::fmt;

use serde::{Deserialize, Deserializer, Serialize, Serializer};
use url::{Host, Url};

use crate::error::ExtensionError;

const REDACTED_MARKER: &str = "REDACTED";

#[derive(Clone, PartialEq, Eq, Hash)]
pub struct McpEndpoint {
    wire: String,
}

impl McpEndpoint {
    pub fn parse(raw: &str) -> Result<Self, ExtensionError> {
        Self::parse_inner(raw, false)
    }

    pub fn parse_allow_http_loopback(raw: &str) -> Result<Self, ExtensionError> {
        Self::parse_inner(raw, true)
    }

    fn parse_inner(raw: &str, allow_http_loopback: bool) -> Result<Self, ExtensionError> {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            return Err(ExtensionError::InvalidInput(
                "MCP endpoint URL must not be empty".to_string(),
            ));
        }

        let parsed = Url::parse(trimmed).map_err(|err| {
            ExtensionError::InvalidInput(redact_mcp_text(&format!(
                "invalid MCP endpoint URL '{trimmed}': {err}"
            )))
        })?;

        if parsed.host().is_none() {
            return Err(ExtensionError::InvalidInput(redact_mcp_text(&format!(
                "MCP endpoint URL '{trimmed}' must include a host"
            ))));
        }

        match parsed.scheme() {
            "https" => Ok(Self {
                wire: trimmed.to_string(),
            }),
            "http" if allow_http_loopback && is_loopback_host(parsed.host()) => Ok(Self {
                wire: trimmed.to_string(),
            }),
            _ => Err(ExtensionError::InvalidInput(redact_mcp_text(&format!(
                "MCP endpoint URL '{trimmed}' must use https:"
            )))),
        }
    }

    pub fn wire_href(&self) -> &str {
        &self.wire
    }

    pub fn redacted(&self) -> String {
        redact_mcp_text(&self.wire)
    }

    pub fn scheme(&self) -> &str {
        self.wire
            .split_once("://")
            .map(|(scheme, _)| scheme)
            .unwrap_or("")
    }
}

impl fmt::Display for McpEndpoint {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.redacted())
    }
}

impl fmt::Debug for McpEndpoint {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_tuple("McpEndpoint")
            .field(&self.redacted())
            .finish()
    }
}

impl Serialize for McpEndpoint {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        serializer.serialize_str(&self.redacted())
    }
}

impl<'de> Deserialize<'de> for McpEndpoint {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let raw = String::deserialize(deserializer)?;
        Self::parse(&raw).map_err(serde::de::Error::custom)
    }
}

fn is_loopback_host(host: Option<Host<&str>>) -> bool {
    match host {
        Some(Host::Domain(domain)) => domain.eq_ignore_ascii_case("localhost"),
        Some(Host::Ipv4(ip)) => ip.is_loopback(),
        Some(Host::Ipv6(ip)) => ip.is_loopback(),
        None => false,
    }
}

pub fn redact_mcp_text(text: &str) -> String {
    let stripped = strip_userinfo(text);
    let mut out = String::with_capacity(stripped.len());
    let mut i = 0;

    while i < stripped.len() {
        let ch = stripped[i..].chars().next().expect("valid utf-8 boundary");
        if is_token_boundary(ch) {
            out.push(ch);
            i += ch.len_utf8();
            continue;
        }
        let mut j = i;
        while j < stripped.len() {
            let next = stripped[j..].chars().next().expect("valid utf-8 boundary");
            if is_token_boundary(next) {
                break;
            }
            j += next.len_utf8();
        }
        out.push_str(&redact_token(&stripped[i..j]));
        i = j;
    }

    out
}

fn find_scheme(text: &str, from: usize) -> Option<(usize, usize)> {
    let bytes = text.as_bytes();
    let mut i = from;
    while i < bytes.len() {
        if bytes.len() - i >= 8 && bytes[i..i + 8].eq_ignore_ascii_case(b"https://") {
            return Some((i, 8));
        }
        if bytes.len() - i >= 7 && bytes[i..i + 7].eq_ignore_ascii_case(b"http://") {
            return Some((i, 7));
        }
        let ch = text[i..].chars().next().expect("valid utf-8 boundary");
        i += ch.len_utf8();
    }
    None
}

fn is_authority_end(ch: char) -> bool {
    matches!(
        ch,
        '/' | '?' | '#' | '"' | '\'' | '<' | '>' | ' ' | '\n' | '\r' | '\t'
    )
}

fn strip_userinfo(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut i = 0;

    while i < text.len() {
        let Some((scheme_start, scheme_len)) = find_scheme(text, i) else {
            out.push_str(&text[i..]);
            break;
        };

        out.push_str(&text[i..scheme_start]);
        let auth_start = scheme_start + scheme_len;
        let mut auth_end = auth_start;
        while auth_end < text.len() {
            let ch = text[auth_end..]
                .chars()
                .next()
                .expect("valid utf-8 boundary");
            if is_authority_end(ch) {
                break;
            }
            auth_end += ch.len_utf8();
        }

        let authority = &text[auth_start..auth_end];
        out.push_str(&text[scheme_start..auth_start]);
        if let Some(at_pos) = authority.rfind('@') {
            out.push_str(&authority[at_pos + 1..]);
        } else {
            out.push_str(authority);
        }
        i = auth_end;
    }

    out
}

fn redact_query(query: &str) -> String {
    let (prefix, body) = match query.strip_prefix('?') {
        Some(rest) => ("?", rest),
        None => ("", query),
    };
    if body.is_empty() {
        return query.to_string();
    }

    let redacted_pairs: Vec<String> = body
        .split('&')
        .map(|pair| match pair.split_once('=') {
            Some((key, val)) if !val.is_empty() => format!("{key}={REDACTED_MARKER}"),
            _ => pair.to_string(),
        })
        .collect();

    format!("{prefix}{}", redacted_pairs.join("&"))
}

fn redact_token(token: &str) -> String {
    let scrubbed_bot_path = redact_bot_token_path(token);
    let Some(query_start) = scrubbed_bot_path.find('?') else {
        return scrubbed_bot_path;
    };
    let hash_pos = scrubbed_bot_path.find('#');
    if let Some(hash) = hash_pos {
        if query_start > hash {
            return scrubbed_bot_path;
        }
    }
    let query_end = match hash_pos {
        Some(hash) if hash >= query_start => hash,
        _ => scrubbed_bot_path.len(),
    };

    format!(
        "{}{}{}",
        &scrubbed_bot_path[..query_start],
        redact_query(&scrubbed_bot_path[query_start..query_end]),
        &scrubbed_bot_path[query_end..]
    )
}

fn redact_bot_token_path(token: &str) -> String {
    let lower = token.to_ascii_lowercase();
    let Some(pos) = lower.find("/bot") else {
        return token.to_string();
    };
    let after_bot = pos + 4;
    let rest = &token[after_bot..];
    let seg_end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let seg = &rest[..seg_end];
    if let Some((digits, secret)) = seg.split_once(':') {
        if (8..=10).contains(&digits.len())
            && digits.bytes().all(|b| b.is_ascii_digit())
            && secret.len() >= 20
        {
            return format!("{}/bot{REDACTED_MARKER}{}", &token[..pos], &rest[seg_end..]);
        }
    }
    token.to_string()
}

fn is_token_boundary(ch: char) -> bool {
    matches!(ch, '"' | '\'' | '<' | '>') || ch.is_whitespace()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn endpoint_enforces_https_and_redacts_errors() {
        let err =
            McpEndpoint::parse("http://alice:topsecret@api.example.com/mcp?api_key=sk-123456")
                .unwrap_err();
        let msg = err.to_string();
        assert!(msg.contains("https:"));
        assert!(msg.contains("api.example.com/mcp?api_key=REDACTED"));
        assert!(!msg.contains("alice"));
        assert!(!msg.contains("topsecret"));
        assert!(!msg.contains("sk-123456"));

        let bad_scheme =
            McpEndpoint::parse("ftp://user:pw@files.example.com/mcp?token=abc").unwrap_err();
        assert!(!bad_scheme.to_string().contains("abc"));
    }

    #[test]
    fn endpoint_redacts_display_debug_and_serialize_while_preserving_wire_href() {
        let raw =
            "https://bot:super-secret@mcp.example.com/v1?token=tok_999&mode=live&flag&empty=#sec";
        let ep = McpEndpoint::parse(raw).unwrap();

        assert_eq!(ep.wire_href(), raw);
        assert_eq!(ep.scheme(), "https");

        let expected = "https://mcp.example.com/v1?token=REDACTED&mode=REDACTED&flag&empty=#sec";
        assert_eq!(ep.to_string(), expected);
        assert_eq!(format!("{ep:?}"), format!("McpEndpoint({expected:?})"));
        assert_eq!(
            serde_json::to_string(&ep).unwrap(),
            format!("\"{expected}\"")
        );

        assert!(!ep.to_string().contains("super-secret"));
        assert!(!format!("{ep:?}").contains("tok_999"));
        assert!(!serde_json::to_string(&ep).unwrap().contains("bot:"));
    }

    #[test]
    fn loopback_helper_allows_only_loopback_http() {
        let ok_v4 =
            McpEndpoint::parse_allow_http_loopback("http://127.0.0.1:4123/mcp?k=secret").unwrap();
        assert_eq!(ok_v4.to_string(), "http://127.0.0.1:4123/mcp?k=REDACTED");

        assert!(McpEndpoint::parse_allow_http_loopback("http://localhost:8080/mcp").is_ok());
        assert!(McpEndpoint::parse_allow_http_loopback("http://[::1]:8080/mcp").is_ok());
        assert!(McpEndpoint::parse_allow_http_loopback("https://remote.example.com/mcp").is_ok());

        let err = McpEndpoint::parse_allow_http_loopback("http://remote.example.com/mcp?k=secret")
            .unwrap_err();
        assert!(!err.to_string().contains("secret"));
    }

    #[test]
    fn redact_mcp_text_handles_multiple_urls_and_unicode() {
        let input =
            "request failed for HTTPS://u:p@host.io/path?a=1&b=2 and http://x@other.io/é?tok=zz";
        let redacted = redact_mcp_text(input);
        assert_eq!(
            redacted,
            "request failed for HTTPS://host.io/path?a=REDACTED&b=REDACTED and http://other.io/é?tok=REDACTED"
        );
    }
}
