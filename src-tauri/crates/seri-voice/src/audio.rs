use std::collections::VecDeque;
use std::str::FromStr;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc, Condvar, Mutex};
use std::thread::JoinHandle;
use std::time::Duration;

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{DeviceId, ErrorKind, Sample, SampleFormat};

use crate::error::VoiceError;
use crate::types::AudioInputDeviceView;

pub const TARGET_SAMPLE_RATE: u32 = 16_000;
/// ~42 ms window at 16 kHz -> ~23.8 Hz meter cadence.
pub const LEVEL_WINDOW_SAMPLES: usize = 672;
pub const NEAR_LIMIT_WINDOW_SECS: u32 = 15;
pub const MIN_SALVAGE_DURATION_MS: u64 = 500;
pub const MIN_SPEECH_CLIP_MS: u64 = 350;
pub const MIN_ACTIVE_SPEECH_MS: u64 = 120;
pub const ACTIVITY_FRAME_SAMPLES: usize = 320; // 20 ms at 16 kHz
/// Linear amplitude threshold corresponding to -45 dBFS (`10^(-45/20)`).
pub const SPEECH_ACTIVITY_RMS_THRESHOLD: f32 = 0.005_623_413;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SpeechActivity {
    pub duration_ms: u64,
    pub active_ms: u64,
    pub rms: f32,
    pub peak: f32,
    pub has_speech: bool,
}

pub fn samples_duration_ms(num_samples_16khz: usize) -> u64 {
    ((num_samples_16khz as u64).saturating_mul(1000)) / u64::from(TARGET_SAMPLE_RATE)
}

/// Evaluates whether captured 16 kHz mono audio contains actual speech rather than
/// silence or ultra-short mic clicks, preventing Whisper hallucinations on silent clips.
pub fn analyze_speech_activity(samples_16khz: &[f32]) -> SpeechActivity {
    let duration_ms = samples_duration_ms(samples_16khz.len());
    if samples_16khz.is_empty() {
        return SpeechActivity {
            duration_ms: 0,
            active_ms: 0,
            rms: 0.0,
            peak: 0.0,
            has_speech: false,
        };
    }

    let mut total_sq = 0.0_f64;
    let mut peak = 0.0_f32;
    for &s in samples_16khz {
        let clamped = if s.is_finite() { s } else { 0.0 };
        let abs = clamped.abs();
        if abs > peak {
            peak = abs;
        }
        total_sq += f64::from(clamped) * f64::from(clamped);
    }
    let rms = (total_sq / (samples_16khz.len() as f64)).sqrt() as f32;

    let mut active_frames = 0u64;
    for frame in samples_16khz.chunks(ACTIVITY_FRAME_SAMPLES) {
        if frame.is_empty() {
            continue;
        }
        let frame_sq: f64 = frame
            .iter()
            .map(|&s| {
                let v = if s.is_finite() { f64::from(s) } else { 0.0 };
                v * v
            })
            .sum();
        let frame_rms = (frame_sq / (frame.len() as f64)).sqrt() as f32;
        if frame_rms >= SPEECH_ACTIVITY_RMS_THRESHOLD {
            active_frames += 1;
        }
    }

    let frame_ms = samples_duration_ms(ACTIVITY_FRAME_SAMPLES).max(1);
    let active_ms = active_frames.saturating_mul(frame_ms);
    let has_speech = duration_ms >= MIN_SPEECH_CLIP_MS && active_ms >= MIN_ACTIVE_SPEECH_MS;

    SpeechActivity {
        duration_ms,
        active_ms,
        rms,
        peak,
        has_speech,
    }
}

/// Encodes 16 kHz mono normalized `f32` PCM samples into a 16-bit signed PCM RIFF/WAVE buffer.
pub fn encode_wav_16khz_mono(samples: &[f32]) -> Vec<u8> {
    let data_bytes = samples.len().saturating_mul(2);
    let data_len_u32 = u32::try_from(data_bytes).unwrap_or(u32::MAX - 36);
    let riff_size = 36u32.saturating_add(data_len_u32);
    let sample_rate = TARGET_SAMPLE_RATE;
    let channels: u16 = 1;
    let bits_per_sample: u16 = 16;
    let block_align: u16 = channels * (bits_per_sample / 8);
    let byte_rate: u32 = sample_rate * u32::from(block_align);

    let mut wav = Vec::with_capacity(44 + data_bytes);
    wav.extend_from_slice(b"RIFF");
    wav.extend_from_slice(&riff_size.to_le_bytes());
    wav.extend_from_slice(b"WAVE");
    wav.extend_from_slice(b"fmt ");
    wav.extend_from_slice(&16u32.to_le_bytes()); // PCM fmt chunk size
    wav.extend_from_slice(&1u16.to_le_bytes()); // PCM audio format
    wav.extend_from_slice(&channels.to_le_bytes());
    wav.extend_from_slice(&sample_rate.to_le_bytes());
    wav.extend_from_slice(&byte_rate.to_le_bytes());
    wav.extend_from_slice(&block_align.to_le_bytes());
    wav.extend_from_slice(&bits_per_sample.to_le_bytes());
    wav.extend_from_slice(b"data");
    wav.extend_from_slice(&data_len_u32.to_le_bytes());

    let max_samples = (data_len_u32 / 2) as usize;
    for &sample in samples.iter().take(max_samples) {
        let clamped = if sample.is_finite() {
            sample.clamp(-1.0, 1.0)
        } else {
            0.0
        };
        let scaled = (clamped * f32::from(i16::MAX)).round();
        let pcm_i16 = scaled.clamp(f32::from(i16::MIN), f32::from(i16::MAX)) as i16;
        wav.extend_from_slice(&pcm_i16.to_le_bytes());
    }

    wav
}

