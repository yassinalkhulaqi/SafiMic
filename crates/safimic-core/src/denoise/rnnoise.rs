//! RNNoise engine, backed by the pure-Rust `nnnoiseless` port.

use nnnoiseless::{DenoiseState, FRAME_SIZE};

use super::Denoiser;

/// Sample scale expected by RNNoise (it was trained on 16-bit integer amplitudes).
const RNNOISE_SCALE: f32 = 32_768.0;

/// RNNoise: very cheap, robust, slightly robotic on heavy noise.
pub struct RnnNoise {
    state: Box<DenoiseState<'static>>,
    scratch: [f32; FRAME_SIZE],
}

impl RnnNoise {
    /// Creates a fresh RNNoise engine.
    pub fn new() -> Self {
        Self {
            state: DenoiseState::new(),
            scratch: [0.0; FRAME_SIZE],
        }
    }
}

impl Default for RnnNoise {
    fn default() -> Self {
        Self::new()
    }
}

impl Denoiser for RnnNoise {
    fn name(&self) -> &'static str {
        "rnnoise"
    }

    fn frame_size(&self) -> usize {
        FRAME_SIZE
    }

    fn process_frame(&mut self, frame: &mut [f32]) {
        // Never panic on the audio thread (ADR-026): the stage guarantees
        // exact frames; anything else is sanitized passthrough.
        debug_assert_eq!(frame.len(), FRAME_SIZE);
        if frame.len() != FRAME_SIZE {
            for s in frame.iter_mut() {
                *s = crate::dsp::sanitize(*s);
            }
            return;
        }
        for (dst, src) in self.scratch.iter_mut().zip(frame.iter()) {
            // Sanitize + clamp into the int16 range the model expects.
            *dst = crate::dsp::sanitize(*src).clamp(-1.0, 1.0) * RNNOISE_SCALE;
        }
        self.state.process_frame(frame, &self.scratch);
        for s in frame.iter_mut() {
            *s = crate::dsp::sanitize(*s) / RNNOISE_SCALE;
        }
    }

    fn reset(&mut self) {
        self.state = DenoiseState::new();
    }
}
