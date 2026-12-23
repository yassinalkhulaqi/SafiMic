//! Denoise stage: converts arbitrary block sizes into whole engine frames.

use std::collections::VecDeque;

use crate::denoise::Denoiser;
use crate::{AudioFrame, Stage};

/// Wraps a [`Denoiser`] into a [`Stage`].
///
/// The stage is one frame behind the input (the engine needs a full frame before it can emit
/// output), which is reported by [`Stage::latency_samples`].
pub struct Denoise {
    enabled: bool,
    engine: Box<dyn Denoiser>,
    pending_in: Vec<f32>,
    pending_out: VecDeque<f32>,
    scratch: Vec<f32>,
}

impl Denoise {
    /// Creates an enabled stage around `engine`.
    pub fn new(engine: Box<dyn Denoiser>) -> Self {
        let frame = engine.frame_size();
        Self {
            enabled: true,
            engine,
            pending_in: Vec::with_capacity(frame),
            pending_out: VecDeque::with_capacity(frame * 2),
            scratch: vec![0.0; frame],
        }
    }

    /// Name of the underlying engine.
    pub fn engine_name(&self) -> &'static str {
        self.engine.name()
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
        let frame_size = self.engine.frame_size();
        if self.pending_in.is_empty() && self.pending_out.is_empty() && frame.len() == frame_size {
            self.engine.process_frame(frame.samples_mut());
            return;
        }
        for sample in frame.samples_mut() {
            self.pending_in.push(*sample);
            if self.pending_in.len() == frame_size {
                self.scratch.copy_from_slice(&self.pending_in);
                self.engine.process_frame(&mut self.scratch);
                self.pending_out.extend(self.scratch.iter().copied());
                self.pending_in.clear();
            }
            *sample = self.pending_out.pop_front().unwrap_or(0.0);
        }
    }

    fn reset(&mut self) {
        self.engine.reset();
        self.pending_in.clear();
        self.pending_out.clear();
    }

    fn set_enabled(&mut self, enabled: bool) {
        self.enabled = enabled;
    }

    fn is_enabled(&self) -> bool {
        self.enabled
    }

    fn latency_samples(&self) -> usize {
        self.engine.latency_samples()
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
