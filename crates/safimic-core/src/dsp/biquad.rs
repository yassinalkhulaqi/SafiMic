//! Second-order IIR section (direct form II transposed).

use std::f32::consts::PI;

/// A normalized biquad section: `y[n] = b0*x[n] + b1*x[n-1] + b2*x[n-2] - a1*y[n-1] - a2*y[n-2]`.
#[derive(Clone, Copy, Debug)]
pub struct Biquad {
    b0: f32,
    b1: f32,
    b2: f32,
    a1: f32,
    a2: f32,
    z1: f32,
    z2: f32,
}

impl Biquad {
    /// Creates a section from unnormalized coefficients (divided by `a0`).
    ///
    /// A zero/non-finite `a0` or any non-finite coefficient yields the identity
    /// section instead of a permanently poisoned filter (ADR-026).
    #[allow(clippy::too_many_arguments)]
    pub fn new(b0: f32, b1: f32, b2: f32, a0: f32, a1: f32, a2: f32) -> Self {
        let coeffs = [b0, b1, b2, a0, a1, a2];
        if !a0.is_finite() || a0 == 0.0 || coeffs.iter().any(|c| !c.is_finite()) {
            return Self {
                b0: 1.0,
                b1: 0.0,
                b2: 0.0,
                a1: 0.0,
                a2: 0.0,
                z1: 0.0,
                z2: 0.0,
            };
        }
        let inv = 1.0 / a0;
        Self {
            b0: b0 * inv,
            b1: b1 * inv,
            b2: b2 * inv,
            a1: a1 * inv,
            a2: a2 * inv,
            z1: 0.0,
            z2: 0.0,
        }
    }

    /// Second-order Butterworth high-pass at `cutoff_hz`.
    pub fn highpass(cutoff_hz: f32, sample_rate: f32) -> Self {
        let (b0, b1, b2, a0, a1, a2) = {
            let w0 = 2.0 * PI * cutoff_hz / sample_rate;
            let cos = w0.cos();
            let alpha = w0.sin() / (2.0 * std::f32::consts::FRAC_1_SQRT_2);
            (
                (1.0 + cos) / 2.0,
                -(1.0 + cos),
                (1.0 + cos) / 2.0,
                1.0 + alpha,
                -2.0 * cos,
                1.0 - alpha,
            )
        };
        Self::new(b0, b1, b2, a0, a1, a2)
    }

    /// Second-order Butterworth low-pass at `cutoff_hz`.
    pub fn lowpass(cutoff_hz: f32, sample_rate: f32) -> Self {
        let w0 = 2.0 * PI * cutoff_hz / sample_rate;
        let cos = w0.cos();
        let alpha = w0.sin() / (2.0 * std::f32::consts::FRAC_1_SQRT_2);
        Self::new(
            (1.0 - cos) / 2.0,
            1.0 - cos,
            (1.0 - cos) / 2.0,
            1.0 + alpha,
            -2.0 * cos,
            1.0 - alpha,
        )
    }

    /// Peaking EQ: `gain_db` boost/cut around `freq_hz` with quality factor `q`.
    pub fn peaking(freq_hz: f32, q: f32, gain_db: f32, sample_rate: f32) -> Self {
        let a = 10f32.powf(gain_db / 40.0);
        let w0 = 2.0 * PI * freq_hz / sample_rate;
        let cos = w0.cos();
        let alpha = w0.sin() / (2.0 * q);
        Self::new(
            1.0 + alpha * a,
            -2.0 * cos,
            1.0 - alpha * a,
            1.0 + alpha / a,
            -2.0 * cos,
            1.0 - alpha / a,
        )
    }

    /// Low shelf: `gain_db` below `freq_hz`.
    pub fn low_shelf(freq_hz: f32, gain_db: f32, sample_rate: f32) -> Self {
        let a = 10f32.powf(gain_db / 40.0);
        let w0 = 2.0 * PI * freq_hz / sample_rate;
        let cos = w0.cos();
        let alpha = w0.sin() / 2.0 * std::f32::consts::SQRT_2;
        let sqrt_a = a.sqrt();
        let two_sqrt_a_alpha = 2.0 * sqrt_a * alpha;
        Self::new(
            a * ((a + 1.0) - (a - 1.0) * cos + two_sqrt_a_alpha),
            2.0 * a * ((a - 1.0) - (a + 1.0) * cos),
            a * ((a + 1.0) - (a - 1.0) * cos - two_sqrt_a_alpha),
            (a + 1.0) + (a - 1.0) * cos + two_sqrt_a_alpha,
            -2.0 * ((a - 1.0) + (a + 1.0) * cos),
            (a + 1.0) + (a - 1.0) * cos - two_sqrt_a_alpha,
        )
    }