/// Decodes a standard RIFF/WAVE PCM (16-bit signed integer or 32-bit IEEE float) buffer
/// into normalized 16 kHz mono `f32` samples suitable for `LocalWhisperRuntime`.
pub fn decode_wav_to_16khz_mono(bytes: &[u8]) -> Result<Vec<f32>, VoiceError> {
    if bytes.len() < 44 || &bytes[0..4] != b"RIFF" || &bytes[8..12] != b"WAVE" {
        return Err(VoiceError::internal(
            "Audio buffer is not a standard RIFF/WAVE file.",
        ));
    }
    let mut cursor = 12usize;
    let mut audio_format: Option<u16> = None;
    let mut channels: Option<u16> = None;
    let mut sample_rate: Option<u32> = None;
    let mut bits_per_sample: Option<u16> = None;
    let mut data_slice: Option<&[u8]> = None;

    while cursor + 8 <= bytes.len() {
        let chunk_id = &bytes[cursor..cursor + 4];
        let chunk_len = u32::from_le_bytes([
            bytes[cursor + 4],
            bytes[cursor + 5],
            bytes[cursor + 6],
            bytes[cursor + 7],
        ]) as usize;
        cursor += 8;
        let end = cursor.saturating_add(chunk_len).min(bytes.len());
        let chunk_data = &bytes[cursor..end];

        if chunk_id == b"fmt " && chunk_data.len() >= 16 {
            audio_format = Some(u16::from_le_bytes([chunk_data[0], chunk_data[1]]));
            channels = Some(u16::from_le_bytes([chunk_data[2], chunk_data[3]]));
            sample_rate = Some(u32::from_le_bytes([
                chunk_data[4],
                chunk_data[5],
                chunk_data[6],
                chunk_data[7],
            ]));
            bits_per_sample = Some(u16::from_le_bytes([chunk_data[14], chunk_data[15]]));
        } else if chunk_id == b"data" {
            data_slice = Some(chunk_data);
            break;
        }
        // RIFF chunks are word-aligned (padded to even byte boundary).
        cursor = end + (chunk_len % 2);
    }

    let fmt = audio_format.ok_or_else(|| VoiceError::internal("WAV missing fmt chunk."))?;
    let ch = channels
        .filter(|&c| c >= 1)
        .ok_or_else(|| VoiceError::internal("WAV missing valid channel count."))?;
    let sr = sample_rate
        .filter(|&r| r >= 1_000)
        .ok_or_else(|| VoiceError::internal("WAV missing valid sample rate."))?;
    let bps =
        bits_per_sample.ok_or_else(|| VoiceError::internal("WAV missing bits_per_sample."))?;
    let data = data_slice.ok_or_else(|| VoiceError::internal("WAV missing data chunk."))?;

    let samples: Vec<f32> = match (fmt, bps) {
        (1, 16) => data
            .as_chunks::<2>()
            .0
            .iter()
            .map(|c| f32::from(i16::from_le_bytes(*c)) / f32::from(i16::MAX))
            .collect(),
        (3, 32) => data
            .as_chunks::<4>()
            .0
            .iter()
            .map(|c| f32::from_le_bytes(*c))
            .collect(),
        _ => {
            return Err(VoiceError::internal(format!(
                "Unsupported WAV format (code={fmt}, bits={bps}); expected 16-bit PCM or 32-bit float."
            )));
        }
    };
    Ok(resample_to_16khz_mono(&samples, ch, sr))
}

/// Stateful streaming downmixer + linear resampler to 16 kHz mono `f32`.
#[derive(Debug, Clone)]
pub struct StreamingResampler {
    channels: usize,
    input_rate: u32,
    step: f64,
    next_pos: f64,
    prev_sample: Option<f32>,
    mono_scratch: Vec<f32>,
}

impl StreamingResampler {
    pub fn new(channels: u16, input_rate: u32) -> Self {
        let channels = usize::from(channels.max(1));
        let input_rate = input_rate.max(1);
        let step = f64::from(input_rate) / f64::from(TARGET_SAMPLE_RATE);
        Self {
            channels,
            input_rate,
            step,
            next_pos: 0.0,
            prev_sample: None,
            mono_scratch: Vec::new(),
        }
    }

