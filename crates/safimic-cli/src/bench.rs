//! Pinned-dataset quality benchmark.
//!
//! Mixes clean speech with fixed degradations at a fixed SNR, runs every processing
//! variant and records SI-SDR plus the rendered WAVs, which `scripts/bench_quality.py`
//! turns into PESQ/STOI/DNSMOS numbers and `scripts/bench_report.py` into a report.
//! The dataset itself is never committed: `scripts/fetch_bench_data.py` downloads it
//! and verifies every file against `bench/manifest.json`.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{bail, Context, Result};
use claxon::FlacReader;
use safimic_core::synth;
use safimic_core::{ChainConfig, DenoiseEngine, DspChain, Preset, SAMPLE_RATE};
use serde::{Deserialize, Serialize};

use crate::latency::{measure, run_chain};
use crate::{make_denoiser, read_wav, resample, write_wav};

/// The benchmark dataset manifest (`bench/manifest.json`).
#[derive(Clone, Debug, Deserialize)]
pub struct Manifest {
    pub version: u32,
    pub speech: SpeechSet,
    pub noise: NoiseSet,
    pub degradations: Vec<Degradation>,
    pub mix: MixConfig,
}

/// Clean speech files, all extracted from one pinned archive.
#[derive(Clone, Debug, Deserialize)]
pub struct SpeechSet {
    pub name: String,
    pub url: String,
    pub archive_sha256: String,
    pub license: String,
    pub files: Vec<PinnedFile>,
}

/// One file pinned by SHA-256.
#[derive(Clone, Debug, Deserialize)]
pub struct PinnedFile {
    pub path: String,
    pub sha256: String,
}

/// Noise files fetched individually from a pinned repository revision.
#[derive(Clone, Debug, Deserialize)]
pub struct NoiseSet {
    pub name: String,
    pub base_url: String,
    pub license: String,
    pub files: Vec<PinnedFile>,
}

/// One way of degrading the clean speech.
#[derive(Clone, Debug, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum Degradation {
    /// Additive noise from one or more noise files mixed together.
    Additive { name: String, sources: Vec<String> },
    /// Additive babble made of overlapping speech utterances.
    Babble { name: String, voices: usize },
    /// Convolution with a synthetic room impulse response.
    Reverb { name: String, t60: f32 },
}

impl Degradation {
    /// Short stable name used in case ids and reports.
    pub fn name(&self) -> &str {
        match self {
            Self::Additive { name, .. } | Self::Babble { name, .. } | Self::Reverb { name, .. } => {
                name
            }
        }
    }
}

/// Mixing parameters shared by every case.
#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
pub struct MixConfig {
    pub snr_db: f32,
    pub seed: u64,
}

/// One processing configuration under test.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Variant {
    /// Degraded input, no processing.
    Raw,
    /// Denoise with RNNoise only.
    RnnNoise,
    /// Denoise with DeepFilterNet3 only.
    DeepFilterNet,
    /// The full Noisy Room chain (DeepFilterNet3 plus every DSP stage).
    FullChain,
}

impl Variant {
    /// Every variant, in report order.
    pub const ALL: [Variant; 4] = [
        Variant::Raw,
        Variant::RnnNoise,
        Variant::DeepFilterNet,
        Variant::FullChain,
    ];

    /// Short stable key used in JSON and file names.
    pub fn key(self) -> &'static str {
        match self {
            Self::Raw => "raw",
            Self::RnnNoise => "rnnoise",
            Self::DeepFilterNet => "dfn3",
            Self::FullChain => "full",
        }
    }
}

/// What to benchmark.
#[derive(Clone, Debug)]
pub struct BenchOptions {
    pub manifest: PathBuf,
    pub data_dir: PathBuf,
    pub out_dir: PathBuf,
    /// Only the first N speech files (a smoke run).
    pub limit: Option<usize>,
    pub variants: Vec<Variant>,
    /// Render one WAV per case and variant for the external metric scripts.
    pub write_wavs: bool,
}

impl Default for BenchOptions {
    fn default() -> Self {
        Self {
            manifest: PathBuf::from("bench/manifest.json"),
            data_dir: PathBuf::from("bench/data"),
            out_dir: PathBuf::from("bench/out"),
            limit: None,
            variants: Variant::ALL.to_vec(),
            write_wavs: true,
        }
    }
}

