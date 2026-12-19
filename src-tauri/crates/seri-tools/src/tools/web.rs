use std::future::Future;
use std::io;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};
use std::sync::{Arc, LazyLock};
use std::time::Duration;

use regex::Regex;
use reqwest::dns::{Addrs, Name, Resolve, Resolving};
use reqwest::header::CONTENT_TYPE;
use reqwest::Client;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use tokio_util::sync::CancellationToken;
use url::Url;

use crate::error::ToolError;
use crate::truncate::{cap_head_tail, DEFAULT_MAX_TOOL_RESULT_UTF16};

const MAX_REDIRECTS: usize = 5;
const MAX_FETCH_BYTES: usize = 2 * 1024 * 1024;
const DEFAULT_SEARCH_RESULTS: usize = 5;
const MAX_SEARCH_RESULTS: usize = 20;

const BLOCKED_METADATA_HOSTS: &[&str] = &[
    "metadata.google.internal",
    "metadata.goog",
    "metadata.azure.com",
    "instance-data",
];

static COMMENT_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?is)<!--.*?-->").expect("valid html comment regex"));
static STRIP_BLOCK_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"(?is)<(script|style|noscript|svg|head)\b[^>]*>.*?</(script|style|noscript|svg|head)>",
    )
    .expect("valid strip block regex")
});
static BLOCK_BREAK_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)</?(p|div|br|li|tr|h[1-6]|section|article|header|footer|main|blockquote|pre|hr|ul|ol|table)\b[^>]*>")
        .expect("valid block tag regex")
});
static ANY_TAG_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?s)<[^>]+>").expect("valid html tag regex"));
static DDG_LINK_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"(?is)<a[^>]*class="[^"]*result__a[^"]*"[^>]*href="([^"]+)"[^>]*>(.*?)</a>"#)
        .expect("valid ddg link regex")
});
static DDG_SNIPPET_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"(?is)<(?:a|div)[^>]*class="[^"]*result__snippet[^"]*"[^>]*>(.*?)</(?:a|div)>"#)
        .expect("valid ddg snippet regex")
});

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WebFetchOutput {
    pub final_url: String,
    pub status: u16,
    pub content_type: String,
    pub content: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(
    tag = "provider",
    rename_all = "kebab-case",
    rename_all_fields = "camelCase"
)]
pub enum WebSearchProvider {
    #[default]
    DuckDuckGoHtml,
    Tavily {
        api_key: String,
    },
    Brave {
        api_key: String,
    },
    Searxng {
        base_url: String,
    },
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct WebSearchConfig {
    pub provider: WebSearchProvider,
    pub endpoint_override: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct WebSearchResult {
    pub title: String,
    pub url: String,
    pub snippet: String,
}

pub type WebHttpClient = Client;

pub fn build_web_http_client() -> Result<Client, ToolError> {
    Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .connect_timeout(Duration::from_secs(15))
        .timeout(Duration::from_secs(30))
        .user_agent("SeriDesktop/0.2 (+https://seriora.ai)")
        .build()
        .map_err(|err| ToolError::Execution(format!("failed to build HTTP client: {err}")))
}

struct PinnedDnsResolver {
    expected_host: String,
    addrs: Vec<SocketAddr>,
}

impl Resolve for PinnedDnsResolver {
    fn resolve(&self, name: Name) -> Resolving {
        let requested = name.as_str().trim_end_matches('.').to_ascii_lowercase();
        let expected = self.expected_host.clone();
        let addrs = self.addrs.clone();
        Box::pin(async move {
            if requested != expected || addrs.is_empty() {
                return Err(Box::new(io::Error::new(
                    io::ErrorKind::PermissionDenied,
                    format!("SSRF blocked: unpinned DNS lookup for \"{requested}\""),
                ))
                    as Box<dyn std::error::Error + Send + Sync>);
            }
            let iter: Addrs = Box::new(addrs.into_iter());
            Ok(iter)
        })
    }
}

fn build_pinned_fetch_client(host: &str, addrs: &[SocketAddr]) -> Result<Client, ToolError> {
    build_pinned_client_with_timeout(host, addrs, Duration::from_secs(30))
}

fn build_pinned_client_with_timeout(
    host: &str,
    addrs: &[SocketAddr],
    timeout: Duration,
) -> Result<Client, ToolError> {
    let expected_host = host
        .trim_start_matches('[')
        .trim_end_matches(']')
        .trim_end_matches('.')
        .to_ascii_lowercase();
    Client::builder()
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .connect_timeout(Duration::from_secs(15))
        .timeout(timeout)
        .user_agent("SeriDesktop/0.2 (+https://seriora.ai)")
        .dns_resolver(Arc::new(PinnedDnsResolver {
            expected_host,
            addrs: addrs.to_vec(),
        }))
        .build()
        .map_err(|err| ToolError::Execution(format!("failed to build pinned HTTP client: {err}")))
}

/// Validates a URL against SSRF/IMDS/private-IP rails, resolves DNS once, and returns a
/// redirect-disabled `reqwest::Client` pinned to the validated socket addresses.
pub async fn build_ssrf_pinned_client(
    raw_url: &str,
    allow_loopback: bool,
    timeout: Duration,
    cancel: &CancellationToken,
) -> Result<(Url, Client), ToolError> {
    let (parsed, addrs) =
        validate_and_resolve_url_with(raw_url, allow_loopback, cancel, &system_lookup_host).await?;
    let host = parsed
        .host_str()
        .ok_or_else(|| ToolError::InvalidInput("URL must contain a host".to_string()))?;
    let client = build_pinned_client_with_timeout(host, &addrs, timeout)?;
    Ok((parsed, client))
}

fn is_blocked_ipv4(v4: Ipv4Addr) -> bool {
    let o = v4.octets();
    v4.is_loopback()
        || v4.is_private()
        || v4.is_link_local()
        || v4.is_unspecified()
        || v4.is_broadcast()
        || v4.is_multicast()
        || o[0] == 0
        || o[0] >= 240
        || (o[0] == 100 && (o[1] & 0b1100_0000) == 64)
        || (o[0] == 192 && o[1] == 0 && (o[2] == 0 || o[2] == 2))
        || (o[0] == 198 && (o[1] == 18 || o[1] == 19))
        || (o[0] == 198 && o[1] == 51 && o[2] == 100)
        || (o[0] == 203 && o[1] == 0 && o[2] == 113)
}

fn is_blocked_ipv6(v6: Ipv6Addr) -> bool {
    if let Some(v4) = v6.to_ipv4_mapped() {
        return is_blocked_ipv4(v4);
    }
    if let Some(v4) = v6.to_ipv4() {
        if !v6.is_loopback() && !v6.is_unspecified() {
            return is_blocked_ipv4(v4);
        }
    }
    let seg = v6.segments();
    let is_nat64_well_known = seg[0] == 0x0064
        && seg[1] == 0xff9b
        && seg[2] == 0
        && seg[3] == 0
        && seg[4] == 0
        && seg[5] == 0;
    let is_nat64_local = seg[0] == 0x0064 && seg[1] == 0xff9b && seg[2] == 0x0001;
    let is_teredo = seg[0] == 0x2001 && seg[1] == 0x0000;
    let is_6to4 = seg[0] == 0x2002;
    let is_discard_only = seg[0] == 0x0100 && seg[1] == 0 && seg[2] == 0 && seg[3] == 0;
    let is_documentation = seg[0] == 0x2001 && seg[1] == 0x0db8;
    v6.is_loopback()
        || v6.is_unspecified()
        || v6.is_multicast()
        || (seg[0] & 0xfe00) == 0xfc00
        || (seg[0] & 0xffc0) == 0xfe80
        || (seg[0] & 0xffc0) == 0xfec0
        || is_nat64_well_known
        || is_nat64_local
        || is_teredo
        || is_6to4
        || is_discard_only
        || is_documentation
}

pub fn is_blocked_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => is_blocked_ipv4(v4),
        IpAddr::V6(v6) => is_blocked_ipv6(v6),
    }
}

