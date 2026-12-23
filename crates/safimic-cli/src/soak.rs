//! Long-run stability harness.
//!
//! Feeds a continuous synthetic speech + noise stream through the DSP chain for a
//! requested wall-clock duration and tracks the things that break during long runs:
//! memory growth (RSS), deadline misses ("xruns"), sample drift and non-finite output.
//! It needs no audio device, so it runs on CI and on this server; the real device
//! path is exercised by the real-time engine and its own xrun counters.

use std::time::{Duration, Instant};

use anyhow::{bail, Result};
use safimic_core::{synth, AudioFrame, ChainConfig, DspChain, BLOCK_SIZE, SAMPLE_RATE};
use serde::Serialize;

use crate::make_denoiser;

/// What to soak and for how long.
#[derive(Clone, Debug)]
pub struct SoakOptions {
    /// Wall-clock duration.
    pub duration: Duration,
    /// Chain configuration (the full Noisy Room preset by default).
    pub config: ChainConfig,
    /// Pace the processing to real time and count deadline misses as xruns.
    pub realtime: bool,
    /// Fail when RSS grows by more than this (ignored where RSS is unavailable).
    pub max_rss_growth_mb: f64,
    /// Length of the synthetic source buffer, in seconds.
    pub loop_seconds: f32,
}

impl Default for SoakOptions {
    fn default() -> Self {
        Self {
            duration: Duration::from_secs(3600),
            config: ChainConfig::from_preset(safimic_core::Preset::NoisyRoom),
            realtime: false,
            max_rss_growth_mb: 5.0,
            loop_seconds: 10.0,
        }
    }
}

/// Outcome of a soak run.
#[derive(Clone, Debug, Serialize)]
pub struct SoakReport {
    pub duration_s: f64,
    /// Seconds of audio processed (can exceed `duration_s` when not paced).
    pub audio_s: f64,
    pub blocks: u64,
    /// Output samples minus input samples; the chain must preserve the length.
    pub drift_samples: i64,
    /// Blocks that missed their real-time deadline (always 0 when not paced).
    pub xruns: u64,
    /// Output samples that were NaN or infinite.
    pub non_finite: u64,
    pub peak: f32,
    /// Real-time factor: audio seconds per wall-clock second.
    pub realtime_factor: f64,
    pub rss_start_mb: Option<f64>,
    pub rss_end_mb: Option<f64>,
    pub rss_max_mb: Option<f64>,
    pub rss_growth_mb: Option<f64>,
    pub realtime: bool,
}

impl SoakReport {
    /// Human-readable multi-line summary.
    pub fn summary(&self) -> String {
        let rss = match (self.rss_start_mb, self.rss_end_mb, self.rss_max_mb) {
            (Some(start), Some(end), Some(max)) => format!(
                "rss:      {start:.1} -> {end:.1} MB (max {max:.1}, growth {:+.1} MB)",
                end - start
            ),
            _ => "rss:      unavailable on this platform".to_string(),
        };
        format!(
            "soak:     {:.0} s wall, {:.1} s audio ({:.2}x realtime), {} blocks\n\
             xruns:    {}\ndrift:    {} samples\nnon-finite: {}\npeak:     {:.1} dBFS\n{}",
            self.duration_s,
            self.audio_s,
            self.realtime_factor,
            self.blocks,
            self.xruns,
            self.drift_samples,
            self.non_finite,
            20.0 * self.peak.max(1e-9).log10(),
            rss
        )
    }

    /// Errors when a stability criterion failed.
    pub fn check(&self, max_rss_growth_mb: f64) -> Result<()> {
        if self.xruns > 0 {
            bail!("{} real-time deadline misses", self.xruns);
        }
        if self.drift_samples != 0 {
            bail!("{} samples of drift", self.drift_samples);
        }
        if self.non_finite > 0 {
            bail!("{} non-finite output samples", self.non_finite);
        }
        if let Some(growth) = self.rss_growth_mb {
            if growth > max_rss_growth_mb {
                bail!("RSS grew by {growth:.1} MB (limit {max_rss_growth_mb} MB)");
            }
        }
        Ok(())
    }
}

/// Resident set size of this process in megabytes, when the platform exposes it.
pub fn rss_mb() -> Option<f64> {
    #[cfg(target_os = "linux")]
    {
        let statm = std::fs::read_to_string("/proc/self/statm").ok()?;
        let pages: f64 = statm.split_whitespace().nth(1)?.parse().ok()?;
        Some(pages * 4096.0 / (1024.0 * 1024.0))
    }
    #[cfg(not(target_os = "linux"))]
    {
        None
    }
}

