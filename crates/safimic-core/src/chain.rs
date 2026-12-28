//! Ordered DSP chain.

use crate::{AudioFrame, ChainConfig, DenoiseConfig, Denoiser, Stage};

/// Canonical order of the processing stages, matching `ARCHITECTURE.md`.
pub const STAGE_ORDER: [&str; 9] = [
    "highpass",
    "denoise",
    "dereverb",
    "gate",
    "eq",
    "deesser",
    "compressor",
    "agc",
    "limiter",
];

/// A sequence of stages processed in insertion order.
#[derive(Default)]
pub struct DspChain {
    stages: Vec<Box<dyn Stage>>,
}

impl DspChain {
    /// Builds a chain from stages; the order is preserved.
    pub fn new(stages: Vec<Box<dyn Stage>>) -> Self {
        Self { stages }
    }

    /// Builds the chain described by a configuration, using RNNoise for denoising.
    ///
    /// Every implemented stage is inserted in canonical order and then enabled or bypassed
    /// according to the configuration, so the UI can toggle stages without rebuilding.
    pub fn from_config(config: &ChainConfig) -> Self {
        Self::from_config_with_denoiser(config, |_| Box::new(crate::denoise::RnnNoise::new()))
    }

    /// Builds the chain described by a configuration, with a caller-provided denoiser factory.
    ///
    /// This keeps `safimic-core` free of heavy engines: the CLI/desktop can plug in
    /// DeepFilterNet while tests use RNNoise.
    ///
    /// The denoise stage is always inserted (built lazily, so no model loads
    /// until it is enabled and first used) — a chain built with denoising off
    /// can therefore enable it at runtime, as the UI toggles expect (ADR-026).
    pub fn from_config_with_denoiser(
        config: &ChainConfig,
        make_denoiser: impl FnMut(&DenoiseConfig) -> Box<dyn Denoiser> + 'static,
    ) -> Self {
        use crate::stages::{Agc, Compressor, Deesser, Dereverb, Eq, Gate, Limiter};

        let config = &config.scaled_by_strength();
        // Geometry hints for the lazy stage, corrected when the engine is
        // built. Both bundled engines use 480-sample frames; DeepFilterNet3's
        // pinned model adds 1440 samples (960 FFT - 480 hop + 2*480 lookahead).
        let (frame_hint, latency_hint) = match config.denoise.engine {
            crate::DenoiseEngine::DeepFilterNet => (480, 1440),
            crate::DenoiseEngine::RnnNoise => (480, 480),
        };

        let mut stages: Vec<Box<dyn Stage>> = Vec::new();
        stages.push(Box::new(crate::stages::Highpass::new(
            config.highpass.cutoff_hz,
        )));
        stages.push(Box::new(crate::stages::Denoise::new_lazy(
            make_denoiser,
            config.denoise,
            frame_hint,
            latency_hint,
        )));
        stages.push(Box::new(Dereverb::new(&config.dereverb)));
        stages.push(Box::new(Gate::new(&config.gate)));
        stages.push(Box::new(Eq::new(&config.eq)));
        stages.push(Box::new(Deesser::new(&config.deesser)));
        stages.push(Box::new(Compressor::new(&config.compressor)));
        stages.push(Box::new(Agc::new(&config.agc)));
        stages.push(Box::new(Limiter::new(&config.limiter)));
        let mut chain = Self::new(stages);
        chain.set_enabled("highpass", config.highpass.enabled);
        chain.set_enabled("denoise", config.denoise.enabled);
        chain.set_enabled("dereverb", config.dereverb.enabled);
        chain.set_enabled("gate", config.gate.enabled);
        chain.set_enabled("eq", config.eq.enabled);
        chain.set_enabled("deesser", config.deesser.enabled);
        chain.set_enabled("compressor", config.compressor.enabled);
        chain.set_enabled("agc", config.agc.enabled);
        chain.set_enabled("limiter", config.limiter.enabled);
        chain
    }

    /// Processes one frame through every stage.
    ///
    /// Non-finite samples are replaced with silence on entry: one NaN would
    /// otherwise poison every IIR/envelope state downstream permanently
    /// (ADR-026).
    pub fn process(&mut self, frame: &mut AudioFrame) {
        for s in frame.samples_mut() {
            *s = crate::dsp::sanitize(*s);
        }
        for stage in &mut self.stages {
            stage.process(frame);
        }
    }

