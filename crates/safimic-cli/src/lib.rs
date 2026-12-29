//! SafiMic command-line engine library: WAV I/O, resampling and the processing pipeline.

pub mod bench;
pub mod latency;
pub mod soak;

use std::path::Path;

use anyhow::{bail, Context, Result};
use hound::{SampleFormat, WavReader, WavSpec, WavWriter};
use rubato::{
    audioadapter_buffers::direct::InterleavedSlice, Async, FixedAsync, Resampler,
    SincInterpolationParameters,
};
use safimic_core::{
    AudioFrame, ChainConfig, DenoiseConfig, DenoiseEngine, Denoiser, DspChain, RnnNoise,
    BLOCK_SIZE, SAMPLE_RATE,
};
use safimic_dfn::DeepFilterNet;

/// Creates the denoiser selected by `config`, falling back to RNNoise if DeepFilterNet fails.
pub fn make_denoiser(config: &DenoiseConfig) -> Box<dyn Denoiser> {
    match config.engine {
        DenoiseEngine::DeepFilterNet => {
            match DeepFilterNet::with_attenuation(config.attenuation_db) {
                Ok(d) => Box::new(d),
                Err(e) => {
                    eprintln!("warning: {e}; falling back to RNNoise");
                    Box::new(RnnNoise::new())
                }
            }
        }
        DenoiseEngine::RnnNoise => Box::new(RnnNoise::new()),
    }
}

/// Decoded mono audio and its original rate.
pub struct WavData {
    pub samples: Vec<f32>,
    pub sample_rate: u32,
}

/// Reads a WAV file of any supported format, downmixing to mono `f32`.
pub fn read_wav(path: &Path) -> Result<WavData> {
    let mut reader =
        WavReader::open(path).with_context(|| format!("cannot open {}", path.display()))?;
    let spec = reader.spec();
    let channels = spec.channels as usize;
    if channels == 0 {
        bail!("{} has zero channels", path.display());
    }
    let interleaved: Vec<f32> = match spec.sample_format {
        SampleFormat::Float => reader
            .samples::<f32>()
            .collect::<Result<Vec<_>, _>>()
            .context("invalid float samples")?,
        SampleFormat::Int => match spec.bits_per_sample {
            8 => reader
                .samples::<i8>()
                .map(|s| s.map(|v| v as f32 / 128.0))
                .collect::<Result<Vec<_>, _>>()
                .context("invalid 8-bit samples")?,
            16 => reader
                .samples::<i16>()
                .map(|s| s.map(|v| v as f32 / 32768.0))
                .collect::<Result<Vec<_>, _>>()
                .context("invalid 16-bit samples")?,
            24 | 32 => {
                let scale = (1i64 << (spec.bits_per_sample - 1)) as f32;
                reader
                    .samples::<i32>()
                    .map(|s| s.map(|v| v as f32 / scale))
                    .collect::<Result<Vec<_>, _>>()
                    .context("invalid 24/32-bit samples")?
            }
            bits => bail!("unsupported integer bit depth: {bits}"),
        },
    };
    let mono = downmix(&interleaved, channels);
    Ok(WavData {
        samples: mono,
        sample_rate: spec.sample_rate,
    })
}

fn downmix(interleaved: &[f32], channels: usize) -> Vec<f32> {
    if channels == 1 {
        return interleaved.to_vec();
    }
    interleaved
        .chunks_exact(channels)
        .map(|c| c.iter().sum::<f32>() / channels as f32)
        .collect()
}

/// Writes mono `f32` samples as a 32-bit float WAV.
pub fn write_wav(path: &Path, samples: &[f32], sample_rate: u32) -> Result<()> {
    if let Some(dir) = path.parent() {
        if !dir.as_os_str().is_empty() {
            std::fs::create_dir_all(dir)
                .with_context(|| format!("cannot create {}", dir.display()))?;
        }
    }
    let spec = WavSpec {
        channels: 1,
        sample_rate,
        bits_per_sample: 32,
        sample_format: SampleFormat::Float,
    };
    let mut writer = WavWriter::create(path, spec)
        .with_context(|| format!("cannot create {}", path.display()))?;
    for s in samples {
        writer.write_sample(*s).context("write sample")?;
    }
    writer.finalize().context("finalize wav")?;
    Ok(())
}

