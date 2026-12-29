use std::net::IpAddr;
use std::time::Duration;

use base64::Engine as _;
use reqwest::multipart::{Form, Part};
use reqwest::Client;
use serde::Deserialize;
use seri_tools::tools::web::build_ssrf_pinned_client;
use tokio_util::sync::CancellationToken;
use url::Url;

use crate::engines::TranscriptionOutput;
use crate::error::VoiceError;
use crate::types::{
    DEFAULT_CUSTOM_STT_MODEL, DEFAULT_GEMINI_STT_MODEL, DEFAULT_GROQ_STT_MODEL,
    DEFAULT_OPENAI_STT_MODEL, MAX_INITIAL_PROMPT_CHARS,
};

pub const OPENAI_API_BASE_URL: &str = "https://api.openai.com/v1";
pub const GROQ_API_BASE_URL: &str = "https://api.groq.com/openai/v1";
pub const GEMINI_API_BASE_URL: &str = "https://generativelanguage.googleapis.com";

const REMOTE_STT_TIMEOUT: Duration = Duration::from_secs(90);

#[derive(Debug, Deserialize)]
struct OpenAiTranscriptionResponse {
    #[serde(default)]
    text: String,
    #[serde(default)]
    language: Option<String>,
}

#[derive(Debug, Deserialize)]
struct GeminiGenerateResponse {
    #[serde(default)]
    candidates: Vec<GeminiCandidate>,
}

#[derive(Debug, Deserialize)]
struct GeminiCandidate {
    #[serde(default)]
    content: Option<GeminiContent>,
}

#[derive(Debug, Deserialize)]
struct GeminiContent {
    #[serde(default)]
    parts: Vec<GeminiPart>,
}

#[derive(Debug, Deserialize)]
struct GeminiPart {
    #[serde(default)]
    text: Option<String>,
}

fn is_loopback_host(host: &str) -> bool {
    let trimmed = host
        .trim_start_matches('[')
        .trim_end_matches(']')
        .trim_end_matches('.')
        .to_ascii_lowercase();
    if trimmed == "localhost" {
        return true;
    }
    trimmed.parse::<IpAddr>().is_ok_and(|ip| ip.is_loopback())
}

/// Validates a custom OpenAI-compatible STT base URL at the configuration boundary.
/// Local loopback hosts (`127.0.0.1`, `::1`, `localhost`) may use `http://` or `https://`;
/// remote hosts must use `https://`.
pub fn validate_custom_stt_base_url(raw: &str) -> Result<String, VoiceError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(VoiceError::invalid_endpoint(
            "Custom speech-to-text endpoint URL is required.",
        ));
    }
    if trimmed.chars().any(char::is_control) {
        return Err(VoiceError::invalid_endpoint(
            "Custom speech-to-text endpoint URL must not contain control characters.",
        ));
    }
    let parsed = Url::parse(trimmed)
        .map_err(|err| VoiceError::invalid_endpoint(format!("Invalid endpoint URL: {err}")))?;
    if !parsed.username().is_empty() || parsed.password().is_some() {
        return Err(VoiceError::invalid_endpoint(
            "Endpoint URL must not embed credentials. Store API keys in the key field instead.",
        ));
    }
    let host = parsed
        .host_str()
        .filter(|h| !h.is_empty())
        .ok_or_else(|| VoiceError::invalid_endpoint("Endpoint URL must include a host."))?;

    match parsed.scheme() {
        "https" => {}
        "http" if is_loopback_host(host) => {}
        "http" => {
            return Err(VoiceError::invalid_endpoint(
                "Remote speech-to-text endpoints must use https:// (plain http:// is only allowed for localhost/127.0.0.1).",
            ));
        }
        other => {
            return Err(VoiceError::invalid_endpoint(format!(
                "Unsupported endpoint scheme '{other}': only https:// (or http:// on loopback) is allowed."
            )));
        }
    }

    Ok(trimmed.trim_end_matches('/').to_string())
}

fn transcriptions_endpoint_url(base_url: &str) -> String {
    let trimmed = base_url.trim().trim_end_matches('/');
    if trimmed.ends_with("/audio/transcriptions") {
        trimmed.to_string()
    } else {
        format!("{trimmed}/audio/transcriptions")
    }
}