fn is_ip_allowed(ip: IpAddr, allow_loopback: bool) -> bool {
    if allow_loopback && ip.is_loopback() {
        return true;
    }
    !is_blocked_ip(ip)
}

async fn validate_and_resolve_url_with<F, Fut>(
    raw_url: &str,
    allow_loopback: bool,
    cancel: &CancellationToken,
    lookup_fn: &F,
) -> Result<(Url, Vec<SocketAddr>), ToolError>
where
    F: Fn(String, u16) -> Fut,
    Fut: Future<Output = io::Result<Vec<SocketAddr>>>,
{
    let parsed = Url::parse(raw_url.trim())
        .map_err(|err| ToolError::InvalidInput(format!("invalid URL \"{raw_url}\": {err}")))?;

    match parsed.scheme() {
        "http" | "https" => {}
        scheme => {
            return Err(ToolError::InvalidInput(format!(
                "unsupported URL scheme \"{scheme}\": only http and https are allowed"
            )));
        }
    }

    let host = parsed
        .host_str()
        .filter(|h| !h.is_empty())
        .ok_or_else(|| ToolError::InvalidInput("URL must contain a host".to_string()))?;

    let host_lower = host.trim_end_matches('.').to_ascii_lowercase();
    if BLOCKED_METADATA_HOSTS.contains(&host_lower.as_str()) {
        return Err(ToolError::Containment(format!(
            "SSRF blocked: metadata host \"{host}\" is forbidden"
        )));
    }

    let port = parsed
        .port_or_known_default()
        .ok_or_else(|| ToolError::InvalidInput("URL has no known port".to_string()))?;

    let lookup_host = host.trim_start_matches('[').trim_end_matches(']');
    if let Ok(ip) = lookup_host.parse::<IpAddr>() {
        if !is_ip_allowed(ip, allow_loopback) {
            return Err(ToolError::Containment(format!(
                "SSRF blocked: target IP {ip} is not a public address"
            )));
        }
        return Ok((parsed, vec![SocketAddr::new(ip, port)]));
    }

    let addrs = tokio::select! {
        biased;
        () = cancel.cancelled() => return Err(ToolError::Cancelled),
        res = lookup_fn(lookup_host.to_string(), port) => {
            res.map_err(|err| ToolError::Execution(format!("DNS resolution failed for \"{host}\": {err}")))?
        }
    };

    if addrs.is_empty() {
        return Err(ToolError::Execution(format!(
            "DNS resolution returned no addresses for \"{host}\""
        )));
    }

    for addr in &addrs {
        if !is_ip_allowed(addr.ip(), allow_loopback) {
            return Err(ToolError::Containment(format!(
                "SSRF blocked: \"{host}\" resolved to non-public IP {}",
                addr.ip()
            )));
        }
    }

    Ok((parsed, addrs))
}

