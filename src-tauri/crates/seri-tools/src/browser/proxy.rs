use std::collections::HashMap;
use std::future::Future;
use std::io::{self, Cursor};
use std::net::SocketAddr;
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex as StdMutex};
use std::time::{Duration, Instant};

use tokio::io::{AsyncBufReadExt, AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt, BufReader};
use tokio::net::{TcpListener, TcpStream};
use tokio_util::sync::CancellationToken;
use url::Url;

use crate::browser::safety::{
    is_active_cdp_port, is_blocked_metadata_host, is_ip_allowed_for_browser,
    validate_and_resolve_browser_target_with,
};
use crate::error::ToolError;

pub const PINNED_DNS_CACHE_TTL: Duration = Duration::from_secs(30);
const PINNED_DNS_CACHE_MAX_ENTRIES: usize = 512;
const MAX_HTTP_HEADER_BYTES: usize = 64 * 1024;
const PROXY_CONNECT_TIMEOUT: Duration = Duration::from_secs(15);
const PROXY_READ_HEAD_TIMEOUT: Duration = Duration::from_secs(15);

pub(crate) type HostLookupFn = Arc<
    dyn Fn(String, u16) -> Pin<Box<dyn Future<Output = io::Result<Vec<SocketAddr>>> + Send>>
        + Send
        + Sync,
>;

fn system_host_lookup() -> HostLookupFn {
    Arc::new(|host, port| {
        Box::pin(async move {
            let addrs = tokio::net::lookup_host((host.as_str(), port)).await?;
            Ok(addrs.collect())
        })
    })
}

struct CachedPinnedAddrs {
    addrs: Vec<SocketAddr>,
    expires_at: Instant,
}

type CacheKey = (String, u16, bool);

/// Local IP-pinned DNS resolver with a short TTL (`<= 30s`) used exclusively by
/// `BrowserProxyHandle`. Never caches blocked/private results and always re-checks
/// active CDP ports and `allow_localhost` on every hit.
struct PinnedDnsResolver {
    cache: StdMutex<HashMap<CacheKey, CachedPinnedAddrs>>,
    self_proxy_port: u16,
    ttl: Duration,
    lookup: HostLookupFn,
}

impl PinnedDnsResolver {
    fn new(self_proxy_port: u16, ttl: Duration, lookup: HostLookupFn) -> Self {
        Self {
            cache: StdMutex::new(HashMap::new()),
            self_proxy_port,
            ttl: ttl.min(PINNED_DNS_CACHE_TTL),
            lookup,
        }
    }

    async fn resolve_and_validate(
        &self,
        host: &str,
        port: u16,
        allow_localhost: bool,
        cancel: &CancellationToken,
    ) -> Result<Vec<SocketAddr>, ToolError> {
        let trimmed = host.trim();
        if trimmed.is_empty() {
            return Err(ToolError::InvalidInput(
                "Proxy target must contain a host".to_string(),
            ));
        }
        if port == 0 {
            return Err(ToolError::InvalidInput(
                "Proxy target port must be non-zero".to_string(),
            ));
        }

        let lookup_host = trimmed.trim_start_matches('[').trim_end_matches(']');
        let host_lower = lookup_host.trim_end_matches('.').to_ascii_lowercase();

        if is_blocked_metadata_host(&host_lower) {
            return Err(ToolError::Containment(format!(
                "Browser proxy SSRF blocked: cloud metadata host \"{trimmed}\" is forbidden"
            )));
        }

        if host_lower == "localhost" && (is_active_cdp_port(port) || port == self.self_proxy_port) {
            return Err(ToolError::Containment(format!(
                "Browser proxy SSRF blocked: loopback port {port} is a protected internal endpoint"
            )));
        }

        let cache_key = (host_lower.clone(), port, allow_localhost);
        let cached = self.cache.lock().ok().and_then(|cache| {
            cache
                .get(&cache_key)
                .filter(|entry| Instant::now() < entry.expires_at)
                .map(|entry| entry.addrs.clone())
        });

        if let Some(addrs) = cached {
            for addr in &addrs {
                if addr.ip().is_loopback()
                    && (is_active_cdp_port(addr.port()) || addr.port() == self.self_proxy_port)
                {
                    self.evict(&cache_key);
                    return Err(ToolError::Containment(format!(
                        "Browser proxy SSRF blocked: loopback port {} is a protected internal endpoint",
                        addr.port()
                    )));
                }
                if !is_ip_allowed_for_browser(addr.ip(), allow_localhost) {
                    self.evict(&cache_key);
                    return Err(ToolError::Containment(format!(
                        "Browser proxy SSRF blocked: target IP {} is not allowed (allow_localhost={allow_localhost})",
                        addr.ip()
                    )));
                }
            }
            return Ok(addrs);
        }

        let lookup = Arc::clone(&self.lookup);
        let addrs = validate_and_resolve_browser_target_with(
            trimmed,
            port,
            allow_localhost,
            cancel,
            move |h, p| lookup(h, p),
        )
        .await?;

        for addr in &addrs {
            if addr.ip().is_loopback() && addr.port() == self.self_proxy_port {
                return Err(ToolError::Containment(format!(
                    "Browser proxy SSRF blocked: loopback port {} is the local browser proxy",
                    addr.port()
                )));
            }
        }

        if !self.ttl.is_zero() {
            if let Ok(mut cache) = self.cache.lock() {
                let now = Instant::now();
                if cache.len() >= PINNED_DNS_CACHE_MAX_ENTRIES {
                    cache.retain(|_, v| now < v.expires_at);
                    if cache.len() >= PINNED_DNS_CACHE_MAX_ENTRIES {
                        if let Some(oldest_key) = cache
                            .iter()
                            .min_by_key(|(_, v)| v.expires_at)
                            .map(|(k, _)| k.clone())
                        {
                            cache.remove(&oldest_key);
                        }
                    }
                }
                cache.insert(
                    cache_key,
                    CachedPinnedAddrs {
                        addrs: addrs.clone(),
                        expires_at: now + self.ttl,
                    },
                );
            }
        }

        Ok(addrs)
    }

