//! SafiMic command-line engine.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use anyhow::{Context, Result};
use clap::{Parser, Subcommand, ValueEnum};
use safimic_audio::engine::{AudioEngine, EngineConfig, ProcessorFactory};
use safimic_audio::fake::FakeBackend;
use safimic_audio::{list_devices, CpalBackend};
use safimic_cli::bench::{run_bench, BenchOptions, Variant};
use safimic_cli::latency::measure_config;
use safimic_cli::make_denoiser;
use safimic_cli::soak::{run_soak, SoakOptions};
use safimic_cli::{process_file, ProcessOptions};
use safimic_core::{AudioFrame, ChainConfig, DspChain, Preset, BLOCK_SIZE};

#[derive(Parser)]
#[command(
    name = "safimic-cli",
    version,
    about = "SafiMic audio engine (WAV in, clean WAV out)"
)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Process a WAV file: resample to 48 kHz, clean it, write a 32-bit float WAV.
    Process {
        /// Input WAV (any rate, any channels, PCM or float).
        input: PathBuf,
        /// Output WAV (mono, 48 kHz, 32-bit float).
        output: PathBuf,
        /// Preset configuration.
        #[arg(long, value_enum, default_value = "meeting")]
        preset: PresetArg,
        /// Load a full ChainConfig JSON instead of a preset.
        #[arg(long, conflicts_with = "preset")]
        config: Option<PathBuf>,
        /// Skip the DSP chain (dry signal after resampling).
        #[arg(long)]
        bypass: bool,
        /// Enable or disable one stage, e.g. --stage highpass=off (repeatable).
        #[arg(long, value_parser = parse_stage, value_name = "NAME=on|off")]
        stage: Vec<(String, bool)>,
    },
    /// Run the pinned-dataset quality benchmark (see bench/manifest.json).
    Bench {
        /// Dataset manifest.
        #[arg(long, default_value = "bench/manifest.json")]
        manifest: PathBuf,
        /// Verified dataset directory (run scripts/fetch_bench_data.py first).
        #[arg(long, default_value = "bench/data")]
        data_dir: PathBuf,
        /// Output directory for results.json and the rendered WAVs.
        #[arg(long, default_value = "bench/out")]
        out_dir: PathBuf,
        /// Only the first N speech files (smoke run).
        #[arg(long)]
        limit: Option<usize>,
        /// Variants to run (repeatable or comma separated); default: all.
        #[arg(long, value_enum, value_delimiter = ',')]
        variants: Vec<VariantArg>,
        /// Write results.json only, without the per-variant WAVs.
        #[arg(long)]
        no_wav: bool,
    },
    /// Measure the algorithmic latency of a preset by cross-correlation.
    Latency {
        /// Preset configuration to measure.
        #[arg(long, value_enum, default_value = "noisy-room")]
        preset: PresetArg,
        /// Number of probe trials (statistics are reported over them).
        #[arg(long, default_value_t = 9)]
        trials: usize,
        /// Exit with an error when the p95 latency exceeds this budget, in ms.
        #[arg(long, default_value_t = 40.0)]
        max_ms: f32,
    },
    /// List the input and output audio devices.
    Devices,
    /// Detect a virtual audio driver and print the setup steps.
    VirtualDevice,
    /// Run the live path: capture, clean and play back (to the virtual mic).
    Listen {
        /// Input device name (default: system default input).
        #[arg(long)]
        input: Option<String>,
        /// Output device name (default: system default output).
        #[arg(long)]
        output: Option<String>,
        /// Preset configuration.
        #[arg(long, value_enum, default_value = "meeting")]
        preset: PresetArg,
        /// Override the denoising engine (the preset uses DeepFilterNet3).
        #[arg(long, value_enum)]
        engine: Option<EngineArg>,
        /// Create the PipeWire virtual microphone and play into it (Linux).
        #[arg(long, conflicts_with = "fake")]
        virtual_mic: bool,
        /// Stop after this many seconds (default: run until Ctrl+C).
        #[arg(long)]
        seconds: Option<f64>,
        /// Use the fake device instead of hardware (tests, CI, demos).
        #[arg(long, hide = true)]
        fake: bool,
    },
    /// Run the long-run stability soak (no audio device needed).
    Soak {
        /// Wall-clock hours to run.
        #[arg(long, default_value_t = 1.0)]
        hours: f64,
        /// Preset configuration to exercise.
        #[arg(long, value_enum, default_value = "noisy-room")]
        preset: PresetArg,
        /// Pace to real time and count deadline misses as xruns.
        #[arg(long)]
        realtime: bool,
        /// Maximum allowed RSS growth, in MB.
        #[arg(long, default_value_t = 5.0)]
        max_rss_growth_mb: f64,
        /// Write the JSON report to this file.
        #[arg(long)]
        json: Option<PathBuf>,
    },
}

