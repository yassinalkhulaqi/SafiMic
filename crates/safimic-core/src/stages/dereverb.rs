//! Late-reverberation suppression in the STFT domain.
//!
//! The late tail is modelled statistically: at every frequency bin it is the decayed
//! peak of recently emitted power (a diffuse-field model), tracked with one recursive
//! estimate and a short history ring. The current power is then Wiener-weighted against
//! that estimate. The decay constant is estimated online from the signal's own
//! free-decay segments (blind T60), so no room calibration is needed.

use std::collections::VecDeque;
use std::f32::consts::PI;
use std::sync::Arc;

use realfft::num_complex::Complex;
use realfft::{ComplexToReal, RealFftPlanner, RealToComplex};

use crate::{AudioFrame, DereverbConfig, Stage, SAMPLE_RATE};

/// FFT size: 5.3 ms of context, 187 Hz per bin.
const FFT_SIZE: usize = 256;
/// Hop size, half the window (perfect reconstruction with sqrt-Hann windows).
const HOP: usize = FFT_SIZE / 2;
/// Complex bins including DC and Nyquist.
const BINS: usize = FFT_SIZE / 2 + 1;
/// Frames between the direct sound and the start of the late tail (~53 ms).
const LATE_DELAY_FRAMES: usize = 20;
/// Gain floor (-12 dB): a band is never fully removed.
const GAIN_FLOOR: f32 = 0.251_188_65;
/// Bounds of the blind T60 estimate, in seconds.
const MIN_T60: f32 = 0.1;
const MAX_T60: f32 = 1.5;
/// Assumed T60 before the estimator has seen a decay.
const INITIAL_T60: f32 = 0.5;
/// Minimum number of frames in a decay run before it yields a T60 estimate.
const MIN_DECAY_FRAMES: u32 = 10;
/// Minimum total drop over a decay run, in dB.
const MIN_DECAY_DB: f32 = 5.0;
/// Longest decay run used for one estimate.
const MAX_DECAY_FRAMES: u32 = 64;

/// Suppresses the late-reverb tail while keeping the direct sound.
///
/// Adds one FFT window of algorithmic latency (see [`Stage::latency_samples`]).
pub struct Dereverb {
    enabled: bool,
    over_subtraction: f32,
    fwd: Arc<dyn RealToComplex<f32>>,
    inv: Arc<dyn ComplexToReal<f32>>,
    scratch_fwd: Vec<Complex<f32>>,
    scratch_inv: Vec<Complex<f32>>,
    window: Vec<f32>,
    in_buf: Vec<f32>,
    in_fill: usize,
    ola: Vec<f32>,
    ready: VecDeque<f32>,
    time_buf: Vec<f32>,
    out_time: Vec<f32>,
    spec: Vec<Complex<f32>>,
    spec_out: Vec<Complex<f32>>,
    power_hist: Vec<f32>,
    hist_pos: usize,
    late: Vec<f32>,
    gain_prev: Vec<f32>,
    t60: f32,
    peak_db: f32,
    run_frames: u32,
    run_sum_y: f32,
    run_sum_ty: f32,
    run_first: f32,
    run_last: f32,
}

impl Dereverb {
    /// Builds a de-reverberator from configuration.
    pub fn new(config: &DereverbConfig) -> Self {
        let amount = crate::dsp::clamp_finite(config.amount, 0.0, 1.0, 0.5);
        let mut planner = RealFftPlanner::<f32>::new();
        let fwd = planner.plan_fft_forward(FFT_SIZE);
        let inv = planner.plan_fft_inverse(FFT_SIZE);
        let scratch_fwd = fwd.make_scratch_vec();
        let scratch_inv = inv.make_scratch_vec();
        let window: Vec<f32> = (0..FFT_SIZE)
            .map(|i| (0.5 - 0.5 * (2.0 * PI * i as f32 / FFT_SIZE as f32).cos()).sqrt())
            .collect();
        // Sized for large caller blocks so `process` never reallocates.
        let mut ready = VecDeque::with_capacity(8192);
        // Priming the output with one window of zeros fixes the latency at FFT_SIZE and
        // lets every pushed sample be emitted exactly once, in order.
        ready.extend(std::iter::repeat_n(0.0, FFT_SIZE));
        Self {
            enabled: config.enabled,
            // amount = 0 must be the identity (ADR-026): previously the
            // 0.4 floor still subtracted a fifth of the power spectrum.
            over_subtraction: amount,
            fwd,
            inv,
            scratch_fwd,
            scratch_inv,
            window,
            in_buf: vec![0.0; FFT_SIZE],
            in_fill: 0,
            ola: vec![0.0; FFT_SIZE],
            ready,
            time_buf: vec![0.0; FFT_SIZE],
            out_time: vec![0.0; FFT_SIZE],
            spec: vec![Complex::default(); BINS],
            spec_out: vec![Complex::default(); BINS],
            power_hist: vec![0.0; LATE_DELAY_FRAMES * BINS],
            hist_pos: 0,
            late: vec![0.0; BINS],
            gain_prev: vec![1.0; BINS],
            t60: INITIAL_T60,
            peak_db: -120.0,
            run_frames: 0,
            run_sum_y: 0.0,
            run_sum_ty: 0.0,
            run_first: 0.0,
            run_last: 0.0,
        }
    }