async fn system_lookup_host(host: String, port: u16) -> io::Result<Vec<SocketAddr>> {
    tokio::net::lookup_host((host.as_str(), port))
        .await
        .map(Iterator::collect)
}

fn decode_html_entities(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut chars = input.char_indices().peekable();

    while let Some((idx, ch)) = chars.next() {
        if ch != '&' {
            out.push(ch);
            continue;
        }
        let rest = &input[idx + 1..];
        let Some(semi) = rest.find(';').filter(|&pos| pos <= 12) else {
            out.push('&');
            continue;
        };
        let entity = &rest[..semi];
        let decoded: Option<char> = match entity {
            "amp" => Some('&'),
            "lt" => Some('<'),
            "gt" => Some('>'),
            "quot" => Some('"'),
            "apos" | "#39" | "#x27" | "#X27" => Some('\''),
            "nbsp" => Some(' '),
            _ if entity.starts_with("#x") || entity.starts_with("#X") => {
                u32::from_str_radix(&entity[2..], 16)
                    .ok()
                    .and_then(char::from_u32)
            }
            _ if entity.starts_with('#') => {
                entity[1..].parse::<u32>().ok().and_then(char::from_u32)
            }
            _ => None,
        };

        if let Some(decoded_ch) = decoded {
            out.push(decoded_ch);
            let advance_to = idx + 1 + semi + 1;
            while let Some(&(next_idx, _)) = chars.peek() {
                if next_idx < advance_to {
                    chars.next();
                } else {
                    break;
                }
            }
        } else {
            out.push('&');
        }
    }

    out
}

pub fn html_to_readable_text(html: &str) -> String {
    let no_comments = COMMENT_RE.replace_all(html, "");
    let no_blocks = STRIP_BLOCK_RE.replace_all(&no_comments, "\n");
    let with_breaks = BLOCK_BREAK_RE.replace_all(&no_blocks, "\n");
    let stripped = ANY_TAG_RE.replace_all(&with_breaks, "");
    let decoded = decode_html_entities(&stripped);

    let mut lines = Vec::new();
    let mut consecutive_empty = 0usize;
    for raw_line in decoded.lines() {
        let collapsed: String = raw_line.split_whitespace().collect::<Vec<_>>().join(" ");
        if collapsed.is_empty() {
            consecutive_empty += 1;
            if consecutive_empty <= 1 && !lines.is_empty() {
                lines.push(String::new());
            }
        } else {
            consecutive_empty = 0;
            lines.push(collapsed);
        }
    }
    while lines.last().is_some_and(String::is_empty) {
        lines.pop();
    }
    lines.join("\n")
}