fn build_standard_http_client() -> Result<Client, VoiceError> {
    Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .connect_timeout(Duration::from_secs(15))
        .timeout(REMOTE_STT_TIMEOUT)
        .user_agent("SeriDesktop/0.2 (+https://seriora.ai)")
        .build()
        .map_err(|err| VoiceError::internal(format!("Failed to build HTTP client: {err}")))
}

pub async fn transcribe_openai(
    wav_bytes: Vec<u8>,
    api_key: &str,
    model: Option<&str>,
    language: Option<&str>,
    initial_prompt: Option<&str>,
    cancel: &CancellationToken,
) -> Result<TranscriptionOutput, VoiceError> {
    transcribe_openai_audio(
        wav_bytes,
        "audio.wav",
        "audio/wav",
        api_key,
        model,
        language,
        initial_prompt,
        cancel,
    )
    .await
}

#[allow(clippy::too_many_arguments)]
pub async fn transcribe_openai_audio(
    audio_bytes: Vec<u8>,
    filename: &str,
    mime_type: &str,
    api_key: &str,
    model: Option<&str>,
    language: Option<&str>,
    initial_prompt: Option<&str>,
    cancel: &CancellationToken,
) -> Result<TranscriptionOutput, VoiceError> {
    let client = build_standard_http_client()?;
    let model = model
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(DEFAULT_OPENAI_STT_MODEL);
    transcribe_openai_compat_audio_with_client(
        &client,
        &transcriptions_endpoint_url(OPENAI_API_BASE_URL),
        Some(api_key),
        model,
        audio_bytes,
        filename,
        mime_type,
        language,
        initial_prompt,
        "OpenAI",
        cancel,
    )
    .await
}

pub async fn transcribe_groq(
    wav_bytes: Vec<u8>,
    api_key: &str,
    model: Option<&str>,
    language: Option<&str>,
    initial_prompt: Option<&str>,
    cancel: &CancellationToken,
) -> Result<TranscriptionOutput, VoiceError> {
    transcribe_groq_audio(
        wav_bytes,
        "audio.wav",
        "audio/wav",
        api_key,
        model,
        language,
        initial_prompt,
        cancel,
    )
    .await
}

#[allow(clippy::too_many_arguments)]
pub async fn transcribe_groq_audio(
    audio_bytes: Vec<u8>,
    filename: &str,
    mime_type: &str,
    api_key: &str,
    model: Option<&str>,
    language: Option<&str>,
    initial_prompt: Option<&str>,
    cancel: &CancellationToken,
) -> Result<TranscriptionOutput, VoiceError> {
    let client = build_standard_http_client()?;
    let model = model
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(DEFAULT_GROQ_STT_MODEL);
    transcribe_openai_compat_audio_with_client(
        &client,
        &transcriptions_endpoint_url(GROQ_API_BASE_URL),
        Some(api_key),
        model,
        audio_bytes,
        filename,
        mime_type,
        language,
        initial_prompt,
        "Groq",
        cancel,
    )
    .await
}

pub async fn transcribe_custom_openai_compat(
    base_url: &str,
    api_key: Option<&str>,
    model: Option<&str>,
    wav_bytes: Vec<u8>,
    language: Option<&str>,
    initial_prompt: Option<&str>,
    cancel: &CancellationToken,
) -> Result<TranscriptionOutput, VoiceError> {
    transcribe_custom_openai_compat_audio(
        base_url,
        api_key,
        model,
        wav_bytes,
        "audio.wav",
        "audio/wav",
        language,
        initial_prompt,
        cancel,
    )
    .await
}

#[allow(clippy::too_many_arguments)]
pub async fn transcribe_custom_openai_compat_audio(
    base_url: &str,
    api_key: Option<&str>,
    model: Option<&str>,
    audio_bytes: Vec<u8>,
    filename: &str,
    mime_type: &str,
    language: Option<&str>,
    initial_prompt: Option<&str>,
    cancel: &CancellationToken,
) -> Result<TranscriptionOutput, VoiceError> {
    let validated_base = validate_custom_stt_base_url(base_url)?;
    let endpoint_url = transcriptions_endpoint_url(&validated_base);
    let (_parsed, pinned_client) =
        build_ssrf_pinned_client(&endpoint_url, true, REMOTE_STT_TIMEOUT, cancel)
            .await
            .map_err(|err| match err {
                seri_tools::ToolError::Cancelled => VoiceError::cancelled(),
                seri_tools::ToolError::Containment(msg)
                | seri_tools::ToolError::InvalidInput(msg) => VoiceError::invalid_endpoint(msg),
                other => VoiceError::network(other.to_string()),
            })?;

    let model = model
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(DEFAULT_CUSTOM_STT_MODEL);

    transcribe_openai_compat_audio_with_client(
        &pinned_client,
        &endpoint_url,
        api_key.map(str::trim).filter(|s| !s.is_empty()),
        model,
        audio_bytes,
        filename,
        mime_type,
        language,
        initial_prompt,
        "Custom STT",
        cancel,
    )
    .await
}

