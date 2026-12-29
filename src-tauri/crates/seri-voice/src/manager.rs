use std::path::PathBuf;
use std::sync::{Arc, RwLock};
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use tokio::sync::Mutex as AsyncMutex;
use tokio_util::sync::CancellationToken;
use url::Url;
use uuid::Uuid;

use crate::audio::{
    analyze_speech_activity, decode_wav_to_16khz_mono, encode_wav_16khz_mono, ActiveCaptureSession,
    AudioCaptureBackend, CaptureCallbackEvent, CaptureStartRequest, CpalCaptureBackend,
};
use crate::engines::local_whisper::{DownloadProgressCallback, LocalWhisperRuntime};
use crate::engines::remote::{
    transcribe_custom_openai_compat, transcribe_custom_openai_compat_audio, transcribe_gemini,
    transcribe_gemini_audio, transcribe_groq, transcribe_groq_audio, transcribe_openai,
    transcribe_openai_audio, validate_custom_stt_base_url,
};
use crate::error::VoiceError;
use crate::types::{
    AudioInputDeviceView, LocalModelStatusView, LocalWhisperModelId, VoiceConfig,
    VoiceDownloadProgressEvent, VoiceProviderKind, VoiceSessionEvent, VoiceSessionState,
    VoiceTranscriptionResult,
};

pub type VoiceSessionEventCallback = Arc<dyn Fn(VoiceSessionEvent) + Send + Sync>;

#[derive(Debug, Clone)]
pub enum ResolvedTranscriptionRoute {
    LocalWhisper {
        model: LocalWhisperModelId,
    },
    OpenAiApi {
        api_key: String,
        model: String,
    },
    GroqApi {
        api_key: String,
        model: String,
    },
    GoogleGeminiApi {
        api_key: String,
        model: String,
    },
    CustomOpenAiCompat {
        base_url: String,
        api_key: Option<String>,
        model: String,
    },
}

impl ResolvedTranscriptionRoute {
    pub fn provider(&self) -> VoiceProviderKind {
        match self {
            Self::LocalWhisper { .. } => VoiceProviderKind::LocalWhisper,
            Self::OpenAiApi { .. } => VoiceProviderKind::OpenAiApi,
            Self::GroqApi { .. } => VoiceProviderKind::GroqApi,
            Self::GoogleGeminiApi { .. } => VoiceProviderKind::GoogleGeminiApi,
            Self::CustomOpenAiCompat { .. } => VoiceProviderKind::CustomOpenAiCompat,
        }
    }

    pub fn model_id(&self) -> String {
        match self {
            Self::LocalWhisper { model } => model.spec().slug.to_string(),
            Self::OpenAiApi { model, .. }
            | Self::GroqApi { model, .. }
            | Self::GoogleGeminiApi { model, .. }
            | Self::CustomOpenAiCompat { model, .. } => model.clone(),
        }
    }

    pub fn route_label(&self) -> String {
        match self {
            Self::LocalWhisper { model } => format!("Local · {}", model.spec().display_name),
            Self::OpenAiApi { model, .. } => format!("OpenAI API · {model}"),
            Self::GroqApi { model, .. } => format!("Groq API · {model}"),
            Self::GoogleGeminiApi { model, .. } => format!("Google Gemini · {model}"),
            Self::CustomOpenAiCompat { base_url, .. } => {
                let host = Url::parse(base_url)
                    .ok()
                    .and_then(|u| match (u.host_str(), u.port()) {
                        (Some(h), Some(p)) => Some(format!("{h}:{p}")),
                        (Some(h), None) => Some(h.to_string()),
                        _ => None,
                    })
                    .unwrap_or_else(|| base_url.clone());
                format!("Custom STT · {host}")
            }
        }
    }
}

enum SessionSlot {
    Idle,
    Recording {
        recording_id: String,
        device_name: String,
        started_at_ms: i64,
        handle: Box<dyn ActiveCaptureSession>,
    },
    Transcribing {
        recording_id: String,
        provider: VoiceProviderKind,
        route_label: String,
        audio_duration_ms: u64,
        cancel: CancellationToken,
    },
}

impl SessionSlot {
    fn to_public_state(&self) -> VoiceSessionState {
        match self {
            Self::Idle => VoiceSessionState::Idle,
            Self::Recording {
                recording_id,
                device_name,
                started_at_ms,
                ..
            } => VoiceSessionState::Recording {
                recording_id: recording_id.clone(),
                device_name: device_name.clone(),
                started_at_ms: *started_at_ms,
            },
            Self::Transcribing {
                recording_id,
                provider,
                route_label,
                audio_duration_ms,
                ..
            } => VoiceSessionState::Transcribing {
                recording_id: recording_id.clone(),
                provider: *provider,
                route_label: route_label.clone(),
                audio_duration_ms: *audio_duration_ms,
            },
        }
    }
}