/// Machine and version information attached to every result file.
#[derive(Clone, Debug, Serialize)]
pub struct HostInfo {
    pub os: String,
    pub arch: String,
    pub cpus: usize,
    pub cpu_model: String,
}

/// Identity of one pinned dataset.
#[derive(Clone, Debug, Serialize)]
pub struct DatasetId {
    pub name: String,
    pub pinned: String,
}

/// Per-variant result of one case.
#[derive(Clone, Debug, Serialize)]
pub struct VariantResult {
    pub si_sdr_db: f32,
    pub latency_samples: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub wav: Option<String>,
}

/// One speech file degraded one way.
#[derive(Clone, Debug, Serialize)]
pub struct CaseResult {
    pub id: String,
    pub speech: String,
    pub degradation: String,
    pub duration_s: f32,
    pub variants: BTreeMap<String, VariantResult>,
}

/// Aggregate SI-SDR over all cases for one variant.
#[derive(Clone, Debug, Serialize)]
pub struct Summary {
    pub mean_si_sdr_db: f32,
    pub cases: usize,
    /// Latency measured by cross-correlation of a noise probe (milliseconds).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub measured_latency_ms: Option<f32>,
}

/// The full benchmark result, serialized as `results.json`.
#[derive(Clone, Debug, Serialize)]
pub struct BenchResults {
    pub safimic_version: String,
    pub speech_dataset: DatasetId,
    pub noise_dataset: DatasetId,
    pub mix: MixConfig,
    pub host: HostInfo,
    pub cases: Vec<CaseResult>,
    pub summary: BTreeMap<String, Summary>,
}

/// Loads and validates the manifest.
pub fn load_manifest(path: &Path) -> Result<Manifest> {
    let text =
        fs::read_to_string(path).with_context(|| format!("cannot read {}", path.display()))?;
    let manifest: Manifest = serde_json::from_str(&text)
        .with_context(|| format!("invalid manifest {}", path.display()))?;
    if manifest.version != 1 {
        bail!("unsupported manifest version {}", manifest.version);
    }
    for degradation in &manifest.degradations {
        if let Degradation::Additive { sources, .. } = degradation {
            for source in sources {
                if !manifest.noise.files.iter().any(|f| &f.path == source) {
                    bail!(
                        "degradation {} references unknown noise file {source}",
                        degradation.name()
                    );
                }
            }
        }
    }
    Ok(manifest)
}

/// Reads a WAV or FLAC file as mono `f32` at its native rate.
pub fn read_audio(path: &Path) -> Result<(Vec<f32>, u32)> {
    let is_flac = path
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("flac"));
    if !is_flac {
        let data = read_wav(path)?;
        return Ok((data.samples, data.sample_rate));
    }
    let mut reader =
        FlacReader::open(path).with_context(|| format!("cannot open {}", path.display()))?;
    let info = reader.streaminfo();
    let channels = info.channels.max(1) as usize;
    let scale = 1.0 / (1i64 << (info.bits_per_sample - 1)) as f32;
    let mut interleaved = Vec::new();
    for sample in reader.samples() {
        interleaved.push(sample.context("invalid flac sample")? as f32 * scale);
    }
    let mono = if channels == 1 {
        interleaved
    } else {
        interleaved
            .chunks_exact(channels)
            .map(|c| c.iter().sum::<f32>() / channels as f32)
            .collect()
    };
    Ok((mono, info.sample_rate))
}

/// A chain with only the denoiser enabled.
pub fn denoise_only(engine: DenoiseEngine) -> ChainConfig {
    let mut c = ChainConfig::from_preset(Preset::Custom);
    c.highpass.enabled = false;
    c.denoise.enabled = true;
    c.denoise.engine = engine;
    c.dereverb.enabled = false;
    c.gate.enabled = false;
    c.eq.enabled = false;
    c.deesser.enabled = false;
    c.compressor.enabled = false;
    c.agc.enabled = false;
    c.limiter.enabled = false;
    c
}

