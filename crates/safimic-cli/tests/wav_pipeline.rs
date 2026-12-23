//! End-to-end WAV pipeline tests: real files on disk, real resampling, real DSP chain.

use std::path::Path;

use hound::{SampleFormat, WavReader, WavSpec, WavWriter};
use safimic_cli::{process_file, read_wav, ProcessOptions};
use safimic_core::{ChainConfig, Preset, SAMPLE_RATE};

fn write_int_wav(path: &Path, rate: u32, channels: u16, samples: &[i16]) {
    let spec = WavSpec {
        channels,
        sample_rate: rate,
        bits_per_sample: 16,
        sample_format: SampleFormat::Int,
    };
    let mut w = WavWriter::create(path, spec).unwrap();
    for s in samples {
        w.write_sample(*s).unwrap();
    }
    w.finalize().unwrap();
}

fn read_float_wav(path: &Path) -> (u32, Vec<f32>) {
    let mut r = WavReader::open(path).unwrap();
    let spec = r.spec();
    assert_eq!(spec.sample_format, SampleFormat::Float);
    assert_eq!(spec.channels, 1);
    let samples = r.samples::<f32>().map(Result::unwrap).collect();
    (spec.sample_rate, samples)
}

#[test]
fn bypass_at_48k_is_bit_exact_after_downmix() {
    let dir = tempfile::tempdir().unwrap();
    let input = dir.path().join("in.wav");
    let output = dir.path().join("out.wav");
    let interleaved: Vec<i16> = vec![1000, -1000, 32000, 0, -32000, 16000, 0, 0];
    write_int_wav(&input, 48_000, 2, &interleaved);

    let stats = process_file(
        &input,
        &output,
        &ProcessOptions {
            bypass: true,
            ..ProcessOptions::default()
        },
    )
    .unwrap();
    assert_eq!(stats.input_rate, 48_000);
    assert_eq!(stats.output_samples, 4);

    let (rate, samples) = read_float_wav(&output);
    assert_eq!(rate, SAMPLE_RATE);
    let expected: Vec<f32> = interleaved
        .chunks_exact(2)
        .map(|c| (c[0] as f32 / 32768.0 + c[1] as f32 / 32768.0) / 2.0)
        .collect();
    assert_eq!(samples, expected);
}

#[test]
fn resamples_44k1_to_48k_with_expected_length() {
    let dir = tempfile::tempdir().unwrap();
    let input = dir.path().join("in.wav");
    let output = dir.path().join("out.wav");
    let n = 44_100;
    let samples: Vec<i16> = (0..n)
        .map(|i| (((i as f32) * 0.05).sin() * 10000.0) as i16)
        .collect();
    write_int_wav(&input, 44_100, 1, &samples);

    let stats = process_file(
        &input,
        &output,
        &ProcessOptions {
            bypass: true,
            ..ProcessOptions::default()
        },
    )
    .unwrap();
    assert!(
        (stats.output_samples as i64 - 48_000).abs() < 32,
        "got {} samples",
        stats.output_samples
    );
    let (rate, out) = read_float_wav(&output);
    assert_eq!(rate, 48_000);
    assert!(out.iter().all(|s| s.is_finite()));
    assert!(
        out.iter().any(|s| s.abs() > 0.01),
        "resampled signal is silent"
    );
}

#[test]
fn highpass_removes_dc_in_the_pipeline() {
    let dir = tempfile::tempdir().unwrap();
    let input = dir.path().join("dc.wav");
    let output = dir.path().join("dc_clean.wav");
    let samples: Vec<i16> = vec![16384; 24_000];
    write_int_wav(&input, 48_000, 1, &samples);

    process_file(
        &input,
        &output,
        &ProcessOptions {
            config: ChainConfig::from_preset(Preset::Meeting),
            ..ProcessOptions::default()
        },
    )
    .unwrap();
    let (_, out) = read_float_wav(&output);
    let tail = &out[out.len() / 2..];
    let mean: f32 = tail.iter().sum::<f32>() / tail.len() as f32;
    assert!(mean.abs() < 0.01, "DC residue {mean}");
}