    /// Resets every stage.
    pub fn reset(&mut self) {
        for stage in &mut self.stages {
            stage.reset();
        }
    }

    /// Enables or bypasses the stage with the given name. Returns false if absent.
    pub fn set_enabled(&mut self, name: &str, enabled: bool) -> bool {
        for stage in &mut self.stages {
            if stage.name() == name {
                stage.set_enabled(enabled);
                return true;
            }
        }
        false
    }

    /// Total algorithmic latency of the enabled stages, in samples.
    ///
    /// A bypassed stage does not delay the signal, so it must not count towards the
    /// latency used for alignment (the benchmark and the UI rely on this).
    pub fn latency_samples(&self) -> usize {
        self.stages
            .iter()
            .filter(|s| s.is_enabled())
            .map(|s| s.latency_samples())
            .sum()
    }

    /// Stage names in processing order.
    pub fn stage_names(&self) -> Vec<&'static str> {
        self.stages.iter().map(|s| s.name()).collect()
    }

    /// Number of stages.
    pub fn len(&self) -> usize {
        self.stages.len()
    }

    /// True when the chain has no stages.
    pub fn is_empty(&self) -> bool {
        self.stages.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::stages::Gain;
    use std::sync::{Arc, Mutex};

    struct Recorder {
        label: &'static str,
        log: Arc<Mutex<Vec<&'static str>>>,
    }

    impl Stage for Recorder {
        fn name(&self) -> &'static str {
            self.label
        }
        fn process(&mut self, _frame: &mut AudioFrame) {
            self.log.lock().unwrap().push(self.label);
        }
        fn reset(&mut self) {}
        fn set_enabled(&mut self, _enabled: bool) {}
        fn is_enabled(&self) -> bool {
            true
        }
    }

    #[test]
    fn stages_run_in_insertion_order() {
        let log = Arc::new(Mutex::new(Vec::new()));
        let mut chain = DspChain::new(vec![
            Box::new(Recorder {
                label: "a",
                log: log.clone(),
            }),
            Box::new(Recorder {
                label: "b",
                log: log.clone(),
            }),
            Box::new(Recorder {
                label: "c",
                log: log.clone(),
            }),
        ]);
        chain.process(&mut AudioFrame::silent(4));
        assert_eq!(*log.lock().unwrap(), vec!["a", "b", "c"]);
    }

    #[test]
    fn bypassed_gain_is_bit_exact_through_the_chain() {
        let mut chain = DspChain::new(vec![Box::new(Gain::new(12.0))]);
        assert!(chain.set_enabled("gain", false));
        let mut f = AudioFrame::from_samples(vec![0.1, -0.2, 0.3]);
        let dry = f.clone();
        chain.process(&mut f);
        assert_eq!(f, dry);
        assert!(!chain.set_enabled("missing", false));
    }

    #[test]
    fn enabled_gain_changes_the_signal() {
        let mut chain = DspChain::new(vec![Box::new(Gain::new(-6.0))]);
        let mut f = AudioFrame::from_samples(vec![0.5]);
        chain.process(&mut f);
        let expected = 0.5 * 10f32.powf(-6.0 / 20.0);
        assert!((f.samples()[0] - expected).abs() < 1e-6);
    }

    #[test]
    fn latency_is_summed() {
        let chain = DspChain::new(vec![Box::new(Gain::new(0.0)), Box::new(Gain::new(0.0))]);
        assert_eq!(chain.latency_samples(), 0);
        assert_eq!(chain.len(), 2);
        assert!(!chain.is_empty());
        assert_eq!(chain.stage_names(), vec!["gain", "gain"]);
    }

    struct Delayed {
        latency: usize,
        enabled: bool,
    }

    impl Stage for Delayed {
        fn name(&self) -> &'static str {
            "delayed"
        }
        fn process(&mut self, _frame: &mut AudioFrame) {}
        fn reset(&mut self) {}
        fn set_enabled(&mut self, enabled: bool) {
            self.enabled = enabled;
        }
        fn is_enabled(&self) -> bool {
            self.enabled
        }
        fn latency_samples(&self) -> usize {
            self.latency
        }
    }

    #[test]
    fn latency_counts_only_enabled_stages() {
        let mut chain = DspChain::new(vec![
            Box::new(Delayed {
                latency: 256,
                enabled: true,
            }),
            Box::new(Delayed {
                latency: 480,
                enabled: true,
            }),
        ]);
        assert_eq!(chain.latency_samples(), 736);
        assert!(chain.set_enabled("delayed", false));
        assert_eq!(chain.latency_samples(), 480);
    }

    #[test]
    fn canonical_order_has_no_duplicates() {
        let mut seen = std::collections::HashSet::new();
        for name in STAGE_ORDER {
            assert!(seen.insert(name), "duplicate stage {name}");
        }
    }

    #[test]
    fn chain_follows_the_canonical_stage_order() {
        let chain = DspChain::from_config(&ChainConfig::default());
        let names = chain.stage_names();
        let mut positions = names.iter().map(|n| {
            STAGE_ORDER
                .iter()
                .position(|o| o == n)
                .unwrap_or_else(|| panic!("stage {n} missing from STAGE_ORDER"))
        });
        assert!(positions.next().is_some());
        assert!(
            positions.is_sorted(),
            "stages out of canonical order: {names:?}"
        );
    }

    #[test]
    fn non_finite_samples_do_not_poison_the_chain() {
        // One NaN/Inf burst must not latch any stage state (ADR-026): the
        // block after the glitch is processed normally again.
        let config = ChainConfig::from_preset(crate::Preset::NoisyRoom);
        let mut chain = DspChain::from_config(&config);
        let mut glitch = vec![0.2f32; 480];
        glitch[10] = f32::NAN;
        glitch[20] = f32::INFINITY;
        glitch[30] = f32::NEG_INFINITY;
        let mut frame = AudioFrame::from_samples(glitch);
        chain.process(&mut frame);
        assert!(
            frame.samples().iter().all(|s| s.is_finite()),
            "glitch block poisoned output"
        );
        let tone: Vec<f32> = (0..480)
            .map(|i| 0.2 * (2.0 * std::f32::consts::PI * 220.0 * i as f32 / 48_000.0).sin())
            .collect();
        let mut frame = AudioFrame::from_samples(tone);
        chain.process(&mut frame);
        assert!(frame.samples().iter().all(|s| s.is_finite()));
        assert!(frame.peak() > 0.05, "chain stayed dead after glitch");
    }

    #[test]
    fn denoise_can_be_enabled_at_runtime() {
        // A chain built with denoising off keeps the (lazy) stage, so the
        // runtime toggle the UI relies on works (ADR-026).
        let mut config = ChainConfig::from_preset(crate::Preset::Meeting);
        config.denoise.enabled = false;
        let mut chain = DspChain::from_config(&config);
        assert!(chain.set_enabled("denoise", true));
        let mut f = AudioFrame::from_samples(vec![0.1f32; 480]);
        chain.process(&mut f);
        assert!(f.samples().iter().all(|s| s.is_finite()));
    }

    #[test]
    fn full_chain_is_stable_on_60s_of_speech() {
        use crate::synth;
        use crate::Preset;

        let speech = synth::speech_like(60.0);
        let mut noise_state = 3u32;
        let noisy: Vec<f32> = speech
            .iter()
            .map(|s| s + 0.02 * synth::lcg_noise(&mut noise_state))
            .collect();
        // NoisyRoom exercises the enabled superset for stability purposes
        // (post ADR-017 it leaves de-reverb/compressor/AGC off by default).
        let config = ChainConfig::from_preset(Preset::NoisyRoom);
        let mut chain = DspChain::from_config(&config);
        assert!(chain.stage_names().contains(&"dereverb"));
        let mut peak = 0.0f32;
        for block in noisy.chunks(crate::BLOCK_SIZE) {
            let mut padded = block.to_vec();
            padded.resize(crate::BLOCK_SIZE, 0.0);
            let mut frame = AudioFrame::from_samples(padded);
            chain.process(&mut frame);
            assert!(
                frame.samples().iter().all(|s| s.is_finite()),
                "non-finite output"
            );
            peak = peak.max(frame.peak());
        }
        assert!(peak <= 1.0, "limiter exceeded: {peak}");
    }
}
