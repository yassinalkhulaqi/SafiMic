//! Denoise stage: converts arbitrary block sizes into whole engine frames.

use std::collections::VecDeque;

use crate::denoise::Denoiser;
use crate::{AudioFrame, DenoiseConfig, Stage};

/// Wraps a [`Denoiser`] into a [`Stage`].
///
/// The stage is one frame behind the input (the engine needs a full frame before it can emit
/// output), which is reported by [`Stage::latency_samples`].
///
/// The engine can be constructed lazily ([`Denoise::new_lazy`]): building a
/// chain then does not load the DeepFilterNet model, and a chain built with
/// denoising disabled can still be enabled at runtime. Frame-based blocks
/// take a zero-copy fast path with only the engine latency; arbitrary block
/// sizes go through the buffering path, which adds one frame of delay —
/// reported by [`Stage::latency_samples`] once it has been used (ADR-026).
/// Builds a denoiser from its configuration (used for lazy construction).
pub type DenoiserFactory = Box<dyn FnMut(&DenoiseConfig) -> Box<dyn Denoiser>>;

pub struct Denoise {
    enabled: bool,
    config: Option<DenoiseConfig>,
    factory: Option<DenoiserFactory>,
    engine: Option<Box<dyn Denoiser>>,
    engine_fresh: bool,
    frame_size: usize,
    latency_hint: usize,
    primed: bool,
    pending_in: Vec<f32>,
    pending_out: VecDeque<f32>,
    scratch: Vec<f32>,
}

impl Denoise {
    /// Creates an enabled stage around an already-built `engine`.
    pub fn new(engine: Box<dyn Denoiser>) -> Self {
        let frame = engine.frame_size();
        let latency_hint = engine.latency_samples();
        Self {
            enabled: true,
            config: None,
            factory: None,
            engine: Some(engine),
            engine_fresh: true,
            frame_size: frame,
            latency_hint,
            primed: false,
            pending_in: Vec::with_capacity(frame),
            pending_out: VecDeque::with_capacity(frame * 2),
            scratch: vec![0.0; frame],
        }
    }

    /// Creates a stage whose engine is built on first use from `config` via
    /// `make_engine`. `frame_size_hint`/`latency_hint` describe the expected
    /// engine until it exists (both bundled engines use 480-sample frames;
    /// DeepFilterNet3 adds 1440 samples of latency, RNNoise 480).
    pub fn new_lazy(
        make_engine: impl FnMut(&DenoiseConfig) -> Box<dyn Denoiser> + 'static,
        config: DenoiseConfig,
        frame_size_hint: usize,
        latency_hint: usize,
    ) -> Self {
        Self {
            enabled: true,
            config: Some(config),
            factory: Some(Box::new(make_engine)),
            engine: None,
            engine_fresh: true,
            frame_size: frame_size_hint.max(1),
            latency_hint,
            primed: false,
            pending_in: Vec::with_capacity(frame_size_hint.max(1)),
            pending_out: VecDeque::with_capacity(frame_size_hint.max(1) * 2),
            scratch: vec![0.0; frame_size_hint.max(1)],
        }
    }

    fn ensure_engine(&mut self) {
        if self.engine.is_some() {
            return;
        }
        if let (Some(mut factory), Some(config)) = (self.factory.take(), self.config) {
            let engine = factory(&config);
            self.frame_size = engine.frame_size();
            self.latency_hint = engine.latency_samples();
            self.scratch.resize(self.frame_size, 0.0);
            self.engine = Some(engine);
            self.engine_fresh = true;
        }
    }

    fn flush(&mut self) {
        self.pending_in.clear();
        self.pending_out.clear();
        self.primed = false;
    }

    /// Name of the underlying engine.
    pub fn engine_name(&self) -> &'static str {
        match &self.engine {
            Some(engine) => engine.name(),
            None => match self.config.as_ref().map(|c| c.engine) {
                Some(crate::DenoiseEngine::RnnNoise) => "rnnoise",
                _ => "deepfilternet3",
            },
        }
    }
}

