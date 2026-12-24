use candle_core::{Device, Tensor};
use candle_transformers::models::whisper::{self as m, audio as whisper_audio, Config};

use crate::error::VoiceError;

pub const WHISPER_SAMPLE_RATE: usize = m::SAMPLE_RATE;
pub const WHISPER_N_FFT: usize = m::N_FFT;
pub const WHISPER_HOP_LENGTH: usize = m::HOP_LENGTH;
pub const WHISPER_CHUNK_SAMPLES: usize = m::N_SAMPLES;
pub const WHISPER_CHUNK_FRAMES: usize = m::N_FRAMES;

fn hz_to_mel_slaney(freq_hz: f64) -> f64 {
    const F_SP: f64 = 200.0 / 3.0;
    const MIN_LOG_HZ: f64 = 1000.0;
    const MIN_LOG_MEL: f64 = MIN_LOG_HZ / F_SP;
    let logstep = (6.4_f64).ln() / 27.0;

    if freq_hz >= MIN_LOG_HZ {
        MIN_LOG_MEL + (freq_hz / MIN_LOG_HZ).ln() / logstep
    } else {
        freq_hz / F_SP
    }
}

fn mel_to_hz_slaney(mel: f64) -> f64 {
    const F_SP: f64 = 200.0 / 3.0;
    const MIN_LOG_HZ: f64 = 1000.0;
    const MIN_LOG_MEL: f64 = MIN_LOG_HZ / F_SP;
    let logstep = (6.4_f64).ln() / 27.0;

    if mel >= MIN_LOG_MEL {
        MIN_LOG_HZ * (logstep * (mel - MIN_LOG_MEL)).exp()
    } else {
        F_SP * mel
    }
}

/// Generates Whisper's Slaney-normalized Mel filterbank matrix of shape
/// `(num_mel_bins, 1 + n_fft / 2)` flattened in row-major order.
/// Supports both 80-bin (Tiny/Base/Small/Medium/Large-v2) and 128-bin (Large-v3/Turbo) models.
pub fn whisper_slaney_mel_filters(num_mel_bins: usize) -> Vec<f32> {
    slaney_mel_filters(WHISPER_SAMPLE_RATE, WHISPER_N_FFT, num_mel_bins)
}

pub fn slaney_mel_filters(sample_rate: usize, n_fft: usize, num_mel_bins: usize) -> Vec<f32> {
    assert!(num_mel_bins > 0, "num_mel_bins must be > 0");
    assert!(
        n_fft >= 2 && n_fft.is_multiple_of(2),
        "n_fft must be even and >= 2"
    );

    let n_freqs = 1 + n_fft / 2;
    let f_min = 0.0_f64;
    let f_max = (sample_rate as f64) / 2.0;

    let min_mel = hz_to_mel_slaney(f_min);
    let max_mel = hz_to_mel_slaney(f_max);
    let n_points = num_mel_bins + 2;

    let mel_freqs: Vec<f64> = (0..n_points)
        .map(|i| {
            let frac = (i as f64) / ((n_points - 1) as f64);
            mel_to_hz_slaney(min_mel + frac * (max_mel - min_mel))
        })
        .collect();

    let fft_freqs: Vec<f64> = (0..n_freqs)
        .map(|k| (k as f64) * (sample_rate as f64) / (n_fft as f64))
        .collect();

    let mut weights = vec![0.0_f32; num_mel_bins * n_freqs];

    for m_idx in 0..num_mel_bins {
        let f_left = mel_freqs[m_idx];
        let f_center = mel_freqs[m_idx + 1];
        let f_right = mel_freqs[m_idx + 2];

        let left_span = (f_center - f_left).max(f64::EPSILON);
        let right_span = (f_right - f_center).max(f64::EPSILON);
        let enorm = 2.0 / (f_right - f_left).max(f64::EPSILON);

        for (k, &freq) in fft_freqs.iter().enumerate() {
            let lower = (freq - f_left) / left_span;
            let upper = (f_right - freq) / right_span;
            let tri = lower.min(upper).max(0.0);
            weights[m_idx * n_freqs + k] = (tri * enorm) as f32;
        }
    }

    weights
}