    fn evict(&self, key: &CacheKey) {
        if let Ok(mut cache) = self.cache.lock() {
            cache.remove(key);
        }
    }
}

/// Lightweight local Rust HTTP & HTTPS `CONNECT` proxy bound to `127.0.0.1:0`
/// enforcing SSRF rails and IP-pinned outbound dialing for Chromium sessions.
pub struct BrowserProxyHandle {
    port: u16,
    allow_localhost: Arc<AtomicBool>,
    shutdown: CancellationToken,
}

impl BrowserProxyHandle {
    pub async fn start(allow_localhost: bool) -> Result<Self, ToolError> {
        Self::start_with_resolver(allow_localhost, PINNED_DNS_CACHE_TTL, system_host_lookup()).await
    }

    pub(crate) async fn start_with_resolver(
        allow_localhost: bool,
        ttl: Duration,
        lookup: HostLookupFn,
    ) -> Result<Self, ToolError> {
        let listener = TcpListener::bind(("127.0.0.1", 0)).await.map_err(|err| {
            ToolError::Execution(format!("Failed binding local browser proxy: {err}"))
        })?;
        let port = listener
            .local_addr()
            .map_err(|err| {
                ToolError::Execution(format!("Failed reading local browser proxy address: {err}"))
            })?
            .port();

        let allow_localhost_flag = Arc::new(AtomicBool::new(allow_localhost));
        let shutdown = CancellationToken::new();
        let resolver = Arc::new(PinnedDnsResolver::new(port, ttl, lookup));

        let accept_shutdown = shutdown.clone();
        let accept_allow_localhost = Arc::clone(&allow_localhost_flag);
        tokio::spawn(async move {
            loop {
                let accepted = tokio::select! {
                    biased;
                    () = accept_shutdown.cancelled() => break,
                    res = listener.accept() => res,
                };
                let Ok((stream, _peer)) = accepted else {
                    break;
                };
                let _ = stream.set_nodelay(true);
                let conn_resolver = Arc::clone(&resolver);
                let conn_allow_localhost = Arc::clone(&accept_allow_localhost);
                let conn_shutdown = accept_shutdown.clone();
                tokio::spawn(async move {
                    let _ = handle_proxy_connection(
                        stream,
                        conn_resolver,
                        conn_allow_localhost,
                        conn_shutdown,
                    )
                    .await;
                });
            }
        });

        Ok(Self {
            port,
            allow_localhost: allow_localhost_flag,
            shutdown,
        })
    }

    pub fn port(&self) -> u16 {
        self.port
    }

    pub fn proxy_server_arg(&self) -> String {
        format!("http://127.0.0.1:{}", self.port)
    }