#[allow(clippy::too_many_arguments)]
pub async fn transcribe_openai_compat_with_client(
    client: &Client,
    endpoint_url: &str,
    api_key: Option<&str>,
    model: &str,
    wav_bytes: Vec<u8>,
    language: Option<&str>,
    initial_prompt: Option<&str>,
    provider_label: &str,
    cancel: &CancellationToken,
) -> Result<TranscriptionOutput, VoiceError> {
    transcribe_openai_compat_audio_with_client(
        client,
        endpoint_url,
        api_key,
        model,
        wav_bytes,
        "audio.wav",
        "audio/wav",
        language,
        initial_prompt,
        provider_label,
        cancel,
    )
    .await
}

#[allow(clippy::too_many_arguments)]
pub async fn transcribe_openai_compat_audio_with_client(
    client: &Client,
    endpoint_url: &str,
    api_key: Option<&str>,
    model: &str,
    audio_bytes: Vec<u8>,
    filename: &str,
    mime_type: &str,
    language: Option<&str>,
    initial_prompt: Option<&str>,
    provider_label: &str,
    cancel: &CancellationToken,
) -> Result<TranscriptionOutput, VoiceError> {
    let clean_mime = mime_type
        .split(';')
        .next()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("audio/ogg");
    let file_part = Part::bytes(audio_bytes)
        .file_name(filename.to_string())
        .mime_str(clean_mime)
        .map_err(|err| {
            VoiceError::internal(format!("Failed to build audio multipart part: {err}"))
        })?;

    let mut form = Form::new()
        .part("file", file_part)
        .text("model", model.to_string())
        .text("response_format", "json".to_string());

    if let Some(lang) = normalize_iso_language(language) {
        form = form.text("language", lang);
    }
    if let Some(prompt) = normalize_prompt(initial_prompt) {
        form = form.text("prompt", prompt);
    }

    let mut req = client.post(endpoint_url).multipart(form);
    if let Some(key) = api_key {
        req = req.bearer_auth(key);
    }

    let response = tokio::select! {
        biased;
        () = cancel.cancelled() => return Err(VoiceError::cancelled()),
        res = req.send() => {
            res.map_err(|err| VoiceError::network(format!("{provider_label} transcription request failed: {err}")))?
        }
    };

    let status = response.status();
    let body = tokio::select! {
        biased;
        () = cancel.cancelled() => return Err(VoiceError::cancelled()),
        res = response.text() => {
            res.map_err(|err| VoiceError::network(format!("Failed to read {provider_label} response: {err}")))?
        }
    };

    if !status.is_success() {
        return Err(map_http_provider_error(
            provider_label,
            status.as_u16(),
            &body,
        ));
    }

    let parsed: OpenAiTranscriptionResponse = serde_json::from_str(&body).map_err(|err| {
        VoiceError::provider(format!(
            "{provider_label} returned unexpected transcription payload: {err}"
        ))
    })?;

    Ok(TranscriptionOutput {
        text: parsed.text.trim().to_string(),
        detected_language: parsed.language.or_else(|| normalize_iso_language(language)),
    })
}

pub async fn transcribe_gemini(
    wav_bytes: Vec<u8>,
    api_key: &str,
    model: Option<&str>,
    language: Option<&str>,
    initial_prompt: Option<&str>,
    cancel: &CancellationToken,
) -> Result<TranscriptionOutput, VoiceError> {
    transcribe_gemini_audio(
        wav_bytes,
        "audio/wav",
        api_key,
        model,
        language,
        initial_prompt,
        cancel,
    )
    .await
}

