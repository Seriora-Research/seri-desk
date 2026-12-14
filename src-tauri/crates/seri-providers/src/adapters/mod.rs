pub mod anthropic;
pub mod google;
pub mod openai_chat;
pub mod openai_responses;

use std::collections::{BTreeMap, VecDeque};

use futures_util::stream::{self, BoxStream, StreamExt};
use reqwest::header::{HeaderName, HeaderValue};
use reqwest::{Client, RequestBuilder, Response, StatusCode};
use serde_json::{Map, Value};
use tokio_util::sync::CancellationToken;

use crate::error::ProviderError;
use crate::stall::open_stream_with_first_byte_retry;
use crate::stream::{SseEvent, SseParser, StreamChunk, StreamRequest};
use crate::types::ProtocolAdapterKind;

const USER_AGENT: &str = concat!("seri-desk/", env!("CARGO_PKG_VERSION"));

const CONTEXT_OVERFLOW_PATTERNS: &[&str] = &[
    "context_length_exceeded",
    "context length exceeded",
    "maximum context length",
    "prompt is too long",
    "input is too long",
    "too many tokens",
    "token count exceeds",
    "exceeds the maximum number of tokens",
    "exceeds the model's maximum",
    "exceeds context window",
    "request_too_large",
    "request too large",
    "payload too large",
];

const HOSTED_QUOTA_CODES: &[&str] = &["allowance_exhausted", "free_daily_cap", "paid_daily_cap"];

#[derive(Debug, Clone)]
pub struct ProviderClient {
    http: Client,
}

impl ProviderClient {
    pub fn new() -> Result<Self, ProviderError> {
        let http = Client::builder()
            .user_agent(USER_AGENT)
            .tcp_nodelay(true)
            .build()
            .map_err(|err| ProviderError::Http(format!("failed to build HTTP client: {err}")))?;
        Ok(Self { http })
    }

    pub fn with_http_client(http: Client) -> Self {
        Self { http }
    }

    pub fn http_client(&self) -> &Client {
        &self.http
    }

    pub async fn stream(
        &self,
        adapter: ProtocolAdapterKind,
        req: StreamRequest,
        cancel: CancellationToken,
    ) -> Result<BoxStream<'static, Result<StreamChunk, ProviderError>>, ProviderError> {
        let stall = req.stall;
        let http = self.http.clone();

        open_stream_with_first_byte_retry(
            move |attempt_cancel| {
                let http = http.clone();
                let req = req.clone();
                async move {
                    match adapter {
                        ProtocolAdapterKind::OpenAiChatCompat => {
                            let builder = openai_chat::build_request(&http, &req)?;
                            let response = send_request(builder, &attempt_cancel).await?;
                            Ok(drive_sse_response(
                                response,
                                openai_chat::OpenAiChatDecoder::default(),
                                attempt_cancel,
                            ))
                        }
                        ProtocolAdapterKind::OpenAiResponses => {
                            let builder = openai_responses::build_request(&http, &req)?;
                            let response = send_request(builder, &attempt_cancel).await?;
                            Ok(drive_sse_response(
                                response,
                                openai_responses::OpenAiResponsesDecoder::new(
                                    req.capabilities.needs_refusal_recovery,
                                ),
                                attempt_cancel,
                            ))
                        }
                        ProtocolAdapterKind::AnthropicMessages => {
                            let builder = anthropic::build_request(&http, &req)?;
                            let response = send_request(builder, &attempt_cancel).await?;
                            Ok(drive_sse_response(
                                response,
                                anthropic::AnthropicDecoder::default(),
                                attempt_cancel,
                            ))
                        }
                        ProtocolAdapterKind::GoogleGemini => {
                            let builder = google::build_request(&http, &req)?;
                            let response = send_request(builder, &attempt_cancel).await?;
                            Ok(drive_sse_response(
                                response,
                                google::GoogleGeminiDecoder::default(),
                                attempt_cancel,
                            ))
                        }
                    }
                }
            },
            stall,
            cancel,
        )
        .await
    }
}