pub struct VoiceManager {
    audio: Arc<dyn AudioCaptureBackend>,
    local_whisper: Arc<LocalWhisperRuntime>,
    slot: Arc<AsyncMutex<SessionSlot>>,
    on_session_event: Arc<RwLock<Option<VoiceSessionEventCallback>>>,
    on_download_progress: Arc<RwLock<Option<DownloadProgressCallback>>>,
}

impl VoiceManager {
    pub fn new(models_dir: PathBuf) -> Self {
        Self::with_audio_backend(models_dir, Arc::new(CpalCaptureBackend::new()))
    }

    pub fn with_audio_backend(models_dir: PathBuf, audio: Arc<dyn AudioCaptureBackend>) -> Self {
        Self {
            audio,
            local_whisper: Arc::new(LocalWhisperRuntime::new(models_dir)),
            slot: Arc::new(AsyncMutex::new(SessionSlot::Idle)),
            on_session_event: Arc::new(RwLock::new(None)),
            on_download_progress: Arc::new(RwLock::new(None)),
        }
    }

    pub fn local_whisper(&self) -> &Arc<LocalWhisperRuntime> {
        &self.local_whisper
    }

    pub fn set_on_session_event(&self, callback: VoiceSessionEventCallback) {
        if let Ok(mut guard) = self.on_session_event.write() {
            *guard = Some(callback);
        }
    }

    pub fn set_on_download_progress(&self, callback: DownloadProgressCallback) {
        if let Ok(mut guard) = self.on_download_progress.write() {
            *guard = Some(callback);
        }
    }

    fn emit_session_event(&self, event: VoiceSessionEvent) {
        let cb = self
            .on_session_event
            .read()
            .ok()
            .and_then(|g| g.as_ref().cloned());
        if let Some(emit) = cb {
            emit(event);
        }
    }

    pub fn list_input_devices(&self) -> Result<Vec<AudioInputDeviceView>, VoiceError> {
        self.audio.list_input_devices()
    }

    pub async fn session_state(&self) -> VoiceSessionState {
        self.slot.lock().await.to_public_state()
    }

    pub fn is_local_model_installed(&self, model: LocalWhisperModelId) -> bool {
        self.local_whisper.is_installed(model)
    }

    pub async fn list_local_model_statuses(&self) -> Vec<LocalModelStatusView> {
        self.local_whisper.list_model_statuses().await
    }

    pub async fn download_local_model(&self, model: LocalWhisperModelId) -> Result<(), VoiceError> {
        let progress_emitter = Arc::clone(&self.on_download_progress);
        let cb: DownloadProgressCallback = Arc::new(move |evt: VoiceDownloadProgressEvent| {
            let sink = progress_emitter
                .read()
                .ok()
                .and_then(|g| g.as_ref().cloned());
            if let Some(emit) = sink {
                emit(evt);
            }
        });
        self.local_whisper.download_model(model, Some(cb)).await
    }

    pub fn cancel_local_download(&self, model: Option<LocalWhisperModelId>) -> bool {
        self.local_whisper.cancel_download(model)
    }

    pub async fn delete_local_model(&self, model: LocalWhisperModelId) -> Result<(), VoiceError> {
        self.local_whisper.delete_model(model).await
    }

    pub async fn unload_local_model(&self) -> bool {
        self.local_whisper.unload_model().await
    }

    /// Headless audio transcription for external messaging voice notes (WhatsApp, Telegram, Slack).
    /// Runs independently of the desktop microphone slot and enforces zero silent fallback.
    pub async fn transcribe_audio_bytes(
        &self,
        bytes: Vec<u8>,
        filename: Option<&str>,
        mime_type: &str,
        config: &VoiceConfig,
        route: ResolvedTranscriptionRoute,
        cancel: CancellationToken,
    ) -> Result<String, VoiceError> {
        if bytes.is_empty() {
            return Err(VoiceError::internal("Audio attachment is empty."));
        }
        self.validate_route_ready(&route)?;
        let clean_mime = mime_type
            .split(';')
            .next()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or("audio/ogg");
        let effective_filename = filename
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| default_filename_for_mime(clean_mime));

