//! The [`Stage`] trait implemented by every DSP block.

use crate::AudioFrame;

/// One processing block of the DSP chain.
///
/// Stages are owned by a chain and processed in a fixed order. `process` is called from the
/// real-time worker thread: implementations must not allocate, lock, log or block.
///
/// The trait is deliberately not `Send`: the chain is constructed inside the audio worker
/// thread and never crosses threads (the inference runtimes of some denoisers are `Rc`-based).
pub trait Stage {
    /// Stable short name, used in logs, presets and tests.
    fn name(&self) -> &'static str;

    /// Processes one frame in place.
    fn process(&mut self, frame: &mut AudioFrame);

    /// Clears internal state (filters, envelopes) so the next frame starts clean.
    fn reset(&mut self);

    /// Enables or bypasses the stage. A bypassed stage must be bit-exact transparent.
    fn set_enabled(&mut self, enabled: bool);

    /// Whether the stage currently processes audio.
    fn is_enabled(&self) -> bool;

    /// Algorithmic latency added by this stage, in samples.
    fn latency_samples(&self) -> usize {
        0
    }
}
