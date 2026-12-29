//! Shared DSP helpers.

mod biquad;

pub use biquad::Biquad;

/// Converts decibels to a linear amplitude factor.
#[inline]
pub fn db_to_lin(db: f32) -> f32 {
    10f32.powf(db / 20.0)
}

/// Converts a linear amplitude to decibels (clamped to -180 dB).
#[inline]
pub fn lin_to_db(x: f32) -> f32 {
    20.0 * x.abs().max(1e-9).log10()
}

/// One-pole smoothing coefficient for a time constant in milliseconds at 48 kHz.
#[inline]
pub fn one_pole_coef(ms: f32) -> f32 {
    (-1.0 / (ms.max(0.01) * 0.001 * crate::SAMPLE_RATE as f32)).exp()
}

/// Returns `value` when finite, otherwise `fallback`.
///
/// Stage constructors run on the audio worker thread: a NaN or infinite
/// configuration value must never reach a coefficient, gain or envelope, where
/// it would poison the state permanently (ADR-026).
#[inline]
pub fn finite_or(value: f32, fallback: f32) -> f32 {
    if value.is_finite() {
        value
    } else {
        fallback
    }
}

/// Replaces a legitimate value outside `[lo, hi]` with the clamp bound, and a
/// non-finite value with `fallback` (itself clamped into the range).
#[inline]
pub fn clamp_finite(value: f32, lo: f32, hi: f32, fallback: f32) -> f32 {
    finite_or(value, fallback).clamp(lo, hi)
}

/// One audio sample, made safe: non-finite values become silence.
#[inline]
pub fn sanitize(sample: f32) -> f32 {
    if sample.is_finite() {
        sample
    } else {
        0.0
    }
}
