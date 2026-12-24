use serde::{Deserialize, Serialize};
use specta_typescript::Number;

pub const DEFAULT_MAX_DURATION_SECS: u32 = 120;
pub const MIN_MAX_DURATION_SECS: u32 = 10;
pub const MAX_MAX_DURATION_SECS: u32 = 180;
pub const MAX_INITIAL_PROMPT_CHARS: usize = 240;

pub const DEFAULT_OPENAI_STT_MODEL: &str = "gpt-4o-mini-transcribe";
pub const DEFAULT_GROQ_STT_MODEL: &str = "whisper-large-v3-turbo";
pub const DEFAULT_GEMINI_STT_MODEL: &str = "gemini-2.5-flash";
pub const DEFAULT_CUSTOM_STT_MODEL: &str = "whisper-1";

fn default_true() -> bool {
    true
}

fn default_max_duration_secs() -> u32 {
    DEFAULT_MAX_DURATION_SECS
}

#[derive(
    Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize, specta::Type,
)]
#[serde(rename_all = "kebab-case")]
pub enum VoiceProviderKind {
    #[default]
    LocalWhisper,
    OpenAiApi,
    GroqApi,
    GoogleGeminiApi,
    CustomOpenAiCompat,
}

impl VoiceProviderKind {
    pub fn display_name(self) -> &'static str {
        match self {
            Self::LocalWhisper => "Local Whisper",
            Self::OpenAiApi => "OpenAI API",
            Self::GroqApi => "Groq API",
            Self::GoogleGeminiApi => "Google Gemini API",
            Self::CustomOpenAiCompat => "Custom OpenAI-Compatible",
        }
    }

    pub fn byok_provider_id(self) -> Option<&'static str> {
        match self {
            Self::OpenAiApi => Some("openai"),
            Self::GroqApi => Some("groq"),
            Self::GoogleGeminiApi => Some("google"),
            Self::LocalWhisper | Self::CustomOpenAiCompat => None,
        }
    }

    pub fn default_api_model(self) -> Option<&'static str> {
        match self {
            Self::LocalWhisper => None,
            Self::OpenAiApi => Some(DEFAULT_OPENAI_STT_MODEL),
            Self::GroqApi => Some(DEFAULT_GROQ_STT_MODEL),
            Self::GoogleGeminiApi => Some(DEFAULT_GEMINI_STT_MODEL),
            Self::CustomOpenAiCompat => Some(DEFAULT_CUSTOM_STT_MODEL),
        }
    }
}

