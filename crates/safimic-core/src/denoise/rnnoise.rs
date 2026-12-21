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
        assert_eq!(
            frame.len(),
            FRAME_SIZE,
            "RNNoise needs {FRAME_SIZE} samples"
        );
        for (dst, src) in self.scratch.iter_mut().zip(frame.iter()) {
            *dst = *src * RNNOISE_SCALE;
        }
        self.state.process_frame(frame, &self.scratch);
        for s in frame.iter_mut() {
            *s /= RNNOISE_SCALE;
        }
    }

    fn reset(&mut self) {
        self.state = DenoiseState::new();
    }
}
