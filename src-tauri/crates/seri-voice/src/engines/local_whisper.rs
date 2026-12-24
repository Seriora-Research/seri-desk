use std::fs::{self, File};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex as StdMutex};
use std::time::{Duration, Instant};

use candle_core::{Device, IndexOp, Tensor};
use candle_nn::ops::softmax_last_dim;
use candle_transformers::models::whisper::{
    self as m, model::Whisper as NormalWhisper, quantized_model::Whisper as QuantizedWhisper,
    Config as WhisperConfig, DTYPE,
};
use candle_transformers::quantized_var_builder::VarBuilder as QuantizedVarBuilder;
use futures_util::StreamExt;
use reqwest::Client;
use serde::{Deserialize, Serialize};
use seri_storage::fs::atomic_write;
use sha2::{Digest, Sha256};
use tokio::sync::Mutex as AsyncMutex;
use tokio_util::sync::CancellationToken;

use crate::audio::SPEECH_ACTIVITY_RMS_THRESHOLD;
use crate::engines::TranscriptionOutput;
use crate::error::VoiceError;
use crate::mel::{chunk_pcm_to_mel_tensor, whisper_slaney_mel_filters, WHISPER_CHUNK_SAMPLES};
use crate::tokenizer::WhisperTokenizer;
use crate::types::{
    LocalModelStatusView, LocalWeightsFormat, LocalWhisperModelId, LocalWhisperModelSpec,
    VoiceDownloadProgressEvent,
};

pub const DEFAULT_HF_BASE_URL: &str = "https://huggingface.co";
pub const MODEL_IDLE_UNLOAD_TIMEOUT: Duration = Duration::from_secs(10 * 60);
const REAPER_CHECK_INTERVAL: Duration = Duration::from_secs(60);
const NO_SPEECH_PROB_THRESHOLD: f32 = 0.65;
const MAX_PROMPT_TOKENS: usize = 64;
const PROGRESS_EMIT_THROTTLE: Duration = Duration::from_millis(120);
const PROGRESS_MIN_PERCENT_DELTA: u8 = 1;

const MANIFEST_FILE_NAME: &str = "manifest.json";
const CONFIG_FILE_NAME: &str = "config.json";
const TOKENIZER_FILE_NAME: &str = "tokenizer.json";
const STARTOFPREV_TOKEN: &str = "<|startofprev|>";

pub type DownloadProgressCallback = Arc<dyn Fn(VoiceDownloadProgressEvent) + Send + Sync>;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct InstalledModelManifest {
    model_id: LocalWhisperModelId,
    hf_repo: String,
    hf_commit: String,
    weights_file: String,
    weights_sha256: String,
}

enum WhisperWeights {
    Normal(NormalWhisper),
    Quantized(QuantizedWhisper),
}

impl WhisperWeights {
    fn reset_kv_cache(&mut self) {
        match self {
            Self::Normal(model) => model.reset_kv_cache(),
            Self::Quantized(model) => model.reset_kv_cache(),
        }
    }

    fn encoder_forward(&mut self, x: &Tensor, flush_kv_cache: bool) -> candle_core::Result<Tensor> {
        match self {
            Self::Normal(model) => model.encoder.forward(x, flush_kv_cache),
            Self::Quantized(model) => model.encoder.forward(x, flush_kv_cache),
        }
    }

    fn decoder_forward(
        &mut self,
        x: &Tensor,
        xa: &Tensor,
        flush_kv_cache: bool,
    ) -> candle_core::Result<Tensor> {
        match self {
            Self::Normal(model) => model.decoder.forward(x, xa, flush_kv_cache),
            Self::Quantized(model) => model.decoder.forward(x, xa, flush_kv_cache),
        }
    }

    fn decoder_final_linear(&self, x: &Tensor) -> candle_core::Result<Tensor> {
        match self {
            Self::Normal(model) => model.decoder.final_linear(x),
            Self::Quantized(model) => model.decoder.final_linear(x),
        }
    }
}

struct LoadedWhisperModel {
    weights: WhisperWeights,
    config: WhisperConfig,
    tokenizer: WhisperTokenizer,
    mel_filters: Vec<f32>,
    suppress_mask: Vec<f32>,
    sot_token: u32,
    eot_token: u32,
    transcribe_token: u32,
    no_timestamps_token: u32,
    no_speech_token: Option<u32>,
    startofprev_token: Option<u32>,
    timestamp_begin: Option<u32>,
    language_tokens: Vec<(String, u32)>,
}

