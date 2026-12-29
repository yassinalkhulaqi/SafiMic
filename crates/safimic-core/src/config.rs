//! Configuration types for the DSP chain, serialized as JSON in the app settings.

use serde::{Deserialize, Serialize};

/// Which denoising engine to use.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum DenoiseEngine {
    /// DeepFilterNet3, the primary engine (best quality, more CPU).
    #[default]
    DeepFilterNet,
    /// RNNoise, the light fallback engine.
    RnnNoise,
}

/// Ready-made configurations for the main screen.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Preset {
    /// Speech intelligibility first, moderate suppression.
    #[default]
    Meeting,
    /// Aggressive suppression and gate, punchy EQ.
    Gaming,
    /// Natural voice with de-esser and compression.
    Podcast,
    /// Maximum suppression and de-reverb for bad rooms.
    NoisyRoom,
    /// User-tweaked configuration.
    Custom,
}

/// Equalizer presets.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum EqPreset {
    /// No tone shaping.
    Flat,
    /// Gentle presence lift for speech.
    #[default]
    Voice,
    /// Brighter, punchier for games.
    Gaming,
    /// Warm low end, smooth top for podcasts.
    Podcast,
}

/// High-pass filter settings.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct HighpassConfig {
    pub enabled: bool,
    /// Cutoff frequency in hertz.
    pub cutoff_hz: f32,
}

impl Default for HighpassConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            // 40 Hz, retuned from 80 Hz on the pinned benchmark (ADR-026):
            // an 80 Hz minimum-phase high-pass ahead of DeepFilterNet3 cost
            // 4.0 dB SI-SDR / 0.023 PESQ, while 40 Hz is perceptually neutral
            // (PESQ +0.004) and still removes DC and handling rumble.
            cutoff_hz: 40.0,
        }
    }
}

/// Denoiser settings.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct DenoiseConfig {
    pub enabled: bool,
    pub engine: DenoiseEngine,
    /// Maximum attenuation applied to noise, in dB.
    pub attenuation_db: f32,
}

impl Default for DenoiseConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            engine: DenoiseEngine::DeepFilterNet,
            attenuation_db: 100.0,
        }
    }
}

/// De-reverberation settings.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct DereverbConfig {
    pub enabled: bool,
    /// 0..=1, how much late reverb is suppressed.
    pub amount: f32,
}

impl Default for DereverbConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            amount: 0.5,
        }
    }
}

/// Noise gate settings.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct GateConfig {
    pub enabled: bool,
    /// Level below which the gate closes, in dBFS.
    pub threshold_db: f32,
    /// Level above which the gate opens, in dBFS.
    pub open_threshold_db: f32,
    /// Attack time in milliseconds.
    pub attack_ms: f32,
    /// Release time in milliseconds.
    pub release_ms: f32,
}

impl Default for GateConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            threshold_db: -48.0,
            open_threshold_db: -42.0,
            attack_ms: 2.0,
            release_ms: 120.0,
        }
    }
}

/// Equalizer settings.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct EqConfig {
    pub enabled: bool,
    pub preset: EqPreset,
}

impl Default for EqConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            preset: EqPreset::Voice,
        }
    }
}

/// De-esser settings.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct DeesserConfig {
    pub enabled: bool,
    /// Threshold in dBFS at the sibilance band.
    pub threshold_db: f32,
    /// Center of the sibilance band in hertz.
    pub frequency_hz: f32,
}

impl Default for DeesserConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            threshold_db: -32.0,
            frequency_hz: 6500.0,
        }
    }
}

/// Compressor settings.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct CompressorConfig {
    pub enabled: bool,
    pub threshold_db: f32,
    pub ratio: f32,
    pub attack_ms: f32,
    pub release_ms: f32,
    pub makeup_db: f32,
}

impl Default for CompressorConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            threshold_db: -24.0,
            ratio: 2.5,
            attack_ms: 8.0,
            release_ms: 120.0,
            makeup_db: 2.0,
        }
    }
}

/// Automatic gain control settings.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct AgcConfig {
    pub enabled: bool,
    /// Target RMS level in dBFS.
    pub target_db: f32,
    /// Maximum boost applied, in dB.
    pub max_gain_db: f32,
}