    pub fn set_allow_localhost(&self, allow_localhost: bool) {
        self.allow_localhost
            .store(allow_localhost, Ordering::SeqCst);
    }

    pub fn shutdown(&self) {
        self.shutdown.cancel();
    }
}

impl Drop for BrowserProxyHandle {
    fn drop(&mut self) {
        self.shutdown();
    }
}

async fn handle_proxy_connection(
    mut client: TcpStream,
    resolver: Arc<PinnedDnsResolver>,
    allow_localhost: Arc<AtomicBool>,
    shutdown: CancellationToken,
) -> io::Result<()> {
    let Some((head, leftover)) = read_http_head(&mut client, &shutdown).await? else {
        return Ok(());
    };

    let head_str = match std::str::from_utf8(&head) {
        Ok(s) => s,
        Err(_) => {
            write_error_response(
                &mut client,
                "400 Bad Request",
                "Invalid HTTP request encoding",
            )
            .await?;
            return Ok(());
        }
    };

    let mut lines = head_str.split("\r\n");
    let Some(request_line) = lines.next() else {
        write_error_response(&mut client, "400 Bad Request", "Empty HTTP request").await?;
        return Ok(());
    };
    let mut parts = request_line.split_whitespace();
    let (Some(method), Some(target), Some(version)) = (parts.next(), parts.next(), parts.next())
    else {
        write_error_response(
            &mut client,
            "400 Bad Request",
            "Malformed HTTP request line",
        )
        .await?;
        return Ok(());
    };

    let allow_local = allow_localhost.load(Ordering::SeqCst);

    if method.eq_ignore_ascii_case("CONNECT") {
        let Some((host, port)) = parse_connect_authority(target) else {
            write_error_response(
                &mut client,
                "400 Bad Request",
                "Malformed CONNECT authority",
            )
            .await?;
            return Ok(());
        };

        let addrs = match resolver
            .resolve_and_validate(&host, port, allow_local, &shutdown)
            .await
        {
            Ok(addrs) => addrs,
            Err(err) => {
                write_error_response(&mut client, "403 Forbidden", &err.to_string()).await?;
                return Ok(());
            }
        };

        let mut upstream =
            match connect_pinned_addrs(&addrs, PROXY_CONNECT_TIMEOUT, &shutdown).await {
                Ok(stream) => stream,
                Err(err) => {
                    write_error_response(
                        &mut client,
                        "502 Bad Gateway",
                        &format!("Upstream connect failed: {err}"),
                    )
                    .await?;
                    return Ok(());
                }
            };

        client
            .write_all(b"HTTP/1.1 200 Connection Established\r\n\r\n")
            .await?;
        client.flush().await?;
        if !leftover.is_empty() {
            upstream.write_all(&leftover).await?;
            upstream.flush().await?;
        }

        tokio::select! {
            biased;
            () = shutdown.cancelled() => {}
            _ = tokio::io::copy_bidirectional(&mut client, &mut upstream) => {}
        }
        return Ok(());
    }

    // Plain HTTP proxy request (must use http:// scheme).
    let parsed_url = match Url::parse(target) {
        Ok(url) => url,
        Err(_) => {
            write_error_response(
                &mut client,
                "400 Bad Request",
                "Expected absolute http:// proxy URI",
            )
            .await?;
            return Ok(());
        }
    };

    if parsed_url.scheme() != "http" {
        write_error_response(
            &mut client,
            "403 Forbidden",
            &format!(
                "Browser proxy blocked non-HTTP scheme \"{}\"",
                parsed_url.scheme()
            ),
        )
        .await?;
        return Ok(());
    }

    let Some(host) = parsed_url.host_str().filter(|h| !h.is_empty()) else {
        write_error_response(&mut client, "400 Bad Request", "URL missing host").await?;
        return Ok(());
    };
    let port = parsed_url.port_or_known_default().unwrap_or(80);

    let addrs = match resolver
        .resolve_and_validate(host, port, allow_local, &shutdown)
        .await
    {
        Ok(addrs) => addrs,
        Err(err) => {
            write_error_response(&mut client, "403 Forbidden", &err.to_string()).await?;
            return Ok(());
        }
    };

    let mut upstream = match connect_pinned_addrs(&addrs, PROXY_CONNECT_TIMEOUT, &shutdown).await {
        Ok(stream) => stream,
        Err(err) => {
            write_error_response(
                &mut client,
                "502 Bad Gateway",
                &format!("Upstream connect failed: {err}"),
            )
            .await?;
            return Ok(());
        }
    };

    let mut has_host_header = false;
    let mut is_chunked = false;
    let mut content_length: Option<u64> = None;
    let mut has_upgrade = false;
    let mut connection_has_upgrade = false;
    let mut forwarded_headers: Vec<&str> = Vec::new();

    for line in lines {
        if line.is_empty() {
            break;
        }
        if let Some((name, value)) = line.split_once(':') {
            let name_trimmed = name.trim();
            let val_trimmed = value.trim();
            if name_trimmed.eq_ignore_ascii_case("proxy-connection")
                || name_trimmed.eq_ignore_ascii_case("proxy-authorization")
                || name_trimmed.eq_ignore_ascii_case("proxy-authenticate")
                || name_trimmed.eq_ignore_ascii_case("keep-alive")
            {
                continue;
            }
            if name_trimmed.eq_ignore_ascii_case("host") {
                has_host_header = true;
            } else if name_trimmed.eq_ignore_ascii_case("transfer-encoding")
                && val_trimmed.to_ascii_lowercase().contains("chunked")
            {
                is_chunked = true;
            } else if name_trimmed.eq_ignore_ascii_case("content-length") {
                if let Ok(len) = val_trimmed.parse::<u64>() {
                    content_length = Some(len);
                }
            } else if name_trimmed.eq_ignore_ascii_case("upgrade") {
                has_upgrade = true;
            } else if name_trimmed.eq_ignore_ascii_case("connection") {
                if val_trimmed.to_ascii_lowercase().contains("upgrade") {
                    connection_has_upgrade = true;
                }
                // Drop client Connection header unless upgrading.
                continue;
            }
            forwarded_headers.push(line);
        }
    }

    let is_upgrade = has_upgrade && connection_has_upgrade;
    let mut origin_target = parsed_url.path().to_string();
    if origin_target.is_empty() {
        origin_target.push('/');
    }
    if let Some(query) = parsed_url.query() {
        origin_target.push('?');
        origin_target.push_str(query);
    }

    let mut req_buf = String::with_capacity(head.len() + 64);
    req_buf.push_str(method);
    req_buf.push(' ');
    req_buf.push_str(&origin_target);
    req_buf.push(' ');
    req_buf.push_str(version);
    req_buf.push_str("\r\n");

    if !has_host_header {
        if let Some(explicit_port) = parsed_url.port() {
            req_buf.push_str(&format!("Host: {host}:{explicit_port}\r\n"));
        } else {
            req_buf.push_str(&format!("Host: {host}\r\n"));
        }
    }

    for hdr in forwarded_headers {
        req_buf.push_str(hdr);
        req_buf.push_str("\r\n");
    }

    if is_upgrade {
        req_buf.push_str("Connection: Upgrade\r\n");
    } else {
        req_buf.push_str("Connection: close\r\n");
    }
    req_buf.push_str("\r\n");

    upstream.write_all(req_buf.as_bytes()).await?;

    if is_upgrade {
        if !leftover.is_empty() {
            upstream.write_all(&leftover).await?;
        }
        upstream.flush().await?;
        tokio::select! {
            biased;
            () = shutdown.cancelled() => {}
            _ = tokio::io::copy_bidirectional(&mut client, &mut upstream) => {}
        }
        return Ok(());
    }

    // Forward optional HTTP request body to upstream.
    if is_chunked {
        let mut reader = BufReader::new(Cursor::new(leftover).chain(&mut client));
        copy_chunked_body(&mut reader, &mut upstream).await?;
    } else if let Some(len) = content_length.filter(|l| *l > 0) {
        let mut reader = Cursor::new(leftover).chain(&mut client);
        copy_exact_len(&mut reader, &mut upstream, len).await?;
    }
    upstream.flush().await?;

    // Stream HTTP response(s) from upstream back to client.
    let is_head_method = method.eq_ignore_ascii_case("HEAD");
    let mut pending_resp_bytes = Vec::new();
    loop {
        let Some((resp_head, resp_leftover)) =
            read_http_head_with_prefix(&mut upstream, pending_resp_bytes, &shutdown).await?
        else {
            break;
        };

        let resp_info = parse_response_head(&resp_head);
        let rewritten_head = rewrite_response_head_close(&resp_head, resp_info.status);
        client.write_all(&rewritten_head).await?;
        client.write_all(b"\r\n\r\n").await?;

        // 1xx interim responses (e.g., 100 Continue) have no body and are followed by another head.
        if (100..200).contains(&resp_info.status) && resp_info.status != 101 {
            pending_resp_bytes = resp_leftover;
            continue;
        }

        if resp_info.status == 101 {
            if !resp_leftover.is_empty() {
                client.write_all(&resp_leftover).await?;
            }
            client.flush().await?;
            tokio::select! {
                biased;
                () = shutdown.cancelled() => {}
                _ = tokio::io::copy_bidirectional(&mut client, &mut upstream) => {}
            }
            break;
        }

        if is_head_method || resp_info.status == 204 || resp_info.status == 304 {
            client.flush().await?;
            break;
        }

        if resp_info.is_chunked {
            let mut reader = BufReader::new(Cursor::new(resp_leftover).chain(&mut upstream));
            copy_chunked_body(&mut reader, &mut client).await?;
        } else if let Some(len) = resp_info.content_length {
            let mut reader = Cursor::new(resp_leftover).chain(&mut upstream);
            copy_exact_len(&mut reader, &mut client, len).await?;
        } else {
            if !resp_leftover.is_empty() {
                client.write_all(&resp_leftover).await?;
            }
            tokio::select! {
                biased;
                () = shutdown.cancelled() => {}
                _ = tokio::io::copy(&mut upstream, &mut client) => {}
            }
        }
        client.flush().await?;
        break;
    }

    let _ = client.shutdown().await;
    Ok(())
}