    pub fn push_interleaved(&mut self, interleaved: &[f32], out: &mut Vec<f32>) {
        if interleaved.is_empty() {
            return;
        }
        let frames = interleaved.len() / self.channels;
        if frames == 0 {
            return;
        }

        self.mono_scratch.clear();
        self.mono_scratch.reserve(frames);
        if self.channels == 1 {
            for &s in &interleaved[..frames] {
                self.mono_scratch.push(if s.is_finite() { s } else { 0.0 });
            }
        } else {
            let inv_ch = 1.0 / (self.channels as f32);
            for frame in interleaved.chunks_exact(self.channels) {
                let mut sum = 0.0_f32;
                for &s in frame {
                    if s.is_finite() {
                        sum += s;
                    }
                }
                self.mono_scratch.push(sum * inv_ch);
            }
        }

        if self.input_rate == TARGET_SAMPLE_RATE {
            out.extend_from_slice(&self.mono_scratch);
            self.prev_sample = self.mono_scratch.last().copied();
            return;
        }

        // Virtual timeline for this chunk: index 0 is `prev_sample` (if present),
        // followed by `mono_scratch[0..frames]`.
        let (has_prev, prev) = match self.prev_sample {
            Some(p) => (true, p),
            None => (false, self.mono_scratch[0]),
        };
        let total_len = frames + usize::from(has_prev);
        let max_interp_pos = (total_len - 1) as f64;

        let sample_at = |idx: usize| -> f32 {
            if has_prev {
                if idx == 0 {
                    prev
                } else {
                    self.mono_scratch[idx - 1]
                }
            } else {
                self.mono_scratch[idx]
            }
        };

        while self.next_pos <= max_interp_pos {
            let idx = self.next_pos.floor() as usize;
            let frac = (self.next_pos - (idx as f64)) as f32;
            let s0 = sample_at(idx);
            let s1 = sample_at((idx + 1).min(total_len - 1));
            out.push(s0 + (s1 - s0) * frac);
            self.next_pos += self.step;
        }

        // Shift `next_pos` relative to the new `prev_sample` (last sample of this chunk),
        // which will become index 0 on the next chunk.
        self.next_pos -= max_interp_pos;
        if self.next_pos < 0.0 {
            self.next_pos = 0.0;
        }
        self.prev_sample = self.mono_scratch.last().copied();
    }
}

/// Pure helper converting an interleaved buffer at `(channels, sample_rate)` to 16 kHz mono.
pub fn resample_to_16khz_mono(interleaved: &[f32], channels: u16, sample_rate: u32) -> Vec<f32> {
    let mut resampler = StreamingResampler::new(channels, sample_rate);
    let frames = interleaved.len() / usize::from(channels.max(1));
    let expected = ((frames as u64).saturating_mul(u64::from(TARGET_SAMPLE_RATE))
        / u64::from(sample_rate.max(1))) as usize
        + 8;
    let mut out = Vec::with_capacity(expected);
    resampler.push_interleaved(interleaved, &mut out);
    out
}

#[derive(Debug, Clone, PartialEq)]
pub enum CaptureCallbackEvent {
    Level {
        rms: f32,
        peak: f32,
        elapsed_ms: u64,
        near_limit: bool,
    },
    AutoStoppedMaxDuration {
        duration_ms: u64,
    },
    DeviceDisconnected {
        salvaged: bool,
    },
}

pub type CaptureEventCallback = Arc<dyn Fn(CaptureCallbackEvent) + Send + Sync>;

pub struct CaptureStartRequest {
    pub recording_id: String,
    pub device_id: Option<String>,
    pub max_duration_secs: u32,
    pub on_event: CaptureEventCallback,
}

#[derive(Debug, Clone)]
pub struct CapturedAudio {
    pub samples_16khz: Vec<f32>,
    pub duration_ms: u64,
    pub device_name: String,
    pub auto_stopped_max_duration: bool,
    pub disconnected: bool,
    pub salvaged_disconnect: bool,
}

pub trait ActiveCaptureSession: Send {
    fn device_name(&self) -> &str;
    fn stop(self: Box<Self>) -> CapturedAudio;
    fn cancel(self: Box<Self>);
}

pub trait AudioCaptureBackend: Send + Sync {
    fn list_input_devices(&self) -> Result<Vec<AudioInputDeviceView>, VoiceError>;
    fn start_capture(
        &self,
        request: CaptureStartRequest,
    ) -> Result<Box<dyn ActiveCaptureSession>, VoiceError>;
}

/// Filters raw ALSA `hw:` / `plughw:` device names on Linux when at least one
/// default/virtual device is available.
pub fn filter_linux_alsa_devices(devices: Vec<AudioInputDeviceView>) -> Vec<AudioInputDeviceView> {
    let has_non_raw = devices
        .iter()
        .any(|d| d.is_default || !is_raw_alsa_device_name(&d.name));
    if !has_non_raw {
        return devices;
    }
    devices
        .into_iter()
        .filter(|d| d.is_default || !is_raw_alsa_device_name(&d.name))
        .collect()
}

fn is_raw_alsa_device_name(name: &str) -> bool {
    let trimmed = name.trim();
    trimmed.starts_with("hw:") || trimmed.starts_with("plughw:")
}

struct SharedCaptureBuffer {
    samples_16khz: Vec<f32>,
    max_samples: usize,
    max_duration_ms: u64,
    level_sum_sq: f64,
    level_peak: f32,
    level_count: usize,
    auto_stopped: bool,
    disconnected: bool,
    salvaged_disconnect: bool,
    stopped: bool,
}

impl SharedCaptureBuffer {
    fn new(max_duration_secs: u32) -> Self {
        let max_samples = (max_duration_secs as usize).saturating_mul(TARGET_SAMPLE_RATE as usize);
        Self {
            samples_16khz: Vec::with_capacity(
                (TARGET_SAMPLE_RATE as usize)
                    .saturating_mul(10)
                    .min(max_samples),
            ),
            max_samples,
            max_duration_ms: u64::from(max_duration_secs).saturating_mul(1000),
            level_sum_sq: 0.0,
            level_peak: 0.0,
            level_count: 0,
            auto_stopped: false,
            disconnected: false,
            salvaged_disconnect: false,
            stopped: false,
        }
    }