        let output = match route {
            ResolvedTranscriptionRoute::LocalWhisper { model } => {
                let pcm_16k = if bytes.len() >= 12 && &bytes[0..4] == b"RIFF" {
                    decode_wav_to_16khz_mono(&bytes)?
                } else {
                    decode_compressed_audio_via_ffmpeg(&bytes, &cancel).await?
                };
                self.local_whisper
                    .transcribe(
                        model,
                        pcm_16k,
                        config.language.clone(),
                        config.initial_prompt.clone(),
                        cancel,
                    )
                    .await?
            }
            ResolvedTranscriptionRoute::OpenAiApi { api_key, model } => {
                transcribe_openai_audio(
                    bytes,
                    effective_filename,
                    clean_mime,
                    &api_key,
                    Some(&model),
                    config.language.as_deref(),
                    config.initial_prompt.as_deref(),
                    &cancel,
                )
                .await?
            }
            ResolvedTranscriptionRoute::GroqApi { api_key, model } => {
                transcribe_groq_audio(
                    bytes,
                    effective_filename,
                    clean_mime,
                    &api_key,
                    Some(&model),
                    config.language.as_deref(),
                    config.initial_prompt.as_deref(),
                    &cancel,
                )
                .await?
            }
            ResolvedTranscriptionRoute::GoogleGeminiApi { api_key, model } => {
                transcribe_gemini_audio(
                    bytes,
                    clean_mime,
                    &api_key,
                    Some(&model),
                    config.language.as_deref(),
                    config.initial_prompt.as_deref(),
                    &cancel,
                )
                .await?
            }
            ResolvedTranscriptionRoute::CustomOpenAiCompat {
                base_url,
                api_key,
                model,
            } => {
                transcribe_custom_openai_compat_audio(
                    &base_url,
                    api_key.as_deref(),
                    Some(&model),
                    bytes,
                    effective_filename,
                    clean_mime,
                    config.language.as_deref(),
                    config.initial_prompt.as_deref(),
                    &cancel,
                )
                .await?
            }
        };