/// Resamples mono audio to `to_rate` with a high-quality sinc resampler.
pub fn resample(input: &[f32], from_rate: u32, to_rate: u32) -> Result<Vec<f32>> {
    if from_rate == to_rate || input.is_empty() {
        return Ok(input.to_vec());
    }
    let ratio = to_rate as f64 / from_rate as f64;
    let params = SincInterpolationParameters::default();
    let mut resampler = Async::<f32>::new_sinc(ratio, 1.1, &params, 1024, 1, FixedAsync::Input)
        .context("cannot create resampler")?;
    let adapter = InterleavedSlice::new(input, 1, input.len()).context("input adapter")?;
    let output = resampler
        .process_all(&adapter, input.len(), None)
        .context("resampling failed")?;
    Ok(output.take_data())
}

/// Options for [`process_file`].
#[derive(Clone, Debug, Default)]
pub struct ProcessOptions {
    /// Skip the DSP chain entirely (dry signal, after resampling).
    pub bypass: bool,
    /// Chain configuration.
    pub config: ChainConfig,
    /// Per-stage overrides: `(stage name, enabled)`.
    pub stage_overrides: Vec<(String, bool)>,
}

/// Statistics from one processed file.
#[derive(Clone, Debug)]
pub struct ProcessStats {
    pub input_rate: u32,
    pub input_samples: usize,
    pub output_samples: usize,
    pub peak: f32,
}

/// Reads `input`, resamples to 48 kHz, runs the DSP chain and writes `output`.
pub fn process_file(input: &Path, output: &Path, options: &ProcessOptions) -> Result<ProcessStats> {
    let data = read_wav(input)?;
    let resampled = resample(&data.samples, data.sample_rate, SAMPLE_RATE)?;
    let mut samples = resampled;

    if !options.bypass {
        let mut chain = DspChain::from_config_with_denoiser(&options.config, make_denoiser);
        for (name, enabled) in &options.stage_overrides {
            if !chain.set_enabled(name, *enabled) {
                bail!("unknown stage: {name}");
            }
        }
        let input_len = samples.len();
        let mut out: Vec<f32> = Vec::with_capacity(input_len + BLOCK_SIZE);
        for block in samples.chunks(BLOCK_SIZE) {
            let mut padded = block.to_vec();
            padded.resize(BLOCK_SIZE, 0.0);
            let mut frame = AudioFrame::from_samples(padded);
            chain.process(&mut frame);
            out.extend_from_slice(frame.samples());
        }
        // Flush: the chain is delayed by its latency, so the final samples
        // of the input only emerge after `latency` further samples have been
        // pushed through. Feed silence until they appear, then truncate to
        // the input length (ADR-026). Without this the tail of every file
        // lost its last ~30 ms of speech.
        let flush_blocks = chain.latency_samples().div_ceil(BLOCK_SIZE) + 1;
        for _ in 0..flush_blocks {
            let mut frame = AudioFrame::silent(BLOCK_SIZE);
            chain.process(&mut frame);
            out.extend_from_slice(frame.samples());
        }
        out.truncate(input_len);
        samples = out;
    }

    let peak = samples.iter().fold(0.0f32, |m, s| m.max(s.abs()));
    write_wav(output, &samples, SAMPLE_RATE)?;
    Ok(ProcessStats {
        input_rate: data.sample_rate,
        input_samples: data.samples.len(),
        output_samples: samples.len(),
        peak,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn downmix_averages_channels() {
        assert_eq!(downmix(&[1.0, 0.0, 0.5, 0.5], 2), vec![0.5, 0.5]);
        assert_eq!(downmix(&[0.25, -0.25], 1), vec![0.25, -0.25]);
    }
}