    fn ingest_resampled(
        &mut self,
        chunk: &[f32],
    ) -> (Option<CaptureCallbackEvent>, Option<CaptureCallbackEvent>) {
        if self.stopped || self.auto_stopped || self.disconnected || chunk.is_empty() {
            return (None, None);
        }

        let remaining = self.max_samples.saturating_sub(self.samples_16khz.len());
        let to_take = remaining.min(chunk.len());
        let slice = &chunk[..to_take];
        self.samples_16khz.extend_from_slice(slice);

        for &s in slice {
            let v = if s.is_finite() { s } else { 0.0 };
            let abs = v.abs();
            if abs > self.level_peak {
                self.level_peak = abs;
            }
            self.level_sum_sq += f64::from(v) * f64::from(v);
            self.level_count += 1;
        }

        let elapsed_ms = samples_duration_ms(self.samples_16khz.len());
        let near_limit = self.max_duration_ms.saturating_sub(elapsed_ms)
            <= u64::from(NEAR_LIMIT_WINDOW_SECS).saturating_mul(1000);

        let level_event = if self.level_count >= LEVEL_WINDOW_SAMPLES {
            let rms = (self.level_sum_sq / (self.level_count as f64)).sqrt() as f32;
            let peak = self.level_peak;
            self.level_sum_sq = 0.0;
            self.level_peak = 0.0;
            self.level_count = 0;
            Some(CaptureCallbackEvent::Level {
                rms: rms.clamp(0.0, 1.0),
                peak: peak.clamp(0.0, 1.0),
                elapsed_ms,
                near_limit,
            })
        } else {
            None
        };

        let auto_stop_event = if self.samples_16khz.len() >= self.max_samples {
            self.auto_stopped = true;
            Some(CaptureCallbackEvent::AutoStoppedMaxDuration {
                duration_ms: elapsed_ms,
            })
        } else {
            None
        };

        (level_event, auto_stop_event)
    }

    fn mark_disconnected(&mut self) -> Option<CaptureCallbackEvent> {
        if self.stopped || self.disconnected || self.auto_stopped {
            return None;
        }
        self.disconnected = true;
        let activity = analyze_speech_activity(&self.samples_16khz);
        let salvaged = activity.duration_ms >= MIN_SALVAGE_DURATION_MS && activity.has_speech;
        self.salvaged_disconnect = salvaged;
        Some(CaptureCallbackEvent::DeviceDisconnected { salvaged })
    }

    fn zero_and_clear(&mut self) {
        self.stopped = true;
        self.samples_16khz.fill(0.0);
        self.samples_16khz.clear();
        self.samples_16khz.shrink_to_fit();
    }
}

struct StopSignal {
    flag: Mutex<bool>,
    cvar: Condvar,
}

impl StopSignal {
    fn new() -> Self {
        Self {
            flag: Mutex::new(false),
            cvar: Condvar::new(),
        }
    }

    fn trigger(&self) {
        if let Ok(mut guard) = self.flag.lock() {
            *guard = true;
            self.cvar.notify_all();
        }
    }

    fn wait(&self) {
        if let Ok(mut guard) = self.flag.lock() {
            while !*guard {
                match self.cvar.wait(guard) {
                    Ok(next) => guard = next,
                    Err(poisoned) => guard = poisoned.into_inner(),
                }
            }
        }
    }
}

pub struct CpalCaptureBackend;

impl CpalCaptureBackend {
    pub fn new() -> Self {
        Self
    }
}

impl Default for CpalCaptureBackend {
    fn default() -> Self {
        Self::new()
    }
}

impl AudioCaptureBackend for CpalCaptureBackend {
    fn list_input_devices(&self) -> Result<Vec<AudioInputDeviceView>, VoiceError> {
        let host = cpal::default_host();
        let default_id = host
            .default_input_device()
            .and_then(|dev| dev.id().ok())
            .map(|id| id.to_string());

        let input_devices = host.input_devices().map_err(map_cpal_error)?;

        let mut devices = Vec::new();
        for device in input_devices {
            let Ok(config) = device.default_input_config() else {
                continue;
            };
            let id = device
                .id()
                .map(|id| id.to_string())
                .unwrap_or_else(|_| device.to_string());
            let name = device
                .description()
                .map(|desc| desc.name().to_string())
                .unwrap_or_else(|_| device.to_string());
            let is_default = default_id.as_deref() == Some(id.as_str());
            devices.push(AudioInputDeviceView {
                id,
                name,
                is_default,
                sample_rate: config.sample_rate(),
                channels: config.channels(),
            });
        }

        #[cfg(target_os = "linux")]
        let mut devices = filter_linux_alsa_devices(devices);

        devices.sort_by(|a, b| {
            b.is_default
                .cmp(&a.is_default)
                .then_with(|| a.name.cmp(&b.name))
        });
        Ok(devices)
    }