        Ok(output.text.trim().to_string())
    }

    /// Validates that the configured route is ready before claiming the microphone.
    /// Enforces zero silent fallback across providers.
    pub fn validate_route_ready(
        &self,
        route: &ResolvedTranscriptionRoute,
    ) -> Result<(), VoiceError> {
        match route {
            ResolvedTranscriptionRoute::LocalWhisper { model } => {
                if !self.local_whisper.is_installed(*model) {
                    return Err(VoiceError::model_not_installed(format!(
                        "{} is not installed yet. Download it in Voice settings before dictating.",
                        model.spec().display_name
                    )));
                }
                Ok(())
            }
            ResolvedTranscriptionRoute::OpenAiApi { api_key, .. }
            | ResolvedTranscriptionRoute::GroqApi { api_key, .. }
            | ResolvedTranscriptionRoute::GoogleGeminiApi { api_key, .. } => {
                if api_key.trim().is_empty() {
                    return Err(VoiceError::missing_api_key(format!(
                        "{} requires an API key. Add one in Settings → Credentials.",
                        route.provider().display_name()
                    )));
                }
                Ok(())
            }
            ResolvedTranscriptionRoute::CustomOpenAiCompat { base_url, .. } => {
                validate_custom_stt_base_url(base_url).map(|_| ())
            }
        }
    }

    pub async fn start_recording(
        &self,
        config: &VoiceConfig,
        route: &ResolvedTranscriptionRoute,
    ) -> Result<VoiceSessionState, VoiceError> {
        if !config.enabled {
            return Err(VoiceError::internal(
                "Voice dictation is disabled in Settings.",
            ));
        }

        if let Err(err) = self.validate_route_ready(route) {
            self.emit_session_event(VoiceSessionEvent::Error {
                recording_id: None,
                code: err.code(),
                message: err.to_string(),
            });
            return Err(err);
        }

        let mut slot = self.slot.lock().await;
        if !matches!(*slot, SessionSlot::Idle) {
            return Err(VoiceError::already_active(
                "A voice recording or transcription is already active.",
            ));
        }

        let recording_id = Uuid::new_v4().to_string();
        let cb_recording_id = recording_id.clone();
        let cb_emitter = Arc::clone(&self.on_session_event);
        let on_event = Arc::new(move |evt: CaptureCallbackEvent| {
            let sink = cb_emitter.read().ok().and_then(|g| g.as_ref().cloned());
            let Some(emit) = sink else {
                return;
            };
            let session_event = match evt {
                CaptureCallbackEvent::Level {
                    rms,
                    peak,
                    elapsed_ms,
                    near_limit,
                } => VoiceSessionEvent::Level {
                    recording_id: cb_recording_id.clone(),
                    rms,
                    peak,
                    elapsed_ms,
                    near_limit,
                },
                CaptureCallbackEvent::AutoStoppedMaxDuration { duration_ms } => {
                    VoiceSessionEvent::AutoStoppedMaxDuration {
                        recording_id: cb_recording_id.clone(),
                        duration_ms,
                    }
                }
                CaptureCallbackEvent::DeviceDisconnected { salvaged } => {
                    VoiceSessionEvent::DeviceDisconnected {
                        recording_id: cb_recording_id.clone(),
                        salvaged,
                    }
                }
            };
            emit(session_event);
        });

        let request = CaptureStartRequest {
            recording_id: recording_id.clone(),
            device_id: config.input_device_id.clone(),
            max_duration_secs: config.max_duration_secs,
            on_event,
        };

        let audio = Arc::clone(&self.audio);
        let handle = tokio::task::spawn_blocking(move || audio.start_capture(request))
            .await
            .map_err(|err| VoiceError::internal(format!("Capture startup task failed: {err}")))?;

        let handle = match handle {
            Ok(h) => h,
            Err(err) => {
                self.emit_session_event(VoiceSessionEvent::Error {
                    recording_id: Some(recording_id),
                    code: err.code(),
                    message: err.to_string(),
                });
                return Err(err);
            }
        };

        let device_name = handle.device_name().to_string();
        let started_at_ms = now_ms();
        *slot = SessionSlot::Recording {
            recording_id,
            device_name,
            started_at_ms,
            handle,
        };
        let state = slot.to_public_state();
        drop(slot);

        self.emit_session_event(VoiceSessionEvent::StateChanged {
            state: state.clone(),
        });
        Ok(state)
    }

    pub async fn stop_recording(
        &self,
        config: &VoiceConfig,
        route: ResolvedTranscriptionRoute,
    ) -> Result<VoiceTranscriptionResult, VoiceError> {
        let provider = route.provider();
        let route_label = route.route_label();
        let model_id = route.model_id();

        let (recording_id, handle, cancel) = {
            let mut slot = self.slot.lock().await;
            let current = std::mem::replace(&mut *slot, SessionSlot::Idle);
            match current {
                SessionSlot::Recording {
                    recording_id,
                    handle,
                    ..
                } => {
                    let cancel = CancellationToken::new();
                    *slot = SessionSlot::Transcribing {
                        recording_id: recording_id.clone(),
                        provider,
                        route_label: route_label.clone(),
                        audio_duration_ms: 0,
                        cancel: cancel.clone(),
                    };
                    (recording_id, handle, cancel)
                }
                other => {
                    *slot = other;
                    return Err(VoiceError::not_recording(
                        "No active voice recording to stop.",
                    ));
                }
            }
        };

        let captured = tokio::task::spawn_blocking(move || handle.stop())
            .await
            .map_err(|err| VoiceError::internal(format!("Audio stop task failed: {err}")));

        let captured = match captured {
            Ok(audio) => audio,
            Err(err) => {
                self.reset_slot_if_matching(&recording_id).await;
                self.emit_session_event(VoiceSessionEvent::Error {
                    recording_id: Some(recording_id),
                    code: err.code(),
                    message: err.to_string(),
                });
                self.emit_session_event(VoiceSessionEvent::StateChanged {
                    state: VoiceSessionState::Idle,
                });
                return Err(err);
            }
        };

        if cancel.is_cancelled() {
            self.reset_slot_if_matching(&recording_id).await;
            return Err(VoiceError::cancelled());
        }

        if captured.disconnected && !captured.salvaged_disconnect {
            self.reset_slot_if_matching(&recording_id).await;
            let err = VoiceError::device_disconnected(
                "Microphone disconnected before enough speech was captured.",
            );
            self.emit_session_event(VoiceSessionEvent::Error {
                recording_id: Some(recording_id),
                code: err.code(),
                message: err.to_string(),
            });
            self.emit_session_event(VoiceSessionEvent::StateChanged {
                state: VoiceSessionState::Idle,
            });
            return Err(err);
        }

        let started_processing = Instant::now();
        let activity = analyze_speech_activity(&captured.samples_16khz);
        if !activity.has_speech {
            self.reset_slot_if_matching(&recording_id).await;
            let result = VoiceTranscriptionResult {
                recording_id,
                text: String::new(),
                detected_language: None,
                provider,
                route_label,
                model_id,
                audio_duration_ms: captured.duration_ms,
                processing_ms: started_processing.elapsed().as_millis() as u64,
                was_silence: true,
                salvaged_disconnect: captured.salvaged_disconnect,
            };
            self.emit_session_event(VoiceSessionEvent::Transcribed {
                result: result.clone(),
            });
            self.emit_session_event(VoiceSessionEvent::StateChanged {
                state: VoiceSessionState::Idle,
            });
            return Ok(result);
        }

        if let Err(err) = self.validate_route_ready(&route) {
            self.reset_slot_if_matching(&recording_id).await;
            self.emit_session_event(VoiceSessionEvent::Error {
                recording_id: Some(recording_id),
                code: err.code(),
                message: err.to_string(),
            });
            self.emit_session_event(VoiceSessionEvent::StateChanged {
                state: VoiceSessionState::Idle,
            });
            return Err(err);
        }

        let transcribing_state = {
            let mut slot = self.slot.lock().await;
            match &mut *slot {
                SessionSlot::Transcribing {
                    recording_id: active_id,
                    audio_duration_ms,
                    ..
                } if *active_id == recording_id => {
                    *audio_duration_ms = captured.duration_ms;
                    Some(slot.to_public_state())
                }
                _ => None,
            }
        };
        let Some(transcribing_state) = transcribing_state else {
            return Err(VoiceError::cancelled());
        };
        self.emit_session_event(VoiceSessionEvent::StateChanged {
            state: transcribing_state,
        });

        let transcription = match route {
            ResolvedTranscriptionRoute::LocalWhisper { model } => {
                self.local_whisper
                    .transcribe(
                        model,
                        captured.samples_16khz,
                        config.language.clone(),
                        config.initial_prompt.clone(),
                        cancel.clone(),
                    )
                    .await
            }
            ResolvedTranscriptionRoute::OpenAiApi { api_key, model } => {
                let wav = encode_wav_16khz_mono(&captured.samples_16khz);
                transcribe_openai(
                    wav,
                    &api_key,
                    Some(&model),
                    config.language.as_deref(),
                    config.initial_prompt.as_deref(),
                    &cancel,
                )
                .await
            }
            ResolvedTranscriptionRoute::GroqApi { api_key, model } => {
                let wav = encode_wav_16khz_mono(&captured.samples_16khz);
                transcribe_groq(
                    wav,
                    &api_key,
                    Some(&model),
                    config.language.as_deref(),
                    config.initial_prompt.as_deref(),
                    &cancel,
                )
                .await
            }
            ResolvedTranscriptionRoute::GoogleGeminiApi { api_key, model } => {
                let wav = encode_wav_16khz_mono(&captured.samples_16khz);
                transcribe_gemini(
                    wav,
                    &api_key,
                    Some(&model),
                    config.language.as_deref(),
                    config.initial_prompt.as_deref(),
                    &cancel,
                )
                .await
            }
            ResolvedTranscriptionRoute::CustomOpenAiCompat {
                base_url,
                api_key,
                model,
            } => {
                let wav = encode_wav_16khz_mono(&captured.samples_16khz);
                transcribe_custom_openai_compat(
                    &base_url,
                    api_key.as_deref(),
                    Some(&model),
                    wav,
                    config.language.as_deref(),
                    config.initial_prompt.as_deref(),
                    &cancel,
                )
                .await
            }
        };

        let reset_happened = self.reset_slot_if_matching(&recording_id).await;
        if cancel.is_cancelled() {
            if reset_happened {
                self.emit_session_event(VoiceSessionEvent::StateChanged {
                    state: VoiceSessionState::Idle,
                });
            }
            return Err(VoiceError::cancelled());
        }

        match transcription {
            Ok(output) => {
                let trimmed = output.text.trim().to_string();
                let result = VoiceTranscriptionResult {
                    recording_id,
                    was_silence: trimmed.is_empty(),
                    text: trimmed,
                    detected_language: output.detected_language,
                    provider,
                    route_label,
                    model_id,
                    audio_duration_ms: captured.duration_ms,
                    processing_ms: started_processing.elapsed().as_millis() as u64,
                    salvaged_disconnect: captured.salvaged_disconnect,
                };
                self.emit_session_event(VoiceSessionEvent::Transcribed {
                    result: result.clone(),
                });
                self.emit_session_event(VoiceSessionEvent::StateChanged {
                    state: VoiceSessionState::Idle,
                });
                Ok(result)
            }
            Err(err) => {
                if matches!(err, VoiceError::Cancelled(_)) {
                    if reset_happened {
                        self.emit_session_event(VoiceSessionEvent::StateChanged {
                            state: VoiceSessionState::Idle,
                        });
                    }
                    return Err(err);
                }
                self.emit_session_event(VoiceSessionEvent::Error {
                    recording_id: Some(recording_id),
                    code: err.code(),
                    message: err.to_string(),
                });
                self.emit_session_event(VoiceSessionEvent::StateChanged {
                    state: VoiceSessionState::Idle,
                });
                Err(err)
            }
        }
    }

    pub async fn cancel_recording(&self) -> bool {
        let taken = {
            let mut slot = self.slot.lock().await;
            match std::mem::replace(&mut *slot, SessionSlot::Idle) {
                SessionSlot::Idle => return false,
                other => other,
            }
        };

        match taken {
            SessionSlot::Recording { handle, .. } => {
                let _ = tokio::task::spawn_blocking(move || handle.cancel()).await;
            }
            SessionSlot::Transcribing { cancel, .. } => {
                cancel.cancel();
            }
            SessionSlot::Idle => return false,
        }

        self.emit_session_event(VoiceSessionEvent::StateChanged {
            state: VoiceSessionState::Idle,
        });
        true
    }

    pub async fn shutdown(&self) {
        let _ = self.cancel_recording().await;
        self.local_whisper.shutdown().await;
    }

    async fn reset_slot_if_matching(&self, recording_id: &str) -> bool {
        let mut slot = self.slot.lock().await;
        let matches = match &*slot {
            SessionSlot::Recording {
                recording_id: id, ..
            }
            | SessionSlot::Transcribing {
                recording_id: id, ..
            } => id == recording_id,
            SessionSlot::Idle => false,
        };
        if matches {
            *slot = SessionSlot::Idle;
            true
        } else {
            false
        }
    }
}

