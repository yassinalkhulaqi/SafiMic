//! Zero-latency peak limiter.

use crate::dsp::{db_to_lin, one_pole_coef};
use crate::{AudioFrame, LimiterConfig, Stage};

/// Guarantees the output never exceeds the ceiling.
///
/// Instant attack with a smoothed release keeps the latency at zero (important for the
/// real-time path); the final clamp is the hard guarantee, the envelope does the smoothing.
#[derive(Clone, Debug)]
pub struct Limiter {
    enabled: bool,
    ceiling: f32,
    release: f32,
    env: f32,
    gain: f32,
}

impl Limiter {
    /// Builds a limiter from configuration.
    pub fn new(config: &LimiterConfig) -> Self {
        Self {
            enabled: config.enabled,
            ceiling: db_to_lin(config.ceiling_db),
            release: one_pole_coef(80.0),
            env: 0.0,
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
        for s in frame.samples_mut() {
            let peak = s.abs();
            self.env = if peak > self.env {
                peak
            } else {
                self.release * self.env + (1.0 - self.release) * peak
            };
            let desired = if self.env > self.ceiling {
                self.ceiling / self.env
            } else {
                1.0
            };
            self.gain = if desired < self.gain {
                desired
            } else {
                self.gain + (desired - self.gain) * (1.0 - self.release)
            };
            *s = (*s * self.gain).clamp(-self.ceiling, self.ceiling);
        }
    }

    fn reset(&mut self) {
        self.env = 0.0;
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