impl Default for AgcConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            target_db: -18.0,
            max_gain_db: 12.0,
        }
    }
}

/// Limiter settings.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct LimiterConfig {
    pub enabled: bool,
    /// Output ceiling in dBFS.
    pub ceiling_db: f32,
}

impl Default for LimiterConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            ceiling_db: -1.0,
        }
    }
}

/// Full DSP chain configuration.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ChainConfig {
    pub preset: Preset,
    /// 0..=100 global strength slider.
    pub strength: u8,
    pub highpass: HighpassConfig,
    pub denoise: DenoiseConfig,
    pub dereverb: DereverbConfig,
    pub gate: GateConfig,
    pub eq: EqConfig,
    pub deesser: DeesserConfig,
    pub compressor: CompressorConfig,
    pub agc: AgcConfig,
    pub limiter: LimiterConfig,
}

impl Default for ChainConfig {
    fn default() -> Self {
        Self::from_preset(Preset::Meeting)
    }
}

impl ChainConfig {
    /// Builds the configuration for a preset.
    pub fn from_preset(preset: Preset) -> Self {
        let mut c = Self {
            preset,
            strength: 50,
            highpass: HighpassConfig::default(),
            denoise: DenoiseConfig::default(),
            dereverb: DereverbConfig::default(),
            gate: GateConfig::default(),
            eq: EqConfig::default(),
            deesser: DeesserConfig::default(),
            compressor: CompressorConfig::default(),
            agc: AgcConfig::default(),
            limiter: LimiterConfig::default(),
        };
        match preset {
            Preset::Meeting => {
                c.denoise.attenuation_db = 100.0;
                c.gate.threshold_db = -48.0;
                c.gate.open_threshold_db = -42.0;
                c.eq.preset = EqPreset::Voice;
                c.compressor.ratio = 2.0;
                c.agc.enabled = true;
                c.agc.max_gain_db = 6.0;
            }
            Preset::Gaming => {
                c.strength = 65;
                // Effective cap 75 * 0.65 ~= 49 dB: the attenuation sweep on
                // the pinned set found ~50 dB the best PESQ/DNSMOS balance
                // (85-100 dB cost 0.08 PESQ and 0.07-0.29 DNSMOS OVR).
                c.denoise.attenuation_db = 75.0;
                c.gate.threshold_db = -40.0;
                c.gate.open_threshold_db = -34.0;
                c.gate.release_ms = 80.0;
                c.eq.preset = EqPreset::Gaming;
                c.compressor.ratio = 3.0;
                c.deesser.enabled = true;
            }
            Preset::Podcast => {
                c.strength = 35;
                c.denoise.attenuation_db = 100.0;
                c.gate.enabled = false;
                c.eq.preset = EqPreset::Podcast;
                c.deesser.enabled = true;
                c.compressor.ratio = 2.5;
                c.compressor.makeup_db = 3.0;
                c.agc.target_db = -16.0;
            }
            Preset::NoisyRoom => {
                // Tuned on the pinned benchmark (ADR-017): de-reverb and heavy
                // compression/AGC lowered PESQ/STOI/DNSMOS, so they stay gentle.
                // Attenuation cap 60 * 0.85 ~= 51 dB effective: the sweep in
                // ADR-026 found ~50 dB the best PESQ/DNSMOS-OVR balance.
                c.strength = 85;
                c.denoise.attenuation_db = 60.0;
                c.dereverb.enabled = false;
                c.gate.threshold_db = -42.0;
                c.gate.open_threshold_db = -36.0;
                c.eq.preset = EqPreset::Voice;
                c.deesser.enabled = true;
                c.compressor.enabled = false;
                c.agc.enabled = false;
            }
            Preset::Custom => {}
        }
        c
    }