#[allow(clippy::too_many_arguments)]
pub async fn transcribe_gemini_audio(
    audio_bytes: Vec<u8>,
    mime_type: &str,
    api_key: &str,
    model: Option<&str>,
    language: Option<&str>,
    initial_prompt: Option<&str>,
    cancel: &CancellationToken,
) -> Result<TranscriptionOutput, VoiceError> {
    let client = build_standard_http_client()?;
    transcribe_gemini_audio_with_base_url(
        &client,
        GEMINI_API_BASE_URL,
        audio_bytes,
        mime_type,
        api_key,
        model,
        language,
        initial_prompt,
        cancel,
    )
    .await
}

#[allow(clippy::too_many_arguments)]
pub async fn transcribe_gemini_with_base_url(
    client: &Client,
    base_url: &str,
    wav_bytes: Vec<u8>,
    api_key: &str,
    model: Option<&str>,
    language: Option<&str>,
    initial_prompt: Option<&str>,
    cancel: &CancellationToken,
) -> Result<TranscriptionOutput, VoiceError> {
    transcribe_gemini_audio_with_base_url(
        client,
        base_url,
        wav_bytes,
        "audio/wav",
        api_key,
        model,
        language,
        initial_prompt,
        cancel,
    )
    .await
}

#[allow(clippy::too_many_arguments)]
pub async fn transcribe_gemini_audio_with_base_url(
    client: &Client,
    base_url: &str,
    audio_bytes: Vec<u8>,
    mime_type: &str,
    api_key: &str,
    model: Option<&str>,
    language: Option<&str>,
    initial_prompt: Option<&str>,
    cancel: &CancellationToken,
) -> Result<TranscriptionOutput, VoiceError> {
    let model = model
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(DEFAULT_GEMINI_STT_MODEL);
    let model_clean = model.strip_prefix("models/").unwrap_or(model);
    let endpoint = format!(
        "{}/v1beta/models/{model_clean}:generateContent",
        base_url.trim_end_matches('/')
    );

    let clean_mime = mime_type
        .split(';')
        .next()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("audio/ogg");
    let instruction = build_gemini_transcription_prompt(language, initial_prompt);
    let audio_b64 = base64::engine::general_purpose::STANDARD.encode(&audio_bytes);
    let payload = serde_json::json!({
        "contents": [{
            "parts": [
                { "text": instruction },
                {
                    "inlineData": {
                        "mimeType": clean_mime,
                        "data": audio_b64
                    }
                }
            ]
        }],
        "generationConfig": {
            "temperature": 0.0
        }
    });

    let response = tokio::select! {
        biased;
        () = cancel.cancelled() => return Err(VoiceError::cancelled()),
        res = client
            .post(&endpoint)
            .header("x-goog-api-key", api_key)
            .json(&payload)
            .send() => {
                res.map_err(|err| VoiceError::network(format!("Google Gemini transcription request failed: {err}")))?
            }
    };

    let status = response.status();
    let body = tokio::select! {
        biased;
        () = cancel.cancelled() => return Err(VoiceError::cancelled()),
        res = response.text() => {
            res.map_err(|err| VoiceError::network(format!("Failed to read Google Gemini response: {err}")))?
        }
    };

    if !status.is_success() {
        return Err(map_http_provider_error(
            "Google Gemini",
            status.as_u16(),
            &body,
        ));
    }

    let parsed: GeminiGenerateResponse = serde_json::from_str(&body).map_err(|err| {
        VoiceError::provider(format!(
            "Google Gemini returned unexpected transcription payload: {err}"
        ))
    })?;

    let text = parsed
        .candidates
        .into_iter()
        .next()
        .and_then(|c| c.content)
        .map(|content| {
            content
                .parts
                .into_iter()
                .filter_map(|p| p.text)
                .collect::<Vec<_>>()
                .join("")
        })
        .unwrap_or_default()
        .trim()
        .to_string();

    Ok(TranscriptionOutput {
        text,
        detected_language: normalize_iso_language(language),
    })
}

fn build_gemini_transcription_prompt(
    language: Option<&str>,
    initial_prompt: Option<&str>,
) -> String {
    let mut prompt = String::from(
        "Transcribe the spoken audio verbatim with natural punctuation. Return ONLY the transcript text with no commentary, timestamps, labels, or markdown. If there is only silence or background noise, return an empty response.",
    );
    if let Some(lang) = normalize_iso_language(language) {
        prompt.push_str(&format!(" Spoken language hint: {lang}."));
    }
    if let Some(vocab) = normalize_prompt(initial_prompt) {
        prompt.push_str(&format!(" Vocabulary/spelling hints: {vocab}"));
    }
    prompt
}

