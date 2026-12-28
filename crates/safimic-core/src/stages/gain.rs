//! Static gain stage, used for strength scaling and makeup gain.

use crate::{AudioFrame, Stage};

/// Applies a constant gain in decibels.
#[derive(Clone, Debug)]
pub struct Gain {
    enabled: bool,
    gain_db: f32,
    linear: f32,
}

impl Gain {
    /// Creates an enabled gain stage.
    pub fn new(gain_db: f32) -> Self {
        let mut g = Self {
            enabled: true,
            gain_db: 0.0,
            linear: 1.0,
        };
        g.set_gain_db(gain_db);
        g
    }

    /// Changes the gain. Values are clamped to [+-]60 dB.
    pub fn set_gain_db(&mut self, gain_db: f32) {
        self.gain_db = crate::dsp::clamp_finite(gain_db, -60.0, 60.0, 0.0);
        self.linear = 10f32.powf(self.gain_db / 20.0);
    }

    /// Current gain in decibels.
    pub fn gain_db(&self) -> f32 {
        self.gain_db
    }
}

impl Stage for Gain {
    fn name(&self) -> &'static str {
        "gain"
    }

    fn process(&mut self, frame: &mut AudioFrame) {
        if !self.enabled {
            return;
        }
        for s in frame.samples_mut() {
            *s *= self.linear;
        }
    }

    fn reset(&mut self) {}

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

    fn frame() -> AudioFrame {
        AudioFrame::from_samples(vec![0.5, -0.25, 0.0, 1.0])
    }

    #[test]
    fn doubles_amplitude_at_plus_6db() {
        let mut g = Gain::new(6.020_600_5);
        let mut f = frame();
        g.process(&mut f);
        assert!((f.samples()[0] - 1.0).abs() < 1e-5);
        assert!((f.samples()[1] + 0.5).abs() < 1e-5);
    }

    #[test]
    fn bypass_is_bit_exact() {
        let mut g = Gain::new(12.0);
        g.set_enabled(false);
        assert!(!g.is_enabled());
        let mut f = frame();
        let dry = f.clone();
        g.process(&mut f);
        assert_eq!(f, dry);
    }

    #[test]
    fn gain_is_clamped() {
        let mut g = Gain::new(100.0);
        assert_eq!(g.gain_db(), 60.0);
        g.set_gain_db(-100.0);
        assert_eq!(g.gain_db(), -60.0);
    }
}
