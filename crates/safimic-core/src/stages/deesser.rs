//! Split-band de-esser.

use crate::dsp::{db_to_lin, lin_to_db, one_pole_coef, Biquad};
use crate::{AudioFrame, DeesserConfig, Stage, SAMPLE_RATE};

/// Compresses only the sibilance band, leaving the low band untouched.
#[derive(Clone, Debug)]
pub struct Deesser {
    enabled: bool,
    threshold_db: f32,
    high_split: Biquad,
    low_split: Biquad,
    env: f32,
    gain: f32,
    attack: f32,
    release: f32,
}

impl Deesser {
    /// Builds a de-esser from configuration.
    pub fn new(config: &DeesserConfig) -> Self {
        Self {
            enabled: config.enabled,
            threshold_db: config.threshold_db,
            high_split: Biquad::highpass(config.frequency_hz, SAMPLE_RATE as f32),
            low_split: Biquad::lowpass(config.frequency_hz, SAMPLE_RATE as f32),
            env: 0.0,
            gain: 1.0,
            attack: one_pole_coef(1.0),
            release: one_pole_coef(60.0),
        }
    }
}

impl Stage for Deesser {
    fn name(&self) -> &'static str {
        "deesser"
    }

    fn process(&mut self, frame: &mut AudioFrame) {
        if !self.enabled {
            return;
        }
        for s in frame.samples_mut() {
            let high = self.high_split.process(*s);
            let low = self.low_split.process(*s);
            let level = high.abs();
            let coef = if level > self.env {
                self.attack
            } else {
                self.release
            };
            self.env = coef * self.env + (1.0 - coef) * level;
            let env_db = lin_to_db(self.env);
            let over = (env_db - self.threshold_db).max(0.0);
            let target = db_to_lin(-over * 0.75);
            let smooth = if target < self.gain {
                self.attack
            } else {
                self.release
            };
            self.gain = smooth * self.gain + (1.0 - smooth) * target;
            *s = low + high * self.gain;
        }
    }

    fn reset(&mut self) {
        self.high_split.reset();
        self.low_split.reset();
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

    fn tone(freq: f32, amp: f32) -> Vec<f32> {
        (0..48_000)
            .map(|i| amp * (2.0 * std::f32::consts::PI * freq * i as f32 / 48_000.0).sin())
            .collect()
    }

    fn cfg() -> DeesserConfig {
        DeesserConfig {
            enabled: true,
            threshold_db: -30.0,
            frequency_hz: 6_000.0,
        }
    }

    #[test]
    fn attenuates_sibilance() {
        let input = tone(7_000.0, 0.5);
        let mut d = Deesser::new(&cfg());
        let mut f = AudioFrame::from_samples(input.clone());
        d.process(&mut f);
        let ratio = rms(&f.samples()[24_000..]) / rms(&input[24_000..]);
        assert!(ratio < 0.8, "sibilance not reduced: {ratio}");
    }

    #[test]
    fn leaves_low_band_alone() {
        let input = tone(200.0, 0.5);
        let mut d = Deesser::new(&cfg());
        let mut f = AudioFrame::from_samples(input.clone());
        d.process(&mut f);
        let ratio = rms(&f.samples()[24_000..]) / rms(&input[24_000..]);
        assert!((ratio - 1.0).abs() < 0.05, "low band changed: {ratio}");
    }

    #[test]
    fn bypass_is_bit_exact() {
        let mut d = Deesser::new(&DeesserConfig {
            enabled: false,
            ..cfg()
        });
        let mut f = AudioFrame::from_samples(vec![0.3, -0.4]);
        let dry = f.clone();
        d.process(&mut f);
        assert_eq!(f, dry);
    }
}