fn default_filename_for_mime(mime: &str) -> &'static str {
    let lower = mime.to_ascii_lowercase();
    if lower.contains("wav") {
        "voice.wav"
    } else if lower.contains("mpeg") || lower.contains("mp3") {
        "voice.mp3"
    } else if lower.contains("mp4") || lower.contains("m4a") {
        "voice.m4a"
    } else if lower.contains("webm") {
        "voice.webm"
    } else {
        "voice.ogg"
    }
}

async fn decode_compressed_audio_via_ffmpeg(
    bytes: &[u8],
    cancel: &CancellationToken,
) -> Result<Vec<f32>, VoiceError> {
    use std::process::Stdio;
    use tokio::io::AsyncWriteExt;
    use tokio::process::Command;

    let mut child = Command::new("ffmpeg")
        .kill_on_drop(true)
        .args([
            "-hide_banner",
            "-loglevel",
            "error",
            "-i",
            "pipe:0",
            "-f",
            "wav",
            "-ar",
            "16000",
            "-ac",
            "1",
            "pipe:1",
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|_| {
            VoiceError::internal(
                "Local Whisper needs WAV audio or `ffmpeg` on PATH to decode OGG/Opus voice notes. Install ffmpeg or select OpenAI / Groq / Gemini in Settings -> Voice.",
            )
        })?;

    if let Some(mut stdin) = child.stdin.take() {
        let _ = stdin.write_all(bytes).await;
        drop(stdin);
    }

    let output = tokio::select! {
        biased;
        () = cancel.cancelled() => {
            return Err(VoiceError::cancelled());
        }
        res = tokio::time::timeout(std::time::Duration::from_secs(15), child.wait_with_output()) => {
            match res {
                Ok(Ok(out)) => out,
                Ok(Err(err)) => return Err(VoiceError::internal(format!("ffmpeg decode failed: {err}"))),
                Err(_) => return Err(VoiceError::internal("ffmpeg audio decode timed out after 15s.")),
            }
        }
    };

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(VoiceError::internal(format!(
            "ffmpeg failed to decode voice note: {}",
            stderr.trim()
        )));
    }
    decode_wav_to_16khz_mono(&output.stdout)
}

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use tempfile::tempdir;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    use super::*;
    use crate::audio::{synthetic_speech_samples, MockAudioCapture, MockCaptureScript};
    use crate::types::VoiceErrorCode;

    async fn spawn_mock_stt_server(transcript: &'static str, delay_ms: u64) -> String {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            let Ok((mut socket, _)) = listener.accept().await else {
                return;
            };
            let mut req_bytes = Vec::new();
            let mut buf = [0u8; 4096];
            while let Ok(n) = socket.read(&mut buf).await {
                if n == 0 {
                    break;
                }
                req_bytes.extend_from_slice(&buf[..n]);
                let text = String::from_utf8_lossy(&req_bytes);
                if let Some(hdr_end) = text.find("\r\n\r\n") {
                    let headers = &text[..hdr_end];
                    let content_len = headers
                        .lines()
                        .find_map(|line| {
                            line.to_ascii_lowercase()
                                .strip_prefix("content-length:")
                                .and_then(|v| v.trim().parse::<usize>().ok())
                        })
                        .unwrap_or(0);
                    if req_bytes.len() >= hdr_end + 4 + content_len {
                        break;
                    }
                }
            }
            if delay_ms > 0 {
                tokio::time::sleep(std::time::Duration::from_millis(delay_ms)).await;
            }
            let body = serde_json::json!({ "text": transcript, "language": "es" }).to_string();
            let resp = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                body.len(),
                body
            );
            let _ = socket.write_all(resp.as_bytes()).await;
        });
        format!("http://{addr}/v1")
    }

    #[tokio::test]
    async fn state_machine_runs_record_transcribe_idle_and_blocks_double_start() {
        let dir = tempdir().unwrap();
        let mock = Arc::new(MockAudioCapture::new(MockCaptureScript::default()));
        let manager = VoiceManager::with_audio_backend(dir.path().to_path_buf(), mock);

        let events = Arc::new(Mutex::new(Vec::<VoiceSessionEvent>::new()));
        let ev_sink = Arc::clone(&events);
        manager.set_on_session_event(Arc::new(move |evt| {
            ev_sink.lock().unwrap().push(evt);
        }));

        let base_url = spawn_mock_stt_server("Arregla los tests en Rust", 0).await;
        let cfg = VoiceConfig {
            provider: VoiceProviderKind::CustomOpenAiCompat,
            custom_base_url: Some(base_url.clone()),
            ..VoiceConfig::default()
        };
        let route = ResolvedTranscriptionRoute::CustomOpenAiCompat {
            base_url,
            api_key: None,
            model: "whisper-1".to_string(),
        };

        let started = manager.start_recording(&cfg, &route).await.unwrap();
        assert!(matches!(started, VoiceSessionState::Recording { .. }));

        let dup_err = manager.start_recording(&cfg, &route).await.unwrap_err();
        assert_eq!(dup_err.code(), VoiceErrorCode::AlreadyActive);

        let result = manager.stop_recording(&cfg, route).await.unwrap();
        assert_eq!(result.text, "Arregla los tests en Rust");
        assert!(!result.was_silence);
        assert!(!result.salvaged_disconnect);
        assert_eq!(manager.session_state().await, VoiceSessionState::Idle);

        let recorded = events.lock().unwrap();
        assert!(recorded
            .iter()
            .any(|e| matches!(e, VoiceSessionEvent::Level { .. })));
        assert!(recorded
            .iter()
            .any(|e| matches!(e, VoiceSessionEvent::Transcribed { .. })));
    }

    #[tokio::test]
    async fn disconnect_salvages_speech_over_500ms_and_rejects_short_disconnect() {
        let dir = tempdir().unwrap();
        let mock = Arc::new(MockAudioCapture::new(MockCaptureScript {
            device_name: "USB Mic".to_string(),
            samples_16khz: synthetic_speech_samples(800, 320.0, 0.25),
            disconnect_during_capture: true,
            emit_auto_stop: false,
            fail_start: None,
        }));
        let manager = VoiceManager::with_audio_backend(
            dir.path().to_path_buf(),
            Arc::clone(&mock) as Arc<dyn AudioCaptureBackend>,
        );

        let base_url = spawn_mock_stt_server("Audio rescatado tras desconexión", 0).await;
        let cfg = VoiceConfig {
            provider: VoiceProviderKind::CustomOpenAiCompat,
            custom_base_url: Some(base_url.clone()),
            ..VoiceConfig::default()
        };
        let route = ResolvedTranscriptionRoute::CustomOpenAiCompat {
            base_url: base_url.clone(),
            api_key: None,
            model: "whisper-1".to_string(),
        };

        manager.start_recording(&cfg, &route).await.unwrap();
        let salvaged = manager.stop_recording(&cfg, route.clone()).await.unwrap();
        assert_eq!(salvaged.text, "Audio rescatado tras desconexión");
        assert!(salvaged.salvaged_disconnect);

        mock.push_script(MockCaptureScript {
            device_name: "USB Mic".to_string(),
            samples_16khz: synthetic_speech_samples(200, 320.0, 0.25),
            disconnect_during_capture: true,
            emit_auto_stop: false,
            fail_start: None,
        });
        manager.start_recording(&cfg, &route).await.unwrap();
        let err = manager.stop_recording(&cfg, route).await.unwrap_err();
        assert_eq!(err.code(), VoiceErrorCode::DeviceDisconnected);
        assert_eq!(manager.session_state().await, VoiceSessionState::Idle);
    }

    #[tokio::test]
    async fn silence_gate_returns_was_silence_without_calling_remote_provider() {
        let dir = tempdir().unwrap();
        let mock = Arc::new(MockAudioCapture::new(MockCaptureScript {
            device_name: "Quiet Mic".to_string(),
            samples_16khz: vec![0.0_f32; 16_000],
            disconnect_during_capture: false,
            emit_auto_stop: false,
            fail_start: None,
        }));
        let manager = VoiceManager::with_audio_backend(dir.path().to_path_buf(), mock);

        // Unreachable port: if silence gate didn't short-circuit, this would fail with NetworkError.
        let cfg = VoiceConfig {
            provider: VoiceProviderKind::CustomOpenAiCompat,
            custom_base_url: Some("http://127.0.0.1:9".to_string()),
            ..VoiceConfig::default()
        };
        let route = ResolvedTranscriptionRoute::CustomOpenAiCompat {
            base_url: "http://127.0.0.1:9".to_string(),
            api_key: None,
            model: "whisper-1".to_string(),
        };

        manager.start_recording(&cfg, &route).await.unwrap();
        let res = manager.stop_recording(&cfg, route).await.unwrap();
        assert!(res.was_silence);
        assert!(res.text.is_empty());
    }

    #[tokio::test]
    async fn enforces_zero_silent_fallback_for_uninstalled_model_and_missing_key() {
        let dir = tempdir().unwrap();
        let mock = Arc::new(MockAudioCapture::new(MockCaptureScript::default()));
        let manager = VoiceManager::with_audio_backend(dir.path().to_path_buf(), mock);

        let local_cfg = VoiceConfig::default();
        let local_route = ResolvedTranscriptionRoute::LocalWhisper {
            model: LocalWhisperModelId::TinyQ8,
        };
        let err = manager
            .start_recording(&local_cfg, &local_route)
            .await
            .unwrap_err();
        assert_eq!(err.code(), VoiceErrorCode::ModelNotInstalled);

        let openai_cfg = VoiceConfig {
            provider: VoiceProviderKind::OpenAiApi,
            ..VoiceConfig::default()
        };
        let missing_key_route = ResolvedTranscriptionRoute::OpenAiApi {
            api_key: String::new(),
            model: "gpt-4o-mini-transcribe".to_string(),
        };
        let err = manager
            .start_recording(&openai_cfg, &missing_key_route)
            .await
            .unwrap_err();
        assert_eq!(err.code(), VoiceErrorCode::MissingApiKey);
    }

    #[tokio::test]
    async fn cancel_recording_clears_buffer_during_capture_and_aborts_inflight_transcription() {
        let dir = tempdir().unwrap();
        let mock = Arc::new(MockAudioCapture::new(MockCaptureScript::default()));
        let manager = Arc::new(VoiceManager::with_audio_backend(
            dir.path().to_path_buf(),
            Arc::clone(&mock) as Arc<dyn AudioCaptureBackend>,
        ));

        let base_url = spawn_mock_stt_server("Delayed result", 500).await;
        let cfg = VoiceConfig {
            provider: VoiceProviderKind::CustomOpenAiCompat,
            custom_base_url: Some(base_url.clone()),
            ..VoiceConfig::default()
        };
        let route = ResolvedTranscriptionRoute::CustomOpenAiCompat {
            base_url,
            api_key: None,
            model: "whisper-1".to_string(),
        };

        manager.start_recording(&cfg, &route).await.unwrap();
        assert!(manager.cancel_recording().await);
        assert!(mock.was_cancelled());
        assert_eq!(manager.session_state().await, VoiceSessionState::Idle);
        assert!(!manager.cancel_recording().await);

        manager.start_recording(&cfg, &route).await.unwrap();
        let mgr_clone = Arc::clone(&manager);
        let cfg_clone = cfg.clone();
        let route_clone = route.clone();
        let stop_task =
            tokio::spawn(async move { mgr_clone.stop_recording(&cfg_clone, route_clone).await });

        tokio::time::sleep(std::time::Duration::from_millis(40)).await;
        assert!(manager.cancel_recording().await);

        let stop_res = stop_task.await.unwrap();
        assert_eq!(stop_res.unwrap_err().code(), VoiceErrorCode::Cancelled);
        assert_eq!(manager.session_state().await, VoiceSessionState::Idle);
    }

    #[tokio::test]
    async fn headless_transcribe_audio_bytes_forwards_ogg_voice_note_without_touching_mic_slot() {
        let dir = tempdir().unwrap();
        let mock = Arc::new(MockAudioCapture::new(MockCaptureScript::default()));
        let manager = VoiceManager::with_audio_backend(dir.path().to_path_buf(), mock);

        let base_url = spawn_mock_stt_server("Hola Seri, revisa los PRs abiertos", 0).await;
        let cfg = VoiceConfig {
            provider: VoiceProviderKind::CustomOpenAiCompat,
            custom_base_url: Some(base_url.clone()),
            ..VoiceConfig::default()
        };
        let route = ResolvedTranscriptionRoute::CustomOpenAiCompat {
            base_url,
            api_key: None,
            model: "whisper-1".to_string(),
        };

        let text = manager
            .transcribe_audio_bytes(
                b"OggS-fake-opus-voice-note-payload".to_vec(),
                Some("voice.ogg"),
                "audio/ogg; codecs=opus",
                &cfg,
                route,
                CancellationToken::new(),
            )
            .await
            .unwrap();
        assert_eq!(text, "Hola Seri, revisa los PRs abiertos");
        assert_eq!(manager.session_state().await, VoiceSessionState::Idle);
    }
}