pub fn parse_openrouter_affordable_tokens(body: &str) -> Option<u32> {
    if let Ok(parsed) = serde_json::from_str::<Value>(body) {
        if let Some(code) = parsed.get("code").and_then(Value::as_str) {
            if HOSTED_QUOTA_CODES.contains(&code) {
                return None;
            }
        }
    }

    let lower = body.to_ascii_lowercase();
    let needle = "can only afford";
    let mut search_from = 0;

    while let Some(pos) = lower[search_from..].find(needle) {
        let after = &lower[search_from + pos + needle.len()..];
        let trimmed = after.trim_start_matches(|ch: char| ch.is_ascii_whitespace());
        let digits_len = trimmed.bytes().take_while(|b| b.is_ascii_digit()).count();
        if digits_len > 0 {
            if let Ok(tokens) = trimmed[..digits_len].parse::<u32>() {
                if tokens >= 1 {
                    return Some(tokens);
                }
            }
        }
        search_from += pos + needle.len();
    }

    None
}

pub(crate) fn classify_http_error(status: StatusCode, body: &str) -> ProviderError {
    let code = status.as_u16();
    let message = extract_error_message(body, code);

    match code {
        401 | 403 => ProviderError::Auth {
            status: code,
            message,
        },
        402 => ProviderError::InsufficientCredits {
            affordable_output_tokens: parse_openrouter_affordable_tokens(body),
            message,
        },
        413 => ProviderError::ContextOverflow(message),
        400 | 422 if is_context_overflow_body(body) => ProviderError::ContextOverflow(message),
        _ => ProviderError::HttpStatus {
            status: code,
            message,
        },
    }
}

fn is_context_overflow_body(body: &str) -> bool {
    let lower = body.to_ascii_lowercase();
    CONTEXT_OVERFLOW_PATTERNS
        .iter()
        .any(|pattern| lower.contains(pattern))
}

pub(crate) fn extract_error_message(body: &str, status: u16) -> String {
    if let Ok(value) = serde_json::from_str::<Value>(body) {
        if let Some(msg) = value
            .get("error")
            .and_then(|err| err.get("message").or(Some(err)))
            .and_then(Value::as_str)
            .filter(|s| !s.trim().is_empty())
        {
            return msg.trim().to_string();
        }
        if let Some(msg) = value
            .get("message")
            .and_then(Value::as_str)
            .filter(|s| !s.trim().is_empty())
        {
            return msg.trim().to_string();
        }
    }

    let trimmed = body.trim();
    if trimmed.is_empty() {
        format!("HTTP {status}")
    } else if trimmed.len() > 512 {
        format!("{}...", &trimmed[..512])
    } else {
        trimmed.to_string()
    }
}

pub(crate) fn join_endpoint(base_url: &str, path: &str) -> String {
    format!(
        "{}/{}",
        base_url.trim_end_matches('/'),
        path.trim_start_matches('/')
    )
}

pub(crate) fn apply_extra_headers(
    mut builder: RequestBuilder,
    extra_headers: &BTreeMap<String, String>,
) -> Result<RequestBuilder, ProviderError> {
    for (key, value) in extra_headers {
        let header_name = HeaderName::from_bytes(key.as_bytes()).map_err(|err| {
            ProviderError::InvalidRoute(format!("invalid header name '{key}': {err}"))
        })?;
        let header_value = HeaderValue::from_str(value).map_err(|err| {
            ProviderError::InvalidRoute(format!("invalid header value for '{key}': {err}"))
        })?;
        builder = builder.header(header_name, header_value);
    }
    Ok(builder)
}

pub(crate) fn merge_json_object(target: &mut Map<String, Value>, extra: Value) {
    if let Value::Object(map) = extra {
        for (key, value) in map {
            target.insert(key, value);
        }
    }
}

