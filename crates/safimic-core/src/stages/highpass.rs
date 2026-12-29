//! High-pass stage: removes rumble, DC and handling noise.

use crate::dsp::Biquad;
use crate::{AudioFrame, Stage};

/// Second-order Butterworth high-pass at a configurable cutoff.
#[derive(Clone, Debug)]
pub struct Highpass {
    enabled: bool,
    cutoff_hz: f32,
    filter: Biquad,
}

impl Highpass {
    /// Creates an enabled high-pass at `cutoff_hz` for a 48 kHz stream.
    pub fn new(cutoff_hz: f32) -> Self {
        let cutoff = crate::dsp::clamp_finite(cutoff_hz, 20.0, 400.0, 40.0);
        Self {
            enabled: true,
            cutoff_hz: cutoff,
            filter: Biquad::highpass(cutoff, crate::SAMPLE_RATE as f32),
        }
    }

    /// Current cutoff in hertz.
    pub fn cutoff_hz(&self) -> f32 {
        self.cutoff_hz
    }

    /// Changes the cutoff and rebuilds the filter.
    pub fn set_cutoff_hz(&mut self, cutoff_hz: f32) {
        self.cutoff_hz = crate::dsp::clamp_finite(cutoff_hz, 20.0, 400.0, 40.0);
        self.filter = Biquad::highpass(self.cutoff_hz, crate::SAMPLE_RATE as f32);
    }
}

impl Stage for Highpass {
    fn name(&self) -> &'static str {
        "highpass"
    }

    fn process(&mut self, frame: &mut AudioFrame) {
        if !self.enabled {
            return;
        }
        for s in frame.samples_mut() {
            *s = self.filter.process(*s);
        }
    }

    fn reset(&mut self) {
        self.filter.reset();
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

    #[test]
    fn bypass_is_bit_exact() {
        let mut hp = Highpass::new(80.0);
        hp.set_enabled(false);
        let mut f = AudioFrame::from_samples(vec![0.5, -0.5, 0.25]);
        let dry = f.clone();
        hp.process(&mut f);
        assert_eq!(f, dry);
    }

    #[test]
    fn enabled_removes_dc() {
        let mut hp = Highpass::new(80.0);
        let mut f = AudioFrame::from_samples(vec![0.5; 4800]);
        hp.process(&mut f);
        assert!(f.samples()[2400..].iter().all(|v| v.abs() < 1e-3));
    }

    #[test]
    fn cutoff_is_clamped() {
        assert_eq!(Highpass::new(1000.0).cutoff_hz(), 400.0);
        assert_eq!(Highpass::new(1.0).cutoff_hz(), 20.0);
    }
}
