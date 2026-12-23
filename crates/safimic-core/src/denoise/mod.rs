//! Pluggable denoising engines.

mod rnnoise;

pub use rnnoise::RnnNoise;

/// A frame-based noise suppression engine.
///
/// Engines process fixed-size frames at 48 kHz. The [`crate::stages::Denoise`] stage takes care
/// of buffering arbitrary block sizes into whole frames. Not `Send` for the same reason as
/// [`crate::Stage`]: the engine lives in the audio worker thread.
pub trait Denoiser {
    /// Stable engine name.
    fn name(&self) -> &'static str;

    /// Required frame length in samples.
    fn frame_size(&self) -> usize;

    /// Processes exactly [`frame_size`](Self::frame_size) samples in place.
    fn process_frame(&mut self, frame: &mut [f32]);

    /// Clears internal state.
    fn reset(&mut self);

    /// Algorithmic latency in samples.
    fn latency_samples(&self) -> usize {
        self.frame_size()
    }
}