    fn start_capture(
        &self,
        request: CaptureStartRequest,
    ) -> Result<Box<dyn ActiveCaptureSession>, VoiceError> {
        let shared = Arc::new(Mutex::new(SharedCaptureBuffer::new(
            request.max_duration_secs,
        )));
        let stop_signal = Arc::new(StopSignal::new());
        let (init_tx, init_rx) = mpsc::sync_channel::<Result<String, VoiceError>>(1);

        let thread_shared = Arc::clone(&shared);
        let thread_stop = Arc::clone(&stop_signal);
        let device_id = request.device_id;
        let on_event = request.on_event;

        let join_handle = std::thread::Builder::new()
            .name("seri-voice-capture".to_string())
            .spawn(move || {
                run_cpal_capture_thread(device_id, thread_shared, thread_stop, on_event, init_tx);
            })
            .map_err(|err| {
                VoiceError::internal(format!("Failed to spawn audio capture thread: {err}"))
            })?;

        match init_rx.recv_timeout(Duration::from_secs(10)) {
            Ok(Ok(device_name)) => Ok(Box::new(CpalCaptureSession {
                device_name,
                shared,
                stop_signal,
                join_handle: Some(join_handle),
            })),
            Ok(Err(err)) => {
                stop_signal.trigger();
                let _ = join_handle.join();
                Err(err)
            }
            Err(_) => {
                stop_signal.trigger();
                Err(VoiceError::internal(
                    "Timed out initializing microphone capture stream.",
                ))
            }
        }
    }
}

struct CpalCaptureSession {
    device_name: String,
    shared: Arc<Mutex<SharedCaptureBuffer>>,
    stop_signal: Arc<StopSignal>,
    join_handle: Option<JoinHandle<()>>,
}

impl ActiveCaptureSession for CpalCaptureSession {
    fn device_name(&self) -> &str {
        &self.device_name
    }

    fn stop(mut self: Box<Self>) -> CapturedAudio {
        if let Ok(mut guard) = self.shared.lock() {
            guard.stopped = true;
        }
        self.stop_signal.trigger();
        if let Some(handle) = self.join_handle.take() {
            let _ = handle.join();
        }
        let mut guard = self
            .shared
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let samples_16khz = std::mem::take(&mut guard.samples_16khz);
        let duration_ms = samples_duration_ms(samples_16khz.len());
        CapturedAudio {
            samples_16khz,
            duration_ms,
            device_name: self.device_name.clone(),
            auto_stopped_max_duration: guard.auto_stopped,
            disconnected: guard.disconnected,
            salvaged_disconnect: guard.salvaged_disconnect,
        }
    }

    fn cancel(mut self: Box<Self>) {
        if let Ok(mut guard) = self.shared.lock() {
            guard.zero_and_clear();
        }
        self.stop_signal.trigger();
        if let Some(handle) = self.join_handle.take() {
            let _ = handle.join();
        }
        if let Ok(mut guard) = self.shared.lock() {
            guard.zero_and_clear();
        }
    }
}

impl Drop for CpalCaptureSession {
    fn drop(&mut self) {
        if let Ok(mut guard) = self.shared.lock() {
            guard.zero_and_clear();
        }
        self.stop_signal.trigger();
        if let Some(handle) = self.join_handle.take() {
            let _ = handle.join();
        }
    }
}

fn map_cpal_error(err: cpal::Error) -> VoiceError {
    match err.kind() {
        ErrorKind::PermissionDenied => VoiceError::permission_denied(
            "Microphone access was denied by the operating system. Grant microphone permission to Seri and try again.",
        ),
        ErrorKind::DeviceNotAvailable | ErrorKind::HostUnavailable => VoiceError::no_input_device(
            format!("No audio input device available: {err}"),
        ),
        _ => VoiceError::internal(format!("Audio input error: {err}")),
    }
}

fn select_input_device(
    host: &cpal::Host,
    requested_id: Option<&str>,
) -> Result<cpal::Device, VoiceError> {
    if let Some(raw_id) = requested_id.map(str::trim).filter(|s| !s.is_empty()) {
        if let Ok(parsed_id) = DeviceId::from_str(raw_id) {
            if let Some(dev) = host.device_by_id(&parsed_id) {
                return Ok(dev);
            }
        }
        if let Ok(devices) = host.input_devices() {
            for dev in devices {
                let id_matches = dev.id().ok().is_some_and(|id| id.to_string() == raw_id);
                let name_matches = dev
                    .description()
                    .ok()
                    .is_some_and(|desc| desc.name() == raw_id)
                    || dev.to_string() == raw_id;
                if id_matches || name_matches {
                    return Ok(dev);
                }
            }
        }
    }

    host.default_input_device().ok_or_else(|| {
        VoiceError::no_input_device("No microphone or audio input device was detected.")
    })
}

