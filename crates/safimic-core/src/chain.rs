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
    pub fn from_config_with_denoiser(
        config: &ChainConfig,
        mut make_denoiser: impl FnMut(&DenoiseConfig) -> Box<dyn Denoiser>,
    ) -> Self {
        use crate::stages::{Agc, Compressor, Deesser, Eq, Gate, Limiter};

        let mut stages: Vec<Box<dyn Stage>> = Vec::new();
        stages.push(Box::new(crate::stages::Highpass::new(
            config.highpass.cutoff_hz,
        )));
        if config.denoise.enabled {
            stages.push(Box::new(crate::stages::Denoise::new(make_denoiser(
                &config.denoise,
            ))));
        }
        stages.push(Box::new(Gate::new(&config.gate)));
        stages.push(Box::new(Eq::new(&config.eq)));
        stages.push(Box::new(Deesser::new(&config.deesser)));
        stages.push(Box::new(Compressor::new(&config.compressor)));
        stages.push(Box::new(Agc::new(&config.agc)));
        stages.push(Box::new(Limiter::new(&config.limiter)));
        let mut chain = Self::new(stages);
        chain.set_enabled("highpass", config.highpass.enabled);
        chain.set_enabled("denoise", config.denoise.enabled);
        chain.set_enabled("gate", config.gate.enabled);
        chain.set_enabled("eq", config.eq.enabled);
        chain.set_enabled("deesser", config.deesser.enabled);
        chain.set_enabled("compressor", config.compressor.enabled);
        chain.set_enabled("agc", config.agc.enabled);
        chain.set_enabled("limiter", config.limiter.enabled);
        chain
    }

    /// Processes one frame through every stage.
    pub fn process(&mut self, frame: &mut AudioFrame) {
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

    /// Total algorithmic latency of the chain, in samples.
    pub fn latency_samples(&self) -> usize {
        self.stages.iter().map(|s| s.latency_samples()).sum()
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

    #[test]
    fn canonical_order_has_no_duplicates() {
        let mut seen = std::collections::HashSet::new();
        for name in STAGE_ORDER {
            assert!(seen.insert(name), "duplicate stage {name}");
        }
    }
}
