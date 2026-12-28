//! Split-band de-esser.

use crate::dsp::{db_to_lin, lin_to_db, one_pole_coef, Biquad};
use crate::{AudioFrame, DeesserConfig, Stage, SAMPLE_RATE};

/// Compresses only the sibilance band, leaving the low band untouched.
///
/// The crossover is subtractive: `low = LP(x)`, `high = x - low`. At unity
/// detector gain the output is therefore exactly the input at every frequency.
/// The previous parallel LP+HP split summed to a perfect notch at the
/// crossover frequency (the two Butterworth sections are 180 degrees apart
/// there), carving a hole through 5-8 kHz even when idle (ADR-026).
#[derive(Clone, Debug)]
pub struct Deesser {
    enabled: bool,
    threshold_db: f32,
    low_split: Biquad,
    env: f32,
    gain: f32,
    attack: f32,
    release: f32,
}

impl Deesser {
    /// Builds a de-esser from configuration.
    pub fn new(config: &DeesserConfig) -> Self {
        let frequency_hz =
            crate::dsp::clamp_finite(config.frequency_hz, 2_000.0, 12_000.0, 6_500.0);
        Self {
            enabled: config.enabled,
            threshold_db: crate::dsp::clamp_finite(config.threshold_db, -80.0, 0.0, -32.0),
            low_split: Biquad::lowpass(frequency_hz, SAMPLE_RATE as f32),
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
            let dry = crate::dsp::sanitize(*s);
            let low = self.low_split.process(dry);
            let high = dry - low;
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
    fn unity_gain_is_transparent_across_the_crossover() {
        // Threshold 0 dBFS: the detector can never trigger, so a correct
        // complementary split must pass every tone (including exactly at and
        // around the 6.5 kHz crossover) within half a dB. The old parallel
        // LP+HP split had a perfect notch at 6.5 kHz (ADR-026).
        let mut d = Deesser::new(&DeesserConfig {
            threshold_db: 0.0,
            ..cfg()
        });
        for freq in [
            200.0, 1_000.0, 4_000.0, 6_000.0, 6_500.0, 7_000.0, 8_000.0, 14_000.0,
        ] {
            let mut dd = Deesser::new(&DeesserConfig {
                threshold_db: 0.0,
                ..cfg()
            });
            let input = tone(freq, 0.4);
            let mut f = AudioFrame::from_samples(input.clone());
            dd.process(&mut f);
            let ratio = rms(&f.samples()[24_000..]) / rms(&input[24_000..]);
            let db = 20.0 * ratio.log10();
            assert!(
                db.abs() < 0.5,
                "{freq} Hz changed by {db:.2} dB at unity gain"
            );
            let _ = &mut d;
        }
    }

    #[test]
    fn loud_sibilance_at_the_crossover_is_attenuated() {
        let input = tone(6_500.0, 0.5);
        let mut d = Deesser::new(&cfg());
        let mut f = AudioFrame::from_samples(input.clone());
        d.process(&mut f);
        let ratio = rms(&f.samples()[24_000..]) / rms(&input[24_000..]);
        assert!(ratio < 0.85, "crossover sibilance not reduced: {ratio}");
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
