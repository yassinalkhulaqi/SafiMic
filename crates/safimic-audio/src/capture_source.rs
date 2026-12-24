//! An abstract capture source: something that produces microphone samples
//! from outside the audio device layer (for example the phone link).

use std::time::Duration;

/// A blocking source of mono f32 samples at 48 kHz.
///
/// Implementations are shared between the producer thread (network, test)
/// and the capture thread started by [`crate::PhoneBackend`], so they must be
/// `Send + Sync`. Reads may block; they never run on the audio callback.
pub trait CaptureSource: Send + Sync {
    /// Fills `out` with as many samples as are available, waiting at most
    /// `timeout` for the first one. Returns the number of samples written
    /// (0 on timeout).
    fn read(&self, out: &mut [f32], timeout: Duration) -> usize;

    /// Drops anything buffered (used when the engine restarts).
    fn reset(&self);

    /// A short name for the UI ("Phone (Wi-Fi)").
    fn name(&self) -> String {
        "external source".to_string()
    }
}