impl LoadedWhisperModel {
    fn load(model_dir: &Path, spec: &LocalWhisperModelSpec) -> Result<Self, VoiceError> {
        let config_path = model_dir.join(CONFIG_FILE_NAME);
        let tokenizer_path = model_dir.join(TOKENIZER_FILE_NAME);
        let weights_path = model_dir.join(spec.weights_local_file);

        let config_raw = fs::read_to_string(&config_path).map_err(|err| {
            VoiceError::internal(format!(
                "Failed to read Whisper config '{}': {err}",
                config_path.display()
            ))
        })?;
        let config: WhisperConfig = serde_json::from_str(&config_raw)
            .map_err(|err| VoiceError::internal(format!("Invalid Whisper config JSON: {err}")))?;

        let tokenizer = WhisperTokenizer::from_file(&tokenizer_path)?;
        let mel_filters = whisper_slaney_mel_filters(config.num_mel_bins);

        let device = Device::Cpu;
        let weights = match spec.weights_format {
            LocalWeightsFormat::Gguf => {
                let vb = QuantizedVarBuilder::from_gguf(&weights_path, &device).map_err(|err| {
                    VoiceError::internal(format!(
                        "Failed to load GGUF Whisper weights '{}': {err}",
                        weights_path.display()
                    ))
                })?;
                let model = QuantizedWhisper::load(&vb, config.clone()).map_err(|err| {
                    VoiceError::internal(format!("Failed to initialize quantized Whisper: {err}"))
                })?;
                WhisperWeights::Quantized(model)
            }
            LocalWeightsFormat::Safetensors => {
                let bytes = fs::read(&weights_path).map_err(|err| {
                    VoiceError::internal(format!(
                        "Failed to read safetensors weights '{}': {err}",
                        weights_path.display()
                    ))
                })?;
                let vb = candle_nn::VarBuilder::from_buffered_safetensors(bytes, DTYPE, &device)
                    .map_err(|err| {
                        VoiceError::internal(format!(
                            "Failed to parse safetensors Whisper weights: {err}"
                        ))
                    })?;
                let model = NormalWhisper::load(&vb, config.clone()).map_err(|err| {
                    VoiceError::internal(format!("Failed to initialize Whisper model: {err}"))
                })?;
                WhisperWeights::Normal(model)
            }
        };

        let sot_token = tokenizer.token_id(m::SOT_TOKEN).ok_or_else(|| {
            VoiceError::internal("Whisper tokenizer is missing <|startoftranscript|>")
        })?;
        let eot_token = tokenizer
            .token_id(m::EOT_TOKEN)
            .ok_or_else(|| VoiceError::internal("Whisper tokenizer is missing <|endoftext|>"))?;
        let transcribe_token = tokenizer
            .token_id(m::TRANSCRIBE_TOKEN)
            .ok_or_else(|| VoiceError::internal("Whisper tokenizer is missing <|transcribe|>"))?;
        let no_timestamps_token = tokenizer
            .token_id(m::NO_TIMESTAMPS_TOKEN)
            .ok_or_else(|| VoiceError::internal("Whisper tokenizer is missing <|notimestamps|>"))?;
        let no_speech_token = m::NO_SPEECH_TOKENS
            .iter()
            .find_map(|tok| tokenizer.token_id(tok));
        let startofprev_token = tokenizer.token_id(STARTOFPREV_TOKEN);
        let timestamp_begin = tokenizer.token_id("<|0.00|>");
        let language_tokens = tokenizer.language_tokens();

        let mut suppress_mask = vec![0.0_f32; config.vocab_size];
        for &tok_id in &config.suppress_tokens {
            if let Some(slot) = suppress_mask.get_mut(tok_id as usize) {
                *slot = f32::NEG_INFINITY;
            }
        }
        for control_tok in [
            Some(sot_token),
            Some(transcribe_token),
            tokenizer.token_id(m::TRANSLATE_TOKEN),
            Some(no_timestamps_token),
            no_speech_token,
            startofprev_token,
        ]
        .into_iter()
        .flatten()
        {
            if let Some(slot) = suppress_mask.get_mut(control_tok as usize) {
                *slot = f32::NEG_INFINITY;
            }
        }
        for &(_, lang_id) in &language_tokens {
            if let Some(slot) = suppress_mask.get_mut(lang_id as usize) {
                *slot = f32::NEG_INFINITY;
            }
        }
        if let Some(ts_begin) = timestamp_begin {
            for slot in suppress_mask.iter_mut().skip(ts_begin as usize) {
                *slot = f32::NEG_INFINITY;
            }
        }

        Ok(Self {
            weights,
            config,
            tokenizer,
            mel_filters,
            suppress_mask,
            sot_token,
            eot_token,
            transcribe_token,
            no_timestamps_token,
            no_speech_token,
            startofprev_token,
            timestamp_begin,
            language_tokens,
        })
    }

    fn transcribe(
        &mut self,
        samples_16khz: &[f32],
        requested_language: Option<&str>,
        initial_prompt: Option<&str>,
        cancel: &CancellationToken,
    ) -> Result<TranscriptionOutput, VoiceError> {
        let device = Device::Cpu;
        let forced_lang =
            requested_language.and_then(|lang| self.tokenizer.language_token_id(lang));
        let prompt_tokens = initial_prompt
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(|p| self.tokenizer.encode_prompt(p, MAX_PROMPT_TOKENS))
            .filter(|ids| !ids.is_empty());

        let mut detected_language = forced_lang.as_ref().map(|(code, _)| code.clone());
        let mut active_lang_token = forced_lang.map(|(_, id)| id);
        let mut chunk_texts = Vec::new();

        for chunk in samples_16khz.chunks(WHISPER_CHUNK_SAMPLES) {
            if cancel.is_cancelled() {
                return Err(VoiceError::cancelled());
            }
            let chunk_peak = chunk.iter().fold(0.0_f32, |acc, &s| {
                acc.max(if s.is_finite() { s.abs() } else { 0.0 })
            });
            if chunk_peak < SPEECH_ACTIVITY_RMS_THRESHOLD {
                continue;
            }

            let mel_tensor =
                chunk_pcm_to_mel_tensor(&self.config, chunk, &self.mel_filters, &device)?;
            self.weights.reset_kv_cache();
            let audio_features = self
                .weights
                .encoder_forward(&mel_tensor, true)
                .map_err(|err| VoiceError::internal(format!("Whisper encoder failed: {err}")))?;

            if cancel.is_cancelled() {
                return Err(VoiceError::cancelled());
            }

            if active_lang_token.is_none() && !self.language_tokens.is_empty() {
                let (code, tok_id) = self.detect_language(&audio_features, &device)?;
                detected_language = Some(code);
                active_lang_token = Some(tok_id);
            }

            if cancel.is_cancelled() {
                return Err(VoiceError::cancelled());
            }

            let text = self.decode_chunk(
                &audio_features,
                active_lang_token,
                prompt_tokens.as_deref(),
                &device,
                cancel,
            )?;
            if !text.is_empty() {
                chunk_texts.push(text);
            }
        }

        Ok(TranscriptionOutput {
            text: chunk_texts.join(" ").trim().to_string(),
            detected_language,
        })
    }