fn run_cpal_capture_thread(
    requested_device_id: Option<String>,
    shared: Arc<Mutex<SharedCaptureBuffer>>,
    stop_signal: Arc<StopSignal>,
    on_event: CaptureEventCallback,
    init_tx: mpsc::SyncSender<Result<String, VoiceError>>,
) {
    let host = cpal::default_host();
    let device = match select_input_device(&host, requested_device_id.as_deref()) {
        Ok(dev) => dev,
        Err(err) => {
            let _ = init_tx.send(Err(err));
            return;
        }
    };

    let device_name = device
        .description()
        .map(|desc| desc.name().to_string())
        .unwrap_or_else(|_| device.to_string());

    let supported_config = match device.default_input_config() {
        Ok(cfg) => cfg,
        Err(err) => {
            let _ = init_tx.send(Err(map_cpal_error(err)));
            return;
        }
    };

    let sample_format = supported_config.sample_format();
    let channels = supported_config.channels();
    let sample_rate = supported_config.sample_rate();
    let stream_config: cpal::StreamConfig = supported_config.into();

    let err_shared = Arc::clone(&shared);
    let err_stop = Arc::clone(&stop_signal);
    let err_on_event = Arc::clone(&on_event);
    let error_callback = move |err: cpal::Error| {
        if matches!(
            err.kind(),
            ErrorKind::DeviceChanged | ErrorKind::Xrun | ErrorKind::RealtimeDenied
        ) {
            return;
        }
        let disconnect_event = err_shared
            .lock()
            .ok()
            .and_then(|mut guard| guard.mark_disconnected());
        err_stop.trigger();
        if let Some(evt) = disconnect_event {
            err_on_event(evt);
        }
    };

    let build_result = match sample_format {
        SampleFormat::F32 => build_typed_input_stream::<f32>(
            &device,
            &stream_config,
            channels,
            sample_rate,
            Arc::clone(&shared),
            Arc::clone(&stop_signal),
            Arc::clone(&on_event),
            error_callback,
        ),
        SampleFormat::I16 => build_typed_input_stream::<i16>(
            &device,
            &stream_config,
            channels,
            sample_rate,
            Arc::clone(&shared),
            Arc::clone(&stop_signal),
            Arc::clone(&on_event),
            error_callback,
        ),
        SampleFormat::U16 => build_typed_input_stream::<u16>(
            &device,
            &stream_config,
            channels,
            sample_rate,
            Arc::clone(&shared),
            Arc::clone(&stop_signal),
            Arc::clone(&on_event),
            error_callback,
        ),
        SampleFormat::I32 => build_typed_input_stream::<i32>(
            &device,
            &stream_config,
            channels,
            sample_rate,
            Arc::clone(&shared),
            Arc::clone(&stop_signal),
            Arc::clone(&on_event),
            error_callback,
        ),
        SampleFormat::F64 => build_typed_input_stream::<f64>(
            &device,
            &stream_config,
            channels,
            sample_rate,
            Arc::clone(&shared),
            Arc::clone(&stop_signal),
            Arc::clone(&on_event),
            error_callback,
        ),
        other => Err(VoiceError::internal(format!(
            "Unsupported microphone sample format: {other}"
        ))),
    };

    let stream = match build_result {
        Ok(stream) => stream,
        Err(err) => {
            let _ = init_tx.send(Err(err));
            return;
        }
    };

    if let Err(err) = stream.play() {
        let _ = init_tx.send(Err(map_cpal_error(err)));
        return;
    }

    let _ = init_tx.send(Ok(device_name));
    stop_signal.wait();
    drop(stream);
}

#[allow(clippy::too_many_arguments)]
fn build_typed_input_stream<T>(
    device: &cpal::Device,
    config: &cpal::StreamConfig,
    channels: u16,
    sample_rate: u32,
    shared: Arc<Mutex<SharedCaptureBuffer>>,
    stop_signal: Arc<StopSignal>,
    on_event: CaptureEventCallback,
    error_callback: impl FnMut(cpal::Error) + Send + 'static,
) -> Result<cpal::Stream, VoiceError>
where
    T: cpal::SizedSample + Sample,
    f32: cpal::FromSample<T>,
{
    let mut resampler = StreamingResampler::new(channels, sample_rate);
    let mut f32_scratch = Vec::<f32>::new();
    let mut resampled_scratch = Vec::<f32>::new();

    device
        .build_input_stream(
            *config,
            move |data: &[T], _: &cpal::InputCallbackInfo| {
                f32_scratch.clear();
                f32_scratch.reserve(data.len());
                for &sample in data {
                    f32_scratch.push(sample.to_sample::<f32>());
                }

                resampled_scratch.clear();
                resampler.push_interleaved(&f32_scratch, &mut resampled_scratch);

                let (level_event, auto_stop_event) = match shared.lock() {
                    Ok(mut guard) => guard.ingest_resampled(&resampled_scratch),
                    Err(_) => (None, None),
                };

                if let Some(evt) = level_event {
                    on_event(evt);
                }
                if let Some(evt) = auto_stop_event {
                    stop_signal.trigger();
                    on_event(evt);
                }
            },
            error_callback,
            None,
        )
        .map_err(map_cpal_error)
}

/// Deterministic in-memory mock audio capture backend for unit and integration tests.
#[derive(Debug, Clone)]
pub struct MockCaptureScript {
    pub device_name: String,
    pub samples_16khz: Vec<f32>,
    pub disconnect_during_capture: bool,
    pub emit_auto_stop: bool,
    pub fail_start: Option<VoiceErrorCodeSpec>,
}

#[derive(Debug, Clone)]
pub enum VoiceErrorCodeSpec {
    PermissionDenied(String),
    NoInputDevice(String),
}

impl Default for MockCaptureScript {
    fn default() -> Self {
        Self {
            device_name: "Mock Studio Mic".to_string(),
            samples_16khz: synthetic_speech_samples(1_000, 440.0, 0.25),
            disconnect_during_capture: false,
            emit_auto_stop: false,
            fail_start: None,
        }
    }
}

