//! Feed-forward compressor with a soft knee.

use crate::dsp::{db_to_lin, lin_to_db, one_pole_coef};
use crate::{AudioFrame, CompressorConfig, Stage};

const KNEE_DB: f32 = 6.0;

/// Reduces dynamics above a threshold.
#[derive(Clone, Debug)]
pub struct Compressor {
    enabled: bool,
    threshold_db: f32,
    ratio: f32,
    attack: f32,
    release: f32,
    makeup: f32,
    env: f32,
    gain: f32,
}

impl Compressor {
    /// Builds a compressor from configuration.
    pub fn new(config: &CompressorConfig) -> Self {
        Self {
            enabled: config.enabled,
            threshold_db: config.threshold_db,
            ratio: config.ratio.max(1.0),
            attack: one_pole_coef(config.attack_ms),
            release: one_pole_coef(config.release_ms),
            makeup: db_to_lin(config.makeup_db),
            env: 0.0,
            gain: 1.0,
        }
    }

    fn gain_reduction_db(&self, level_db: f32) -> f32 {
        let over = level_db - self.threshold_db;
        let slope = 1.0 - 1.0 / self.ratio;
        if over <= -KNEE_DB / 2.0 {
            0.0
        } else if over >= KNEE_DB / 2.0 {
            over * slope
        } else {
            let x = over + KNEE_DB / 2.0;
            slope * x * x / (2.0 * KNEE_DB)
        }
    }
}

impl Stage for Compressor {
    fn name(&self) -> &'static str {
        "compressor"
    }

    fn process(&mut self, frame: &mut AudioFrame) {
        if !self.enabled {
            return;
        }
        for s in frame.samples_mut() {
            let level = s.abs();
            let coef = if level > self.env {
                self.attack
            } else {
                self.release
            };
            self.env = coef * self.env + (1.0 - coef) * level;
            let target = db_to_lin(-self.gain_reduction_db(lin_to_db(self.env)));
            let smooth = if target < self.gain {
                self.attack
            } else {
                self.release
            };
            self.gain = smooth * self.gain + (1.0 - smooth) * target;
            *s = *s * self.gain * self.makeup;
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

    fn rms(x: &[f32]) -> f32 {
        (x.iter().map(|v| v * v).sum::<f32>() / x.len() as f32).sqrt()
    }

    fn cfg() -> CompressorConfig {
        CompressorConfig {
            enabled: true,
            threshold_db: -20.0,
            ratio: 4.0,
            attack_ms: 5.0,
            release_ms: 50.0,
            makeup_db: 0.0,
        }
    }

    #[test]
    fn loud_signal_is_compressed() {
        let input = vec![0.5; 48_000];
        let mut c = Compressor::new(&cfg());
        let mut f = AudioFrame::from_samples(input.clone());
        c.process(&mut f);
        let ratio = rms(&f.samples()[24_000..]) / rms(&input[24_000..]);
        assert!(ratio < 0.4, "not compressed: {ratio}");
        assert!(ratio > 0.25, "over-compressed: {ratio}");
    }

    #[test]
    fn quiet_signal_is_untouched() {
        let input: Vec<f32> = (0..48_000)
            .map(|i| 0.01 * (2.0 * std::f32::consts::PI * 300.0 * i as f32 / 48_000.0).sin())
            .collect();
        let mut c = Compressor::new(&cfg());
        let mut f = AudioFrame::from_samples(input.clone());
        c.process(&mut f);
        let ratio = rms(&f.samples()[24_000..]) / rms(&input[24_000..]);
        assert!((ratio - 1.0).abs() < 0.05, "quiet signal changed: {ratio}");
    }

    #[test]
    fn makeup_gain_is_applied() {
        let input: Vec<f32> = (0..48_000)
            .map(|i| 0.01 * (2.0 * std::f32::consts::PI * 300.0 * i as f32 / 48_000.0).sin())
            .collect();
        let mut c = Compressor::new(&CompressorConfig {
            makeup_db: 6.0,
            ..cfg()
        });
        let mut f = AudioFrame::from_samples(input.clone());
        c.process(&mut f);
        let ratio = rms(&f.samples()[24_000..]) / rms(&input[24_000..]);
        assert!((ratio - 2.0).abs() < 0.15, "makeup ratio {ratio}");
    }

    #[test]
    fn bypass_is_bit_exact() {
        let mut c = Compressor::new(&CompressorConfig {
            enabled: false,
            ..cfg()
        });
        let mut f = AudioFrame::from_samples(vec![0.9, -0.9]);
        let dry = f.clone();
        c.process(&mut f);
        assert_eq!(f, dry);
    }
}