/// Computes a fixed 30-second Whisper log-mel spectrogram tensor of shape
/// `(1, config.num_mel_bins, 3000)` on `device`.
pub fn chunk_pcm_to_mel_tensor(
    config: &Config,
    chunk_samples_16khz: &[f32],
    mel_filters: &[f32],
    device: &Device,
) -> Result<Tensor, VoiceError> {
    let trimmed = if chunk_samples_16khz.len() > WHISPER_CHUNK_SAMPLES {
        &chunk_samples_16khz[..WHISPER_CHUNK_SAMPLES]
    } else {
        chunk_samples_16khz
    };

    let mel = whisper_audio::pcm_to_mel(config, trimmed, mel_filters);
    let n_mels = config.num_mel_bins;
    if n_mels == 0 || !mel.len().is_multiple_of(n_mels) {
        return Err(VoiceError::internal(
            "Invalid mel spectrogram dimensions produced for Whisper input.",
        ));
    }
    let total_frames = mel.len() / n_mels;

    let tensor = Tensor::from_vec(mel, (1, n_mels, total_frames), device)
        .map_err(|err| VoiceError::internal(format!("Failed to build mel tensor: {err}")))?;

    if total_frames >= WHISPER_CHUNK_FRAMES {
        tensor
            .narrow(2, 0, WHISPER_CHUNK_FRAMES)
            .map_err(|err| VoiceError::internal(format!("Failed to slice mel tensor: {err}")))
    } else {
        let pad_frames = WHISPER_CHUNK_FRAMES - total_frames;
        let pad = Tensor::zeros((1, n_mels, pad_frames), candle_core::DType::F32, device)
            .map_err(|err| VoiceError::internal(format!("Failed to pad mel tensor: {err}")))?;
        Tensor::cat(&[&tensor, &pad], 2).map_err(|err| {
            VoiceError::internal(format!("Failed to concatenate mel padding: {err}"))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slaney_mel_filterbank_80_and_128_have_exact_shape_finiteness_and_area_norm() {
        let df = (WHISPER_SAMPLE_RATE as f64) / (WHISPER_N_FFT as f64); // 40 Hz per bin

        for n_mels in [80usize, 128usize] {
            let filters = whisper_slaney_mel_filters(n_mels);
            let n_freqs = 1 + WHISPER_N_FFT / 2;
            assert_eq!(filters.len(), n_mels * n_freqs);
            assert!(filters.iter().all(|v| v.is_finite() && *v >= 0.0));

            for m_idx in 0..n_mels {
                let row = &filters[m_idx * n_freqs..(m_idx + 1) * n_freqs];
                let sum: f64 = row.iter().map(|&v| f64::from(v)).sum();
                assert!(sum > 0.0, "mel bin {m_idx} (n_mels={n_mels}) had zero sum");

                // Interior wide triangular filters integrate to ~1.0 under Slaney area normalization.
                if m_idx >= n_mels / 2 && m_idx + 2 < n_mels {
                    let area = sum * df;
                    assert!(
                        (area - 1.0).abs() < 0.12,
                        "mel bin {m_idx} (n_mels={n_mels}) area={area:.4} deviated from 1.0"
                    );
                }
            }
        }
    }

    #[test]
    fn chunk_pcm_to_mel_tensor_always_outputs_exact_3000_frames() {
        let cfg = Config {
            num_mel_bins: 80,
            max_source_positions: 1500,
            d_model: 384,
            encoder_attention_heads: 6,
            encoder_layers: 4,
            vocab_size: 51865,
            max_target_positions: 448,
            decoder_attention_heads: 6,
            decoder_layers: 4,
            suppress_tokens: vec![],
        };
        let filters = whisper_slaney_mel_filters(80);
        let short_sine: Vec<f32> = (0..16_000)
            .map(|i| (2.0 * std::f32::consts::PI * 440.0 * (i as f32) / 16_000.0).sin() * 0.25)
            .collect();

        let tensor = chunk_pcm_to_mel_tensor(&cfg, &short_sine, &filters, &Device::Cpu).unwrap();
        assert_eq!(tensor.dims(), &[1, 80, WHISPER_CHUNK_FRAMES]);

        let values = tensor.flatten_all().unwrap().to_vec1::<f32>().unwrap();
        assert!(values.iter().all(|v| v.is_finite()));
    }
}