pub fn synthetic_speech_samples(duration_ms: u64, freq_hz: f32, amplitude: f32) -> Vec<f32> {
    let count = ((duration_ms as usize) * (TARGET_SAMPLE_RATE as usize)) / 1000;
    (0..count)
        .map(|i| {
            let t = (i as f32) / (TARGET_SAMPLE_RATE as f32);
            (2.0 * std::f32::consts::PI * freq_hz * t).sin() * amplitude
        })
        .collect()
}

pub struct MockAudioCapture {
    devices: Mutex<Vec<AudioInputDeviceView>>,
    scripts: Mutex<VecDeque<MockCaptureScript>>,
    fallback_script: Mutex<MockCaptureScript>,
    cancelled_flag: Arc<AtomicBool>,
}

impl MockAudioCapture {
    pub fn new(script: MockCaptureScript) -> Self {
        let mut scripts = VecDeque::new();
        scripts.push_back(script.clone());
        Self {
            devices: Mutex::new(vec![AudioInputDeviceView {
                id: "mock-default".to_string(),
                name: "Mock Studio Mic".to_string(),
                is_default: true,
                sample_rate: 48_000,
                channels: 2,
            }]),
            scripts: Mutex::new(scripts),
            fallback_script: Mutex::new(script),
            cancelled_flag: Arc::new(AtomicBool::new(false)),
        }
    }

    pub fn push_script(&self, script: MockCaptureScript) {
        if let Ok(mut fallback) = self.fallback_script.lock() {
            *fallback = script.clone();
        }
        if let Ok(mut guard) = self.scripts.lock() {
            guard.push_back(script);
        }
    }

    pub fn was_cancelled(&self) -> bool {
        self.cancelled_flag.load(Ordering::SeqCst)
    }
}

impl AudioCaptureBackend for MockAudioCapture {
    fn list_input_devices(&self) -> Result<Vec<AudioInputDeviceView>, VoiceError> {
        Ok(self.devices.lock().map(|g| g.clone()).unwrap_or_default())
    }

    fn start_capture(
        &self,
        request: CaptureStartRequest,
    ) -> Result<Box<dyn ActiveCaptureSession>, VoiceError> {
        let script = self
            .scripts
            .lock()
            .ok()
            .and_then(|mut g| g.pop_front())
            .or_else(|| self.fallback_script.lock().ok().map(|g| g.clone()))
            .unwrap_or_default();

        if let Some(ref fail) = script.fail_start {
            return match fail {
                VoiceErrorCodeSpec::PermissionDenied(msg) => {
                    Err(VoiceError::permission_denied(msg))
                }
                VoiceErrorCodeSpec::NoInputDevice(msg) => Err(VoiceError::no_input_device(msg)),
            };
        }

        let max_samples =
            (request.max_duration_secs as usize).saturating_mul(TARGET_SAMPLE_RATE as usize);
        let mut samples = script.samples_16khz;
        if samples.len() > max_samples {
            samples.truncate(max_samples);
        }

        let activity = analyze_speech_activity(&samples);
        (request.on_event)(CaptureCallbackEvent::Level {
            rms: activity.rms.clamp(0.0, 1.0),
            peak: activity.peak.clamp(0.0, 1.0),
            elapsed_ms: activity.duration_ms,
            near_limit: u64::from(request.max_duration_secs)
                .saturating_mul(1000)
                .saturating_sub(activity.duration_ms)
                <= u64::from(NEAR_LIMIT_WINDOW_SECS).saturating_mul(1000),
        });

        let salvaged_disconnect = script.disconnect_during_capture
            && activity.duration_ms >= MIN_SALVAGE_DURATION_MS
            && activity.has_speech;

        if script.disconnect_during_capture {
            (request.on_event)(CaptureCallbackEvent::DeviceDisconnected {
                salvaged: salvaged_disconnect,
            });
        } else if script.emit_auto_stop {
            (request.on_event)(CaptureCallbackEvent::AutoStoppedMaxDuration {
                duration_ms: activity.duration_ms,
            });
        }

        self.cancelled_flag.store(false, Ordering::SeqCst);

        Ok(Box::new(MockCaptureSession {
            device_name: script.device_name,
            samples_16khz: samples,
            auto_stopped_max_duration: script.emit_auto_stop,
            disconnected: script.disconnect_during_capture,
            salvaged_disconnect,
            cancelled_flag: Arc::clone(&self.cancelled_flag),
        }))
    }
}

struct MockCaptureSession {
    device_name: String,
    samples_16khz: Vec<f32>,
    auto_stopped_max_duration: bool,
    disconnected: bool,
    salvaged_disconnect: bool,
    cancelled_flag: Arc<AtomicBool>,
}

impl ActiveCaptureSession for MockCaptureSession {
    fn device_name(&self) -> &str {
        &self.device_name
    }

    fn stop(self: Box<Self>) -> CapturedAudio {
        let duration_ms = samples_duration_ms(self.samples_16khz.len());
        CapturedAudio {
            samples_16khz: self.samples_16khz,
            duration_ms,
            device_name: self.device_name,
            auto_stopped_max_duration: self.auto_stopped_max_duration,
            disconnected: self.disconnected,
            salvaged_disconnect: self.salvaged_disconnect,
        }
    }