struct ResponseHeadInfo {
    status: u16,
    is_chunked: bool,
    content_length: Option<u64>,
}

fn parse_response_head(head: &[u8]) -> ResponseHeadInfo {
    let text = String::from_utf8_lossy(head);
    let mut lines = text.split("\r\n");
    let status = lines
        .next()
        .and_then(|line| line.split_whitespace().nth(1))
        .and_then(|code| code.parse::<u16>().ok())
        .unwrap_or(200);

    let mut is_chunked = false;
    let mut content_length = None;
    for line in lines {
        if let Some((name, val)) = line.split_once(':') {
            let name_t = name.trim();
            let val_t = val.trim();
            if name_t.eq_ignore_ascii_case("transfer-encoding")
                && val_t.to_ascii_lowercase().contains("chunked")
            {
                is_chunked = true;
            } else if name_t.eq_ignore_ascii_case("content-length") {
                if let Ok(len) = val_t.parse::<u64>() {
                    content_length = Some(len);
                }
            }
        }
    }

    ResponseHeadInfo {
        status,
        is_chunked,
        content_length,
    }
}

fn rewrite_response_head_close(head: &[u8], status: u16) -> Vec<u8> {
    if status < 200 || status == 101 {
        return head.to_vec();
    }
    let text = String::from_utf8_lossy(head);
    let mut out = String::with_capacity(head.len() + 24);
    let mut lines = text.split("\r\n");
    if let Some(status_line) = lines.next() {
        out.push_str(status_line);
    }
    for line in lines {
        if let Some((name, _)) = line.split_once(':') {
            let name_t = name.trim();
            if name_t.eq_ignore_ascii_case("connection")
                || name_t.eq_ignore_ascii_case("proxy-connection")
                || name_t.eq_ignore_ascii_case("keep-alive")
            {
                continue;
            }
        }
        out.push_str("\r\n");
        out.push_str(line);
    }
    out.push_str("\r\nConnection: close");
    out.into_bytes()
}

