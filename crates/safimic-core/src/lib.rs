//! SafiMic core: pure DSP and configuration types.
//!
//! This crate performs no I/O, allocates nothing inside the audio processing path, and has no
//! platform dependencies, so it compiles and tests everywhere (including CI).

pub mod frame;

pub use frame::AudioFrame;

/// Internal sample rate, in hertz. All DSP runs at this rate.
pub const SAMPLE_RATE: u32 = 48_000;

/// Processing block size in samples (10 ms at 48 kHz).
pub const BLOCK_SIZE: usize = 480;