    fn cancel(mut self: Box<Self>) {
        self.cancelled_flag.store(true, Ordering::SeqCst);
        self.samples_16khz.fill(0.0);
        self.samples_16khz.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wav_encoder_writes_valid_16khz_mono_pcm_header_and_clamped_samples() {
        let samples = vec![0.0, 0.5, -0.5, 1.5, -1.5];
        let wav = encode_wav_16khz_mono(&samples);
        assert_eq!(wav.len(), 44 + samples.len() * 2);
        assert_eq!(&wav[0..4], b"RIFF");
        assert_eq!(u32::from_le_bytes(wav[4..8].try_into().unwrap()), 36 + 10);
        assert_eq!(&wav[8..12], b"WAVE");
        assert_eq!(&wav[12..16], b"fmt ");
        assert_eq!(u16::from_le_bytes(wav[20..22].try_into().unwrap()), 1); // PCM
        assert_eq!(u16::from_le_bytes(wav[22..24].try_into().unwrap()), 1); // mono
        assert_eq!(
            u32::from_le_bytes(wav[24..28].try_into().unwrap()),
            TARGET_SAMPLE_RATE
        );
        assert_eq!(u16::from_le_bytes(wav[34..36].try_into().unwrap()), 16); // bits/sample
        assert_eq!(&wav[36..40], b"data");
        assert_eq!(u32::from_le_bytes(wav[40..44].try_into().unwrap()), 10);

        let s0 = i16::from_le_bytes(wav[44..46].try_into().unwrap());
        let s3 = i16::from_le_bytes(wav[50..52].try_into().unwrap());
        let s4 = i16::from_le_bytes(wav[52..54].try_into().unwrap());
        assert_eq!(s0, 0);
        assert_eq!(s3, i16::MAX);
        assert_eq!(s4, -i16::MAX);
    }

    #[test]
    fn resampler_converts_48khz_stereo_and_8khz_mono_to_16khz_mono() {
        let mut stereo_48k = Vec::with_capacity(48_000 * 2);
        for _ in 0..48_000 {
            stereo_48k.push(0.4_f32);
            stereo_48k.push(0.2_f32);
        }
        let out = resample_to_16khz_mono(&stereo_48k, 2, 48_000);
        assert!((out.len() as isize - 16_000).abs() <= 2);
        assert!(out.iter().all(|&s| (s - 0.3).abs() < 1e-4));

        let mono_8k: Vec<f32> = (0..4_000)
            .map(|i| (2.0 * std::f32::consts::PI * 200.0 * (i as f32) / 8_000.0).sin() * 0.5)
            .collect();
        let up = resample_to_16khz_mono(&mono_8k, 1, 8_000);
        assert!((up.len() as isize - 8_000).abs() <= 2);
    }

    #[test]
    fn silence_gate_rejects_short_and_silent_clips_and_accepts_speech() {
        let too_short = synthetic_speech_samples(250, 440.0, 0.4);
        assert!(!analyze_speech_activity(&too_short).has_speech);

        let silent_2s = vec![0.0005_f32; 32_000];
        let silent_act = analyze_speech_activity(&silent_2s);
        assert_eq!(silent_act.duration_ms, 2_000);
        assert_eq!(silent_act.active_ms, 0);
        assert!(!silent_act.has_speech);

        let mut click = vec![0.0_f32; 16_000];
        for s in click.iter_mut().take(960) {
            *s = 0.2;
        }
        assert!(!analyze_speech_activity(&click).has_speech);

        let speech = synthetic_speech_samples(800, 300.0, 0.2);
        let speech_act = analyze_speech_activity(&speech);
        assert!(speech_act.has_speech);
        assert!(speech_act.active_ms >= 700);
    }

    #[test]
    fn linux_alsa_filter_hides_raw_hw_when_virtual_devices_exist() {
        let devices = vec![
            AudioInputDeviceView {
                id: "1".into(),
                name: "default".into(),
                is_default: true,
                sample_rate: 48_000,
                channels: 2,
            },
            AudioInputDeviceView {
                id: "2".into(),
                name: "hw:CARD=PCH,DEV=0".into(),
                is_default: false,
                sample_rate: 48_000,
                channels: 2,
            },
            AudioInputDeviceView {
                id: "3".into(),
                name: "plughw:CARD=USB,DEV=0".into(),
                is_default: false,
                sample_rate: 48_000,
                channels: 1,
            },
            AudioInputDeviceView {
                id: "4".into(),
                name: "pipewire".into(),
                is_default: false,
                sample_rate: 48_000,
                channels: 2,
            },
        ];
        let filtered = filter_linux_alsa_devices(devices);
        let names: Vec<&str> = filtered.iter().map(|d| d.name.as_str()).collect();
        assert_eq!(names, vec!["default", "pipewire"]);

        let only_raw = vec![AudioInputDeviceView {
            id: "2".into(),
            name: "hw:CARD=PCH,DEV=0".into(),
            is_default: false,
            sample_rate: 48_000,
            channels: 2,
        }];
        assert_eq!(filter_linux_alsa_devices(only_raw).len(), 1);
    }

    #[test]
    fn wav_decoder_roundtrips_16khz_mono_pcm() {
        let orig = synthetic_speech_samples(400, 440.0, 0.3);
        let wav = encode_wav_16khz_mono(&orig);
        let decoded = decode_wav_to_16khz_mono(&wav).unwrap();
        assert_eq!(decoded.len(), orig.len());
        let max_err = orig
            .iter()
            .zip(&decoded)
            .map(|(a, b)| (a - b).abs())
            .fold(0.0_f32, f32::max);
        assert!(max_err < 0.001, "unexpected WAV roundtrip error: {max_err}");
    }
}
