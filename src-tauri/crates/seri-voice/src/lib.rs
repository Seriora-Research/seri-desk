//! Local and BYOK speech-to-text dictation engine for Seri Desktop.

pub mod audio;
pub mod engines;
pub mod error;
pub mod manager;
pub mod mel;
pub mod tokenizer;
pub mod types;

pub use audio::{
    analyze_speech_activity, decode_wav_to_16khz_mono, encode_wav_16khz_mono,
    filter_linux_alsa_devices, resample_to_16khz_mono, synthetic_speech_samples,
    ActiveCaptureSession, AudioCaptureBackend, CaptureCallbackEvent, CaptureEventCallback,
    CaptureStartRequest, CapturedAudio, CpalCaptureBackend, MockAudioCapture, MockCaptureScript,
    SpeechActivity, StreamingResampler, VoiceErrorCodeSpec, TARGET_SAMPLE_RATE,
};
pub use engines::local_whisper::{
    DownloadProgressCallback, LocalWhisperRuntime, DEFAULT_HF_BASE_URL, MODEL_IDLE_UNLOAD_TIMEOUT,
};
pub use engines::remote::{
    transcribe_custom_openai_compat, transcribe_custom_openai_compat_audio, transcribe_gemini,
    transcribe_gemini_audio, transcribe_groq, transcribe_groq_audio, transcribe_openai,
    transcribe_openai_audio, validate_custom_stt_base_url, GEMINI_API_BASE_URL, GROQ_API_BASE_URL,
    OPENAI_API_BASE_URL,
};
pub use engines::TranscriptionOutput;
pub use error::VoiceError;
pub use manager::{ResolvedTranscriptionRoute, VoiceManager, VoiceSessionEventCallback};
pub use mel::{chunk_pcm_to_mel_tensor, slaney_mel_filters, whisper_slaney_mel_filters};
pub use tokenizer::{build_gpt2_byte_tables, WhisperTokenizer, WHISPER_LANGUAGE_CODES};
pub use types::{
    AudioInputDeviceView, LocalModelStatusView, LocalWeightsFormat, LocalWhisperModelId,
    LocalWhisperModelSpec, SaveVoiceConfigInput, VoiceConfig, VoiceConfigView,
    VoiceDownloadProgressEvent, VoiceErrorCode, VoiceProviderKind, VoiceProviderReadinessView,
    VoiceSessionEvent, VoiceSessionState, VoiceTranscriptionResult, DEFAULT_CUSTOM_STT_MODEL,
    DEFAULT_GEMINI_STT_MODEL, DEFAULT_GROQ_STT_MODEL, DEFAULT_MAX_DURATION_SECS,
    DEFAULT_OPENAI_STT_MODEL, LOCAL_WHISPER_MODELS, MAX_INITIAL_PROMPT_CHARS,
    MAX_MAX_DURATION_SECS, MIN_MAX_DURATION_SECS,
};