#[test]
fn stage_override_can_disable_highpass() {
    let dir = tempfile::tempdir().unwrap();
    let input = dir.path().join("dc.wav");
    let output = dir.path().join("dc_raw.wav");
    let samples: Vec<i16> = vec![16384; 24_000];
    write_int_wav(&input, 48_000, 1, &samples);

    let mut config = ChainConfig::from_preset(Preset::Meeting);
    config.denoise.enabled = false;
    config.gate.enabled = false;
    config.eq.enabled = false;
    config.deesser.enabled = false;
    config.compressor.enabled = false;
    config.agc.enabled = false;
    config.limiter.enabled = false;

    process_file(
        &input,
        &output,
        &ProcessOptions {
            config: config.clone(),
            stage_overrides: vec![("highpass".to_string(), false)],
            ..ProcessOptions::default()
        },
    )
    .unwrap();
    let (_, out) = read_float_wav(&output);
    assert!((out[out.len() - 1] - 0.5).abs() < 1e-3, "DC should survive");

    process_file(
        &input,
        &output,
        &ProcessOptions {
            config,
            ..ProcessOptions::default()
        },
    )
    .unwrap();
    let (_, out) = read_float_wav(&output);
    assert!(out[out.len() - 1].abs() < 0.01, "DC should be removed");
}

#[test]
fn stage_override_can_enable_dereverb() {
    let dir = tempfile::tempdir().unwrap();
    let input = dir.path().join("reverb.wav");
    let off = dir.path().join("off.wav");
    let on = dir.path().join("on.wav");

    let sr = 48_000usize;
    let n = 2 * sr;
    let mut signal = vec![0.0f32; n];
    let mut state = 1u32;
    for impulse in [0usize, 9600, 19200, 28800] {
        signal[impulse] += 0.5;
        for j in 1..9600.min(n - impulse) {
            let t = j as f32 / sr as f32;
            let env = (-6.9 * t / 0.5).exp();
            state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            let noise = (state >> 8) as f32 / (1u32 << 24) as f32 * 2.0 - 1.0;
            signal[impulse + j] += 0.08 * env * noise;
        }
    }
    let samples: Vec<i16> = signal.iter().map(|s| (s * 20_000.0) as i16).collect();
    write_int_wav(&input, 48_000, 1, &samples);

    let mut config = ChainConfig::from_preset(Preset::Meeting);
    config.denoise.enabled = false;
    let disable_all = [
        "highpass",
        "gate",
        "eq",
        "deesser",
        "compressor",
        "agc",
        "limiter",
    ];
    let mut off_overrides: Vec<(String, bool)> =
        disable_all.iter().map(|s| (s.to_string(), false)).collect();
    off_overrides.push(("dereverb".to_string(), false));
    let mut on_overrides = off_overrides.clone();
    on_overrides.pop();
    on_overrides.push(("dereverb".to_string(), true));

    for (output, overrides) in [(&off, off_overrides), (&on, on_overrides)] {
        process_file(
            &input,
            output,
            &ProcessOptions {
                config: config.clone(),
                stage_overrides: overrides,
                ..ProcessOptions::default()
            },
        )
        .unwrap();
    }

    let (_, off_samples) = read_float_wav(&off);
    let (_, on_samples) = read_float_wav(&on);
    assert_eq!(off_samples.len(), signal.len());
    assert_eq!(on_samples.len(), signal.len());

    let tail_rms = |x: &[f32]| {
        let mut sum = 0.0f64;
        let mut count = 0usize;
        for impulse in [0usize, 9600, 19200, 28800] {
            for s in &x[impulse + 4_800..(impulse + 9_000).min(x.len())] {
                sum += (*s as f64) * (*s as f64);
                count += 1;
            }
        }
        (sum / count as f64).sqrt() as f32
    };
    let before = tail_rms(&off_samples);
    let after = tail_rms(&on_samples);
    assert!(
        after < before * 0.7,
        "dereverb did not reduce the tail: {before} -> {after}"
    );
}

#[test]
fn unknown_stage_is_an_error() {
    let dir = tempfile::tempdir().unwrap();
    let input = dir.path().join("in.wav");
    write_int_wav(&input, 48_000, 1, &[0; 480]);
    let err = process_file(
        &input,
        &dir.path().join("out.wav"),
        &ProcessOptions {
            stage_overrides: vec![("nope".to_string(), true)],
            ..ProcessOptions::default()
        },
    )
    .unwrap_err();
    assert!(err.to_string().contains("unknown stage"));
}

#[test]
fn read_wav_rejects_missing_file() {
    assert!(read_wav(Path::new("/nonexistent/file.wav")).is_err());
}

#[test]
fn cli_binary_prints_help() {
    let out = std::process::Command::new(env!("CARGO_BIN_EXE_safimic-cli"))
        .arg("--help")
        .output()
        .unwrap();
    assert!(out.status.success());
    let text = String::from_utf8_lossy(&out.stdout);
    assert!(text.contains("process"));
}
