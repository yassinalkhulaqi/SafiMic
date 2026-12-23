//! Empirical latency measurement through a DSP chain.
//!
//! A deterministic white-noise probe is fed through the chain in production block
//! sizes and the delay is located by cross-correlation. This measures the delay the
//! chain actually applies, independently of what the stages report: a stage that
//! forgets to report (or over-reports) its latency is caught here.

use anyhow::Result;
use safimic_core::{synth, AudioFrame, ChainConfig, DspChain, BLOCK_SIZE, SAMPLE_RATE};

use crate::make_denoiser;

/// Longest delay searched, in samples (100 ms at 48 kHz).
pub const MAX_LAG: usize = SAMPLE_RATE as usize / 10;

/// Probe length, in seconds.
const PROBE_SECONDS: f32 = 1.0;

/// Samples of the probe used for the correlation (keeps the search cheap).
const CORR_LEN: usize = 12_000;

/// Statistics of a latency measurement.
#[derive(Clone, Debug)]
pub struct LatencyReport {
    /// Algorithmic latency summed over the enabled stages, in milliseconds.
    pub algorithmic_ms: f32,
    /// Measured delay per trial, in milliseconds.
    pub trials_ms: Vec<f32>,
    /// Median of `trials_ms`.
    pub median_ms: f32,
    /// 95th percentile of `trials_ms`.
    pub p95_ms: f32,
}

impl LatencyReport {
    /// Human-readable one-line summary.
    pub fn summary(&self) -> String {
        format!(
            "latency: median {:.2} ms, p95 {:.2} ms (algorithmic {:.2} ms, {} trials)",
            self.median_ms,
            self.p95_ms,
            self.algorithmic_ms,
            self.trials_ms.len()
        )
    }
}

/// Runs `input` through `chain` in `BLOCK_SIZE` blocks and returns the output.
pub fn run_chain(chain: &mut DspChain, input: &[f32]) -> Vec<f32> {
    let mut out = Vec::with_capacity(input.len());
    for block in input.chunks(BLOCK_SIZE) {
        let mut padded = block.to_vec();
        padded.resize(BLOCK_SIZE, 0.0);
        let mut frame = AudioFrame::from_samples(padded);
        chain.process(&mut frame);
        out.extend_from_slice(&frame.samples()[..block.len()]);
    }
    out
}

/// Delay between `reference` and `delayed`, in samples, by maximum correlation.
///
/// Only the first [`CORR_LEN`] input samples are correlated, against every lag up
/// to [`MAX_LAG`]; the probe is white noise, so its autocorrelation peaks sharply.
pub fn best_lag(reference: &[f32], delayed: &[f32]) -> usize {
    let n = CORR_LEN.min(reference.len()).min(delayed.len());
    let mut best = (0usize, f32::NEG_INFINITY);
    for lag in 0..=MAX_LAG {
        if lag + n > delayed.len() {
            break;
        }
        let mut dot = 0.0f32;
        for i in 0..n {
            dot += reference[i] * delayed[lag + i];
        }
        if dot > best.1 {
            best = (lag, dot);
        }
    }
    best.0
}

/// Measures the delay of `chain` with a white-noise probe, one trial per seed.
pub fn measure(chain: &mut DspChain, seed: u64) -> usize {
    // Speech-like probe: denoisers are tuned to keep speech and may suppress a
    // pure white-noise probe almost entirely, which would make the correlation
    // meaningless. A little seeded noise makes every trial a different realization.
    let mut probe = synth::speech_like(PROBE_SECONDS);
    let mut state = seed as u32 ^ 0x5EED_1234;
    for sample in &mut probe {
        *sample += 0.01 * synth::lcg_noise(&mut state);
    }
    chain.reset();
    let output = run_chain(chain, &probe);
    best_lag(&probe, &output)
}

fn percentile(sorted: &[f32], fraction: f32) -> f32 {
    if sorted.is_empty() {
        return 0.0;
    }
    let index = ((sorted.len() as f32 * fraction).ceil() as usize)
        .saturating_sub(1)
        .min(sorted.len() - 1);
    sorted[index]
}

/// Measures `chain` over several trials and summarizes the result.
pub fn measure_report(chain: &mut DspChain, trials: usize) -> LatencyReport {
    let algorithmic_ms = chain.latency_samples() as f32 * 1000.0 / SAMPLE_RATE as f32;
    let mut trials_ms: Vec<f32> = (0..trials.max(1))
        .map(|t| measure(chain, t as u64) as f32 * 1000.0 / SAMPLE_RATE as f32)
        .collect();
    trials_ms.sort_by(f32::total_cmp);
    LatencyReport {
        algorithmic_ms,
        median_ms: percentile(&trials_ms, 0.5),
        p95_ms: percentile(&trials_ms, 0.95),
        trials_ms,
    }
}

/// Builds the chain for `config` and measures it.
pub fn measure_config(config: &ChainConfig, trials: usize) -> Result<LatencyReport> {
    let mut chain = DspChain::from_config_with_denoiser(config, make_denoiser);
    Ok(measure_report(&mut chain, trials))
}

#[cfg(test)]
mod tests {
    use super::*;
    use safimic_core::Preset;

    #[test]
    fn best_lag_finds_an_exact_shift() {
        let mut state = 7u32;
        let reference: Vec<f32> = (0..20_000).map(|_| synth::lcg_noise(&mut state)).collect();
        let mut delayed = vec![0.0; 480];
        delayed.extend(reference.iter().take(19_000).copied());
        assert_eq!(best_lag(&reference, &delayed), 480);
    }

    #[test]
    fn full_chain_latency_fits_the_budget() {
        let config = ChainConfig::from_preset(Preset::NoisyRoom);
        let report = measure_config(&config, 3).expect("latency measurement");
        println!("{}", report.summary());
        // The measured delay must agree with the reported one within one block and
        // must fit the 40 ms local-mic budget.
        assert!(
            (report.median_ms - report.algorithmic_ms).abs() <= 10.0,
            "measured {} ms vs algorithmic {} ms",
            report.median_ms,
            report.algorithmic_ms
        );
        assert!(
            report.p95_ms <= 40.0,
            "p95 {} ms exceeds 40 ms",
            report.p95_ms
        );
    }
}