    /// Current blind T60 estimate, in seconds.
    pub fn t60(&self) -> f32 {
        self.t60
    }

    fn process_frame(&mut self) {
        for ((dst, x), w) in self.time_buf.iter_mut().zip(&self.in_buf).zip(&self.window) {
            *dst = x * w;
        }
        self.fwd
            .process_with_scratch(&mut self.time_buf, &mut self.spec, &mut self.scratch_fwd)
            .expect("FFT sizes are fixed");

        let decay = 10f32.powf(-6.0 * HOP as f32 / (self.t60 * SAMPLE_RATE as f32));
        let over_subtraction = self.over_subtraction;
        let hist_base = self.hist_pos * BINS;
        let mut energy = 0.0f32;

        for (b, out) in self.spec_out.iter_mut().enumerate() {
            let power = self.spec[b].norm_sqr();
            energy += power;
            let lo = self.spec[b.saturating_sub(1)].norm_sqr();
            let hi = self.spec[(b + 1).min(BINS - 1)].norm_sqr();
            let smoothed = (lo + power + hi) / 3.0;
            let delayed = self.power_hist[hist_base + b];
            self.power_hist[hist_base + b] = smoothed;
            self.late[b] = decay * self.late[b].max(delayed);
            let ratio = over_subtraction * self.late[b] / (smoothed + 1e-12);
            let target = (1.0 - ratio).max(GAIN_FLOOR * GAIN_FLOOR).sqrt();
            let gain = 0.5 * self.gain_prev[b] + 0.5 * target;
            self.gain_prev[b] = gain;
            *out = self.spec[b] * gain;
        }
        self.hist_pos = (self.hist_pos + 1) % LATE_DELAY_FRAMES;

        self.inv
            .process_with_scratch(
                &mut self.spec_out,
                &mut self.out_time,
                &mut self.scratch_inv,
            )
            .expect("FFT sizes are fixed");

        let norm = 1.0 / FFT_SIZE as f32;
        for ((acc, y), w) in self.ola.iter_mut().zip(&self.out_time).zip(&self.window) {
            *acc += y * w * norm;
        }
        for &s in &self.ola[..HOP] {
            self.ready.push_back(s);
        }
        self.ola.copy_within(HOP.., 0);
        self.ola[FFT_SIZE - HOP..].fill(0.0);
        self.update_t60(energy / BINS as f32);
    }

    /// Blind T60 from the slope of free-decay segments (least squares per run).
    fn update_t60(&mut self, energy: f32) {
        let frame_s = HOP as f32 / SAMPLE_RATE as f32;
        let db = 10.0 * (energy + 1e-12).log10();
        if db > self.peak_db {
            self.peak_db = db;
        } else {
            self.peak_db = (self.peak_db - 24.0 * frame_s).max(db);
        }
        if self.peak_db - db > 6.0 && db > -70.0 {
            let t = self.run_frames as f32;
            if self.run_frames == 0 {
                self.run_first = db;
            }
            self.run_last = db;
            self.run_frames += 1;
            self.run_sum_y += db;
            self.run_sum_ty += t * db;
            if self.run_frames >= MAX_DECAY_FRAMES {
                self.finish_decay_run();
            }
        } else {
            self.finish_decay_run();
        }
    }

    fn finish_decay_run(&mut self) {
        let n = self.run_frames;
        let drop = self.run_first - self.run_last;
        if n >= MIN_DECAY_FRAMES && drop >= MIN_DECAY_DB {
            let nf = n as f32;
            let sum_t = nf * (nf - 1.0) / 2.0;
            let sum_t2 = nf * (nf - 1.0) * (2.0 * nf - 1.0) / 6.0;
            let slope =
                (nf * self.run_sum_ty - sum_t * self.run_sum_y) / (nf * sum_t2 - sum_t * sum_t);
            if slope < 0.0 {
                let frame_s = HOP as f32 / SAMPLE_RATE as f32;
                let measured = (60.0 * frame_s / -slope).clamp(MIN_T60, MAX_T60);
                self.t60 = 0.9 * self.t60 + 0.1 * measured;
            }
        }
        self.run_frames = 0;
        self.run_sum_y = 0.0;
        self.run_sum_ty = 0.0;
    }

    fn clear_pipeline(&mut self) {
        self.in_buf.fill(0.0);
        self.in_fill = 0;
        self.ola.fill(0.0);
        self.ready.clear();
        self.ready.extend(std::iter::repeat_n(0.0, FFT_SIZE));
        self.power_hist.fill(0.0);
        self.hist_pos = 0;
        self.late.fill(0.0);
        self.gain_prev.fill(1.0);
        self.peak_db = -120.0;
        self.run_frames = 0;
        self.run_sum_y = 0.0;
        self.run_sum_ty = 0.0;
    }
}

