//! SafiMic core: pure DSP and configuration types.
//!
//! This crate performs no I/O, allocates nothing inside the audio processing path, and has no
//! platform dependencies, so it compiles and tests everywhere (including CI).

pub mod chain;
pub mod config;
pub mod denoise;
pub mod dsp;
pub mod frame;
pub mod stage;
pub mod stages;

#[cfg(test)]
pub(crate) mod testutil;

pub use chain::{DspChain, STAGE_ORDER};
pub use config::{
    AgcConfig, ChainConfig, CompressorConfig, ConfigError, DeesserConfig, DenoiseConfig,
    DenoiseEngine, DereverbConfig, EqConfig, EqPreset, GateConfig, HighpassConfig, LimiterConfig,
    Preset,
};
pub use denoise::{Denoiser, RnnNoise};
pub use frame::AudioFrame;
pub use stage::Stage;
pub use stages::{Agc, Compressor, Deesser, Denoise, Dereverb, Eq, Gain, Gate, Highpass, Limiter};

/// Internal sample rate, in hertz. All DSP runs at this rate.
pub const SAMPLE_RATE: u32 = 48_000;

/// Processing block size in samples (10 ms at 48 kHz).
pub const BLOCK_SIZE: usize = 480;