impl Stage for Denoise {
    fn name(&self) -> &'static str {
        "denoise"
    }

    fn process(&mut self, frame: &mut AudioFrame) {
        if !self.enabled {
            return;
        }
        self.ensure_engine();
        let Some(engine) = self.engine.as_mut() else {
            return;
        };
        let frame_size = engine.frame_size();
        if self.pending_in.is_empty() && self.pending_out.is_empty() && frame.len() == frame_size {
            engine.process_frame(frame.samples_mut());
            self.engine_fresh = false;
            return;
        }
        self.primed = true;
        for sample in frame.samples_mut() {
            self.pending_in.push(*sample);
            if self.pending_in.len() == frame_size {
                self.scratch.copy_from_slice(&self.pending_in);
                engine.process_frame(&mut self.scratch);
                self.engine_fresh = false;
                self.pending_out.extend(self.scratch.iter().copied());
                self.pending_in.clear();
            }
            *sample = self.pending_out.pop_front().unwrap_or(0.0);
        }
    }

    fn reset(&mut self) {
        self.flush();
        if let Some(engine) = self.engine.as_mut() {
            engine.reset();
        }
        self.engine_fresh = true;
    }

    fn set_enabled(&mut self, enabled: bool) {
        if enabled != self.enabled {
            // Queued samples belong to the previous mode: replaying them
            // after a bypass would emit stale audio out of order (ADR-026).
            self.flush();
            if enabled {
                self.ensure_engine();
                if !self.engine_fresh {
                    if let Some(engine) = self.engine.as_mut() {
                        engine.reset();
                    }
                    self.engine_fresh = true;
                }
            }
        }
        self.enabled = enabled;
    }

    fn is_enabled(&self) -> bool {
        self.enabled
    }

    fn latency_samples(&self) -> usize {
        let base = match &self.engine {
            Some(engine) => engine.latency_samples(),
            None => self.latency_hint,
        };
        if self.primed {
            base + self.frame_size
        } else {
            base
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::denoise::RnnNoise;

    fn rms(x: &[f32]) -> f32 {
        (x.iter().map(|v| v * v).sum::<f32>() / x.len() as f32).sqrt()
    }

    fn noise(n: usize, seed: u32, amplitude: f32) -> Vec<f32> {
        let mut state = seed;
        (0..n)
            .map(|_| {
                state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                ((state >> 8) as f32 / (1 << 24) as f32 - 0.5) * amplitude
            })
            .collect()
    }

    #[test]
    fn bypass_is_bit_exact() {
        let mut d = Denoise::new(Box::new(RnnNoise::new()));
        d.set_enabled(false);
        let mut f = AudioFrame::from_samples(vec![0.1, -0.2, 0.3]);
        let dry = f.clone();
        d.process(&mut f);
        assert_eq!(f, dry);
    }

    #[test]
    fn reports_engine_and_latency() {
        let d = Denoise::new(Box::new(RnnNoise::new()));
        assert_eq!(d.engine_name(), "rnnoise");
        assert_eq!(d.latency_samples(), 480);
        assert_eq!(d.name(), "denoise");
    }

    #[test]
    fn attenuates_steady_noise() {
        let input = noise(48_000, 42, 0.1);
        let mut d = Denoise::new(Box::new(RnnNoise::new()));
        let mut f = AudioFrame::from_samples(input.clone());
        d.process(&mut f);
        let tail_in = rms(&input[24_000..]);
        let tail_out = rms(&f.samples()[24_000..]);
        let reduction_db = 20.0 * (tail_out / tail_in).log10();
        assert!(reduction_db < -1.0, "only {reduction_db} dB");
    }

    #[test]
    fn preserves_a_harmonic_tone() {
        let input: Vec<f32> = (0..48_000)
            .map(|i| {
                let t = i as f32 / 48_000.0;
                0.3 * (2.0 * std::f32::consts::PI * 150.0 * t).sin()
            })
            .collect();
        let mut d = Denoise::new(Box::new(RnnNoise::new()));
        let mut f = AudioFrame::from_samples(input.clone());
        d.process(&mut f);
        let change_db = 20.0 * (rms(&f.samples()[24_000..]) / rms(&input[24_000..])).log10();
        assert!(change_db.abs() < 1.5, "tone changed by {change_db} dB");
    }

    #[test]
    fn silence_stays_silent() {
        let mut d = Denoise::new(Box::new(RnnNoise::new()));
        let mut f = AudioFrame::silent(4800);
        d.process(&mut f);
        assert!(f.samples().iter().all(|s| s.abs() < 1e-4));
    }

    #[test]
    fn handles_block_sizes_that_are_not_frame_multiples() {
        let mut d = Denoise::new(Box::new(RnnNoise::new()));
        let mut f = AudioFrame::from_samples(noise(1000, 7, 0.5));
        d.process(&mut f);
        assert!(f.samples().iter().all(|s| s.is_finite()));
    }

    #[test]
    fn toggle_flushes_stale_queued_audio() {
        // Samples queued before a bypass must not be replayed after
        // re-enabling (ADR-026).
        let mut d = Denoise::new(Box::new(RnnNoise::new()));
        let mut f = AudioFrame::from_samples(vec![0.9f32; 100]);
        d.process(&mut f);
        d.set_enabled(false);
        d.set_enabled(true);
        let mut f = AudioFrame::silent(480);
        d.process(&mut f);
        assert!(
            f.samples().iter().all(|s| s.abs() < 1e-3),
            "stale loud samples replayed after re-enable"
        );
    }

    #[test]
    fn lazy_engine_builds_on_first_use() {
        let builds = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let counter = builds.clone();
        let config = crate::DenoiseConfig {
            enabled: true,
            ..Default::default()
        };
        let mut d = Denoise::new_lazy(
            move |_| {
                counter.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                Box::new(RnnNoise::new())
            },
            config,
            480,
            480,
        );
        assert_eq!(builds.load(std::sync::atomic::Ordering::SeqCst), 0);
        let mut f = AudioFrame::silent(480);
        d.process(&mut f);
        assert_eq!(builds.load(std::sync::atomic::Ordering::SeqCst), 1);
        assert_eq!(d.latency_samples(), 480);
    }

    #[test]
    fn reset_clears_buffers() {
        let mut d = Denoise::new(Box::new(RnnNoise::new()));
        let mut f = AudioFrame::from_samples(noise(500, 1, 0.5));
        d.process(&mut f);
        d.reset();
        let mut f = AudioFrame::silent(480);
        d.process(&mut f);
        assert!(f.samples().iter().all(|s| s.abs() < 1e-4));
    }
}