impl Stage for Dereverb {
    fn name(&self) -> &'static str {
        "dereverb"
    }

    fn process(&mut self, frame: &mut AudioFrame) {
        if !self.enabled {
            return;
        }
        for &s in frame.samples() {
            self.in_buf[self.in_fill] = s;
            self.in_fill += 1;
            if self.in_fill == FFT_SIZE {
                self.process_frame();
                self.in_buf.copy_within(HOP.., 0);
                self.in_fill = HOP;
            }
        }
        for dst in frame.samples_mut() {
            *dst = self.ready.pop_front().unwrap_or(0.0);
        }
    }

    fn reset(&mut self) {
        self.clear_pipeline();
        self.t60 = INITIAL_T60;
    }

    fn set_enabled(&mut self, enabled: bool) {
        if enabled != self.enabled {
            self.clear_pipeline();
        }
        self.enabled = enabled;
    }

    fn is_enabled(&self) -> bool {
        self.enabled
    }

    fn latency_samples(&self) -> usize {
        FFT_SIZE
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::synth;

    fn cfg(amount: f32) -> DereverbConfig {
        DereverbConfig {
            enabled: true,
            amount,
        }
    }

    fn run(stage: &mut Dereverb, input: &[f32]) -> Vec<f32> {
        let mut out = Vec::with_capacity(input.len());
        for block in input.chunks(crate::BLOCK_SIZE) {
            let mut frame = AudioFrame::from_samples(block.to_vec());
            stage.process(&mut frame);
            out.extend_from_slice(frame.samples());
        }
        out
    }

    #[test]
    fn bypass_is_bit_exact() {
        let mut d = Dereverb::new(&DereverbConfig {
            enabled: false,
            ..cfg(1.0)
        });
        let mut f = AudioFrame::from_samples(vec![0.3, -0.4, 0.5]);
        let dry = f.clone();
        d.process(&mut f);
        assert_eq!(f, dry);
    }

    #[test]
    fn silence_stays_silent() {
        let mut d = Dereverb::new(&cfg(1.0));
        let out = run(&mut d, &vec![0.0; 48_000]);
        assert!(out.iter().all(|s| *s == 0.0));
    }

    #[test]
    fn extreme_inputs_stay_finite_and_bounded() {
        for input in [
            vec![1.0f32; 48_000],
            vec![-1.0f32; 48_000],
            (0..48_000)
                .map(|i| if i % 2 == 0 { 1.0 } else { -1.0 })
                .collect(),
            {
                let mut v = vec![0.0; 48_000];
                v[0] = 1.0;
                v
            },
        ] {
            let mut d = Dereverb::new(&cfg(1.0));
            let out = run(&mut d, &input);
            assert!(out.iter().all(|s| s.is_finite()));
            assert!(out.iter().all(|s| s.abs() < 2.0));
        }
    }

    #[test]
    fn t60_estimator_tracks_a_decay() {
        let mut state = 7u32;
        let decay = (-6.907_755 / (0.6 * SAMPLE_RATE as f32)).exp();
        let input: Vec<f32> = (0..96_000)
            .map(|i| 0.5 * decay.powi(i) * synth::lcg_noise(&mut state))
            .collect();
        let mut d = Dereverb::new(&cfg(0.0));
        run(&mut d, &input);
        let t60 = d.t60();
        assert!(t60 > 0.4 && t60 < 0.9, "T60 estimate off: {t60}");
    }

    #[test]
    fn amount_zero_is_identity() {
        // With no subtraction the STFT round-trip must reproduce the input
        // (delayed by the reported latency) almost exactly (ADR-026).
        let dry = synth::speech_like(1.0);
        let mut d = Dereverb::new(&cfg(0.0));
        let out = run(&mut d, &dry);
        let latency = d.latency_samples();
        let n = dry.len().min(out.len().saturating_sub(latency));
        let score = synth::si_sdr(&out[latency..latency + n], &dry[..n]);
        assert!(
            score > 30.0,
            "amount=0 changed the signal: SI-SDR {score} dB"
        );
    }

    #[test]
    fn measurably_reduces_late_reverb() {
        let dry = synth::speech_like(3.0);
        let rir = synth::synthetic_rir(0.6);
        let wet = synth::convolve(&dry, &rir);
        let wet = synth::normalize_rms(&wet, synth::rms(&dry));

        let mut d = Dereverb::new(&cfg(1.0));
        let out = run(&mut d, &wet);
        let latency = d.latency_samples();
        let n = dry.len().min(out.len() - latency);

        let before = synth::si_sdr(&wet[..n], &dry[..n]);
        let after = synth::si_sdr(&out[latency..latency + n], &dry[..n]);
        println!(
            "SI-SDR before {before:.2} dB, after {after:.2} dB (T60 {:.2})",
            d.t60()
        );
        assert!(
            after > before + 1.5,
            "de-reverb did not measurably help: {before:.2} -> {after:.2} dB"
        );
    }
}