#[derive(Clone, Copy, PartialEq, Eq, ValueEnum)]
enum EngineArg {
    RnnNoise,
    Dfn3,
}

impl From<EngineArg> for safimic_core::DenoiseEngine {
    fn from(engine: EngineArg) -> Self {
        match engine {
            EngineArg::RnnNoise => safimic_core::DenoiseEngine::RnnNoise,
            EngineArg::Dfn3 => safimic_core::DenoiseEngine::DeepFilterNet,
        }
    }
}

#[derive(Clone, Copy, ValueEnum)]
enum VariantArg {
    Raw,
    RnnNoise,
    Dfn3,
    Full,
}

impl From<VariantArg> for Variant {
    fn from(v: VariantArg) -> Self {
        match v {
            VariantArg::Raw => Variant::Raw,
            VariantArg::RnnNoise => Variant::RnnNoise,
            VariantArg::Dfn3 => Variant::DeepFilterNet,
            VariantArg::Full => Variant::FullChain,
        }
    }
}

#[derive(Clone, Copy, ValueEnum)]
enum PresetArg {
    Meeting,
    Gaming,
    Podcast,
    NoisyRoom,
}

impl From<PresetArg> for Preset {
    fn from(p: PresetArg) -> Self {
        match p {
            PresetArg::Meeting => Preset::Meeting,
            PresetArg::Gaming => Preset::Gaming,
            PresetArg::Podcast => Preset::Podcast,
            PresetArg::NoisyRoom => Preset::NoisyRoom,
        }
    }
}

fn parse_stage(s: &str) -> Result<(String, bool), String> {
    let (name, state) = s
        .split_once('=')
        .ok_or_else(|| format!("expected NAME=on|off, got {s}"))?;
    let enabled = match state {
        "on" => true,
        "off" => false,
        other => return Err(format!("expected on or off, got {other}")),
    };
    Ok((name.to_string(), enabled))
}

/// Builds the processor factory: the DSP chain is created on the worker thread.
fn chain_factory(config: ChainConfig) -> ProcessorFactory {
    Box::new(move || {
        let mut chain = DspChain::from_config_with_denoiser(&config, make_denoiser);
        let mut frame = AudioFrame::silent(0);
        Box::new(move |block: &mut [f32]| {
            if frame.len() != block.len() {
                frame = AudioFrame::silent(block.len());
            }
            frame.samples_mut().copy_from_slice(block);
            chain.process(&mut frame);
            block.copy_from_slice(frame.samples());
        })
    })
}

