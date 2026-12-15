use std::collections::HashMap;
use std::future::Future;
use std::net::{IpAddr, SocketAddr};
use std::sync::{LazyLock, RwLock};

use tokio_util::sync::CancellationToken;
use url::Url;

use crate::error::ToolError;
use crate::tools::web::is_blocked_ip;

static ACTIVE_CDP_PORTS: LazyLock<RwLock<HashMap<u16, usize>>> =
    LazyLock::new(|| RwLock::new(HashMap::new()));

/// RAII guard keeping an ephemeral Chromium CDP debugging port registered as blocked
/// from browser navigation/subresource requests regardless of `allow_localhost`.
#[derive(Debug)]
pub struct ActiveCdpPortGuard {
    port: u16,
}

impl Drop for ActiveCdpPortGuard {
    fn drop(&mut self) {
        if let Ok(mut guard) = ACTIVE_CDP_PORTS.write() {
            if let Some(count) = guard.get_mut(&self.port) {
                if *count <= 1 {
                    guard.remove(&self.port);
                } else {
                    *count -= 1;
                }
            }
        }
    }
}

pub fn register_active_cdp_port(port: u16) -> ActiveCdpPortGuard {
    if let Ok(mut guard) = ACTIVE_CDP_PORTS.write() {
        *guard.entry(port).or_insert(0) += 1;
    }
    ActiveCdpPortGuard { port }
}

pub fn is_active_cdp_port(port: u16) -> bool {
    ACTIVE_CDP_PORTS
        .read()
        .map(|guard| guard.contains_key(&port))
        .unwrap_or(false)
}

const BLOCKED_METADATA_HOSTS: &[&str] = &[
    "metadata.google.internal",
    "metadata.goog",
    "metadata.azure.com",
    "instance-data",
];

const SENSITIVE_HOST_KEYWORDS: &[&str] = &[
    "checkout.stripe.com",
    "pay.google.com",
    "paypal.com",
    "mercadopago.com",
    "mercadopago.com.ar",
    "mercadopago.com.br",
    "mercadopago.com.mx",
    "adyen.com",
    "braintreegateway.com",
    "accounts.google.com",
    "login.microsoftonline.com",
    "auth0.com",
    "okta.com",
];

const SENSITIVE_PATH_SEGMENTS: &[&str] = &[
    "/checkout",
    "/payment",
    "/billing",
    "/pay/",
    "/pagar",
    "/pago",
    "/comprar",
    "/reservar",
    "/book/confirm",
    "/booking/confirm",
    "/order/confirm",
    "/place-order",
    "/signin",
    "/sign-in",
    "/login",
    "/oauth",
    "/authorize",
];

const SENSITIVE_FRAGMENT_OR_QUERY_TOKENS: &[&str] = &[
    "login",
    "signin",
    "sign-in",
    "checkout",
    "payment",
    "billing",
    "oauth",
    "authorize",
];

pub fn is_localhost_url(url: &Url) -> bool {
    let Some(host) = url.host_str() else {
        return false;
    };
    let normalized = host
        .trim_start_matches('[')
        .trim_end_matches(']')
        .trim_end_matches('.')
        .to_ascii_lowercase();
    if normalized == "localhost" {
        return true;
    }
    normalized
        .parse::<IpAddr>()
        .map(|ip| ip.is_loopback())
        .unwrap_or(false)
}

pub fn is_sensitive_auth_or_payment_url(raw_url: &str) -> bool {
    let Ok(parsed) = Url::parse(raw_url.trim()) else {
        return false;
    };
    let host = parsed
        .host_str()
        .map(|h| h.to_ascii_lowercase())
        .unwrap_or_default();
    if SENSITIVE_HOST_KEYWORDS
        .iter()
        .any(|needle| host == *needle || host.ends_with(&format!(".{needle}")))
    {
        return true;
    }
    let path = parsed.path().to_ascii_lowercase();
    if SENSITIVE_PATH_SEGMENTS.iter().any(|seg| path.contains(seg)) {
        return true;
    }
    if let Some(fragment) = parsed.fragment() {
        let frag_lower = fragment.to_ascii_lowercase();
        if SENSITIVE_PATH_SEGMENTS
            .iter()
            .any(|seg| frag_lower.contains(seg))
            || SENSITIVE_FRAGMENT_OR_QUERY_TOKENS
                .iter()
                .any(|tok| frag_lower == *tok || frag_lower.starts_with(&format!("{tok}/")))
        {
            return true;
        }
    }
    if let Some(query) = parsed.query() {
        let query_lower = query.to_ascii_lowercase();
        if query_lower.contains("redirect_uri=")
            || query_lower.contains("response_type=code")
            || query_lower.contains("checkout_session")
        {
            return true;
        }
    }
    false
}

/// Validates an intercepted CDP network request (navigations, HTTP redirects, JS nav, XHR/fetch,
/// iframes, subresources). Allows `about:blank` and non-document `data:`/`blob:` subresources;
/// enforces `validate_browser_url` on every other URL.
pub async fn validate_intercepted_browser_request(
    raw_url: &str,
    resource_type: &str,
    allow_localhost: bool,
    cancel: &CancellationToken,
) -> Result<(), ToolError> {
    let trimmed = raw_url.trim();
    if trimmed.eq_ignore_ascii_case("about:blank") {
        return Ok(());
    }
    let lower = trimmed.to_ascii_lowercase();
    let is_document = resource_type.eq_ignore_ascii_case("Document");
    if !is_document && (lower.starts_with("data:") || lower.starts_with("blob:")) {
        return Ok(());
    }
    validate_browser_url(trimmed, allow_localhost, cancel)
        .await
        .map(|_| ())
}