pub(crate) fn parse_tool_arguments(raw: &str) -> Value {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Value::Object(Map::new());
    }
    serde_json::from_str(trimmed).unwrap_or_else(|_| Value::String(raw.to_string()))
}

const VOLATILE_ENV_MARKER: &str = "\n\n# Environment\n";

/// Splits a tiered system prompt into `(stable_prefix, optional_volatile_suffix)` at the
/// `# Environment` boundary so cache breakpoints pin only the immutable prefix.
pub(crate) fn split_system_prompt_for_cache(system: &str) -> (&str, Option<&str>) {
    if let Some(idx) = system.find(VOLATILE_ENV_MARKER) {
        let stable = system[..idx].trim_end();
        let volatile = system[idx + 2..].trim();
        if !stable.is_empty() && !volatile.is_empty() {
            return (stable, Some(volatile));
        }
    }
    (system, None)
}

/// Derives a deterministic `prompt_cache_key` for OpenAI prompt caching that remains stable
/// across turns even when volatile environment metadata changes.
pub(crate) fn derive_openai_prompt_cache_key(req: &StreamRequest) -> String {
    use sha2::{Digest, Sha256};

    if let Some(sid) = req
        .openrouter
        .as_ref()
        .and_then(|o| o.session_id.as_deref())
        .or_else(|| {
            req.extra_headers
                .iter()
                .find(|(k, _)| k.eq_ignore_ascii_case("session_id"))
                .map(|(_, v)| v.as_str())
        })
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        return format!("seri-{sid}");
    }

    let mut hasher = Sha256::new();
    hasher.update(req.provider_id.as_bytes());
    hasher.update(b"\0");
    hasher.update(req.model_id.as_bytes());
    hasher.update(b"\0");
    if let Some(system) = req.system_prompt.as_deref() {
        let (stable, _) = split_system_prompt_for_cache(system);
        hasher.update(stable.as_bytes());
    }
    let digest = hasher.finalize();
    let mut hex = String::with_capacity(24);
    for byte in &digest[..12] {
        use std::fmt::Write as _;
        let _ = write!(&mut hex, "{byte:02x}");
    }
    format!("seri-{hex}")
}

pub(crate) trait SseDecoder: Send + 'static {
    fn decode_event(
        &mut self,
        event: SseEvent,
        out: &mut VecDeque<Result<StreamChunk, ProviderError>>,
    ) -> bool;

    fn finish(&mut self, out: &mut VecDeque<Result<StreamChunk, ProviderError>>);
}

async fn send_request(
    builder: RequestBuilder,
    cancel: &CancellationToken,
) -> Result<Response, ProviderError> {
    if cancel.is_cancelled() {
        return Err(ProviderError::Cancelled);
    }

    let response = tokio::select! {
        biased;
        () = cancel.cancelled() => return Err(ProviderError::Cancelled),
        result = builder.send() => result.map_err(|err| ProviderError::Http(err.to_string()))?,
    };

    if response.status().is_success() {
        return Ok(response);
    }

    let status = response.status();
    let body = tokio::select! {
        biased;
        () = cancel.cancelled() => return Err(ProviderError::Cancelled),
        result = response.text() => result.unwrap_or_default(),
    };
    Err(classify_http_error(status, &body))
}

struct SseDriverState<S, D: SseDecoder> {
    byte_stream: S,
    parser: SseParser,
    decoder: D,
    pending: VecDeque<Result<StreamChunk, ProviderError>>,
    cancel: CancellationToken,
    eof_flushed: bool,
    stopped: bool,
}