fn parse_connect_authority(target: &str) -> Option<(String, u16)> {
    let trimmed = target.trim();
    if let Some(rest) = trimmed.strip_prefix('[') {
        let (host, port_part) = rest.split_once("]:")?;
        let port = port_part.parse::<u16>().ok()?;
        if host.is_empty() || port == 0 {
            return None;
        }
        return Some((host.to_string(), port));
    }
    let (host, port_part) = trimmed.rsplit_once(':')?;
    let port = port_part.parse::<u16>().ok()?;
    if host.is_empty() || host.contains(':') || port == 0 {
        return None;
    }
    Some((host.to_string(), port))
}

async fn connect_pinned_addrs(
    addrs: &[SocketAddr],
    timeout: Duration,
    shutdown: &CancellationToken,
) -> io::Result<TcpStream> {
    let mut last_err = io::Error::new(io::ErrorKind::AddrNotAvailable, "no pinned addresses");
    for addr in addrs {
        let connect_fut = tokio::time::timeout(timeout, TcpStream::connect(*addr));
        let res = tokio::select! {
            biased;
            () = shutdown.cancelled() => {
                return Err(io::Error::new(io::ErrorKind::Interrupted, "proxy shut down"));
            }
            res = connect_fut => res,
        };
        match res {
            Ok(Ok(stream)) => {
                let _ = stream.set_nodelay(true);
                return Ok(stream);
            }
            Ok(Err(err)) => last_err = err,
            Err(_) => {
                last_err = io::Error::new(io::ErrorKind::TimedOut, "upstream connect timed out");
            }
        }
    }
    Err(last_err)
}