    /// Applies the 0-100 strength slider to the processing stages.
    ///
    /// `strength` scales how hard the chain works: the denoiser's attenuation
    /// cap, the de-reverb amount, the gate thresholds, the de-esser threshold,
    /// the compressor ratio/makeup and the AGC boost. Tone stages (high-pass, EQ)
    /// and the limiter are not scaled. 100 returns the configuration unchanged.
    pub fn scaled_by_strength(&self) -> Self {
        let mut c = self.clone();
        // Clamp even when validate() was bypassed (direct construction).
        let s = (self.strength as f32 / 100.0).clamp(0.0, 1.0);
        c.denoise.attenuation_db *= s;
        c.dereverb.amount *= s;
        c.gate.threshold_db -= 24.0 * (1.0 - s);
        c.gate.open_threshold_db -= 24.0 * (1.0 - s);
        c.deesser.threshold_db += 18.0 * (1.0 - s);
        c.compressor.ratio = 1.0 + (self.compressor.ratio - 1.0) * s;
        c.compressor.makeup_db *= s;
        c.agc.max_gain_db *= s;
        c
    }

    /// Enables or disables the stage with the given name. Returns false if unknown.
    pub fn set_stage(&mut self, name: &str, enabled: bool) -> bool {
        match name {
            "highpass" => self.highpass.enabled = enabled,
            "denoise" => self.denoise.enabled = enabled,
            "dereverb" => self.dereverb.enabled = enabled,
            "gate" => self.gate.enabled = enabled,
            "eq" => self.eq.enabled = enabled,
            "deesser" => self.deesser.enabled = enabled,
            "compressor" => self.compressor.enabled = enabled,
            "agc" => self.agc.enabled = enabled,
            "limiter" => self.limiter.enabled = enabled,
            _ => return false,
        }
        true
    }

    /// Checks the ranges of every field. Returns the first problem found.
    pub fn validate(&self) -> Result<(), ConfigError> {
        if self.strength > 100 {
            return Err(ConfigError::Range("strength", 0.0, 100.0));
        }
        check_range("highpass.cutoff_hz", self.highpass.cutoff_hz, 20.0, 400.0)?;
        check_range(
            "denoise.attenuation_db",
            self.denoise.attenuation_db,
            0.0,
            100.0,
        )?;
        check_range("dereverb.amount", self.dereverb.amount, 0.0, 1.0)?;
        check_range("gate.threshold_db", self.gate.threshold_db, -80.0, 0.0)?;
        check_range(
            "gate.open_threshold_db",
            self.gate.open_threshold_db,
            -80.0,
            0.0,
        )?;
        if self.gate.open_threshold_db <= self.gate.threshold_db {
            return Err(ConfigError::Range(
                "gate.open_threshold_db",
                self.gate.threshold_db,
                0.0,
            ));
        }
        check_range("gate.attack_ms", self.gate.attack_ms, 0.1, 50.0)?;
        check_range("gate.release_ms", self.gate.release_ms, 5.0, 1000.0)?;
        check_range(
            "deesser.threshold_db",
            self.deesser.threshold_db,
            -80.0,
            0.0,
        )?;
        check_range(
            "deesser.frequency_hz",
            self.deesser.frequency_hz,
            2000.0,
            12000.0,
        )?;
        check_range(
            "compressor.threshold_db",
            self.compressor.threshold_db,
            -60.0,
            0.0,
        )?;
        check_range("compressor.ratio", self.compressor.ratio, 1.0, 20.0)?;
        check_range(
            "compressor.attack_ms",
            self.compressor.attack_ms,
            0.1,
            100.0,
        )?;
        check_range(
            "compressor.release_ms",
            self.compressor.release_ms,
            10.0,
            2000.0,
        )?;
        check_range("compressor.makeup_db", self.compressor.makeup_db, 0.0, 24.0)?;
        check_range("agc.target_db", self.agc.target_db, -40.0, -3.0)?;
        check_range("agc.max_gain_db", self.agc.max_gain_db, 0.0, 30.0)?;
        check_range("limiter.ceiling_db", self.limiter.ceiling_db, -12.0, 0.0)?;
        Ok(())
    }

    /// Serializes to pretty JSON.
    pub fn to_json(&self) -> String {
        serde_json::to_string_pretty(self).expect("ChainConfig is always serializable")
    }

    /// Parses JSON, rejecting unknown fields and invalid ranges.
    pub fn from_json(json: &str) -> Result<Self, ConfigError> {
        let config: Self =
            serde_json::from_str(json).map_err(|e| ConfigError::Json(e.to_string()))?;
        config.validate()?;
        Ok(config)
    }
}