fn variant_config(variant: Variant) -> Option<ChainConfig> {
    match variant {
        Variant::Raw => None,
        Variant::RnnNoise => Some(denoise_only(DenoiseEngine::RnnNoise)),
        Variant::DeepFilterNet => Some(denoise_only(DenoiseEngine::DeepFilterNet)),
        Variant::FullChain => Some(ChainConfig::from_preset(Preset::NoisyRoom)),
    }
}

/// SplitMix64: tiny, seedable, identical on every platform.
fn splitmix64(state: &mut u64) -> u64 {
    *state = state.wrapping_add(0x9E37_79B9_7F4A_7C15);
    let mut z = *state;
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}

fn mix_at_snr(speech: &[f32], noise: &[f32], snr_db: f32) -> Vec<f32> {
    let speech_rms = synth::rms(speech).max(1e-9);
    let noise_rms = synth::rms(noise).max(1e-9);
    let gain = speech_rms / (noise_rms * 10f32.powf(snr_db / 20.0));
    speech
        .iter()
        .zip(noise)
        .map(|(s, n)| s + gain * n)
        .collect()
}

fn circular_add(bed: &mut [f32], source: &[f32], offset: usize) {
    if source.is_empty() {
        return;
    }
    for (j, s) in bed.iter_mut().enumerate() {
        *s += source[(offset + j) % source.len()];
    }
}

fn degrade(
    speech: &[f32],
    pool: &[&[f32]],
    degradation: &Degradation,
    noise: &BTreeMap<String, Vec<f32>>,
    snr_db: f32,
    seed: u64,
) -> Result<Vec<f32>> {
    let mut state = seed;
    match degradation {
        Degradation::Additive { sources, .. } => {
            let mut bed = vec![0.0f32; speech.len()];
            for source in sources {
                let samples = noise
                    .get(source)
                    .with_context(|| format!("noise file {source} was not loaded"))?;
                let offset = splitmix64(&mut state) as usize % samples.len();
                circular_add(&mut bed, samples, offset);
            }
            Ok(mix_at_snr(speech, &bed, snr_db))
        }
        Degradation::Babble { voices, .. } => {
            let mut bed = vec![0.0f32; speech.len()];
            if !pool.is_empty() {
                for _ in 0..*voices {
                    let source = pool[splitmix64(&mut state) as usize % pool.len()];
                    let offset = splitmix64(&mut state) as usize % source.len();
                    circular_add(&mut bed, source, offset);
                }
            }
            Ok(mix_at_snr(speech, &bed, snr_db))
        }
        Degradation::Reverb { t60, .. } => {
            let rir = synth::synthetic_rir(*t60);
            let wet = synth::convolve(speech, &rir);
            let target = synth::rms(speech);
            Ok(synth::normalize_rms(&wet[..speech.len()], target))
        }
    }
}

fn stem(path: &str) -> String {
    Path::new(path)
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.to_string())
}

fn host_info() -> HostInfo {
    let cpu_model = fs::read_to_string("/proc/cpuinfo")
        .ok()
        .and_then(|text| {
            text.lines()
                .find(|l| l.starts_with("model name"))
                .and_then(|l| l.split_once(':'))
                .map(|(_, v)| v.trim().to_string())
        })
        .unwrap_or_else(|| "unknown".to_string());
    HostInfo {
        os: std::env::consts::OS.to_string(),
        arch: std::env::consts::ARCH.to_string(),
        cpus: std::thread::available_parallelism()
            .map(|n| n.get())
            .unwrap_or(1),
        cpu_model,
    }
}