async fn read_http_head<R: AsyncRead + Unpin>(
    reader: &mut R,
    shutdown: &CancellationToken,
) -> io::Result<Option<(Vec<u8>, Vec<u8>)>> {
    read_http_head_with_prefix(reader, Vec::new(), shutdown).await
}

async fn read_http_head_with_prefix<R: AsyncRead + Unpin>(
    reader: &mut R,
    mut buf: Vec<u8>,
    shutdown: &CancellationToken,
) -> io::Result<Option<(Vec<u8>, Vec<u8>)>> {
    let deadline = tokio::time::sleep(PROXY_READ_HEAD_TIMEOUT);
    tokio::pin!(deadline);

    let mut chunk = [0u8; 4096];
    loop {
        if let Some(pos) = find_header_end(&buf) {
            let leftover = buf.split_off(pos + 4);
            buf.truncate(pos);
            return Ok(Some((buf, leftover)));
        }
        if buf.len() >= MAX_HTTP_HEADER_BYTES {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "HTTP header exceeds maximum size",
            ));
        }
        let n = tokio::select! {
            biased;
            () = shutdown.cancelled() => return Ok(None),
            () = &mut deadline => {
                return Err(io::Error::new(io::ErrorKind::TimedOut, "HTTP header read timed out"));
            }
            res = reader.read(&mut chunk) => res?,
        };
        if n == 0 {
            return Ok(None);
        }
        buf.extend_from_slice(&chunk[..n]);
    }
}

fn find_header_end(buf: &[u8]) -> Option<usize> {
    buf.windows(4).position(|w| w == b"\r\n\r\n")
}

async fn copy_exact_len<R: AsyncRead + Unpin, W: AsyncWrite + Unpin>(
    reader: &mut R,
    writer: &mut W,
    mut remaining: u64,
) -> io::Result<()> {
    let mut buf = [0u8; 16 * 1024];
    while remaining > 0 {
        let to_read = (remaining as usize).min(buf.len());
        let n = reader.read(&mut buf[..to_read]).await?;
        if n == 0 {
            break;
        }
        writer.write_all(&buf[..n]).await?;
        remaining -= n as u64;
    }
    Ok(())
}

async fn copy_chunked_body<R: AsyncRead + Unpin, W: AsyncWrite + Unpin>(
    reader: &mut BufReader<R>,
    writer: &mut W,
) -> io::Result<()> {
    let mut line = String::new();
    loop {
        line.clear();
        let n = reader.read_line(&mut line).await?;
        if n == 0 {
            break;
        }
        writer.write_all(line.as_bytes()).await?;
        let size_hex = line.trim().split(';').next().unwrap_or("").trim();
        let chunk_size = u64::from_str_radix(size_hex, 16)
            .map_err(|_| io::Error::new(io::ErrorKind::InvalidData, "invalid chunk size"))?;
        if chunk_size == 0 {
            // Forward optional trailer headers until terminating CRLF.
            loop {
                line.clear();
                let tn = reader.read_line(&mut line).await?;
                if tn == 0 {
                    break;
                }
                writer.write_all(line.as_bytes()).await?;
                if line == "\r\n" || line == "\n" {
                    break;
                }
            }
            break;
        }
        copy_exact_len(reader, writer, chunk_size).await?;
        // Copy trailing CRLF after chunk payload.
        let mut crlf = [0u8; 2];
        reader.read_exact(&mut crlf).await?;
        writer.write_all(&crlf).await?;
    }
    Ok(())
}

async fn write_error_response<W: AsyncWrite + Unpin>(
    writer: &mut W,
    status: &str,
    body: &str,
) -> io::Result<()> {
    let resp = format!(
        "HTTP/1.1 {status}\r\nContent-Type: text/plain; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    writer.write_all(resp.as_bytes()).await?;
    writer.flush().await?;
    let _ = writer.shutdown().await;
    Ok(())
}
