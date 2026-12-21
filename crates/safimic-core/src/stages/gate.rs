//! Noise gate with hysteresis.

use crate::dsp::{lin_to_db, one_pole_coef};
use crate::{AudioFrame, GateConfig, Stage};

/// Closes below `threshold_db`, opens above `open_threshold_db`.
#[derive(Clone, Debug)]
pub struct Gate {
    enabled: bool,
    threshold_db: f32,
    open_db: f32,
    attack: f32,
    release: f32,
    env: f32,
    gain: f32,
    open: bool,
}

impl Gate {
    /// Builds a gate from configuration.
    pub fn new(config: &GateConfig) -> Self {
        Self {
            enabled: config.enabled,
            threshold_db: config.threshold_db,
            open_db: config.open_threshold_db.max(config.threshold_db),
            attack: one_pole_coef(config.attack_ms),
            release: one_pole_coef(config.release_ms),
            env: 0.0,
            gain: 0.0,
            open: false,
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
        for s in frame.samples_mut() {
            let level = s.abs();
            let env_coef = if level > self.env {
                self.attack
            } else {
                self.release
            };
            self.env = env_coef * self.env + (1.0 - env_coef) * level;
            let db = lin_to_db(self.env);
            if !self.open && db >= self.open_db {
                self.open = true;
            } else if self.open && db <= self.threshold_db {
                self.open = false;
            }
            let target = if self.open { 1.0 } else { 0.0 };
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
        self.gain = 0.0;
        self.open = false;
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
        let mut g = Gate::new(&cfg());
        let mut f = AudioFrame::from_samples(vec![0.002; 48_000]);
        g.process(&mut f);
        let tail = &f.samples()[24_000..];
        assert!(rms(tail) < 0.002 * 0.1, "gate did not close");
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