pub(crate) fn is_blocked_metadata_host(host: &str) -> bool {
    let host_lower = host
        .trim()
        .trim_start_matches('[')
        .trim_end_matches(']')
        .trim_end_matches('.')
        .to_ascii_lowercase();
    BLOCKED_METADATA_HOSTS.contains(&host_lower.as_str())
}

pub(crate) fn is_ip_allowed_for_browser(ip: IpAddr, allow_localhost: bool) -> bool {
    if allow_localhost && ip.is_loopback() {
        return true;
    }
    !is_blocked_ip(ip)
}

pub(crate) async fn validate_and_resolve_browser_target_with<F, Fut>(
    host: &str,
    port: u16,
    allow_localhost: bool,
    cancel: &CancellationToken,
    lookup: F,
) -> Result<Vec<SocketAddr>, ToolError>
where
    F: FnOnce(String, u16) -> Fut,
    Fut: Future<Output = std::io::Result<Vec<SocketAddr>>>,
{
    let trimmed = host.trim();
    if trimmed.is_empty() {
        return Err(ToolError::InvalidInput(
            "URL must contain a host".to_string(),
        ));
    }
    if port == 0 {
        return Err(ToolError::InvalidInput(
            "URL port must be non-zero".to_string(),
        ));
    }

    let lookup_host = trimmed.trim_start_matches('[').trim_end_matches(']');
    let host_lower = lookup_host.trim_end_matches('.').to_ascii_lowercase();
    if BLOCKED_METADATA_HOSTS.contains(&host_lower.as_str()) {
        return Err(ToolError::Containment(format!(
            "Browser SSRF blocked: cloud metadata host \"{trimmed}\" is forbidden"
        )));
    }

    if host_lower == "localhost" && is_active_cdp_port(port) {
        return Err(ToolError::Containment(format!(
            "Browser SSRF blocked: loopback port {port} is an active CDP debugging endpoint"
        )));
    }

    if let Ok(ip) = lookup_host.parse::<IpAddr>() {
        if ip.is_loopback() && is_active_cdp_port(port) {
            return Err(ToolError::Containment(format!(
                "Browser SSRF blocked: loopback port {port} is an active CDP debugging endpoint"
            )));
        }
        if !is_ip_allowed_for_browser(ip, allow_localhost) {
            return Err(ToolError::Containment(format!(
                "Browser SSRF blocked: target IP {ip} is not allowed (allow_localhost={allow_localhost})"
            )));
        }
        return Ok(vec![SocketAddr::new(ip, port)]);
    }

    let resolved = tokio::select! {
        biased;
        () = cancel.cancelled() => return Err(ToolError::Cancelled),
        res = lookup(lookup_host.to_string(), port) => {
            res.map_err(|err| ToolError::Execution(format!("DNS resolution failed for \"{trimmed}\": {err}")))?
        }
    };

    if resolved.is_empty() {
        return Err(ToolError::Execution(format!(
            "DNS resolution returned no addresses for \"{trimmed}\""
        )));
    }

    for addr in &resolved {
        if addr.ip().is_loopback() && is_active_cdp_port(port) {
            return Err(ToolError::Containment(format!(
                "Browser SSRF blocked: \"{trimmed}\" resolved to loopback port {port} (active CDP debugging endpoint)"
            )));
        }
        if !is_ip_allowed_for_browser(addr.ip(), allow_localhost) {
            return Err(ToolError::Containment(format!(
                "Browser SSRF blocked: \"{trimmed}\" resolved to restricted IP {} (allow_localhost={allow_localhost})",
                addr.ip()
            )));
        }
    }

    Ok(resolved)
}

pub async fn validate_and_resolve_browser_target(
    host: &str,
    port: u16,
    allow_localhost: bool,
    cancel: &CancellationToken,
) -> Result<Vec<SocketAddr>, ToolError> {
    validate_and_resolve_browser_target_with(
        host,
        port,
        allow_localhost,
        cancel,
        |h, p| async move {
            let iter = tokio::net::lookup_host((h.as_str(), p)).await?;
            Ok(iter.collect())
        },
    )
    .await
}

pub async fn validate_and_resolve_browser_url(
    raw_url: &str,
    allow_localhost: bool,
    cancel: &CancellationToken,
) -> Result<(Url, Vec<SocketAddr>), ToolError> {
    let trimmed = raw_url.trim();
    if trimmed.is_empty() {
        return Err(ToolError::InvalidInput("URL cannot be empty".to_string()));
    }
    let parsed = Url::parse(trimmed)
        .map_err(|err| ToolError::InvalidInput(format!("invalid URL \"{trimmed}\": {err}")))?;

    match parsed.scheme() {
        "http" | "https" => {}
        scheme => {
            return Err(ToolError::Containment(format!(
                "Browser blocked non-HTTP scheme \"{scheme}\": only http:// and https:// are permitted"
            )));
        }
    }

    let host = parsed
        .host_str()
        .filter(|h| !h.is_empty())
        .ok_or_else(|| ToolError::InvalidInput("URL must contain a host".to_string()))?;

    let port = parsed
        .port_or_known_default()
        .ok_or_else(|| ToolError::InvalidInput("URL has no known port".to_string()))?;

    let addrs = validate_and_resolve_browser_target(host, port, allow_localhost, cancel).await?;
    Ok((parsed, addrs))
}

pub async fn validate_browser_url(
    raw_url: &str,
    allow_localhost: bool,
    cancel: &CancellationToken,
) -> Result<Url, ToolError> {
    let (parsed, _) = validate_and_resolve_browser_url(raw_url, allow_localhost, cancel).await?;
    Ok(parsed)
}
