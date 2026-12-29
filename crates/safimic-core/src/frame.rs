//! Mono audio frame used across the DSP chain.

use crate::SAMPLE_RATE;

/// A mono block of `f32` samples at [`SAMPLE_RATE`].
#[derive(Clone, Debug, PartialEq)]
pub struct AudioFrame {
    samples: Vec<f32>,
}

impl AudioFrame {
    /// Creates a silent frame of `len` samples.
    pub fn silent(len: usize) -> Self {
        Self {
            samples: vec![0.0; len],
        }
    }

    /// Wraps existing samples.
    pub fn from_samples(samples: Vec<f32>) -> Self {
        Self { samples }
    }

    /// Number of samples in the frame.
    pub fn len(&self) -> usize {
        self.samples.len()
    }

    /// True when the frame has no samples.
    pub fn is_empty(&self) -> bool {
        self.samples.is_empty()
    }

    /// Sample rate of the frame.
    pub fn sample_rate(&self) -> u32 {
        SAMPLE_RATE
    }

    /// Read-only access to the samples.
    pub fn samples(&self) -> &[f32] {
        &self.samples
    }

    /// Mutable access to the samples.
    pub fn samples_mut(&mut self) -> &mut [f32] {
        &mut self.samples
    }

    /// Peak absolute level in linear amplitude.
    ///
    /// A non-finite sample makes the peak non-finite too, so meters cannot
    /// silently hide corruption (`f32::max` would drop the NaN).
    pub fn peak(&self) -> f32 {
        self.samples.iter().fold(0.0f32, |m, s| {
            let a = s.abs();
            if !a.is_finite() {
                f32::NAN
            } else if m.is_nan() {
                m
            } else {
                m.max(a)
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn silent_frame_is_zero_and_finite() {
        let f = AudioFrame::silent(480);
        assert_eq!(f.len(), 480);
        assert!(!f.is_empty());
        assert_eq!(f.sample_rate(), SAMPLE_RATE);
        assert!(f.samples().iter().all(|s| *s == 0.0));
        assert_eq!(f.peak(), 0.0);
    }

    #[test]
    fn peak_is_max_abs() {
        let f = AudioFrame::from_samples(vec![0.1, -0.7, 0.3]);
        assert_eq!(f.peak(), 0.7);
    }

    #[test]
    fn empty_frame() {
        let f = AudioFrame::silent(0);
        assert!(f.is_empty());
        assert_eq!(f.peak(), 0.0);
    }
}