/// Runs the whole benchmark described by `options`.
pub fn run_bench(options: &BenchOptions) -> Result<BenchResults> {
    let manifest = load_manifest(&options.manifest)?;

    let mut speech: Vec<(String, Vec<f32>)> = Vec::new();
    for file in manifest
        .speech
        .files
        .iter()
        .take(options.limit.unwrap_or(usize::MAX))
    {
        let path = options.data_dir.join("speech").join(&file.path);
        let (samples, rate) =
            read_audio(&path).with_context(|| format!("cannot read speech {}", file.path))?;
        let at_48k = resample(&samples, rate, SAMPLE_RATE)?;
        speech.push((file.path.clone(), at_48k));
    }
    if speech.is_empty() {
        bail!("no speech files selected");
    }

    let mut noise = BTreeMap::new();
    for file in &manifest.noise.files {
        let path = options.data_dir.join("noise").join(&file.path);
        let (samples, rate) =
            read_audio(&path).with_context(|| format!("cannot read noise {}", file.path))?;
        noise.insert(file.path.clone(), resample(&samples, rate, SAMPLE_RATE)?);
    }

    let mut chains: BTreeMap<Variant, DspChain> = BTreeMap::new();
    let mut measured_latency: BTreeMap<Variant, f32> = BTreeMap::new();
    for variant in &options.variants {
        if let Some(config) = variant_config(*variant) {
            let mut chain = DspChain::from_config_with_denoiser(&config, make_denoiser);
            let delay = measure(&mut chain, 0) as f32 * 1000.0 / SAMPLE_RATE as f32;
            measured_latency.insert(*variant, delay);
            chains.insert(*variant, chain);
        }
    }

    let mut cases = Vec::new();
    for (i, (path, clean)) in speech.iter().enumerate() {
        let pool: Vec<&[f32]> = speech
            .iter()
            .enumerate()
            .filter(|(j, _)| *j != i)
            .map(|(_, (_, s))| s.as_slice())
            .collect();
        for (d, degradation) in manifest.degradations.iter().enumerate() {
            let seed =
                manifest.mix.seed ^ (i as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ d as u64;
            let degraded = degrade(clean, &pool, degradation, &noise, manifest.mix.snr_db, seed)?;
            let case_id = format!("{}__{}", stem(path), degradation.name());
            let case_dir = options.out_dir.join(&case_id);
            if options.write_wavs {
                fs::create_dir_all(&case_dir)
                    .with_context(|| format!("cannot create {}", case_dir.display()))?;
                write_wav(&case_dir.join("clean.wav"), clean, SAMPLE_RATE)?;
            }
            let mut variants = BTreeMap::new();
            for variant in &options.variants {
                let (output, latency) = match chains.get_mut(variant) {
                    Some(chain) => {
                        chain.reset();
                        (run_chain(chain, &degraded), chain.latency_samples())
                    }
                    None => (degraded.clone(), 0),
                };
                let aligned = &output[latency.min(output.len())..];
                let n = aligned.len().min(clean.len());
                let si_sdr_db = synth::si_sdr(&aligned[..n], &clean[..n]);
                let wav = if options.write_wavs {
                    let name = format!("{}.wav", variant.key());
                    write_wav(&case_dir.join(&name), &aligned[..n], SAMPLE_RATE)?;
                    Some(format!("{case_id}/{name}"))
                } else {
                    None
                };
                variants.insert(
                    variant.key().to_string(),
                    VariantResult {
                        si_sdr_db,
                        latency_samples: latency,
                        wav,
                    },
                );
            }
            cases.push(CaseResult {
                id: case_id,
                speech: path.clone(),
                degradation: degradation.name().to_string(),
                duration_s: clean.len() as f32 / SAMPLE_RATE as f32,
                variants,
            });
        }
    }

    let mut summary = BTreeMap::new();
    for variant in &options.variants {
        let scores: Vec<f32> = cases
            .iter()
            .filter_map(|c| c.variants.get(variant.key()).map(|v| v.si_sdr_db))
            .collect();
        if !scores.is_empty() {
            summary.insert(
                variant.key().to_string(),
                Summary {
                    mean_si_sdr_db: scores.iter().sum::<f32>() / scores.len() as f32,
                    cases: scores.len(),
                    measured_latency_ms: measured_latency.get(variant).copied(),
                },
            );
        }
    }

    Ok(BenchResults {
        safimic_version: env!("CARGO_PKG_VERSION").to_string(),
        speech_dataset: DatasetId {
            name: manifest.speech.name.clone(),
            pinned: manifest.speech.archive_sha256.clone(),
        },
        noise_dataset: DatasetId {
            name: manifest.noise.name.clone(),
            pinned: manifest.noise.base_url.clone(),
        },
        mix: manifest.mix,
        host: host_info(),
        cases,
        summary,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn repo_manifest() -> Manifest {
        load_manifest(Path::new(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../bench/manifest.json"
        )))
        .expect("the committed manifest must be valid")
    }

    #[test]
    fn committed_manifest_is_valid_and_pinned() {
        let m = repo_manifest();
        assert_eq!(m.version, 1);
        assert!(!m.speech.files.is_empty());
        assert!(!m.noise.files.is_empty());
        assert_eq!(m.speech.archive_sha256.len(), 64);
        for file in m.speech.files.iter().chain(&m.noise.files) {
            assert_eq!(file.sha256.len(), 64, "{} is not pinned", file.path);
        }
        let names: Vec<&str> = m.degradations.iter().map(|d| d.name()).collect();
        for expected in ["keyboard", "fan", "street", "babble", "reverb"] {
            assert!(names.contains(&expected), "missing degradation {expected}");
        }
    }

    #[test]
    fn mix_hits_the_target_snr() {
        let speech = vec![0.1f32; 48_000];
        let noise = vec![0.05f32; 48_000];
        let mixed = mix_at_snr(&speech, &noise, 6.0);
        let noise_part: Vec<f32> = mixed.iter().zip(&speech).map(|(m, s)| m - s).collect();
        let snr = 20.0 * (synth::rms(&speech) / synth::rms(&noise_part)).log10();
        assert!((snr - 6.0).abs() < 0.01, "SNR {snr}");
    }

    #[test]
    fn degradations_are_deterministic() {
        let clean = synth::speech_like(1.0);
        let noise = synth::speech_like(0.5);
        let noise_map = BTreeMap::from([("audio/n.wav".to_string(), noise.clone())]);
        let pool = vec![noise.as_slice()];
        let degradation = Degradation::Additive {
            name: "fan".to_string(),
            sources: vec!["audio/n.wav".to_string()],
        };
        let a = degrade(&clean, &pool, &degradation, &noise_map, 5.0, 42).unwrap();
        let b = degrade(&clean, &pool, &degradation, &noise_map, 5.0, 42).unwrap();
        let c = degrade(&clean, &pool, &degradation, &noise_map, 5.0, 43).unwrap();
        assert_eq!(a, b);
        assert_ne!(a, c);
    }

    #[test]
    fn bench_runs_end_to_end_on_a_tiny_manifest() {
        let dir = tempfile::tempdir().unwrap();
        let data = dir.path().join("data");
        let out = dir.path().join("out");
        let speech = synth::speech_like(0.5);
        write_wav(&data.join("speech/a.wav"), &speech, SAMPLE_RATE).unwrap();
        write_wav(
            &data.join("noise/n.wav"),
            &synth::speech_like(0.3),
            SAMPLE_RATE,
        )
        .unwrap();
        let manifest = serde_json::json!({
            "version": 1,
            "speech": {
                "name": "tiny", "url": "file:///dev/null", "archive_sha256": "0".repeat(64),
                "license": "test", "files": [{"path": "a.wav", "sha256": "0".repeat(64)}]
            },
            "noise": {
                "name": "tiny", "base_url": "file:///dev/null", "license": "test",
                "files": [{"path": "n.wav", "sha256": "0".repeat(64)}]
            },
            "degradations": [{"name": "fan", "kind": "additive", "sources": ["n.wav"]}],
            "mix": {"snr_db": 5.0, "seed": 7}
        });
        let manifest_path = dir.path().join("manifest.json");
        fs::write(&manifest_path, serde_json::to_string(&manifest).unwrap()).unwrap();

        let options = BenchOptions {
            manifest: manifest_path,
            data_dir: data,
            out_dir: out.clone(),
            limit: None,
            variants: vec![Variant::Raw, Variant::RnnNoise],
            write_wavs: true,
        };
        let results = run_bench(&options).unwrap();
        assert_eq!(results.cases.len(), 1);
        let case = &results.cases[0];
        assert_eq!(case.id, "a__fan");
        assert_eq!(case.variants.len(), 2);
        assert!(case.variants.values().all(|v| v.si_sdr_db.is_finite()));
        assert_eq!(case.variants["raw"].latency_samples, 0);
        assert!(case.variants["rnnoise"].latency_samples > 0);
        assert!(out.join("a__fan/raw.wav").is_file());
        assert!(out.join("a__fan/clean.wav").is_file());
        assert_eq!(results.summary.len(), 2);
    }
}
