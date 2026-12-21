//! SafiMic command-line engine.

use std::path::PathBuf;

use anyhow::{Context, Result};
use clap::{Parser, Subcommand, ValueEnum};
use safimic_cli::{process_file, ProcessOptions};
use safimic_core::{ChainConfig, Preset};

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
    }
    Ok(())
}