    fn detect_language(
        &mut self,
        audio_features: &Tensor,
        device: &Device,
    ) -> Result<(String, u32), VoiceError> {
        let sot = Tensor::new(&[self.sot_token], device)
            .and_then(|t| t.unsqueeze(0))
            .map_err(|err| VoiceError::internal(format!("Whisper SOT tensor failed: {err}")))?;
        let ys = self
            .weights
            .decoder_forward(&sot, audio_features, true)
            .map_err(|err| {
                VoiceError::internal(format!("Whisper language detection failed: {err}"))
            })?;
        let logits = self
            .weights
            .decoder_final_linear(&ys.i((..1, ..1)).map_err(|err| {
                VoiceError::internal(format!("Whisper language slice failed: {err}"))
            })?)
            .map_err(|err| {
                VoiceError::internal(format!("Whisper language projection failed: {err}"))
            })?
            .i((0, 0))
            .map_err(|err| VoiceError::internal(format!("Whisper language index failed: {err}")))?;

        let logits_vec = logits
            .to_vec1::<f32>()
            .map_err(|err| VoiceError::internal(format!("Whisper logits read failed: {err}")))?;

        let mut best_code = "en".to_string();
        let mut best_id = self
            .language_tokens
            .first()
            .map(|(_, id)| *id)
            .unwrap_or(self.sot_token);
        let mut best_score = f32::NEG_INFINITY;

        for (code, id) in &self.language_tokens {
            if let Some(&score) = logits_vec.get(*id as usize) {
                if score > best_score {
                    best_score = score;
                    best_code = code.clone();
                    best_id = *id;
                }
            }
        }

        Ok((best_code, best_id))
    }

    fn decode_chunk(
        &mut self,
        audio_features: &Tensor,
        lang_token: Option<u32>,
        prompt_tokens: Option<&[u32]>,
        device: &Device,
        cancel: &CancellationToken,
    ) -> Result<String, VoiceError> {
        let mut tokens = Vec::with_capacity(80);
        if let (Some(prev_tok), Some(prompt)) = (self.startofprev_token, prompt_tokens) {
            if !prompt.is_empty() {
                tokens.push(prev_tok);
                tokens.extend_from_slice(prompt);
            }
        }
        let sot_index = tokens.len();
        tokens.push(self.sot_token);
        if let Some(lang) = lang_token {
            tokens.push(lang);
        }
        tokens.push(self.transcribe_token);
        tokens.push(self.no_timestamps_token);

        let max_decode_tokens = self
            .config
            .max_target_positions
            .saturating_sub(tokens.len())
            .min(224);
        let mut generated = Vec::new();
        let suppress_tensor =
            Tensor::new(self.suppress_mask.as_slice(), device).map_err(|err| {
                VoiceError::internal(format!("Whisper suppress tensor failed: {err}"))
            })?;

        for step in 0..max_decode_tokens {
            if cancel.is_cancelled() {
                return Err(VoiceError::cancelled());
            }

            let token_tensor = Tensor::new(tokens.as_slice(), device)
                .and_then(|t| t.unsqueeze(0))
                .map_err(|err| {
                    VoiceError::internal(format!("Whisper token tensor failed: {err}"))
                })?;
            let ys = self
                .weights
                .decoder_forward(&token_tensor, audio_features, step == 0)
                .map_err(|err| VoiceError::internal(format!("Whisper decoder failed: {err}")))?;

            let (_, seq_len, _) = ys.dims3().map_err(|err| {
                VoiceError::internal(format!("Whisper decoder dims failed: {err}"))
            })?;

            if step == 0 {
                if let Some(no_speech_id) = self.no_speech_token {
                    let sot_hidden = ys.i((..1, sot_index..sot_index + 1)).map_err(|err| {
                        VoiceError::internal(format!("Whisper SOT hidden slice failed: {err}"))
                    })?;
                    let sot_logits = self
                        .weights
                        .decoder_final_linear(&sot_hidden)
                        .map_err(|err| {
                            VoiceError::internal(format!("Whisper SOT projection failed: {err}"))
                        })?
                        .i((0, 0))
                        .map_err(|err| {
                            VoiceError::internal(format!("Whisper SOT logits index failed: {err}"))
                        })?;
                    let probs = softmax_last_dim(&sot_logits).map_err(|err| {
                        VoiceError::internal(format!("Whisper softmax failed: {err}"))
                    })?;
                    let no_speech_prob = probs
                        .i(no_speech_id as usize)
                        .and_then(|t| t.to_scalar::<f32>())
                        .unwrap_or(0.0);
                    if no_speech_prob > NO_SPEECH_PROB_THRESHOLD {
                        return Ok(String::new());
                    }
                }
            }

            let last_hidden = ys.i((..1, seq_len - 1..seq_len)).map_err(|err| {
                VoiceError::internal(format!("Whisper hidden slice failed: {err}"))
            })?;
            let raw_logits = self
                .weights
                .decoder_final_linear(&last_hidden)
                .map_err(|err| VoiceError::internal(format!("Whisper projection failed: {err}")))?
                .i((0, 0))
                .map_err(|err| {
                    VoiceError::internal(format!("Whisper logits index failed: {err}"))
                })?;

            let masked = raw_logits
                .broadcast_add(&suppress_tensor)
                .map_err(|err| VoiceError::internal(format!("Whisper mask failed: {err}")))?;
            let logits_vec = masked.to_vec1::<f32>().map_err(|err| {
                VoiceError::internal(format!("Whisper logits read failed: {err}"))
            })?;

            let next_token = logits_vec
                .iter()
                .enumerate()
                .max_by(|(_, a), (_, b)| a.total_cmp(b))
                .map(|(idx, _)| idx as u32)
                .unwrap_or(self.eot_token);

            if next_token == self.eot_token {
                break;
            }
            if let Some(ts_begin) = self.timestamp_begin {
                if next_token >= ts_begin {
                    break;
                }
            }

            tokens.push(next_token);
            generated.push(next_token);

            if has_repeating_hallucination_loop(&generated) {
                break;
            }
        }

        Ok(self.tokenizer.decode(&generated, true).trim().to_string())
    }
}

