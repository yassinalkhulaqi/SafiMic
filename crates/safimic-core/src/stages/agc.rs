//! Automatic gain control: slow RMS leveler towards a target.

use crate::dsp::{clamp_finite, db_to_lin, one_pole_coef, sanitize};
use crate::{AgcConfig, AudioFrame, Stage};

/// Below this RMS level the AGC decays its gain back towards unity instead
/// of adapting (pauses must not pump residual noise up; ADR-026).
const PRESENCE_THRESHOLD_DB: f32 = -45.0;

/// Keeps the average speech level near a target.
#[derive(Clone, Debug)]
pub struct Agc {
    enabled: bool,
    target_db: f32,
    max_gain_db: f32,
    energy: f32,
    gain_db: f32,
    rms_coef: f32,
    adapt_coef: f32,
}

impl Agc {
    /// Builds an AGC from configuration.
    pub fn new(config: &AgcConfig) -> Self {
        Self {
            enabled: config.enabled,
            target_db: clamp_finite(config.target_db, -40.0, -3.0, -18.0),
            max_gain_db: clamp_finite(config.max_gain_db, 0.0, 30.0, 12.0),
            energy: 0.0,
            gain_db: 0.0,
            rms_coef: one_pole_coef(50.0),
            adapt_coef: 1.0 - one_pole_coef(300.0),
        }
    }

    /// Current applied gain in dB.
    pub fn gain_db(&self) -> f32 {
        self.gain_db
    }
}

impl Stage for Agc {
    fn name(&self) -> &'static str {
        "agc"
    }

    fn process(&mut self, frame: &mut AudioFrame) {
        if !self.enabled {
            return;
        }
        for s in frame.samples_mut() {
            let x = sanitize(*s);
            self.energy = self.rms_coef * self.energy + (1.0 - self.rms_coef) * (x * x);
            let rms_db = 10.0 * self.energy.max(1e-12).log10();
            if rms_db > PRESENCE_THRESHOLD_DB {
                // Symmetric clamp: max_gain_db = 0 means identity, and the
                // cut side is bounded by the same parameter (ADR-026).
                let desired = (self.target_db - rms_db).clamp(-self.max_gain_db, self.max_gain_db);
                self.gain_db += self.adapt_coef * (desired - self.gain_db);
            } else {
                // Pause: relax slowly towards unity gain (about 3 s).
                self.gain_db += self.adapt_coef * 0.1 * (0.0 - self.gain_db);
            }
            *s = x * db_to_lin(self.gain_db);
        }
    }

    fn reset(&mut self) {
        self.energy = 0.0;
        self.gain_db = 0.0;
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

    fn cfg() -> AgcConfig {
        AgcConfig {
            enabled: true,
            target_db: -18.0,
            max_gain_db: 12.0,
        }
    }

    #[test]
    fn boosts_quiet_speech_towards_target() {
        let input: Vec<f32> = (0..480_000)
            .map(|i| 0.02 * (2.0 * std::f32::consts::PI * 300.0 * i as f32 / 48_000.0).sin())
            .collect();
        let mut a = Agc::new(&cfg());
        let mut f = AudioFrame::from_samples(input.clone());
        a.process(&mut f);
        let out_rms = rms(&f.samples()[240_000..]);
        let in_rms = rms(&input[240_000..]);
        assert!(out_rms > in_rms * 3.0, "not boosted: {out_rms} vs {in_rms}");
        assert!(a.gain_db() > 6.0);
        assert!(a.gain_db() <= 12.0);
    }

    #[test]
    fn loud_signal_is_not_boosted() {
        let input: Vec<f32> = (0..480_000)
            .map(|i| 0.5 * (2.0 * std::f32::consts::PI * 300.0 * i as f32 / 48_000.0).sin())
            .collect();
        let mut a = Agc::new(&cfg());
        let mut f = AudioFrame::from_samples(input.clone());
        a.process(&mut f);
        let ratio = rms(&f.samples()[240_000..]) / rms(&input[240_000..]);
        assert!(ratio <= 1.05, "loud signal amplified: {ratio}");
    }

    #[test]
    fn silence_does_not_get_amplified() {
        let mut a = Agc::new(&cfg());
        let mut f = AudioFrame::silent(48_000);
        a.process(&mut f);
        assert!(f.samples().iter().all(|s| *s == 0.0));
        assert!(a.gain_db().abs() < 1e-6);
    }

    #[test]
    fn zero_max_gain_is_identity() {
        // Symmetric clamp (ADR-026): with no gain budget the AGC must not act
        // at all, including no -12 dB cut on loud speech.
        let input: Vec<f32> = (0..48_000)
            .map(|i| 0.5 * (2.0 * std::f32::consts::PI * 300.0 * i as f32 / 48_000.0).sin())
            .collect();
        let mut a = Agc::new(&AgcConfig {
            max_gain_db: 0.0,
            ..cfg()
        });
        let mut f = AudioFrame::from_samples(input.clone());
        a.process(&mut f);
        let ratio = rms(&f.samples()[24_000..]) / rms(&input[24_000..]);
        assert!(
            (ratio - 1.0).abs() < 0.01,
            "max_gain=0 changed level: {ratio}"
        );
    }

    #[test]
    fn gain_relaxes_to_unity_in_pauses() {
        let mut a = Agc::new(&cfg());
        let quiet_speech: Vec<f32> = (0..48_000)
            .map(|i| 0.02 * (2.0 * std::f32::consts::PI * 300.0 * i as f32 / 48_000.0).sin())
            .collect();
        let mut f = AudioFrame::from_samples(quiet_speech);
        a.process(&mut f);
        let boosted = a.gain_db();
        assert!(boosted > 3.0, "expected a boost first: {boosted}");
        // Near-silence: gain must decay back towards 0 dB, not hold/boost.
        let near_silence = vec![0.0005f32; 48_000 * 3];
        let mut f = AudioFrame::from_samples(near_silence);
        a.process(&mut f);
        assert!(
            a.gain_db() < boosted * 0.6,
            "pause gain {} did not relax from {boosted}",
            a.gain_db()
        );
    }

    #[test]
    fn bypass_is_bit_exact() {
        let mut a = Agc::new(&AgcConfig {
            enabled: false,
            ..cfg()
        });
        let mut f = AudioFrame::from_samples(vec![0.1, -0.1]);
        let dry = f.clone();
        a.process(&mut f);
        assert_eq!(f, dry);
    }
}
