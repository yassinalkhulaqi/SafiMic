//! SafiMic real-time audio engine.
//!
//! The engine is device-agnostic: a [`Backend`] owns the capture/playback
//! streams, the engine runs the (possibly `!Send`) DSP processor on a worker
//! thread, and two lock-free SPSC rings connect them:
//!
//! ```text
//! device capture -> capture ring -> worker (DSP) -> playback ring -> device playback
//! ```
//!
//! The audio callbacks never allocate, lock or block. [`fake::FakeBackend`]
//! provides a deterministic device for tests.

pub mod callbacks;
pub mod engine;
pub mod fake;
pub mod virtual_device;

#[cfg(target_os = "linux")]
pub mod pipewire;

mod cpal_backend;

pub use cpal_backend::{list_devices, CpalBackend};
pub use engine::{
    AudioEngine, Backend, BackendHandle, EngineConfig, EngineSnapshot, EngineStats, Processor,
    ProcessorFactory, StartedBackend,
};

/// Errors raised while starting or running the engine.
#[derive(Debug)]
pub enum Error {
    /// The backend could not open the device or a stream.
    Device(String),
    /// The engine was misconfigured.
    Config(String),
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Error::Device(msg) => write!(f, "audio device error: {msg}"),
            Error::Config(msg) => write!(f, "audio engine configuration error: {msg}"),
        }
    }
}

impl std::error::Error for Error {}