fn has_repeating_hallucination_loop(tokens: &[u32]) -> bool {
    let len = tokens.len();
    for period in 1..=4 {
        let min_window = period * 4;
        if len < min_window {
            continue;
        }
        let pattern = &tokens[len - period..];
        let mut repeats = 1usize;
        let mut cursor = len - period;
        while cursor >= period && &tokens[cursor - period..cursor] == pattern {
            repeats += 1;
            cursor -= period;
        }
        if repeats >= 4 {
            return true;
        }
    }
    false
}

struct CachedWhisperModel {
    model_id: LocalWhisperModelId,
    model: Arc<StdMutex<LoadedWhisperModel>>,
    last_used: Instant,
}

pub struct LocalWhisperRuntime {
    models_dir: PathBuf,
    cached: Arc<AsyncMutex<Option<CachedWhisperModel>>>,
    active_downloads:
        Arc<StdMutex<std::collections::HashMap<LocalWhisperModelId, CancellationToken>>>,
    reaper_cancel: CancellationToken,
    reaper_started: AtomicBool,
}

impl LocalWhisperRuntime {
    pub fn new(models_dir: PathBuf) -> Self {
        Self {
            models_dir,
            cached: Arc::new(AsyncMutex::new(None)),
            active_downloads: Arc::new(StdMutex::new(std::collections::HashMap::new())),
            reaper_cancel: CancellationToken::new(),
            reaper_started: AtomicBool::new(false),
        }
    }

    pub fn models_dir(&self) -> &Path {
        &self.models_dir
    }

    pub fn model_dir(&self, model: LocalWhisperModelId) -> PathBuf {
        self.models_dir.join(model.spec().slug)
    }

    pub fn is_installed(&self, model: LocalWhisperModelId) -> bool {
        let spec = model.spec();
        let dir = self.model_dir(model);
        let manifest_path = dir.join(MANIFEST_FILE_NAME);
        let Ok(raw) = fs::read_to_string(&manifest_path) else {
            return false;
        };
        let Ok(manifest) = serde_json::from_str::<InstalledModelManifest>(&raw) else {
            return false;
        };
        manifest.model_id == model
            && manifest.hf_commit == spec.hf_commit
            && manifest.weights_file == spec.weights_local_file
            && manifest
                .weights_sha256
                .eq_ignore_ascii_case(spec.weights_sha256)
            && dir.join(CONFIG_FILE_NAME).is_file()
            && dir.join(TOKENIZER_FILE_NAME).is_file()
            && dir.join(spec.weights_local_file).is_file()
    }

    pub fn disk_size_bytes(&self, model: LocalWhisperModelId) -> u64 {
        let dir = self.model_dir(model);
        let Ok(entries) = fs::read_dir(&dir) else {
            return 0;
        };
        entries
            .flatten()
            .filter_map(|e| e.metadata().ok())
            .filter(|m| m.is_file())
            .map(|m| m.len())
            .sum()
    }

    pub async fn list_model_statuses(&self) -> Vec<LocalModelStatusView> {
        let loaded_id = {
            let guard = self.cached.lock().await;
            guard.as_ref().map(|entry| entry.model_id)
        };
        let downloading_ids: std::collections::HashSet<LocalWhisperModelId> = self
            .active_downloads
            .lock()
            .map(|g| g.keys().copied().collect())
            .unwrap_or_default();

        LocalWhisperModelId::ALL
            .into_iter()
            .map(|id| {
                let spec = id.spec();
                let installed = self.is_installed(id);
                let disk_size_bytes = if installed {
                    self.disk_size_bytes(id)
                } else {
                    0
                };
                LocalModelStatusView {
                    id,
                    display_name: spec.display_name.to_string(),
                    description: spec.description.to_string(),
                    recommended: spec.recommended,
                    installed,
                    loaded: loaded_id == Some(id),
                    downloading: downloading_ids.contains(&id),
                    total_size_bytes: spec.total_size_bytes(),
                    disk_size_bytes,
                }
            })
            .collect()
    }

    pub async fn unload_model(&self) -> bool {
        let mut guard = self.cached.lock().await;
        guard.take().is_some()
    }

    pub async fn delete_model(&self, model: LocalWhisperModelId) -> Result<(), VoiceError> {
        self.cancel_download(Some(model));
        {
            let mut guard = self.cached.lock().await;
            if guard.as_ref().is_some_and(|e| e.model_id == model) {
                guard.take();
            }
        }
        let dir = self.model_dir(model);
        if dir.exists() {
            fs::remove_dir_all(&dir).map_err(|err| {
                VoiceError::internal(format!(
                    "Failed to delete voice model directory '{}': {err}",
                    dir.display()
                ))
            })?;
        }
        Ok(())
    }