/// Runs the live loop until Ctrl+C or `seconds`.
fn run_listen(
    input: Option<String>,
    output: Option<String>,
    config: ChainConfig,
    seconds: Option<f64>,
    fake: bool,
) -> Result<()> {
    let stopped = Arc::new(AtomicBool::new(false));
    let flag = stopped.clone();
    ctrlc::set_handler(move || flag.store(true, Ordering::SeqCst)).context("signal handler")?;

    let engine_config = EngineConfig::default();
    let factory = chain_factory(config);
    let engine = if fake {
        let blocks = (seconds.unwrap_or(5.0) * 48_000.0 / BLOCK_SIZE as f64).ceil() as usize;
        let (backend, _recorded) = FakeBackend::new(48_000, blocks, BLOCK_SIZE);
        let backend = backend.with_speed(1.0);
        AudioEngine::start(backend, engine_config, factory)?
    } else {
        AudioEngine::start(
            CpalBackend::with_devices(input, output),
            engine_config,
            factory,
        )?
    };
    println!(
        "running at {} Hz, block {} frames - press Ctrl+C to stop",
        engine.sample_rate(),
        engine.config().block_frames
    );

    let started = Instant::now();
    let mut last_report = started;
    while !stopped.load(Ordering::SeqCst) {
        if seconds.is_some_and(|s| started.elapsed().as_secs_f64() >= s) {
            break;
        }
        std::thread::sleep(Duration::from_millis(50));
        if last_report.elapsed() >= Duration::from_secs(1) {
            let stats = engine.stats();
            println!(
                "captured {:8}  played {:8}  capture-overflow {:4}  playback-underflow {:4}",
                stats.captured_frames,
                stats.played_frames,
                stats.capture_overflows,
                stats.playback_underruns
            );
            last_report = Instant::now();
        }
    }
    let stats = engine.stop();
    println!(
        "final: captured {} frames, played {}, {} capture overflows, {} playback underruns, {} device errors",
        stats.captured_frames,
        stats.played_frames,
        stats.capture_overflows,
        stats.playback_underruns,
        stats.device_errors
    );
    if stats.device_errors > 0 {
        anyhow::bail!("the audio device reported {} errors", stats.device_errors);
    }
    Ok(())
}