#[derive(
    Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize, specta::Type,
)]
#[serde(rename_all = "kebab-case")]
pub enum LocalWhisperModelId {
    #[default]
    TinyQ8,
    Base,
    LargeV3TurboQ,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LocalWeightsFormat {
    Gguf,
    Safetensors,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LocalWhisperModelSpec {
    pub id: LocalWhisperModelId,
    pub slug: &'static str,
    pub display_name: &'static str,
    pub description: &'static str,
    pub recommended: bool,
    pub hf_repo: &'static str,
    pub hf_commit: &'static str,
    pub weights_remote_file: &'static str,
    pub weights_local_file: &'static str,
    pub weights_size_bytes: u64,
    pub weights_sha256: &'static str,
    pub weights_format: LocalWeightsFormat,
    pub config_remote_file: &'static str,
    pub config_size_bytes: u64,
    pub tokenizer_remote_file: &'static str,
    pub tokenizer_size_bytes: u64,
}

impl LocalWhisperModelSpec {
    pub const fn total_size_bytes(&self) -> u64 {
        self.weights_size_bytes + self.config_size_bytes + self.tokenizer_size_bytes
    }

    pub fn file_url(&self, base_url: &str, remote_file: &str) -> String {
        let trimmed = base_url.trim_end_matches('/');
        format!(
            "{trimmed}/{}/resolve/{}/{remote_file}",
            self.hf_repo, self.hf_commit
        )
    }
}

pub const LOCAL_WHISPER_MODELS: [LocalWhisperModelSpec; 3] = [
    LocalWhisperModelSpec {
        id: LocalWhisperModelId::TinyQ8,
        slug: "tiny-q8",
        display_name: "Whisper Tiny (Q8)",
        description: "Fast offline starter (~44 MB). Low memory, multilingual.",
        recommended: true,
        hf_repo: "lmz/candle-whisper",
        hf_commit: "02d8350e5402f18725eadb6101b4963d181b0b5e",
        weights_remote_file: "model-tiny-q80.gguf",
        weights_local_file: "model.gguf",
        weights_size_bytes: 41_841_632,
        weights_sha256: "edcc907db61aef092f1244dc1e53c55056b472be343e9bbb4dc12ebd4740392f",
        weights_format: LocalWeightsFormat::Gguf,
        config_remote_file: "config-tiny.json",
        config_size_bytes: 1_983,
        tokenizer_remote_file: "tokenizer-tiny.json",
        tokenizer_size_bytes: 2_480_452,
    },
    LocalWhisperModelSpec {
        id: LocalWhisperModelId::Base,
        slug: "base",
        display_name: "Whisper Base",
        description: "Balanced multilingual accuracy (~293 MB).",
        recommended: false,
        hf_repo: "openai/whisper-base",
        hf_commit: "e37978b90ca9030d5170a5c07aadb050351a65bb",
        weights_remote_file: "model.safetensors",
        weights_local_file: "model.safetensors",
        weights_size_bytes: 290_403_936,
        weights_sha256: "07cadb9f25677c8d50df603e66a98fbd842cce45047139baeb16e6219a1e807b",
        weights_format: LocalWeightsFormat::Safetensors,
        config_remote_file: "config.json",
        config_size_bytes: 1_983,
        tokenizer_remote_file: "tokenizer.json",
        tokenizer_size_bytes: 2_480_466,
    },
    LocalWhisperModelSpec {
        id: LocalWhisperModelId::LargeV3TurboQ,
        slug: "large-v3-turbo-q",
        display_name: "Whisper Large V3 Turbo (Q)",
        description: "Top bilingual Spanish & English accuracy (~478 MB).",
        recommended: false,
        hf_repo: "Demonthos/candle-quantized-whisper-large-v3-turbo",
        hf_commit: "8089153445b2eb314f64358adcb713c606786d2f",
        weights_remote_file: "model.gguf",
        weights_local_file: "model.gguf",
        weights_size_bytes: 475_640_800,
        weights_sha256: "3d8dcbabe5bf0a31c17731adaacedc2da4bdf8c85add73ba52dc4a2d608477ec",
        weights_format: LocalWeightsFormat::Gguf,
        config_remote_file: "config.json",
        config_size_bytes: 1_256,
        tokenizer_remote_file: "tokenizer.json",
        tokenizer_size_bytes: 2_710_337,
    },
];

impl LocalWhisperModelId {
    pub const ALL: [Self; 3] = [Self::TinyQ8, Self::Base, Self::LargeV3TurboQ];

    pub const fn spec(self) -> &'static LocalWhisperModelSpec {
        match self {
            Self::TinyQ8 => &LOCAL_WHISPER_MODELS[0],
            Self::Base => &LOCAL_WHISPER_MODELS[1],
            Self::LargeV3TurboQ => &LOCAL_WHISPER_MODELS[2],
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct VoiceConfig {
    #[serde(default = "default_true")]
    pub enabled: bool,
    #[serde(default)]
    pub provider: VoiceProviderKind,
    #[serde(default)]
    pub local_model: LocalWhisperModelId,
    #[serde(default)]
    pub language: Option<String>,
    #[serde(default)]
    pub initial_prompt: Option<String>,
    #[serde(default)]
    pub input_device_id: Option<String>,
    #[serde(default)]
    pub api_model: Option<String>,
    #[serde(default)]
    pub custom_base_url: Option<String>,
    #[serde(default)]
    pub credential_id: Option<String>,
    #[serde(default)]
    pub auto_send: bool,
    #[serde(default = "default_true")]
    pub shortcut_enabled: bool,
    #[serde(default = "default_max_duration_secs")]
    pub max_duration_secs: u32,
}

impl Default for VoiceConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            provider: VoiceProviderKind::LocalWhisper,
            local_model: LocalWhisperModelId::TinyQ8,
            language: None,
            initial_prompt: None,
            input_device_id: None,
            api_model: None,
            custom_base_url: None,
            credential_id: None,
            auto_send: false,
            shortcut_enabled: true,
            max_duration_secs: DEFAULT_MAX_DURATION_SECS,
        }
    }
}

impl VoiceConfig {
    pub fn normalized(self) -> Self {
        let language = normalize_optional_trimmed(self.language)
            .filter(|lang| !lang.eq_ignore_ascii_case("auto"))
            .map(|lang| lang.to_ascii_lowercase());
        let initial_prompt = normalize_optional_trimmed(self.initial_prompt)
            .map(|p| p.chars().take(MAX_INITIAL_PROMPT_CHARS).collect());
        let input_device_id = normalize_optional_trimmed(self.input_device_id);
        let api_model = normalize_optional_trimmed(self.api_model);
        let custom_base_url = normalize_optional_trimmed(self.custom_base_url)
            .map(|u| u.trim_end_matches('/').to_string());
        let credential_id = normalize_optional_trimmed(self.credential_id);
        let max_duration_secs = self
            .max_duration_secs
            .clamp(MIN_MAX_DURATION_SECS, MAX_MAX_DURATION_SECS);

        Self {
            enabled: self.enabled,
            provider: self.provider,
            local_model: self.local_model,
            language,
            initial_prompt,
            input_device_id,
            api_model,
            custom_base_url,
            credential_id,
            auto_send: self.auto_send,
            shortcut_enabled: self.shortcut_enabled,
            max_duration_secs,
        }
    }