    pub fn cancel_download(&self, model: Option<LocalWhisperModelId>) -> bool {
        let Ok(mut guard) = self.active_downloads.lock() else {
            return false;
        };
        match model {
            Some(id) => {
                if let Some(token) = guard.remove(&id) {
                    token.cancel();
                    true
                } else {
                    false
                }
            }
            None => {
                if guard.is_empty() {
                    return false;
                }
                for (_, token) in guard.drain() {
                    token.cancel();
                }
                true
            }
        }
    }

    pub async fn shutdown(&self) {
        self.cancel_download(None);
        self.reaper_cancel.cancel();
        self.unload_model().await;
    }

    pub async fn download_model(
        &self,
        model: LocalWhisperModelId,
        on_progress: Option<DownloadProgressCallback>,
    ) -> Result<(), VoiceError> {
        self.download_model_from_base_url(model, DEFAULT_HF_BASE_URL, on_progress)
            .await
    }

    pub async fn download_model_from_base_url(
        &self,
        model: LocalWhisperModelId,
        base_url: &str,
        on_progress: Option<DownloadProgressCallback>,
    ) -> Result<(), VoiceError> {
        let cancel = {
            let mut guard = self
                .active_downloads
                .lock()
                .map_err(|_| VoiceError::internal("Download state lock poisoned."))?;
            if guard.contains_key(&model) {
                return Err(VoiceError::already_active(format!(
                    "Model '{}' is already downloading.",
                    model.spec().display_name
                )));
            }
            let token = CancellationToken::new();
            guard.insert(model, token.clone());
            token
        };

        let result = self
            .run_download_flow(model, base_url, &cancel, on_progress.as_ref())
            .await;

        if let Ok(mut guard) = self.active_downloads.lock() {
            guard.remove(&model);
        }

        if let Err(ref err) = result {
            if let Some(cb) = &on_progress {
                if matches!(err, VoiceError::Cancelled(_)) {
                    cb(VoiceDownloadProgressEvent::Cancelled { model });
                } else {
                    cb(VoiceDownloadProgressEvent::Error {
                        model,
                        message: err.to_string(),
                    });
                }
            }
        }

        result
    }

    async fn run_download_flow(
        &self,
        model: LocalWhisperModelId,
        base_url: &str,
        cancel: &CancellationToken,
        on_progress: Option<&DownloadProgressCallback>,
    ) -> Result<(), VoiceError> {
        let spec = model.spec();
        let dir = self.model_dir(model);
        fs::create_dir_all(&dir).map_err(|err| {
            VoiceError::internal(format!(
                "Failed to create voice model directory '{}': {err}",
                dir.display()
            ))
        })?;

        let client = Client::builder()
            .connect_timeout(Duration::from_secs(20))
            .read_timeout(Duration::from_secs(60))
            .user_agent("SeriDesktop/0.2 (+https://seriora.ai)")
            .build()
            .map_err(|err| {
                VoiceError::network(format!("Failed to build download client: {err}"))
            })?;

        let total_expected = spec.total_size_bytes();
        let mut downloaded_total = 0u64;

        let config_url = spec.file_url(base_url, spec.config_remote_file);
        let config_bytes = download_small_file(&client, &config_url, cancel).await?;
        let _: WhisperConfig = serde_json::from_slice(&config_bytes).map_err(|err| {
            VoiceError::internal(format!("Downloaded Whisper config.json is invalid: {err}"))
        })?;
        atomic_write(&dir.join(CONFIG_FILE_NAME), &config_bytes).map_err(|err| {
            VoiceError::internal(format!("Failed to write Whisper config.json: {err}"))
        })?;
        downloaded_total = downloaded_total.saturating_add(config_bytes.len() as u64);
        emit_download_progress(on_progress, model, downloaded_total, Some(total_expected));

        let tokenizer_url = spec.file_url(base_url, spec.tokenizer_remote_file);
        let tokenizer_bytes = download_small_file(&client, &tokenizer_url, cancel).await?;
        let tokenizer_str = std::str::from_utf8(&tokenizer_bytes).map_err(|err| {
            VoiceError::internal(format!(
                "Downloaded Whisper tokenizer.json is not valid UTF-8: {err}"
            ))
        })?;
        let _ = WhisperTokenizer::from_json_str(tokenizer_str)?;
        atomic_write(&dir.join(TOKENIZER_FILE_NAME), &tokenizer_bytes).map_err(|err| {
            VoiceError::internal(format!("Failed to write Whisper tokenizer.json: {err}"))
        })?;
        downloaded_total = downloaded_total.saturating_add(tokenizer_bytes.len() as u64);
        emit_download_progress(on_progress, model, downloaded_total, Some(total_expected));

        let weights_url = spec.file_url(base_url, spec.weights_remote_file);
        let weights_final_path = dir.join(spec.weights_local_file);
        let weights_tmp_path = dir.join(format!(
            "{}.{}.{}.tmp",
            spec.weights_local_file,
            std::process::id(),
            uuid::Uuid::new_v4().simple()
        ));

        let stream_result = stream_verified_weights_to_tmp(
            &client,
            &weights_url,
            &weights_tmp_path,
            model,
            spec.weights_sha256,
            downloaded_total,
            total_expected,
            cancel,
            on_progress,
        )
        .await;

        if let Err(err) = stream_result {
            let _ = fs::remove_file(&weights_tmp_path);
            return Err(err);
        }

        if let Err(err) = rename_file_into_place(&weights_tmp_path, &weights_final_path) {
            let _ = fs::remove_file(&weights_tmp_path);
            return Err(VoiceError::internal(format!(
                "Failed to finalize downloaded Whisper weights: {err}"
            )));
        }

        let manifest = InstalledModelManifest {
            model_id: model,
            hf_repo: spec.hf_repo.to_string(),
            hf_commit: spec.hf_commit.to_string(),
            weights_file: spec.weights_local_file.to_string(),
            weights_sha256: spec.weights_sha256.to_string(),
        };
        let manifest_bytes = serde_json::to_vec_pretty(&manifest).map_err(|err| {
            VoiceError::internal(format!("Failed to serialize model manifest: {err}"))
        })?;
        atomic_write(&dir.join(MANIFEST_FILE_NAME), &manifest_bytes).map_err(|err| {
            VoiceError::internal(format!("Failed to write model manifest: {err}"))
        })?;

        if let Some(cb) = on_progress {
            cb(VoiceDownloadProgressEvent::Ready { model });
        }

        Ok(())
    }