fn check_range(field: &'static str, value: f32, min: f32, max: f32) -> Result<(), ConfigError> {
    if !value.is_finite() || value < min || value > max {
        return Err(ConfigError::Range(field, min, max));
    }
    Ok(())
}

/// Invalid configuration.
#[derive(Clone, Debug, PartialEq)]
pub enum ConfigError {
    /// A numeric field is outside its accepted range.
    Range(&'static str, /*min*/ f32, /*max*/ f32),
    /// JSON could not be parsed.
    Json(String),
}

impl std::fmt::Display for ConfigError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ConfigError::Range(field, min, max) => {
                write!(f, "{field} must be between {min} and {max}")
            }
            ConfigError::Json(msg) => write!(f, "invalid configuration JSON: {msg}"),
        }
    }
}

impl std::error::Error for ConfigError {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_preset_is_valid_and_roundtrips() {
        for preset in [
            Preset::Meeting,
            Preset::Gaming,
            Preset::Podcast,
            Preset::NoisyRoom,
        ] {
            let c = ChainConfig::from_preset(preset);
            assert_eq!(c.preset, preset);
            c.validate().unwrap_or_else(|e| panic!("{preset:?}: {e}"));
            let back = ChainConfig::from_json(&c.to_json()).expect("roundtrip");
            assert_eq!(back, c);
        }
    }

    #[test]
    fn strength_scales_the_processing_stages() {
        let mut full = ChainConfig::from_preset(Preset::NoisyRoom);
        full.strength = 100;
        assert_eq!(full.scaled_by_strength(), full);

        let mut zero = full.clone();
        zero.strength = 0;
        let zero = zero.scaled_by_strength();
        assert_eq!(zero.denoise.attenuation_db, 0.0);
        assert_eq!(zero.dereverb.amount, 0.0);
        assert_eq!(zero.agc.max_gain_db, 0.0);
        assert_eq!(zero.compressor.ratio, 1.0);
        assert!(zero.gate.threshold_db < full.gate.threshold_db);
        assert!(zero.deesser.threshold_db > full.deesser.threshold_db);
        // Tone stages and the limiter keep their settings.
        assert_eq!(zero.eq, full.eq);
        assert_eq!(zero.limiter, full.limiter);
    }

    #[test]
    fn stages_can_be_toggled_by_name() {
        let mut c = ChainConfig::from_preset(Preset::Meeting);
        assert!(c.set_stage("denoise", false));
        assert!(!c.denoise.enabled);
        assert!(c.set_stage("denoise", true));
        assert!(c.denoise.enabled);
        assert!(!c.set_stage("nope", true));
    }

    #[test]
    fn strength_above_100_is_rejected() {
        let c = ChainConfig {
            strength: 101,
            ..ChainConfig::default()
        };
        assert!(matches!(
            c.validate(),
            Err(ConfigError::Range("strength", ..))
        ));
    }

    #[test]
    fn nan_is_rejected() {
        let mut c = ChainConfig::default();
        c.denoise.attenuation_db = f32::NAN;
        assert!(c.validate().is_err());
    }

    #[test]
    fn json_rejects_garbage() {
        assert!(ChainConfig::from_json("{").is_err());
        assert!(ChainConfig::from_json(r#"{"strength": 300}"#).is_err());
    }

    #[test]
    fn unknown_json_fields_are_rejected() {
        // A typo must fail loudly instead of being silently ignored (ADR-026).
        assert!(ChainConfig::from_json(r#"{"strenght": 20}"#).is_err());
        assert!(ChainConfig::from_json(r#"{"gate": {"threshold": -20}}"#).is_err());
    }

    #[test]
    fn gate_open_must_exceed_close_threshold() {
        let mut c = ChainConfig::default();
        c.gate.open_threshold_db = c.gate.threshold_db;
        assert!(c.validate().is_err());
        c.gate.open_threshold_db = c.gate.threshold_db - 1.0;
        assert!(c.validate().is_err());
        c.gate.open_threshold_db = c.gate.threshold_db + 1.0;
        assert!(c.validate().is_ok());
    }

    #[test]
    fn partial_json_uses_defaults() {
        let c = ChainConfig::from_json(r#"{"strength": 20}"#).unwrap();
        assert_eq!(c.strength, 20);
        assert_eq!(c.denoise.engine, DenoiseEngine::DeepFilterNet);
    }
}