async fn web_fetch_with_lookup<F, Fut>(
    url: &str,
    allow_loopback: bool,
    cancel: CancellationToken,
    lookup_fn: F,
) -> Result<WebFetchOutput, ToolError>
where
    F: Fn(String, u16) -> Fut,
    Fut: Future<Output = io::Result<Vec<SocketAddr>>>,
{
    if cancel.is_cancelled() {
        return Err(ToolError::Cancelled);
    }

    let mut current_url = url.to_string();

    for hop in 0..=MAX_REDIRECTS {
        let (parsed, addrs) =
            validate_and_resolve_url_with(&current_url, allow_loopback, &cancel, &lookup_fn)
                .await?;
        let host = parsed
            .host_str()
            .ok_or_else(|| ToolError::InvalidInput("URL must contain a host".to_string()))?;
        let pinned_client = build_pinned_fetch_client(host, &addrs)?;

        let response = tokio::select! {
            biased;
            () = cancel.cancelled() => return Err(ToolError::Cancelled),
            res = pinned_client.get(parsed.clone()).send() => {
                res.map_err(|err| ToolError::Execution(format!("HTTP request failed: {err}")))?
            }
        };

        if response.url().host_str() != parsed.host_str() {
            let _ = validate_and_resolve_url_with(
                response.url().as_str(),
                allow_loopback,
                &cancel,
                &lookup_fn,
            )
            .await?;
        }

        let status = response.status();
        if status.is_redirection() {
            if hop == MAX_REDIRECTS {
                return Err(ToolError::Execution(format!(
                    "too many redirects (exceeded {MAX_REDIRECTS})"
                )));
            }
            let location = response
                .headers()
                .get(reqwest::header::LOCATION)
                .and_then(|val| val.to_str().ok())
                .ok_or_else(|| {
                    ToolError::Execution("redirect response missing Location header".to_string())
                })?;
            let next_url = parsed
                .join(location)
                .map_err(|err| ToolError::InvalidInput(format!("invalid redirect URL: {err}")))?;
            current_url = next_url.to_string();
            continue;
        }

        let final_url = response.url().to_string();
        let content_type = response
            .headers()
            .get(CONTENT_TYPE)
            .and_then(|val| val.to_str().ok())
            .unwrap_or("application/octet-stream")
            .to_string();

        let mut bytes = Vec::new();
        let mut resp = response;
        while bytes.len() < MAX_FETCH_BYTES {
            let chunk = tokio::select! {
                biased;
                () = cancel.cancelled() => return Err(ToolError::Cancelled),
                next = resp.chunk() => {
                    next.map_err(|err| ToolError::Execution(format!("failed reading response body: {err}")))?
                }
            };
            let Some(chunk) = chunk else {
                break;
            };
            let take = (MAX_FETCH_BYTES - bytes.len()).min(chunk.len());
            bytes.extend_from_slice(&chunk[..take]);
        }

        let raw_text = String::from_utf8_lossy(&bytes);
        let is_html = content_type.to_ascii_lowercase().contains("text/html")
            || content_type.to_ascii_lowercase().contains("xhtml")
            || raw_text
                .trim_start()
                .to_ascii_lowercase()
                .starts_with("<!doctype html")
            || raw_text
                .trim_start()
                .to_ascii_lowercase()
                .starts_with("<html");

        let extracted = if is_html {
            html_to_readable_text(&raw_text)
        } else {
            raw_text.into_owned()
        };

        return Ok(WebFetchOutput {
            final_url,
            status: status.as_u16(),
            content_type,
            content: cap_head_tail(&extracted, DEFAULT_MAX_TOOL_RESULT_UTF16),
        });
    }

    Err(ToolError::Execution("redirect loop terminated".to_string()))
}

async fn web_fetch_inner(
    _client: &Client,
    url: &str,
    allow_loopback: bool,
    cancel: CancellationToken,
) -> Result<WebFetchOutput, ToolError> {
    web_fetch_with_lookup(url, allow_loopback, cancel, system_lookup_host).await
}

pub async fn web_fetch(
    client: &Client,
    url: &str,
    cancel: CancellationToken,
) -> Result<WebFetchOutput, ToolError> {
    web_fetch_inner(client, url, false, cancel).await
}

fn unwrap_ddg_url(raw: &str) -> String {
    let decoded = decode_html_entities(raw);
    let candidate = if decoded.starts_with("//") {
        format!("https:{decoded}")
    } else {
        decoded
    };
    if let Ok(parsed) = Url::parse(&candidate) {
        if let Some((_, target)) = parsed.query_pairs().find(|(k, _)| k == "uddg") {
            return target.into_owned();
        }
    }
    candidate
}

pub fn parse_duckduckgo_html(html: &str, max_results: usize) -> Vec<WebSearchResult> {
    let snippets: Vec<String> = DDG_SNIPPET_RE
        .captures_iter(html)
        .map(|cap| html_to_readable_text(&cap[1]))
        .collect();

    DDG_LINK_RE
        .captures_iter(html)
        .enumerate()
        .take(max_results)
        .map(|(idx, cap)| {
            let url = unwrap_ddg_url(&cap[1]);
            let title = html_to_readable_text(&cap[2]);
            let snippet = snippets.get(idx).cloned().unwrap_or_default();
            WebSearchResult {
                title,
                url,
                snippet,
            }
        })
        .collect()
}

pub fn parse_tavily_json(body: &Value, max_results: usize) -> Vec<WebSearchResult> {
    body.get("results")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .take(max_results)
        .filter_map(|item| {
            let url = item.get("url")?.as_str()?.trim().to_string();
            let title = item
                .get("title")
                .and_then(Value::as_str)
                .unwrap_or(&url)
                .trim()
                .to_string();
            let snippet = item
                .get("content")
                .and_then(Value::as_str)
                .unwrap_or("")
                .trim()
                .to_string();
            Some(WebSearchResult {
                title,
                url,
                snippet,
            })
        })
        .collect()
}

