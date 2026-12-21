//! DSP stages.

mod denoise;
mod gain;
mod highpass;

pub use denoise::Denoise;
pub use gain::Gain;
pub use highpass::Highpass;