    pub async fn transcribe(
        &self,
        model: LocalWhisperModelId,
        samples_16khz: Vec<f32>,
        language: Option<String>,
        initial_prompt: Option<String>,
        cancel: CancellationToken,
    ) -> Result<TranscriptionOutput, VoiceError> {
        if !self.is_installed(model) {
            return Err(VoiceError::model_not_installed(format!(
                "{} is not downloaded yet. Download it in Voice settings to dictate offline.",
                model.spec().display_name
            )));
        }

        let loaded_arc = self.get_or_load_model(model, &cancel).await?;
        self.ensure_reaper_started();

        let task_cancel = cancel.clone();
        let output = tokio::task::spawn_blocking(move || {
            if task_cancel.is_cancelled() {
                return Err(VoiceError::cancelled());
            }
            let mut guard = loaded_arc
                .lock()
                .map_err(|_| VoiceError::internal("Local Whisper model lock poisoned."))?;
            guard.transcribe(
                &samples_16khz,
                language.as_deref(),
                initial_prompt.as_deref(),
                &task_cancel,
            )
        })
        .await
        .map_err(|err| VoiceError::internal(format!("Whisper inference task failed: {err}")))??;

        {
            let mut guard = self.cached.lock().await;
            if let Some(entry) = guard.as_mut() {
                if entry.model_id == model {
                    entry.last_used = Instant::now();
                }
            }
        }

        Ok(output)
    }

    async fn get_or_load_model(
        &self,
        model: LocalWhisperModelId,
        cancel: &CancellationToken,
    ) -> Result<Arc<StdMutex<LoadedWhisperModel>>, VoiceError> {
        {
            let mut guard = self.cached.lock().await;
            if let Some(entry) = guard.as_mut() {
                if entry.model_id == model {
                    entry.last_used = Instant::now();
                    return Ok(Arc::clone(&entry.model));
                }
                // Drop previous model weights before allocating new ones.
                guard.take();
            }
        }

        if cancel.is_cancelled() {
            return Err(VoiceError::cancelled());
        }

        let model_dir = self.model_dir(model);
        let spec = model.spec();
        let loaded =
            tokio::task::spawn_blocking(move || LoadedWhisperModel::load(&model_dir, spec))
                .await
                .map_err(|err| {
                    VoiceError::internal(format!("Whisper model loader panicked: {err}"))
                })??;

        if cancel.is_cancelled() {
            return Err(VoiceError::cancelled());
        }

        let arc = Arc::new(StdMutex::new(loaded));
        {
            let mut guard = self.cached.lock().await;
            *guard = Some(CachedWhisperModel {
                model_id: model,
                model: Arc::clone(&arc),
                last_used: Instant::now(),
            });
        }
        Ok(arc)
    }

    fn ensure_reaper_started(&self) {
        if self
            .reaper_started
            .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
            .is_err()
        {
            return;
        }
        let Ok(handle) = tokio::runtime::Handle::try_current() else {
            self.reaper_started.store(false, Ordering::SeqCst);
            return;
        };
        let cached = Arc::clone(&self.cached);
        let cancel = self.reaper_cancel.clone();
        handle.spawn(async move {
            let mut interval = tokio::time::interval(REAPER_CHECK_INTERVAL);
            interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
            loop {
                tokio::select! {
                    biased;
                    () = cancel.cancelled() => break,
                    _ = interval.tick() => {
                        let mut guard = cached.lock().await;
                        if let Some(entry) = guard.as_ref() {
                            if entry.last_used.elapsed() >= MODEL_IDLE_UNLOAD_TIMEOUT {
                                guard.take();
                            }
                        }
                    }
                }
            }
        });
    }
}

async fn download_small_file(
    client: &Client,
    url: &str,
    cancel: &CancellationToken,
) -> Result<Vec<u8>, VoiceError> {
    let response = tokio::select! {
        biased;
        () = cancel.cancelled() => return Err(VoiceError::cancelled()),
        res = client.get(url).send() => {
            res.map_err(|err| VoiceError::network(format!("Model download request failed: {err}")))?
        }
    };

    if !response.status().is_success() {
        return Err(VoiceError::network(format!(
            "Model download returned HTTP {} for '{}'.",
            response.status().as_u16(),
            url
        )));
    }

    let bytes = tokio::select! {
        biased;
        () = cancel.cancelled() => return Err(VoiceError::cancelled()),
        res = response.bytes() => {
            res.map_err(|err| VoiceError::network(format!("Model download body failed: {err}")))?
        }
    };
    Ok(bytes.to_vec())
}

