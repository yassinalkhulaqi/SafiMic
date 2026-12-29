//! Deterministic synthetic signals for tests, benchmarks and soak runs.
//!
//! Everything here is seeded on purpose: measurements must be reproducible on any
//! machine, and no test may download a dataset.

use crate::SAMPLE_RATE;

/// Root-mean-square level of a signal.
pub fn rms(x: &[f32]) -> f32 {
    if x.is_empty() {
        return 0.0;
    }
    (x.iter().map(|v| v * v).sum::<f32>() / x.len() as f32).sqrt()
}

/// Scales a signal to a target RMS level.
pub fn normalize_rms(x: &[f32], target: f32) -> Vec<f32> {
    let scale = target / rms(x).max(1e-12);
    x.iter().map(|v| v * scale).collect()
}

/// Uniform noise in `[-1, 1]` from a small LCG (deterministic across platforms).
pub fn lcg_noise(state: &mut u32) -> f32 {
    *state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
    (*state >> 8) as f32 / (1u32 << 24) as f32 * 2.0 - 1.0
}

/// A speech-like test signal: a gliding harmonic voice with formant weighting and a
/// syllabic envelope, so denoisers and de-reverberators see realistic structure.
pub fn speech_like(seconds: f32) -> Vec<f32> {
    let n = (seconds * SAMPLE_RATE as f32) as usize;
    let fs = SAMPLE_RATE as f32;
    let mut phase = 0.0f32;
    let mut out = Vec::with_capacity(n);
    for i in 0..n {
        let t = i as f32 / fs;
        let f0 = 130.0 + 40.0 * (2.0 * std::f32::consts::PI * 1.3 * t).sin();
        phase += 2.0 * std::f32::consts::PI * f0 / fs;
        let syllable = ((2.0 * std::f32::consts::PI * 3.5 * t).sin())
            .max(0.0)
            .powf(1.5);
        let pause = if (2.0 * std::f32::consts::PI * 0.8 * t).sin() < -0.2 {
            0.03
        } else {
            1.0
        };
        let mut v = 0.0f32;
        for h in 1..=20 {
            let f = h as f32 * f0;
            if f > fs / 2.0 {
                break;
            }
            let formant = 1.0
                + 2.0 * (-((f - 500.0) / 250.0).powi(2)).exp()
                + 1.5 * (-((f - 1500.0) / 350.0).powi(2)).exp()
                + 1.0 * (-((f - 2500.0) / 500.0).powi(2)).exp();
            v += formant / h as f32 * (h as f32 * phase).sin();
        }
        out.push(v * syllable * pause);
    }
    normalize_rms(&out, 0.1)
}

/// A synthetic room impulse response: direct path, four early reflections and a
/// diffuse exponentially decaying tail with the requested `t60`.
///
/// The tail level is chosen so that late energy is 3 dB below early energy
/// (C50 = 3 dB, a typical small room at conversational distance).
pub fn synthetic_rir(t60: f32) -> Vec<f32> {
    // Guard the indexing below against absurd values (offline helper).
    let t60 = if t60.is_finite() && t60 > 0.05 {
        t60
    } else {
        0.05
    };
    let fs = SAMPLE_RATE as f32;
    let len = (t60 * 1.2 * fs) as usize + 1;
    let mut rir = vec![0.0f32; len];
    rir[0] = 1.0;
    let early: [(f32, f32); 4] = [(0.007, 0.5), (0.013, 0.35), (0.023, 0.25), (0.031, 0.2)];
    for (time_s, amp) in early {
        rir[(time_s * fs) as usize] += amp;
    }
    let early_energy = 1.0 + early.iter().map(|(_, a)| a * a).sum::<f32>();
    let start = (0.04 * fs) as usize;
    let k = 6.907_755 / t60;
    let tail_energy: f32 = ((0..len - start).map(|i| (-2.0 * k * i as f32 / fs).exp())).sum();
    let late_energy = early_energy / 10f32.powf(3.0 / 10.0);
    let amp = (3.0 * late_energy / tail_energy).sqrt();
    let mut state = 0x5EED_1234u32;
    for (i, sample) in rir.iter_mut().enumerate().skip(start) {
        let t = (i - start) as f32 / fs;
        *sample += amp * (-k * t).exp() * lcg_noise(&mut state);
    }
    rir
}

/// Full linear convolution `x * h`, computed with an FFT so long test signals stay fast
/// even in debug builds.
pub fn convolve(x: &[f32], h: &[f32]) -> Vec<f32> {
    let out_len = x.len() + h.len() - 1;
    let len = out_len.next_power_of_two();
    let mut planner = realfft::RealFftPlanner::<f32>::new();
    let fwd = planner.plan_fft_forward(len);
    let inv = planner.plan_fft_inverse(len);
    let mut xb = vec![0.0; len];
    xb[..x.len()].copy_from_slice(x);
    let mut hb = vec![0.0; len];
    hb[..h.len()].copy_from_slice(h);
    let mut xs = fwd.make_output_vec();
    fwd.process(&mut xb, &mut xs).expect("fft sizes match");
    let mut hs = fwd.make_output_vec();
    fwd.process(&mut hb, &mut hs).expect("fft sizes match");
    for (a, b) in xs.iter_mut().zip(&hs) {
        *a *= *b;
    }
    let mut out = inv.make_output_vec();
    inv.process(&mut xs, &mut out).expect("fft sizes match");
    let norm = 1.0 / len as f32;
    out[..out_len].iter().map(|v| v * norm).collect()
}

/// Scale-invariant signal-to-distortion ratio in dB: how much of `est` is explained by
/// `target` after the best gain, versus everything else.
pub fn si_sdr(est: &[f32], target: &[f32]) -> f32 {
    let n = est.len().min(target.len());
    if n == 0 {
        return f32::NEG_INFINITY;
    }
    let est = &est[..n];
    let target = &target[..n];
    let dot: f32 = est.iter().zip(target).map(|(e, t)| e * t).sum();
    let target_energy: f32 = target.iter().map(|t| t * t).sum();
    let alpha = dot / target_energy.max(1e-12);
    let mut signal = 0.0f32;
    let mut error = 0.0f32;
    for (e, t) in est.iter().zip(target) {
        let projection = alpha * t;
        signal += projection * projection;
        error += (e - projection).powi(2);
    }
    10.0 * (signal / error.max(1e-12)).log10()
}
