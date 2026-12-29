//! Zero-latency peak limiter.
//!
//! The gain for a block is computed from the block peak before any sample is
//! touched, then ramped linearly across the block (ADR-026). The previous
//! per-sample instantaneous gain modulated every loud cycle and finished
//! with a hard clamp, adding clipping distortion on every peak. A per-sample
//! ceiling division remains as a safety net so the output can never exceed
//! the ceiling, but with the ramp it engages only in the first samples of a
//! sudden loud block. Release is smoothed over about 80 ms. Latency stays
//! zero: the processing block is already buffered by the caller.

use crate::dsp::{clamp_finite, db_to_lin, one_pole_coef, sanitize};
use crate::{AudioFrame, LimiterConfig, Stage};

/// Guarantees the output never exceeds the ceiling.
#[derive(Clone, Debug)]
pub struct Limiter {
    enabled: bool,
    ceiling: f32,
    release: f32,
    gain: f32,
}

impl Limiter {
    /// Builds a limiter from configuration.
    pub fn new(config: &LimiterConfig) -> Self {
        Self {
            enabled: config.enabled,
            ceiling: db_to_lin(clamp_finite(config.ceiling_db, -12.0, 0.0, -1.0)),
            release: one_pole_coef(80.0),
            gain: 1.0,
        }
    }
}

impl Stage for Limiter {
    fn name(&self) -> &'static str {
        "limiter"
    }

    fn process(&mut self, frame: &mut AudioFrame) {
        if !self.enabled {
            return;
        }
        let len = frame.len();
        if len == 0 {
            return;
        }
        let peak = frame
            .samples()
            .iter()
            .fold(0.0f32, |m, s| m.max(sanitize(*s).abs()));
        let start_gain = self.gain;
        let desired = if peak > self.ceiling {
            self.ceiling / peak
        } else {
            1.0
        };
        let end_gain = if desired < start_gain {
            // Attack: reach the needed gain by the end of this block.
            desired
        } else {
            // Release: exponential approach over the block (~80 ms tau).
            let block_alpha = 1.0 - self.release.powi(len as i32);
            start_gain + (desired - start_gain) * block_alpha
        };
        for (i, s) in frame.samples_mut().iter_mut().enumerate() {
            let ramp = if len > 1 {
                start_gain + (end_gain - start_gain) * (i as f32 / (len - 1) as f32)
            } else {
                end_gain
            };
            let x = sanitize(*s);
            let mut g = ramp;
            let ax = x.abs();
            if ax * g > self.ceiling && ax > 0.0 {
                g = g.min(self.ceiling / ax);
            }
            *s = (x * g).clamp(-self.ceiling, self.ceiling);
        }
        self.gain = end_gain;
    }

    fn reset(&mut self) {
        self.gain = 1.0;
    }

    fn set_enabled(&mut self, enabled: bool) {
        self.enabled = enabled;
    }

    fn is_enabled(&self) -> bool {
        self.enabled
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cfg() -> LimiterConfig {
        LimiterConfig {
            enabled: true,
            ceiling_db: -1.0,
        }
    }

    #[test]
    fn never_exceeds_the_ceiling() {
        let mut l = Limiter::new(&cfg());
        let input: Vec<f32> = (0..48_000)
            .map(|i| 1.5 * (2.0 * std::f32::consts::PI * 440.0 * i as f32 / 48_000.0).sin())
            .collect();
        let mut f = AudioFrame::from_samples(input);
        l.process(&mut f);
        let ceiling = db_to_lin(-1.0);
        assert!(f.samples().iter().all(|s| s.abs() <= ceiling + 1e-6));
    }

    #[test]
    fn quiet_signal_passes_unchanged() {
        let mut l = Limiter::new(&cfg());
        let input: Vec<f32> = (0..4800)
            .map(|i| 0.1 * (2.0 * std::f32::consts::PI * 440.0 * i as f32 / 48_000.0).sin())
            .collect();
        let mut f = AudioFrame::from_samples(input.clone());
        l.process(&mut f);
        assert_eq!(f.samples(), &input[..]);
    }

    #[test]
    fn loud_blocks_stay_smooth_and_bounded() {
        // In realtime-sized blocks the ramped gain must not add clicks beyond
        // the input's own maximum slew (ADR-026).
        let mut l = Limiter::new(&cfg());
        let input: Vec<f32> = (0..48_000)
            .map(|i| (2.0 * std::f32::consts::PI * 440.0 * i as f32 / 48_000.0).sin())
            .collect();
        let in_slew = input
            .windows(2)
            .map(|w| (w[1] - w[0]).abs())
            .fold(0.0f32, f32::max);
        let mut out = Vec::with_capacity(input.len());
        for block in input.chunks(480) {
            let mut f = AudioFrame::from_samples(block.to_vec());
            l.process(&mut f);
            out.extend_from_slice(f.samples());
        }
        let ceiling = db_to_lin(-1.0);
        assert!(out.iter().all(|s| s.abs() <= ceiling + 1e-6));
        let out_slew = out
            .windows(2)
            .map(|w| (w[1] - w[0]).abs())
            .fold(0.0f32, f32::max);
        assert!(
            out_slew < in_slew * 1.5,
            "limiter added clicks: slew {out_slew} vs input {in_slew}"
        );
    }

    #[test]
    fn bypass_is_bit_exact() {
        let mut l = Limiter::new(&LimiterConfig {
            enabled: false,
            ..cfg()
        });
        let mut f = AudioFrame::from_samples(vec![2.0, -2.0]);
        let dry = f.clone();
        l.process(&mut f);
        assert_eq!(f, dry);
    }
}
