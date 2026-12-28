//! DeepFilterNet3 denoising engine.
//!
//! The model and inference code are vendored from DeepFilterNet v0.5.6
//! (see `vendor/deepfilternet/PROVENANCE.md`). This crate only adapts it to the
//! [`safimic_core::Denoiser`] trait.

use std::fmt;

use ndarray::{Array2, ArrayView1, ArrayView2, ArrayViewMut2};
use safimic_core::Denoiser;

/// Why DeepFilterNet could not be initialized.
#[derive(Debug)]
pub struct InitError(String);

impl fmt::Display for InitError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "DeepFilterNet init failed: {}", self.0)
    }
}

impl std::error::Error for InitError {}

/// DeepFilterNet3 speech enhancement.
pub struct DeepFilterNet {
    model: df::tract::DfTract,
    noisy: Array2<f32>,
    enhanced: Array2<f32>,
    frame_size: usize,
    latency: usize,
    attenuation_db: f32,
    failed_frames: u64,
}

impl DeepFilterNet {
    /// Loads the embedded DeepFilterNet3 model.
    pub fn new() -> Result<Self, InitError> {
        Self::with_attenuation(100.0)
    }

    /// Loads the model with a maximum noise attenuation, in dB.
    ///
    /// 100 dB (the default) means no limit; 0 dB performs no noise reduction;
    /// values in between cap how far the noise can be pushed down.
    /// Non-finite values fall back to 100 dB (no limit) instead of poisoning
    /// the runtime parameters (ADR-026).
    pub fn with_attenuation(attenuation_db: f32) -> Result<Self, InitError> {
        let attenuation_db = safimic_core::dsp::clamp_finite(attenuation_db, 0.0, 100.0, 100.0);
        let params = df::tract::DfParams::default();
        let runtime = df::tract::RuntimeParams::default().with_atten_lim(attenuation_db);
        let model =
            df::tract::DfTract::new(params, &runtime).map_err(|e| InitError(e.to_string()))?;
        let frame_size = model.hop_size;
        let latency = model.fft_size - model.hop_size + model.lookahead * model.hop_size;
        Ok(Self {
            noisy: Array2::zeros((1, frame_size)),
            enhanced: Array2::zeros((1, frame_size)),
            frame_size,
            latency,
            attenuation_db: attenuation_db.clamp(0.0, 100.0),
            failed_frames: 0,
            model,
        })
    }

    /// Number of frames that failed to process (their output was silence).
    pub fn failed_frames(&self) -> u64 {
        self.failed_frames
    }
}

impl Denoiser for DeepFilterNet {
    fn name(&self) -> &'static str {
        "deepfilternet3"
    }

    fn frame_size(&self) -> usize {
        self.frame_size
    }

    fn process_frame(&mut self, frame: &mut [f32]) {
        // Never panic on the audio thread (ADR-026): a wrong-sized frame is
        // zero-padded/truncated to the model hop instead.
        debug_assert_eq!(frame.len(), self.frame_size);
        {
            let n = frame.len().min(self.frame_size);
            let mut row = self.noisy.row_mut(0);
            row.fill(0.0);
            // Sanitize + clamp: the model was trained on [-1, 1] and its
            // vendor path clips anything beyond +-0.9999.
            for (dst, src) in row.iter_mut().zip(frame[..n].iter()) {
                *dst = safimic_core::dsp::sanitize(*src).clamp(-0.9999, 0.9999);
            }
        }
        let noisy: ArrayView2<f32> = self.noisy.view();
        let enhanced: ArrayViewMut2<f32> = self.enhanced.view_mut();
        match self.model.process(noisy, enhanced) {
            Ok(_snr) => {
                let n = frame.len().min(self.frame_size);
                let out = self.enhanced.row(0);
                // Row is contiguous by construction (Array2 row-major).
                if let Some(out_slice) = out.as_slice() {
                    for (dst, src) in frame[..n].iter_mut().zip(out_slice[..n].iter()) {
                        *dst = safimic_core::dsp::sanitize(*src);
                    }
                }
            }
            Err(_) => {
                // Passthrough the dry frame instead of a 10 ms hole: the
                // caller still holds the unmodified input in `frame`
                // (ADR-026). Count it so the failure stays visible.
                self.failed_frames += 1;
            }
        }
    }

    fn reset(&mut self) {
        if let Ok(model) = DeepFilterNet::with_attenuation(self.attenuation_db) {
            let failed = self.failed_frames;
            *self = model;
            self.failed_frames = failed;
        }
    }

    fn latency_samples(&self) -> usize {
        self.latency
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rms(x: &[f32]) -> f32 {
        (x.iter().map(|v| v * v).sum::<f32>() / x.len() as f32).sqrt()
    }

    #[test]
    fn loads_model_and_reports_geometry() {
        let d = DeepFilterNet::new().expect("model loads");
        assert_eq!(d.name(), "deepfilternet3");
        assert_eq!(d.frame_size(), 480);
        assert_eq!(d.latency_samples(), 1440);
        assert_eq!(d.failed_frames(), 0);
    }

    #[test]
    fn processes_speech_like_signal_and_attenuates_noise() {
        let mut d = DeepFilterNet::new().unwrap();
        let input: Vec<f32> = (0..48_000)
            .map(|i| {
                let t = i as f32 / 48_000.0;
                let speech = 0.2 * (2.0 * std::f32::consts::PI * 180.0 * t).sin();
                let noise = 0.05 * ((i * 7919 % 1000) as f32 / 500.0 - 1.0);
                speech + noise
            })
            .collect();
        let mut output = Vec::with_capacity(input.len());
        for chunk in input.chunks_exact(480) {
            let mut frame = chunk.to_vec();
            d.process_frame(&mut frame);
            output.extend_from_slice(&frame);
        }
        assert_eq!(d.failed_frames(), 0);
        assert!(output.iter().all(|s| s.is_finite()));
        let noise_band = rms(&output[24_000..]) / rms(&input[24_000..]);
        assert!(noise_band < 1.0, "no attenuation: {noise_band}");
    }

    #[test]
    fn is_deterministic() {
        let input: Vec<f32> = (0..4800).map(|i| ((i * 37) % 100) as f32 / 500.0).collect();
        let run = || {
            let mut d = DeepFilterNet::new().unwrap();
            let mut out = Vec::new();
            for chunk in input.chunks_exact(480) {
                let mut frame = chunk.to_vec();
                d.process_frame(&mut frame);
                out.extend_from_slice(&frame);
            }
            out
        };
        assert_eq!(run(), run());
    }

    #[test]
    fn attenuation_limit_caps_noise_reduction() {
        let input: Vec<f32> = (0..48_000)
            .map(|i| 0.05 * ((i * 7919 % 1000) as f32 / 500.0 - 1.0))
            .collect();
        let run = |limit: f32| {
            let mut d = DeepFilterNet::with_attenuation(limit).unwrap();
            let mut out = Vec::new();
            for chunk in input.chunks_exact(480) {
                let mut frame = chunk.to_vec();
                d.process_frame(&mut frame);
                out.extend_from_slice(&frame);
            }
            rms(&out[24_000..])
        };
        let unlimited = run(100.0);
        let capped = run(6.0);
        assert!(
            capped > unlimited * 1.2,
            "6 dB limit ({capped}) should keep more noise than no limit ({unlimited})"
        );
    }

    #[test]
    fn silence_is_silent() {
        let mut d = DeepFilterNet::new().unwrap();
        let mut frame = vec![0.0f32; 480];
        d.process_frame(&mut frame);
        assert!(frame.iter().all(|s| s.abs() < 1e-6));
    }
}
