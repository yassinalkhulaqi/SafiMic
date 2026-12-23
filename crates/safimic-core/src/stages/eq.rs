//! Three-band equalizer with speech-oriented presets.

use crate::dsp::Biquad;
use crate::{AudioFrame, EqConfig, EqPreset, Stage, SAMPLE_RATE};

/// Applies up to three biquad sections according to a preset.
#[derive(Clone, Debug)]
pub struct Eq {
    enabled: bool,
    preset: EqPreset,
    filters: [Option<Biquad>; 3],
}

impl Eq {
    /// Builds the equalizer from configuration.
    pub fn new(config: &EqConfig) -> Self {
        let mut eq = Self {
            enabled: config.enabled,
            preset: EqPreset::Flat,
            filters: [None; 3],
        };
        eq.set_preset(config.preset);
        eq
    }

    /// Current preset.
    pub fn preset(&self) -> EqPreset {
        self.preset
    }

    /// Switches the preset and resets the filters.
    pub fn set_preset(&mut self, preset: EqPreset) {
        self.preset = preset;
        let fs = SAMPLE_RATE as f32;
        self.filters = match preset {
            EqPreset::Flat => [None; 3],
            EqPreset::Voice => [
                Some(Biquad::low_shelf(150.0, -2.0, fs)),
                Some(Biquad::peaking(3_000.0, 1.0, 2.0, fs)),
                Some(Biquad::high_shelf(8_000.0, -1.0, fs)),
            ],
            EqPreset::Gaming => [
                Some(Biquad::low_shelf(120.0, 1.0, fs)),
                Some(Biquad::peaking(4_000.0, 1.2, 3.0, fs)),
                Some(Biquad::high_shelf(9_000.0, 1.0, fs)),
            ],
            EqPreset::Podcast => [
                Some(Biquad::low_shelf(180.0, 2.0, fs)),
                Some(Biquad::peaking(5_000.0, 1.0, 1.5, fs)),
                Some(Biquad::high_shelf(9_000.0, -1.5, fs)),
            ],
        };
    }
}

impl Stage for Eq {
    fn name(&self) -> &'static str {
        "eq"
    }

    fn process(&mut self, frame: &mut AudioFrame) {
        if !self.enabled {
            return;
        }
        for s in frame.samples_mut() {
            let mut x = *s;
            for filter in self.filters.iter_mut().flatten() {
                x = filter.process(x);
            }
            *s = x;
        }
    }

    fn reset(&mut self) {
        for filter in self.filters.iter_mut().flatten() {
            filter.reset();
        }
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

    fn tone(freq: f32) -> Vec<f32> {
        (0..48_000)
            .map(|i| 0.2 * (2.0 * std::f32::consts::PI * freq * i as f32 / 48_000.0).sin())
            .collect()
    }

    fn ratio(preset: EqPreset, freq: f32) -> f32 {
        let mut eq = Eq::new(&EqConfig {
            enabled: true,
            preset,
        });
        let input = tone(freq);
        let mut f = AudioFrame::from_samples(input.clone());
        eq.process(&mut f);
        rms(&f.samples()[24_000..]) / rms(&input[24_000..])
    }

    #[test]
    fn flat_is_transparent() {
        let r = ratio(EqPreset::Flat, 440.0);
        assert!((r - 1.0).abs() < 1e-6);
    }

    #[test]
    fn voice_cuts_low_end() {
        let low = ratio(EqPreset::Voice, 80.0);
        let mid = ratio(EqPreset::Voice, 3000.0);
        assert!(low < 0.95, "80 Hz ratio {low}");
        assert!(mid > 1.05, "3 kHz ratio {mid}");
    }

    #[test]
    fn gaming_boosts_presence() {
        assert!(ratio(EqPreset::Gaming, 4000.0) > 1.2);
    }

    #[test]
    fn bypass_is_bit_exact() {
        let mut eq = Eq::new(&EqConfig {
            enabled: false,
            preset: EqPreset::Voice,
        });
        let mut f = AudioFrame::from_samples(vec![0.1, -0.2]);
        let dry = f.clone();
        eq.process(&mut f);
        assert_eq!(f, dry);
    }

    #[test]
    fn output_is_finite_on_loud_input() {
        let mut eq = Eq::new(&EqConfig {
            enabled: true,
            preset: EqPreset::Gaming,
        });
        let mut f = AudioFrame::from_samples(vec![1.0, -1.0, 1.0, -1.0]);
        eq.process(&mut f);
        assert!(f.samples().iter().all(|s| s.is_finite()));
    }
}
