//! Noise gate with hysteresis, behaving as a downward expander.
//!
//! Three changes over a plain hard gate (ADR-026, from the pinned-benchmark
//! ablation where the old gate cost 0.045 PESQ): the closed state attenuates
//! by a floor of about -16 dB instead of muting (soft consonants and word
//! tails survive), the gate holds open for 100 ms after the last loud sample
//! (word tails are not chopped), and each block is pre-scanned so a loud
//! onset opens the gate from its first sample instead of after the envelope
//! attack. Comparisons run in the linear domain.

use crate::dsp::{clamp_finite, db_to_lin, one_pole_coef, sanitize};
use crate::{AudioFrame, GateConfig, Stage};

/// Closed-state gain floor (about -16 dB).
const GAIN_FLOOR: f32 = 0.15;
/// Gain applied immediately when a block pre-scan opens the gate.
const PREVIEW_GAIN: f32 = 0.8;
/// How long the gate stays open after the level drops, in samples (100 ms).
const HOLD_SAMPLES: usize = 4_800;

/// Closes below `threshold_db`, opens above `open_threshold_db`.
#[derive(Clone, Debug)]
pub struct Gate {
    enabled: bool,
    close_lin: f32,
    open_lin: f32,
    attack: f32,
    release: f32,
    env: f32,
    gain: f32,
    open: bool,
    hold: usize,
}

impl Gate {
    /// Builds a gate from configuration.
    pub fn new(config: &GateConfig) -> Self {
        let threshold_db = clamp_finite(config.threshold_db, -80.0, 0.0, -48.0);
        let open_db = clamp_finite(config.open_threshold_db, -80.0, 0.0, -42.0).max(threshold_db);
        Self {
            enabled: config.enabled,
            close_lin: db_to_lin(threshold_db),
            open_lin: db_to_lin(open_db),
            attack: one_pole_coef(clamp_finite(config.attack_ms, 0.1, 50.0, 2.0)),
            release: one_pole_coef(clamp_finite(config.release_ms, 5.0, 1000.0, 120.0)),
            env: 0.0,
            gain: GAIN_FLOOR,
            open: false,
            hold: 0,
        }
    }

    /// Whether the gate is currently open (useful for the UI).
    pub fn is_open(&self) -> bool {
        self.open
    }
}

impl Stage for Gate {
    fn name(&self) -> &'static str {
        "gate"
    }

    fn process(&mut self, frame: &mut AudioFrame) {
        if !self.enabled {
            return;
        }
        // Block pre-scan: a loud onset opens the gate from sample zero (with a
        // preview gain so the first milliseconds are not lost), at no added
        // latency.
        let block_peak = frame
            .samples()
            .iter()
            .fold(0.0f32, |m, s| m.max(sanitize(*s).abs()));
        if block_peak >= self.open_lin {
            if !self.open {
                self.open = true;
                self.gain = self.gain.max(PREVIEW_GAIN);
                self.env = self.env.max(block_peak);
            }
            self.hold = HOLD_SAMPLES;
        }
        for s in frame.samples_mut() {
            let level = sanitize(*s).abs();
            let env_coef = if level > self.env {
                self.attack
            } else {
                self.release
            };
            self.env = env_coef * self.env + (1.0 - env_coef) * level;
            if self.env >= self.open_lin {
                self.open = true;
                self.hold = HOLD_SAMPLES;
            } else if self.hold > 0 {
                self.hold -= 1;
            } else if self.env <= self.close_lin {
                self.open = false;
            }
            let target = if self.open { 1.0 } else { GAIN_FLOOR };
            let gain_coef = if target > self.gain {
                self.attack
            } else {
                self.release
            };
            self.gain = gain_coef * self.gain + (1.0 - gain_coef) * target;
            *s *= self.gain;
        }
    }

    fn reset(&mut self) {
        self.env = 0.0;
        self.gain = GAIN_FLOOR;
        self.open = false;
        self.hold = 0;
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

    fn rms(x: &[f32]) -> f32 {
        (x.iter().map(|v| v * v).sum::<f32>() / x.len() as f32).sqrt()
    }

    fn cfg() -> GateConfig {
        GateConfig {
            threshold_db: -45.0,
            open_threshold_db: -40.0,
            attack_ms: 1.0,
            release_ms: 30.0,
            ..GateConfig::default()
        }
    }

    #[test]
    fn quiet_signal_is_gated_after_release() {
        // Expander floor is 0.15 (-16 dB): a -54 dBFS signal keeps about
        // 15% amplitude instead of being muted to zero (ADR-026).
        let mut g = Gate::new(&cfg());
        let mut f = AudioFrame::from_samples(vec![0.002; 48_000]);
        g.process(&mut f);
        let tail = &f.samples()[24_000..];
        let ratio = rms(tail) / 0.002;
        assert!(ratio < 0.22, "gate did not close enough: {ratio}");
        assert!(ratio > 0.05, "gate muted instead of expanding: {ratio}");
    }

    #[test]
    fn onset_after_silence_is_not_chopped() {
        let mut g = Gate::new(&cfg());
        let mut input = vec![0.0f32; 24_000];
        input.extend(
            (0..48_000)
                .map(|i| 0.3 * (2.0 * std::f32::consts::PI * 220.0 * i as f32 / 48_000.0).sin()),
        );
        let mut f = AudioFrame::from_samples(input.clone());
        // Process in 480-sample blocks like the realtime engine.
        for block in f.samples_mut().chunks_mut(480) {
            let mut frame = AudioFrame::from_samples(block.to_vec());
            g.process(&mut frame);
            block.copy_from_slice(frame.samples());
        }
        let onset_in = rms(&input[24_000..24_000 + 240]);
        let onset_out = rms(&f.samples()[24_000..24_000 + 240]);
        assert!(
            onset_out > onset_in * 0.8,
            "onset chopped: {} vs {onset_in}",
            onset_out
        );
    }

    #[test]
    fn loud_signal_passes() {
        let mut g = Gate::new(&cfg());
        let input: Vec<f32> = (0..48_000)
            .map(|i| 0.3 * (2.0 * std::f32::consts::PI * 220.0 * i as f32 / 48_000.0).sin())
            .collect();
        let mut f = AudioFrame::from_samples(input.clone());
        g.process(&mut f);
        let ratio = rms(&f.samples()[24_000..]) / rms(&input[24_000..]);
        assert!((ratio - 1.0).abs() < 0.1, "loud signal changed: {ratio}");
        assert!(g.is_open());
    }

    #[test]
    fn bypass_is_bit_exact() {
        let mut g = Gate::new(&cfg());
        g.set_enabled(false);
        let mut f = AudioFrame::from_samples(vec![0.1, -0.2, 0.3]);
        let dry = f.clone();
        g.process(&mut f);
        assert_eq!(f, dry);
    }

    #[test]
    fn reset_closes_the_gate() {
        let mut g = Gate::new(&cfg());
        let mut f = AudioFrame::from_samples(vec![0.5; 4800]);
        g.process(&mut f);
        assert!(g.is_open());
        g.reset();
        assert!(!g.is_open());
    }
}