pub fn parse_brave_json(body: &Value, max_results: usize) -> Vec<WebSearchResult> {
    body.get("web")
        .and_then(|web| web.get("results"))
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .take(max_results)
        .filter_map(|item| {
            let url = item.get("url")?.as_str()?.trim().to_string();
            let title = item
                .get("title")
                .and_then(Value::as_str)
                .unwrap_or(&url)
                .trim()
                .to_string();
            let snippet = item
                .get("description")
                .and_then(Value::as_str)
                .unwrap_or("")
                .trim()
                .to_string();
            Some(WebSearchResult {
                title,
                url,
                snippet,
            })
        })
        .collect()
}

pub fn parse_searxng_json(body: &Value, max_results: usize) -> Vec<WebSearchResult> {
    body.get("results")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .take(max_results)
        .filter_map(|item| {
            let url = item.get("url")?.as_str()?.trim().to_string();
            let title = item
                .get("title")
                .and_then(Value::as_str)
                .unwrap_or(&url)
                .trim()
                .to_string();
            let snippet = item
                .get("content")
                .and_then(Value::as_str)
                .unwrap_or("")
                .trim()
                .to_string();
            Some(WebSearchResult {
                title,
                url,
                snippet,
            })
        })
        .collect()
}

fn is_ddg_challenge_html(html: &str) -> bool {
    let lower = html.to_ascii_lowercase();
    lower.contains("anomaly-modal")
        || lower.contains("challenge-form")
        || lower.contains("unfortunately, bots use duckduckgo")
        || lower.contains("cc=botnet")
        || lower.contains("select all squares containing a duck")
}