pub(crate) fn drive_sse_response<D: SseDecoder>(
    response: Response,
    decoder: D,
    cancel: CancellationToken,
) -> BoxStream<'static, Result<StreamChunk, ProviderError>> {
    let state = SseDriverState {
        byte_stream: Box::pin(response.bytes_stream()),
        parser: SseParser::new(),
        decoder,
        pending: VecDeque::new(),
        cancel,
        eof_flushed: false,
        stopped: false,
    };

    stream::unfold(state, |mut state| async move {
        loop {
            if let Some(item) = state.pending.pop_front() {
                if item.is_err() {
                    state.stopped = true;
                }
                return Some((item, state));
            }
            if state.stopped {
                return None;
            }
            if state.cancel.is_cancelled() {
                state.stopped = true;
                return Some((Err(ProviderError::Cancelled), state));
            }
            if state.eof_flushed {
                return None;
            }

            let next_bytes = tokio::select! {
                biased;
                () = state.cancel.cancelled() => {
                    state.stopped = true;
                    return Some((Err(ProviderError::Cancelled), state));
                }
                chunk = state.byte_stream.next() => chunk,
            };

            match next_bytes {
                Some(Ok(bytes)) => {
                    for event in state.parser.push_bytes(bytes.as_ref()) {
                        let stop = state.decoder.decode_event(event, &mut state.pending);
                        if stop {
                            state.eof_flushed = true;
                            break;
                        }
                    }
                }
                Some(Err(err)) => {
                    state.stopped = true;
                    return Some((Err(ProviderError::Http(err.to_string())), state));
                }
                None => {
                    state.eof_flushed = true;
                    let mut stop = false;
                    for event in state.parser.finish() {
                        if state.decoder.decode_event(event, &mut state.pending) {
                            stop = true;
                            break;
                        }
                    }
                    if !stop {
                        state.decoder.finish(&mut state.pending);
                    }
                }
            }
        }
    })
    .boxed()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_openrouter_affordable_tokens_extracts_positive_integer_and_rejects_noise() {
        assert_eq!(
            parse_openrouter_affordable_tokens(
                r#"{"error":{"message":"You requested up to 16384 tokens, but can only afford 2048."}}"#
            ),
            Some(2048)
        );
        assert_eq!(
            parse_openrouter_affordable_tokens("Can Only Afford   512 tokens"),
            Some(512)
        );
        assert_eq!(
            parse_openrouter_affordable_tokens("can only afford 0"),
            None
        );
        assert_eq!(
            parse_openrouter_affordable_tokens("insufficient credits"),
            None
        );
        assert_eq!(
            parse_openrouter_affordable_tokens(
                r#"{"code":"allowance_exhausted","message":"can only afford 100"}"#
            ),
            None
        );
    }

    #[test]
    fn classify_http_error_maps_auth_credits_context_overflow_and_generic_status() {
        assert!(matches!(
            classify_http_error(
                StatusCode::UNAUTHORIZED,
                r#"{"error":{"message":"bad key"}}"#
            ),
            ProviderError::Auth { status: 401, .. }
        ));
        assert!(matches!(
            classify_http_error(StatusCode::FORBIDDEN, "forbidden"),
            ProviderError::Auth { status: 403, .. }
        ));
        assert!(matches!(
            classify_http_error(
                StatusCode::PAYMENT_REQUIRED,
                r#"{"error":{"message":"You requested 8000 tokens, but can only afford 1024."}}"#
            ),
            ProviderError::InsufficientCredits {
                affordable_output_tokens: Some(1024),
                ..
            }
        ));
        assert!(matches!(
            classify_http_error(
                StatusCode::BAD_REQUEST,
                r#"{"error":{"code":"context_length_exceeded","message":"prompt is too long"}}"#
            ),
            ProviderError::ContextOverflow(_)
        ));
        assert!(matches!(
            classify_http_error(StatusCode::PAYLOAD_TOO_LARGE, "too big"),
            ProviderError::ContextOverflow(_)
        ));
        assert!(matches!(
            classify_http_error(StatusCode::INTERNAL_SERVER_ERROR, "oops"),
            ProviderError::HttpStatus { status: 500, .. }
        ));
    }
}