#[allow(clippy::too_many_arguments)]
async fn stream_verified_weights_to_tmp(
    client: &Client,
    url: &str,
    tmp_path: &Path,
    model: LocalWhisperModelId,
    expected_sha256: &str,
    base_downloaded: u64,
    total_expected: u64,
    cancel: &CancellationToken,
    on_progress: Option<&DownloadProgressCallback>,
) -> Result<(), VoiceError> {
    let response = tokio::select! {
        biased;
        () = cancel.cancelled() => return Err(VoiceError::cancelled()),
        res = client.get(url).send() => {
            res.map_err(|err| VoiceError::network(format!("Model weights download failed: {err}")))?
        }
    };

    if !response.status().is_success() {
        return Err(VoiceError::network(format!(
            "Model weights download returned HTTP {}.",
            response.status().as_u16()
        )));
    }

    let total_bytes = response
        .content_length()
        .map(|len| base_downloaded.saturating_add(len))
        .unwrap_or(total_expected);

    let mut file = File::create(tmp_path).map_err(|err| {
        VoiceError::internal(format!(
            "Failed to create temporary model file '{}': {err}",
            tmp_path.display()
        ))
    })?;

    let mut hasher = Sha256::new();
    let mut downloaded = base_downloaded;
    let mut last_emit = Instant::now()
        .checked_sub(PROGRESS_EMIT_THROTTLE)
        .unwrap_or_else(Instant::now);
    let mut last_percent: Option<u8> = None;

    let mut stream = response.bytes_stream();
    loop {
        let next_chunk = tokio::select! {
            biased;
            () = cancel.cancelled() => return Err(VoiceError::cancelled()),
            chunk = stream.next() => chunk,
        };
        let Some(chunk_res) = next_chunk else {
            break;
        };
        let chunk = chunk_res
            .map_err(|err| VoiceError::network(format!("Model download stream failed: {err}")))?;
        file.write_all(&chunk).map_err(|err| {
            VoiceError::internal(format!("Failed to write model weights chunk: {err}"))
        })?;
        hasher.update(&chunk);
        downloaded = downloaded.saturating_add(chunk.len() as u64);

        let percent = compute_percent(downloaded, Some(total_bytes));
        let percent_advanced = match (percent, last_percent) {
            (Some(curr), Some(prev)) => curr.saturating_sub(prev) >= PROGRESS_MIN_PERCENT_DELTA,
            (Some(_), None) => true,
            _ => false,
        };
        if last_emit.elapsed() >= PROGRESS_EMIT_THROTTLE || percent_advanced {
            last_emit = Instant::now();
            last_percent = percent;
            emit_download_progress(on_progress, model, downloaded, Some(total_bytes));
        }
    }

    file.sync_all()
        .map_err(|err| VoiceError::internal(format!("Failed to fsync model weights: {err}")))?;
    drop(file);

    if let Some(cb) = on_progress {
        cb(VoiceDownloadProgressEvent::Verifying { model });
    }

    let actual_sha256 = hex_encode(&hasher.finalize());
    if !actual_sha256.eq_ignore_ascii_case(expected_sha256) {
        return Err(VoiceError::internal(format!(
            "SHA-256 verification failed for {}: expected {expected_sha256}, got {actual_sha256}.",
            model.spec().display_name
        )));
    }

    Ok(())
}

fn emit_download_progress(
    on_progress: Option<&DownloadProgressCallback>,
    model: LocalWhisperModelId,
    downloaded_bytes: u64,
    total_bytes: Option<u64>,
) {
    if let Some(cb) = on_progress {
        cb(VoiceDownloadProgressEvent::Downloading {
            model,
            downloaded_bytes,
            total_bytes,
            percent: compute_percent(downloaded_bytes, total_bytes),
        });
    }
}

fn compute_percent(downloaded: u64, total: Option<u64>) -> Option<u8> {
    let total = total.filter(|&t| t > 0)?;
    let pct = (u128::from(downloaded).saturating_mul(100) / u128::from(total)).min(100);
    Some(pct as u8)
}

fn hex_encode(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for &b in bytes {
        out.push(HEX[(b >> 4) as usize] as char);
        out.push(HEX[(b & 0x0f) as usize] as char);
    }
    out
}