fn normalize_iso_language(raw: Option<&str>) -> Option<String> {
    let trimmed = raw?.trim().to_ascii_lowercase();
    if trimmed.is_empty() || trimmed == "auto" {
        return None;
    }
    let primary = trimmed.split(['-', '_']).next().unwrap_or(&trimmed);
    (!primary.is_empty()).then(|| primary.to_string())
}

fn normalize_prompt(raw: Option<&str>) -> Option<String> {
    let trimmed = raw?.trim();
    if trimmed.is_empty() {
        return None;
    }
    Some(trimmed.chars().take(MAX_INITIAL_PROMPT_CHARS).collect())
}

fn map_http_provider_error(provider: &str, status: u16, body: &str) -> VoiceError {
    let detail = extract_error_message(body);
    match status {
        401 | 403 => VoiceError::provider(format!(
            "{provider} rejected the API key (HTTP {status}): {detail}"
        )),
        429 => VoiceError::provider(format!(
            "{provider} rate limit exceeded (HTTP 429): {detail}"
        )),
        _ => VoiceError::provider(format!(
            "{provider} transcription failed (HTTP {status}): {detail}"
        )),
    }
}

fn extract_error_message(body: &str) -> String {
    if let Ok(json) = serde_json::from_str::<serde_json::Value>(body) {
        if let Some(msg) = json
            .get("error")
            .and_then(|e| e.get("message"))
            .and_then(|m| m.as_str())
        {
            return truncate_error_detail(msg);
        }
        if let Some(msg) = json.get("message").and_then(|m| m.as_str()) {
            return truncate_error_detail(msg);
        }
    }
    let trimmed = body.trim();
    if trimmed.is_empty() {
        "empty error response".to_string()
    } else {
        truncate_error_detail(trimmed)
    }
}

fn truncate_error_detail(raw: &str) -> String {
    let single_line: String = raw.split_whitespace().collect::<Vec<_>>().join(" ");
    if single_line.chars().count() > 240 {
        let mut out: String = single_line.chars().take(240).collect();
        out.push_str("...");
        out
    } else {
        single_line
    }
}

#[cfg(test)]
mod tests {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    use super::*;
    use crate::audio::encode_wav_16khz_mono;

    #[test]
    fn custom_stt_url_validator_enforces_https_for_remote_and_allows_loopback_http() {
        assert_eq!(
            validate_custom_stt_base_url("http://127.0.0.1:8080/v1/").unwrap(),
            "http://127.0.0.1:8080/v1"
        );
        assert_eq!(
            validate_custom_stt_base_url("http://localhost:9000/v1").unwrap(),
            "http://localhost:9000/v1"
        );
        assert_eq!(
            validate_custom_stt_base_url("https://stt.example.com/v1").unwrap(),
            "https://stt.example.com/v1"
        );

        for invalid in [
            "",
            "http://stt.example.com/v1",
            "ftp://127.0.0.1:8080/v1",
            "https://user:pass@stt.example.com/v1",
        ] {
            let err = validate_custom_stt_base_url(invalid).unwrap_err();
            assert_eq!(err.code(), crate::types::VoiceErrorCode::InvalidEndpoint);
        }
    }

    #[tokio::test]
    async fn custom_stt_blocks_ssrf_private_and_imds_endpoints() {
        let cancel = CancellationToken::new();
        let wav = encode_wav_16khz_mono(&[0.1; 160]);

        for blocked in [
            "https://169.254.169.254/latest/meta-data",
            "https://10.0.0.5/v1",
            "https://192.168.1.50/v1",
            "https://metadata.google.internal/v1",
        ] {
            let err = transcribe_custom_openai_compat(
                blocked,
                None,
                None,
                wav.clone(),
                None,
                None,
                &cancel,
            )
            .await
            .unwrap_err();
            assert_eq!(
                err.code(),
                crate::types::VoiceErrorCode::InvalidEndpoint,
                "expected InvalidEndpoint for {blocked}, got {err:?}"
            );
        }
    }

    #[tokio::test]
    async fn custom_openai_compat_sends_multipart_wav_and_parses_text() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();