    pub fn effective_api_model(&self) -> String {
        self.api_model
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(ToOwned::to_owned)
            .or_else(|| self.provider.default_api_model().map(ToOwned::to_owned))
            .unwrap_or_else(|| self.local_model.spec().slug.to_string())
    }
}

fn normalize_optional_trimmed(raw: Option<String>) -> Option<String> {
    raw.map(|s| s.trim().to_string()).filter(|s| !s.is_empty())
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct SaveVoiceConfigInput {
    pub enabled: bool,
    pub provider: VoiceProviderKind,
    pub local_model: LocalWhisperModelId,
    pub language: Option<String>,
    pub initial_prompt: Option<String>,
    pub input_device_id: Option<String>,
    pub api_model: Option<String>,
    pub custom_base_url: Option<String>,
    pub credential_id: Option<String>,
    pub auto_send: bool,
    pub shortcut_enabled: bool,
    pub max_duration_secs: u32,
    pub custom_api_key: Option<String>,
}

impl SaveVoiceConfigInput {
    pub fn into_voice_config(self) -> (VoiceConfig, Option<String>) {
        let custom_api_key = self.custom_api_key;
        let config = VoiceConfig {
            enabled: self.enabled,
            provider: self.provider,
            local_model: self.local_model,
            language: self.language,
            initial_prompt: self.initial_prompt,
            input_device_id: self.input_device_id,
            api_model: self.api_model,
            custom_base_url: self.custom_base_url,
            credential_id: self.credential_id,
            auto_send: self.auto_send,
            shortcut_enabled: self.shortcut_enabled,
            max_duration_secs: self.max_duration_secs,
        }
        .normalized();
        (config, custom_api_key)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct LocalModelStatusView {
    pub id: LocalWhisperModelId,
    pub display_name: String,
    pub description: String,
    pub recommended: bool,
    pub installed: bool,
    pub loaded: bool,
    pub downloading: bool,
    #[specta(type = Number)]
    pub total_size_bytes: u64,
    #[specta(type = Number)]
    pub disk_size_bytes: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct VoiceProviderReadinessView {
    pub provider: VoiceProviderKind,
    pub ready: bool,
    pub route_label: String,
    pub reason: Option<String>,
    pub needs_model_download: bool,
    pub needs_api_key: bool,
    pub needs_endpoint: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct VoiceConfigView {
    pub config: VoiceConfig,
    pub has_custom_api_key: bool,
    pub has_openai_api_key: bool,
    pub has_groq_api_key: bool,
    pub has_google_api_key: bool,
    pub readiness: VoiceProviderReadinessView,
    pub local_models: Vec<LocalModelStatusView>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct AudioInputDeviceView {
    pub id: String,
    pub name: String,
    pub is_default: bool,
    pub sample_rate: u32,
    pub channels: u16,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(
    tag = "state",
    rename_all = "kebab-case",
    rename_all_fields = "camelCase"
)]
pub enum VoiceSessionState {
    #[default]
    Idle,
    Recording {
        recording_id: String,
        device_name: String,
        #[specta(type = Number)]
        started_at_ms: i64,
    },
    Transcribing {
        recording_id: String,
        provider: VoiceProviderKind,
        route_label: String,
        #[specta(type = Number)]
        audio_duration_ms: u64,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct VoiceTranscriptionResult {
    pub recording_id: String,
    pub text: String,
    pub detected_language: Option<String>,
    pub provider: VoiceProviderKind,
    pub route_label: String,
    pub model_id: String,
    #[specta(type = Number)]
    pub audio_duration_ms: u64,
    #[specta(type = Number)]
    pub processing_ms: u64,
    pub was_silence: bool,
    pub salvaged_disconnect: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "kebab-case")]
pub enum VoiceErrorCode {
    PermissionDenied,
    NoInputDevice,
    DeviceDisconnected,
    AlreadyActive,
    NotRecording,
    ModelNotInstalled,
    MissingApiKey,
    InvalidEndpoint,
    NetworkError,
    ProviderError,
    Cancelled,
    Internal,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, specta::Type)]
#[serde(
    tag = "type",
    rename_all = "kebab-case",
    rename_all_fields = "camelCase"
)]
pub enum VoiceSessionEvent {
    StateChanged {
        state: VoiceSessionState,
    },
    Level {
        recording_id: String,
        #[specta(type = Number)]
        rms: f32,
        #[specta(type = Number)]
        peak: f32,
        #[specta(type = Number)]
        elapsed_ms: u64,
        near_limit: bool,
    },
    AutoStoppedMaxDuration {
        recording_id: String,
        #[specta(type = Number)]
        duration_ms: u64,
    },
    DeviceDisconnected {
        recording_id: String,
        salvaged: bool,
    },
    Transcribed {
        result: VoiceTranscriptionResult,
    },
    Error {
        recording_id: Option<String>,
        code: VoiceErrorCode,
        message: String,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(
    tag = "stage",
    rename_all = "kebab-case",
    rename_all_fields = "camelCase"
)]
pub enum VoiceDownloadProgressEvent {
    Downloading {
        model: LocalWhisperModelId,
        #[specta(type = Number)]
        downloaded_bytes: u64,
        #[specta(type = Option<Number>)]
        total_bytes: Option<u64>,
        percent: Option<u8>,
    },
    Verifying {
        model: LocalWhisperModelId,
    },
    Ready {
        model: LocalWhisperModelId,
    },
    Cancelled {
        model: LocalWhisperModelId,
    },
    Error {
        model: LocalWhisperModelId,
        message: String,
    },
}