pub async fn web_search(
    client: &Client,
    config: &WebSearchConfig,
    query: &str,
    max_results: Option<usize>,
    cancel: CancellationToken,
) -> Result<Vec<WebSearchResult>, ToolError> {
    if cancel.is_cancelled() {
        return Err(ToolError::Cancelled);
    }
    let trimmed = query.trim();
    if trimmed.is_empty() {
        return Err(ToolError::InvalidInput(
            "search query must not be empty".to_string(),
        ));
    }
    let limit = max_results
        .unwrap_or(DEFAULT_SEARCH_RESULTS)
        .clamp(1, MAX_SEARCH_RESULTS);

    match &config.provider {
        WebSearchProvider::DuckDuckGoHtml => {
            let base = config
                .endpoint_override
                .as_deref()
                .unwrap_or("https://html.duckduckgo.com/html/");
            let mut url = Url::parse(base).map_err(|err| {
                ToolError::InvalidInput(format!("invalid search endpoint: {err}"))
            })?;
            url.query_pairs_mut().append_pair("q", trimmed);

            let resp = tokio::select! {
                biased;
                () = cancel.cancelled() => return Err(ToolError::Cancelled),
                res = client.get(url).send() => {
                    res.map_err(|err| ToolError::Execution(format!("DuckDuckGo search failed: {err}")))?
                }
            };
            let status = resp.status();
            let html = tokio::select! {
                biased;
                () = cancel.cancelled() => return Err(ToolError::Cancelled),
                res = resp.text() => {
                    res.map_err(|err| ToolError::Execution(format!("failed reading search body: {err}")))?
                }
            };
            let parsed = parse_duckduckgo_html(&html, limit);
            if parsed.is_empty()
                && (status == reqwest::StatusCode::ACCEPTED
                    || !status.is_success()
                    || is_ddg_challenge_html(&html))
            {
                return Err(ToolError::Execution(format!(
                    "DuckDuckGo keyless HTTP search returned an automated-traffic challenge (HTTP {status}). Pivot immediately to browser_open to search or open target sites directly, or configure Tavily, Brave, or SearXNG in Settings."
                )));
            }
            Ok(parsed)
        }
        WebSearchProvider::Tavily { api_key } => {
            let endpoint = config
                .endpoint_override
                .as_deref()
                .unwrap_or("https://api.tavily.com/search");
            let payload = serde_json::json!({
                "api_key": api_key,
                "query": trimmed,
                "max_results": limit,
            });
            let resp = tokio::select! {
                biased;
                () = cancel.cancelled() => return Err(ToolError::Cancelled),
                res = client.post(endpoint).json(&payload).send() => {
                    res.map_err(|err| ToolError::Execution(format!("Tavily search failed: {err}")))?
                }
            };
            if !resp.status().is_success() {
                return Err(ToolError::Execution(format!(
                    "Tavily search returned HTTP {}",
                    resp.status()
                )));
            }
            let body: Value = tokio::select! {
                biased;
                () = cancel.cancelled() => return Err(ToolError::Cancelled),
                res = resp.json() => {
                    res.map_err(|err| ToolError::Execution(format!("invalid Tavily JSON: {err}")))?
                }
            };
            Ok(parse_tavily_json(&body, limit))
        }
        WebSearchProvider::Brave { api_key } => {
            let base = config
                .endpoint_override
                .as_deref()
                .unwrap_or("https://api.search.brave.com/res/v1/web/search");
            let mut url = Url::parse(base).map_err(|err| {
                ToolError::InvalidInput(format!("invalid search endpoint: {err}"))
            })?;
            url.query_pairs_mut()
                .append_pair("q", trimmed)
                .append_pair("count", &limit.to_string());

            let resp = tokio::select! {
                biased;
                () = cancel.cancelled() => return Err(ToolError::Cancelled),
                res = client.get(url).header("X-Subscription-Token", api_key).send() => {
                    res.map_err(|err| ToolError::Execution(format!("Brave search failed: {err}")))?
                }
            };
            if !resp.status().is_success() {
                return Err(ToolError::Execution(format!(
                    "Brave search returned HTTP {}",
                    resp.status()
                )));
            }
            let body: Value = tokio::select! {
                biased;
                () = cancel.cancelled() => return Err(ToolError::Cancelled),
                res = resp.json() => {
                    res.map_err(|err| ToolError::Execution(format!("invalid Brave JSON: {err}")))?
                }
            };
            Ok(parse_brave_json(&body, limit))
        }
        WebSearchProvider::Searxng { base_url } => {
            let endpoint = config
                .endpoint_override
                .clone()
                .unwrap_or_else(|| format!("{}/search", base_url.trim_end_matches('/')));
            let (mut url, pinned_client) =
                build_ssrf_pinned_client(&endpoint, true, Duration::from_secs(30), &cancel).await?;
            url.query_pairs_mut()
                .append_pair("q", trimmed)
                .append_pair("format", "json");

            let resp = tokio::select! {
                biased;
                () = cancel.cancelled() => return Err(ToolError::Cancelled),
                res = pinned_client.get(url).send() => {
                    res.map_err(|err| ToolError::Execution(format!("SearXNG search failed: {err}")))?
                }
            };
            if !resp.status().is_success() {
                return Err(ToolError::Execution(format!(
                    "SearXNG search returned HTTP {}",
                    resp.status()
                )));
            }
            let body: Value = tokio::select! {
                biased;
                () = cancel.cancelled() => return Err(ToolError::Cancelled),
                res = resp.json() => {
                    res.map_err(|err| ToolError::Execution(format!("invalid SearXNG JSON: {err}")))?
                }
            };
            Ok(parse_searxng_json(&body, limit))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    async fn spawn_mock_http_server(response: String) -> (String, tokio::task::JoinHandle<()>) {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let handle = tokio::spawn(async move {
            if let Ok((mut stream, _)) = listener.accept().await {
                let mut buf = [0u8; 4096];
                let _ = stream.read(&mut buf).await;
                let _ = stream.write_all(response.as_bytes()).await;
                let _ = stream.shutdown().await;
            }
        });
        (format!("http://127.0.0.1:{}", addr.port()), handle)
    }

    #[tokio::test]
    async fn web_fetch_blocks_ssrf_targets_and_non_http_schemes() {
        let client = build_web_http_client().unwrap();
        let cancel = CancellationToken::new();

        for blocked_url in [
            "http://127.0.0.1:8080/secret",
            "http://[::1]:8080/secret",
            "http://169.254.169.254/latest/meta-data/",
            "http://10.0.0.1/admin",
            "http://172.16.0.1/internal",
            "http://192.168.1.1/router",
            "http://0.0.0.0/",
            "http://[::ffff:169.254.169.254]/latest/",
            "http://metadata.google.internal/computeMetadata/v1/",
        ] {
            let err = web_fetch(&client, blocked_url, cancel.clone())
                .await
                .unwrap_err();
            assert!(
                matches!(err, ToolError::Containment(_)),
                "expected Containment SSRF block for {blocked_url}, got {err:?}"
            );
        }

        for bad_scheme in [
            "file:///etc/passwd",
            "ftp://example.com/a",
            "gopher://1.1.1.1/",
        ] {
            let err = web_fetch(&client, bad_scheme, cancel.clone())
                .await
                .unwrap_err();
            assert!(
                matches!(err, ToolError::InvalidInput(_)),
                "expected InvalidInput for {bad_scheme}, got {err:?}"
            );
        }
    }

    #[tokio::test]
    async fn web_fetch_extracts_readable_text_and_blocks_redirect_to_imds() {
        let html = "<!doctype html><html><head><title>Hidden</title><style>body{color:red}</style></head>\
            <body><script>alert('xss')</script><h1>Seri &amp; Rust</h1><p>Hello &#x1F680; world.</p></body></html>";
        let resp = format!(
            "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
            html.len(),
            html
        );
        let (url, server) = spawn_mock_http_server(resp).await;
        let client = build_web_http_client().unwrap();

        let out = web_fetch_inner(&client, &url, true, CancellationToken::new())
            .await
            .unwrap();
        server.await.unwrap();

        assert_eq!(out.status, 200);
        assert!(
            out.content.contains("Seri & Rust"),
            "content: {}",
            out.content
        );
        assert!(
            out.content.contains("Hello 🚀 world."),
            "content: {}",
            out.content
        );
        assert!(!out.content.contains("alert("));
        assert!(!out.content.contains("color:red"));

        let redirect_resp = "HTTP/1.1 302 Found\r\nLocation: http://169.254.169.254/latest/meta-data/\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".to_string();
        let (redir_url, redir_server) = spawn_mock_http_server(redirect_resp).await;
        let redir_err = web_fetch_inner(&client, &redir_url, true, CancellationToken::new())
            .await
            .unwrap_err();
        redir_server.await.unwrap();
        assert!(matches!(redir_err, ToolError::Containment(_)));
    }

    #[tokio::test]
    async fn web_search_parses_duckduckgo_tavily_brave_and_searxng_responses() {
        let ddg_html = r#"
        <div class="result">
          <a class="result__a" href="//duckduckgo.com/l/?uddg=https%3A%2F%2Frust-lang.org%2F">Rust <b>Language</b></a>
          <a class="result__snippet">Systems programming &amp; safety.</a>
        </div>"#;
        let ddg = parse_duckduckgo_html(ddg_html, 5);
        assert_eq!(ddg.len(), 1);
        assert_eq!(ddg[0].title, "Rust Language");
        assert_eq!(ddg[0].url, "https://rust-lang.org/");
        assert_eq!(ddg[0].snippet, "Systems programming & safety.");

        let tavily_json = serde_json::json!({
            "results": [{ "title": "Tauri", "url": "https://v2.tauri.app", "content": "Desktop apps." }]
        });
        let tavily = parse_tavily_json(&tavily_json, 5);
        assert_eq!(tavily[0].title, "Tauri");
        assert_eq!(tavily[0].snippet, "Desktop apps.");

        let brave_json = serde_json::json!({
            "web": { "results": [{ "title": "Ripgrep", "url": "https://github.com/BurntSushi/ripgrep", "description": "Fast search." }] }
        });
        let brave = parse_brave_json(&brave_json, 5);
        assert_eq!(brave[0].title, "Ripgrep");
        assert_eq!(brave[0].snippet, "Fast search.");

        let searx_body = serde_json::json!({
            "results": [{ "title": "Seriora", "url": "https://seriora.ai", "content": "Local AI." }]
        })
        .to_string();
        let http_resp = format!(
            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
            searx_body.len(),
            searx_body
        );
        let (mock_url, server) = spawn_mock_http_server(http_resp).await;
        let client = build_web_http_client().unwrap();
        let config = WebSearchConfig {
            provider: WebSearchProvider::Searxng {
                base_url: mock_url.clone(),
            },
            endpoint_override: None,
        };
        let results = web_search(&client, &config, "seri", Some(5), CancellationToken::new())
            .await
            .unwrap();
        server.await.unwrap();
        assert_eq!(results.len(), 1);
        assert_eq!(results[0].title, "Seriora");
        assert_eq!(results[0].url, "https://seriora.ai");
    }

    #[tokio::test]
    async fn web_fetch_pins_validated_dns_and_prevents_rebinding_second_lookup() {
        use std::sync::atomic::{AtomicUsize, Ordering};

        let body = "pinned ok";
        let resp = format!(
            "HTTP/1.1 200 OK\r\nContent-Type: text/plain\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
            body.len(),
            body
        );
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            if let Ok((mut stream, _)) = listener.accept().await {
                let mut buf = [0u8; 4096];
                let _ = stream.read(&mut buf).await;
                let _ = stream.write_all(resp.as_bytes()).await;
                let _ = stream.shutdown().await;
            }
        });

        // Hostile rebinding DNS: 1st lookup returns validated address; any 2nd lookup would rebind to IMDS.
        let lookups = Arc::new(AtomicUsize::new(0));
        let lookups_clone = Arc::clone(&lookups);
        let url = format!("http://rebind.seri.invalid:{}/data", addr.port());
        let out =
            web_fetch_with_lookup(&url, true, CancellationToken::new(), move |_host, port| {
                let count = lookups_clone.fetch_add(1, Ordering::SeqCst);
                async move {
                    if count == 0 {
                        Ok(vec![SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), port)])
                    } else {
                        Ok(vec![SocketAddr::new(
                            IpAddr::V4(Ipv4Addr::new(169, 254, 169, 254)),
                            port,
                        )])
                    }
                }
            })
            .await
            .unwrap();
        server.await.unwrap();

        assert_eq!(out.status, 200);
        assert_eq!(out.content, "pinned ok");
        assert_eq!(
            lookups.load(Ordering::SeqCst),
            1,
            "DNS must be resolved strictly once and pinned for connect"
        );

        // Mixed public + private DNS answer must fail closed before dialing.
        let mixed_err = web_fetch_with_lookup(
            "http://mixed.seri.invalid/data",
            false,
            CancellationToken::new(),
            |_host, port| async move {
                Ok(vec![
                    SocketAddr::new(IpAddr::V4(Ipv4Addr::new(93, 184, 216, 34)), port),
                    SocketAddr::new(IpAddr::V4(Ipv4Addr::new(169, 254, 169, 254)), port),
                ])
            },
        )
        .await
        .unwrap_err();
        assert!(matches!(mixed_err, ToolError::Containment(_)));
    }

    #[tokio::test]
    async fn blocks_ipv6_transition_ranges_and_imds_searxng_endpoints() {
        for addr in [
            "64:ff9b::a9fe:a9fe",
            "64:ff9b:1::1",
            "2001::1",
            "2002:a9fe:a9fe::1",
            "100::1",
            "2001:db8::1",
        ] {
            let ip: IpAddr = addr.parse().unwrap();
            assert!(is_blocked_ip(ip), "expected transition IPv6 {addr} blocked");
        }

        let public_v6: IpAddr = "2606:2800:220:1:248:1893:25c8:1946".parse().unwrap();
        assert!(!is_blocked_ip(public_v6));

        let client = build_web_http_client().unwrap();
        let bad_searx = WebSearchConfig {
            provider: WebSearchProvider::Searxng {
                base_url: "http://169.254.169.254/latest".to_string(),
            },
            endpoint_override: None,
        };
        let err = web_search(
            &client,
            &bad_searx,
            "test",
            Some(3),
            CancellationToken::new(),
        )
        .await
        .unwrap_err();
        assert!(matches!(err, ToolError::Containment(_)));
    }

    #[tokio::test]
    async fn pinned_client_ignores_http_proxy_env_so_dns_pinning_cannot_be_bypassed() {
        let body = "direct pinned ok";
        let resp = format!(
            "HTTP/1.1 200 OK\r\nContent-Type: text/plain\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
            body.len(),
            body
        );
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            if let Ok((mut stream, _)) = listener.accept().await {
                let mut buf = [0u8; 4096];
                let _ = stream.read(&mut buf).await;
                let _ = stream.write_all(resp.as_bytes()).await;
                let _ = stream.shutdown().await;
            }
        });

        // Build pinned client while HTTP_PROXY points at an unreachable proxy; .no_proxy() must bypass it.
        let prev_http_proxy = std::env::var_os("HTTP_PROXY");
        let prev_http_proxy_lower = std::env::var_os("http_proxy");
        std::env::set_var("HTTP_PROXY", "http://127.0.0.1:1");
        std::env::set_var("http_proxy", "http://127.0.0.1:1");
        let pinned_client = build_pinned_client_with_timeout(
            "noproxy.seri.invalid",
            &[addr],
            Duration::from_secs(5),
        )
        .unwrap();
        match prev_http_proxy {
            Some(v) => std::env::set_var("HTTP_PROXY", v),
            None => std::env::remove_var("HTTP_PROXY"),
        }
        match prev_http_proxy_lower {
            Some(v) => std::env::set_var("http_proxy", v),
            None => std::env::remove_var("http_proxy"),
        }

        let url = format!("http://noproxy.seri.invalid:{}/check", addr.port());
        let response = pinned_client.get(&url).send().await.unwrap();
        assert_eq!(response.status(), reqwest::StatusCode::OK);
        assert_eq!(response.text().await.unwrap(), body);
        server.await.unwrap();
    }

    #[tokio::test]
    async fn web_search_surfaces_duckduckgo_challenge_instead_of_silent_empty_results() {
        let challenge_body = "<html><body><div class=\"anomaly-modal\">Unfortunately, bots use DuckDuckGo too.</div></body></html>";
        let resp = format!(
            "HTTP/1.1 202 Accepted\r\nContent-Type: text/html\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
            challenge_body.len(),
            challenge_body
        );
        let (mock_url, server) = spawn_mock_http_server(resp).await;
        let client = build_web_http_client().unwrap();
        let cfg = WebSearchConfig {
            provider: WebSearchProvider::DuckDuckGoHtml,
            endpoint_override: Some(mock_url),
        };
        let err = web_search(
            &client,
            &cfg,
            "Buenos Aires Tokyo flights",
            Some(5),
            CancellationToken::new(),
        )
        .await
        .unwrap_err();
        server.await.unwrap();
        let msg = err.to_string();
        assert!(
            msg.contains("automated-traffic challenge") && msg.contains("browser_open"),
            "expected explicit challenge error with browser_open pivot, got: {msg}"
        );
    }
}