    /// High shelf: `gain_db` above `freq_hz`.
    pub fn high_shelf(freq_hz: f32, gain_db: f32, sample_rate: f32) -> Self {
        let a = 10f32.powf(gain_db / 40.0);
        let w0 = 2.0 * PI * freq_hz / sample_rate;
        let cos = w0.cos();
        let alpha = w0.sin() / 2.0 * std::f32::consts::SQRT_2;
        let sqrt_a = a.sqrt();
        let two_sqrt_a_alpha = 2.0 * sqrt_a * alpha;
        Self::new(
            a * ((a + 1.0) + (a - 1.0) * cos + two_sqrt_a_alpha),
            -2.0 * a * ((a - 1.0) + (a + 1.0) * cos),
            a * ((a + 1.0) + (a - 1.0) * cos - two_sqrt_a_alpha),
            (a + 1.0) - (a - 1.0) * cos + two_sqrt_a_alpha,
            2.0 * ((a - 1.0) - (a + 1.0) * cos),
            (a + 1.0) - (a - 1.0) * cos - two_sqrt_a_alpha,
        )
    }

    /// Processes one sample.
    ///
    /// Non-finite input is treated as silence and clears the state, so a single
    /// bad sample cannot poison the section forever. Denormal-magnitude outputs
    /// are flushed to zero (far below 24-bit audibility).
    #[inline]
    pub fn process(&mut self, x: f32) -> f32 {
        let x = crate::dsp::sanitize(x);
        let y = self.b0 * x + self.z1;
        if !y.is_finite() {
            self.z1 = 0.0;
            self.z2 = 0.0;
            return 0.0;
        }
        self.z1 = self.b1 * x - self.a1 * y + self.z2;
        self.z2 = self.b2 * x - self.a2 * y;
        if y.abs() < 1e-18 {
            0.0
        } else {
            y
        }
    }

    /// Clears the filter state.
    pub fn reset(&mut self) {
        self.z1 = 0.0;
        self.z2 = 0.0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FS: f32 = 48_000.0;

    fn rms(x: &[f32]) -> f32 {
        (x.iter().map(|v| v * v).sum::<f32>() / x.len() as f32).sqrt()
    }

    fn tone(freq: f32, n: usize) -> Vec<f32> {
        (0..n)
            .map(|i| (2.0 * PI * freq * i as f32 / FS).sin())
            .collect()
    }

    #[test]
    fn highpass_removes_dc() {
        let mut hp = Biquad::highpass(80.0, FS);
        let out: Vec<f32> = (0..4800).map(|_| hp.process(0.5)).collect();
        assert!(out[2400..].iter().all(|v| v.abs() < 1e-3), "DC residue");
    }

    #[test]
    fn highpass_passes_voice_band() {
        let mut hp = Biquad::highpass(80.0, FS);
        let input = tone(1000.0, 9600);
        let out: Vec<f32> = input.iter().map(|v| hp.process(*v)).collect();
        let ratio = rms(&out[4800..]) / rms(&input[4800..]);
        assert!((ratio - 1.0).abs() < 0.02, "1 kHz ratio {ratio}");
    }

    #[test]
    fn highpass_attenuates_low_frequency() {
        let mut hp = Biquad::highpass(80.0, FS);
        let input = tone(30.0, 48_000);
        let out: Vec<f32> = input.iter().map(|v| hp.process(*v)).collect();
        let ratio = rms(&out[24_000..]) / rms(&input[24_000..]);
        assert!(ratio < 0.2, "30 Hz ratio {ratio}");
    }

    #[test]
    fn reset_clears_state() {
        let mut hp = Biquad::highpass(80.0, FS);
        for _ in 0..1000 {
            hp.process(1.0);
        }
        hp.reset();
        assert_eq!(hp.process(0.0), 0.0);
    }

    #[test]
    fn stable_on_impulse() {
        let mut hp = Biquad::highpass(80.0, FS);
        let mut x = 1.0;
        for _ in 0..48_000 {
            let y = hp.process(x);
            assert!(y.is_finite() && y.abs() < 2.0);
            x = 0.0;
        }
    }
}