fn rename_file_into_place(tmp_path: &Path, target_path: &Path) -> std::io::Result<()> {
    #[cfg(windows)]
    {
        for attempt in 0..5 {
            match fs::rename(tmp_path, target_path) {
                Ok(()) => return Ok(()),
                Err(_) if attempt < 4 => {
                    let _ = fs::remove_file(target_path);
                    std::thread::sleep(Duration::from_millis(25));
                }
                Err(err) => return Err(err),
            }
        }
        unreachable!("rename loop returns on last attempt");
    }

    #[cfg(not(windows))]
    {
        fs::rename(tmp_path, target_path)
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use tempfile::tempdir;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    use super::*;

    fn minimal_whisper_config_json() -> String {
        serde_json::json!({
            "num_mel_bins": 80,
            "max_source_positions": 1500,
            "d_model": 384,
            "encoder_attention_heads": 6,
            "encoder_layers": 4,
            "vocab_size": 51865,
            "max_target_positions": 448,
            "decoder_attention_heads": 6,
            "decoder_layers": 4,
            "suppress_tokens": []
        })
        .to_string()
    }

    fn minimal_tokenizer_json() -> String {
        serde_json::json!({
            "model": { "vocab": { "hello": 1 }, "merges": [] },
            "added_tokens": [
                { "id": 50257, "content": "<|endoftext|>", "special": true },
                { "id": 50258, "content": "<|startoftranscript|>", "special": true }
            ]
        })
        .to_string()
    }

    #[test]
    fn repetition_detector_catches_hallucination_cycles_without_false_positives() {
        assert!(has_repeating_hallucination_loop(&[42, 42, 42, 42]));
        assert!(has_repeating_hallucination_loop(&[
            1, 2, 10, 11, 10, 11, 10, 11, 10, 11
        ]));
        assert!(!has_repeating_hallucination_loop(&[1, 2, 3, 4, 5, 6, 7, 8]));
        assert!(!has_repeating_hallucination_loop(&[10, 10, 10]));
    }

    #[tokio::test]
    async fn download_rejects_wrong_sha256_and_cleans_up_tmp_files() {
        let dir = tempdir().unwrap();
        let runtime = LocalWhisperRuntime::new(dir.path().to_path_buf());

        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let cfg_body = minimal_whisper_config_json();
        let tok_body = minimal_tokenizer_json();

        let server = tokio::spawn(async move {
            for _ in 0..3 {
                let Ok((mut socket, _)) = listener.accept().await else {
                    break;
                };
                let mut buf = [0u8; 2048];
                let n = socket.read(&mut buf).await.unwrap_or(0);
                let req = String::from_utf8_lossy(&buf[..n]);
                let body: Vec<u8> = if req.contains("config-tiny.json") {
                    cfg_body.as_bytes().to_vec()
                } else if req.contains("tokenizer-tiny.json") {
                    tok_body.as_bytes().to_vec()
                } else {
                    b"corrupted-gguf-payload".to_vec()
                };
                let header = format!(
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    body.len()
                );
                let _ = socket.write_all(header.as_bytes()).await;
                let _ = socket.write_all(&body).await;
            }
        });

        let events = Arc::new(Mutex::new(Vec::<VoiceDownloadProgressEvent>::new()));
        let cb_events = Arc::clone(&events);
        let cb: DownloadProgressCallback = Arc::new(move |evt| {
            cb_events.lock().unwrap().push(evt);
        });

        let err = runtime
            .download_model_from_base_url(
                LocalWhisperModelId::TinyQ8,
                &format!("http://{addr}"),
                Some(cb),
            )
            .await
            .unwrap_err();
        assert!(err.to_string().contains("SHA-256 verification failed"));
        assert!(!runtime.is_installed(LocalWhisperModelId::TinyQ8));

        let model_dir = runtime.model_dir(LocalWhisperModelId::TinyQ8);
        let remaining_tmps: Vec<_> = fs::read_dir(&model_dir)
            .unwrap()
            .flatten()
            .filter(|e| e.file_name().to_string_lossy().ends_with(".tmp"))
            .collect();
        assert!(
            remaining_tmps.is_empty(),
            "temporary file must be cleaned up"
        );

        {
            let recorded = events.lock().unwrap();
            assert!(recorded
                .iter()
                .any(|e| matches!(e, VoiceDownloadProgressEvent::Verifying { .. })));
            assert!(recorded
                .iter()
                .any(|e| matches!(e, VoiceDownloadProgressEvent::Error { .. })));
        }

        let _ = server.await;
    }

    #[tokio::test]
    async fn download_cancellation_aborts_cleanly_and_removes_tmp_files() {
        let dir = tempdir().unwrap();
        let runtime = Arc::new(LocalWhisperRuntime::new(dir.path().to_path_buf()));

        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let cfg_body = minimal_whisper_config_json();
        let tok_body = minimal_tokenizer_json();

        let server = tokio::spawn(async move {
            for _ in 0..3 {
                let Ok((mut socket, _)) = listener.accept().await else {
                    break;
                };
                let mut buf = [0u8; 2048];
                let n = socket.read(&mut buf).await.unwrap_or(0);
                let req = String::from_utf8_lossy(&buf[..n]);
                if req.contains("config-tiny.json") {
                    let resp = format!(
                        "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                        cfg_body.len(),
                        cfg_body
                    );
                    let _ = socket.write_all(resp.as_bytes()).await;
                } else if req.contains("tokenizer-tiny.json") {
                    let resp = format!(
                        "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                        tok_body.len(),
                        tok_body
                    );
                    let _ = socket.write_all(resp.as_bytes()).await;
                } else {
                    let header =
                        "HTTP/1.1 200 OK\r\nContent-Length: 1000000\r\nConnection: close\r\n\r\n";
                    let _ = socket.write_all(header.as_bytes()).await;
                    let _ = socket.write_all(&[0u8; 4096]).await;
                    tokio::time::sleep(Duration::from_secs(5)).await;
                }
            }
        });

        let events = Arc::new(Mutex::new(Vec::<VoiceDownloadProgressEvent>::new()));
        let cb_events = Arc::clone(&events);
        let cb: DownloadProgressCallback = Arc::new(move |evt| {
            cb_events.lock().unwrap().push(evt);
        });

        let rt_clone = Arc::clone(&runtime);
        let url = format!("http://{addr}");
        let dl_task = tokio::spawn(async move {
            rt_clone
                .download_model_from_base_url(LocalWhisperModelId::TinyQ8, &url, Some(cb))
                .await
        });

        tokio::time::sleep(Duration::from_millis(80)).await;
        assert!(runtime.cancel_download(Some(LocalWhisperModelId::TinyQ8)));

        let err = dl_task.await.unwrap().unwrap_err();
        assert_eq!(err.code(), crate::types::VoiceErrorCode::Cancelled);
        assert!(!runtime.is_installed(LocalWhisperModelId::TinyQ8));

        let model_dir = runtime.model_dir(LocalWhisperModelId::TinyQ8);
        let remaining_tmps: Vec<_> = fs::read_dir(&model_dir)
            .unwrap()
            .flatten()
            .filter(|e| e.file_name().to_string_lossy().ends_with(".tmp"))
            .collect();
        assert!(
            remaining_tmps.is_empty(),
            "temporary file must be cleaned up on cancel"
        );
        assert!(events
            .lock()
            .unwrap()
            .iter()
            .any(|e| matches!(e, VoiceDownloadProgressEvent::Cancelled { .. })));

        server.abort();
    }
}