        let server = tokio::spawn(async move {
            let (mut socket, _) = listener.accept().await.unwrap();
            let mut req_bytes = Vec::new();
            let mut chunk = [0u8; 4096];
            loop {
                let n = socket.read(&mut chunk).await.unwrap();
                if n == 0 {
                    break;
                }
                req_bytes.extend_from_slice(&chunk[..n]);
                let text = String::from_utf8_lossy(&req_bytes);
                if let Some(hdr_end) = text.find("\r\n\r\n") {
                    let headers = &text[..hdr_end];
                    let content_len = headers
                        .lines()
                        .find_map(|line| {
                            let lower = line.to_ascii_lowercase();
                            lower
                                .strip_prefix("content-length:")
                                .and_then(|v| v.trim().parse::<usize>().ok())
                        })
                        .unwrap_or(0);
                    if req_bytes.len() >= hdr_end + 4 + content_len {
                        break;
                    }
                }
            }

            let req_text = String::from_utf8_lossy(&req_bytes);
            assert!(req_text.contains("POST /v1/audio/transcriptions HTTP/1.1"));
            assert!(req_text.contains("authorization: Bearer secret-local-token"));
            assert!(req_text.contains("multipart/form-data"));
            assert!(req_text.contains("filename=\"audio.wav\""));
            assert!(req_text.contains("whisper-large-v3"));
            assert!(req_text.contains("RIFF"));

            let body = r#"{"text":"Hola Seri, revisa el build.","language":"es"}"#;
            let resp = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                body.len(),
                body
            );
            socket.write_all(resp.as_bytes()).await.unwrap();
        });

        let cancel = CancellationToken::new();
        let wav = encode_wav_16khz_mono(&[0.25; 320]);
        let output = transcribe_custom_openai_compat(
            &format!("http://{addr}/v1"),
            Some("secret-local-token"),
            Some("whisper-large-v3"),
            wav,
            Some("es"),
            Some("Seri, Tauri"),
            &cancel,
        )
        .await
        .unwrap();

        assert_eq!(output.text, "Hola Seri, revisa el build.");
        assert_eq!(output.detected_language.as_deref(), Some("es"));
        server.await.unwrap();
    }

    #[tokio::test]
    async fn gemini_transcriber_sends_inline_wav_with_api_key_header_and_parses_candidate() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();

        let server = tokio::spawn(async move {
            let (mut socket, _) = listener.accept().await.unwrap();
            let mut req_bytes = Vec::new();
            let mut chunk = [0u8; 4096];
            loop {
                let n = socket.read(&mut chunk).await.unwrap();
                if n == 0 {
                    break;
                }
                req_bytes.extend_from_slice(&chunk[..n]);
                let text = String::from_utf8_lossy(&req_bytes);
                if let Some(hdr_end) = text.find("\r\n\r\n") {
                    let headers = &text[..hdr_end];
                    let content_len = headers
                        .lines()
                        .find_map(|line| {
                            let lower = line.to_ascii_lowercase();
                            lower
                                .strip_prefix("content-length:")
                                .and_then(|v| v.trim().parse::<usize>().ok())
                        })
                        .unwrap_or(0);
                    if req_bytes.len() >= hdr_end + 4 + content_len {
                        break;
                    }
                }
            }

            let req_text = String::from_utf8_lossy(&req_bytes);
            assert!(
                req_text.contains("POST /v1beta/models/gemini-2.5-flash:generateContent HTTP/1.1")
            );
            assert!(req_text.contains("x-goog-api-key: goog-test-key"));
            assert!(req_text.contains("\"mimeType\":\"audio/wav\""));

            let body = r#"{"candidates":[{"content":{"parts":[{"text":"Run cargo test now."}]}}]}"#;
            let resp = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                body.len(),
                body
            );
            socket.write_all(resp.as_bytes()).await.unwrap();
        });

        let client = build_standard_http_client().unwrap();
        let cancel = CancellationToken::new();
        let wav = encode_wav_16khz_mono(&[0.25; 320]);
        let output = transcribe_gemini_with_base_url(
            &client,
            &format!("http://{addr}"),
            wav,
            "goog-test-key",
            Some("gemini-2.5-flash"),
            Some("en"),
            None,
            &cancel,
        )
        .await
        .unwrap();

        assert_eq!(output.text, "Run cargo test now.");
        assert_eq!(output.detected_language.as_deref(), Some("en"));
        server.await.unwrap();
    }
}