fn main() -> Result<()> {
    let cli = Cli::parse();
    match cli.command {
        Command::Process {
            input,
            output,
            preset,
            config,
            bypass,
            stage,
        } => {
            let config = match config {
                Some(path) => {
                    let json = std::fs::read_to_string(&path)
                        .with_context(|| format!("cannot read {}", path.display()))?;
                    ChainConfig::from_json(&json).context("invalid configuration")?
                }
                None => ChainConfig::from_preset(preset.into()),
            };
            if !bypass {
                config.validate().context("invalid configuration")?;
            }
            let options = ProcessOptions {
                bypass,
                config,
                stage_overrides: stage,
            };
            let stats = process_file(&input, &output, &options)?;
            println!(
                "input:  {} ({} Hz, {} samples)",
                input.display(),
                stats.input_rate,
                stats.input_samples
            );
            println!(
                "output: {} (48000 Hz, {} samples)",
                output.display(),
                stats.output_samples
            );
            println!("peak:   {:.1} dBFS", 20.0 * stats.peak.max(1e-9).log10());
        }
        Command::Bench {
            manifest,
            data_dir,
            out_dir,
            limit,
            variants,
            no_wav,
        } => {
            let variants = if variants.is_empty() {
                Variant::ALL.to_vec()
            } else {
                variants.into_iter().map(Variant::from).collect()
            };
            let options = BenchOptions {
                manifest,
                data_dir,
                out_dir: out_dir.clone(),
                limit,
                variants,
                write_wavs: !no_wav,
            };
            let results = run_bench(&options)?;
            let json = serde_json::to_string_pretty(&results).context("serialize results")?;
            std::fs::create_dir_all(&out_dir)
                .with_context(|| format!("cannot create {}", out_dir.display()))?;
            std::fs::write(out_dir.join("results.json"), json).context("write results.json")?;
            for (variant, summary) in &results.summary {
                println!(
                    "{variant:>8}: mean SI-SDR {:6.2} dB over {} cases",
                    summary.mean_si_sdr_db, summary.cases
                );
            }
            println!("results: {}", out_dir.join("results.json").display());
        }
        Command::Latency {
            preset,
            trials,
            max_ms,
        } => {
            let report = measure_config(&ChainConfig::from_preset(preset.into()), trials)?;
            println!("{}", report.summary());
            for (i, ms) in report.trials_ms.iter().enumerate() {
                println!("  trial {i}: {ms:.3} ms");
            }
            if report.p95_ms > max_ms {
                anyhow::bail!(
                    "p95 latency {:.2} ms exceeds the {max_ms} ms budget",
                    report.p95_ms
                );
            }
        }
        Command::Devices => {
            let devices = list_devices();
            if devices.is_empty() {
                println!("no audio devices found");
            }
            for device in devices {
                println!("{device}");
            }
        }
        Command::VirtualDevice => {
            let (inputs, outputs) = list_devices().iter().fold(
                (Vec::new(), Vec::new()),
                |(mut inputs, mut outputs), line| {
                    if let Some(name) = line.strip_prefix("input:  ") {
                        inputs.push(name.to_string());
                    } else if let Some(name) = line.strip_prefix("output: ") {
                        outputs.push(name.to_string());
                    }
                    (inputs, outputs)
                },
            );
            match safimic_audio::virtual_device::find_playback(&outputs) {
                Some(device) => {
                    println!(
                        "virtual playback device: {} ({})",
                        device.name,
                        device.kind.label()
                    );
                    match safimic_audio::virtual_device::find_recording(&inputs) {
                        Some(recording) => println!(
                            "applications should record from: {} ({})",
                            recording.name,
                            recording.kind.label()
                        ),
                        None => println!(
                            "no matching recording endpoint found.\n{}",
                            device.kind.setup_hint()
                        ),
                    }
                }
                None => {
                    let kind = safimic_audio::virtual_device::DriverKind::VirtualAudioDriver;
                    println!("no virtual audio driver detected.");
                    println!("{}", kind.setup_hint());
                    println!(
                        "On Linux, SafiMic creates the virtual microphone itself (--virtual-mic)."
                    );
                }
            }
        }
        Command::Listen {
            input,
            output,
            preset,
            engine,
            virtual_mic,
            seconds,
            fake,
        } => {
            let mut config = ChainConfig::from_preset(preset.into());
            if let Some(engine) = engine {
                config.denoise.engine = engine.into();
            }
            config.validate().context("invalid configuration")?;

            #[allow(unused_mut)]
            let mut mic = None;
            #[cfg(target_os = "linux")]
            if virtual_mic {
                mic = Some(
                    safimic_audio::pipewire::VirtualMic::create(Box::new(
                        safimic_audio::pipewire::ShellRunner::default(),
                    ))
                    .context("cannot create the virtual microphone")?,
                );
            }
            #[cfg(not(target_os = "linux"))]
            if virtual_mic {
                anyhow::bail!(
                    "--virtual-mic is currently Linux-only; on Windows use a virtual audio driver"
                );
            }
            // With the virtual mic on, the engine plays into the default device:
            // VirtualMic made the SafiMic sink the default (and restores it later).
            #[cfg(target_os = "linux")]
            let output = if mic.is_some() { None } else { output };
            #[cfg(not(target_os = "linux"))]
            let output = {
                let _: Option<()> = mic;
                output
            };
            run_listen(input, output, config, seconds, fake)?;
        }
        Command::Soak {
            hours,
            preset,
            realtime,
            max_rss_growth_mb,
            json,
        } => {
            if !(hours > 0.0 && hours.is_finite()) {
                anyhow::bail!("--hours must be a positive number");
            }
            let options = SoakOptions {
                duration: std::time::Duration::from_secs_f64(hours * 3600.0),
                config: ChainConfig::from_preset(preset.into()),
                realtime,
                max_rss_growth_mb,
                ..SoakOptions::default()
            };
            let report = run_soak(&options)?;
            println!("{}", report.summary());
            if let Some(path) = json {
                let text = serde_json::to_string_pretty(&report).context("serialize soak")?;
                std::fs::write(&path, text)
                    .with_context(|| format!("cannot write {}", path.display()))?;
                println!("report: {}", path.display());
            }
            report.check(max_rss_growth_mb)?;
        }
    }
    Ok(())
}