/// Runs the soak described by `options`.
pub fn run_soak(options: &SoakOptions) -> Result<SoakReport> {
    if options.duration.is_zero() {
        bail!("soak duration must be positive");
    }
    let mut chain = DspChain::from_config_with_denoiser(&options.config, make_denoiser);

    let loop_len = ((options.loop_seconds * SAMPLE_RATE as f32) as usize).max(BLOCK_SIZE);
    let mut source = synth::speech_like(options.loop_seconds);
    source.resize(loop_len, 0.0);
    let mut noise_state = 12345u32;
    for sample in &mut source {
        *sample += 0.02 * synth::lcg_noise(&mut noise_state);
    }

    let block_duration = Duration::from_secs_f64(BLOCK_SIZE as f64 / SAMPLE_RATE as f64);
    let started = Instant::now();
    let rss_start = rss_mb();
    let mut rss_max = rss_start.unwrap_or(0.0);
    let mut rss_end = rss_start;
    let mut last_rss_sample = Instant::now();
    let mut blocks = 0u64;
    let mut xruns = 0u64;
    let mut non_finite = 0u64;
    let mut peak = 0.0f32;
    let mut position = 0usize;
    let mut input_samples = 0u64;
    let mut output_samples = 0u64;

    while started.elapsed() < options.duration {
        let block_started = Instant::now();
        let mut block = Vec::with_capacity(BLOCK_SIZE);
        for _ in 0..BLOCK_SIZE {
            block.push(source[position]);
            position = (position + 1) % loop_len;
        }
        let mut frame = AudioFrame::from_samples(block);
        chain.process(&mut frame);
        for sample in frame.samples() {
            if sample.is_finite() {
                peak = peak.max(sample.abs());
            } else {
                non_finite += 1;
            }
        }
        input_samples += BLOCK_SIZE as u64;
        output_samples += frame.len() as u64;
        blocks += 1;

        if options.realtime {
            let elapsed = block_started.elapsed();
            if elapsed > block_duration {
                xruns += 1;
            } else {
                std::thread::sleep(block_duration - elapsed);
            }
        }
        if last_rss_sample.elapsed() >= Duration::from_secs(1) {
            rss_end = rss_mb();
            if let Some(rss) = rss_end {
                rss_max = rss_max.max(rss);
            }
            last_rss_sample = Instant::now();
        }
    }
    let elapsed = started.elapsed().as_secs_f64();
    let audio_s = blocks as f64 * BLOCK_SIZE as f64 / SAMPLE_RATE as f64;

    Ok(SoakReport {
        duration_s: elapsed,
        audio_s,
        blocks,
        drift_samples: output_samples as i64 - input_samples as i64,
        xruns,
        non_finite,
        peak,
        realtime_factor: audio_s / elapsed,
        rss_start_mb: rss_start,
        rss_end_mb: rss_end,
        rss_max_mb: rss_start.map(|_| rss_max),
        rss_growth_mb: match (rss_start, rss_end) {
            (Some(a), Some(b)) => Some(b - a),
            _ => None,
        },
        realtime: options.realtime,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use safimic_core::{DenoiseEngine, Preset};

    fn fast_config() -> ChainConfig {
        let mut config = ChainConfig::from_preset(Preset::NoisyRoom);
        config.denoise.engine = DenoiseEngine::RnnNoise;
        config
    }

    /// The speed and xrun criteria depend on the machine: on a 2-core box
    /// running the rest of the test suite in parallel, the DSP can miss a
    /// deadline through no fault of its own. Correctness criteria (drift,
    /// non-finite, RSS) are asserted on every attempt; the timing criterion
    /// is retried up to three times and must hold at least once.
    const TIMING_RETRIES: usize = 3;

    #[test]
    fn short_soak_is_stable() {
        let options = SoakOptions {
            duration: Duration::from_secs(2),
            config: fast_config(),
            realtime: false,
            max_rss_growth_mb: 64.0,
            loop_seconds: 1.0,
        };
        let mut last = 0.0;
        for _ in 0..TIMING_RETRIES {
            let report = run_soak(&options).expect("soak");
            println!("{}", report.summary());
            assert!(report.blocks > 0);
            assert_eq!(report.drift_samples, 0);
            assert_eq!(report.non_finite, 0);
            assert!(report.peak.is_finite());
            report.check(64.0).expect("stability criteria");
            last = report.realtime_factor;
            if last > 1.0 {
                return;
            }
        }
        panic!("soak stayed slower than realtime ({last:.2}x) on a busy machine");
    }

    #[test]
    fn paced_soak_counts_no_xruns_on_a_light_chain() {
        let mut config = ChainConfig::from_preset(Preset::Meeting);
        config.denoise.engine = DenoiseEngine::RnnNoise;
        let options = SoakOptions {
            duration: Duration::from_millis(500),
            config,
            realtime: true,
            max_rss_growth_mb: 64.0,
            loop_seconds: 1.0,
        };
        let mut best = u64::MAX;
        for _ in 0..TIMING_RETRIES {
            let report = run_soak(&options).expect("soak");
            assert!(report.realtime);
            assert!(report.realtime_factor < 1.5);
            best = best.min(report.xruns);
            if best == 0 {
                return;
            }
        }
        panic!("paced soak recorded {best} xruns in every attempt (machine too loaded?)");
    }

    #[test]
    fn zero_duration_is_rejected() {
        let options = SoakOptions {
            duration: Duration::ZERO,
            ..SoakOptions::default()
        };
        assert!(run_soak(&options).is_err());
    }
}
