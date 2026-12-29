//! DSP stages.

mod agc;
mod compressor;
mod deesser;
mod denoise;
mod dereverb;
mod eq;
mod gain;
mod gate;
mod highpass;
mod limiter;

pub use agc::Agc;
pub use compressor::Compressor;
pub use deesser::Deesser;
pub use denoise::{Denoise, DenoiserFactory};
pub use dereverb::Dereverb;
pub use eq::Eq;
pub use gain::Gain;
pub use gate::Gate;
pub use highpass::Highpass;
pub use limiter::Limiter;
