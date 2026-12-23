//! SafiMic desktop app: Tauri commands around the real-time audio engine.

use std::sync::atomic::{AtomicU32, AtomicU8, Ordering};
use std::sync::{Arc, Mutex};

use safimic_audio::engine::{AudioEngine, EngineConfig, EngineSnapshot, ProcessorFactory};
use safimic_audio::CpalBackend;
use safimic_core::{
    AudioFrame, ChainConfig, DenoiseConfig, DenoiseEngine, Denoiser, DspChain, Preset, RnnNoise,
    SAMPLE_RATE,
};
use safimic_dfn::DeepFilterNet;
use serde::{Deserialize, Serialize};
use tauri::menu::{Menu, MenuItem};
use tauri::tray::TrayIconBuilder;
use tauri::{AppHandle, Emitter, Manager, State};

/// Persisted user settings (`settings.json` in the app config directory).
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub config: ChainConfig,
    pub input_device: Option<String>,
    pub output_device: Option<String>,
    pub language: String,
    pub theme: String,
    pub virtual_mic: bool,
    pub first_run_done: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            config: ChainConfig::from_preset(Preset::Meeting),
            input_device: None,
            output_device: None,
            language: "en".to_string(),
            theme: "dark".to_string(),
            virtual_mic: true,
            first_run_done: false,
        }
    }
}

/// Values read by the UI meters, written by the audio worker.
#[derive(Default)]
struct Monitor {
    in_peak: AtomicU32,
    out_peak: AtomicU32,
    /// 0 = processed only, 1 = dry only, 2 = alternate dry/processed.
    mode: AtomicU8,
}

#[derive(Default)]
struct AppState {
    settings: Mutex<Settings>,
    engine: Mutex<Option<AudioEngine>>,
    /// Serializes start/stop/restart between UI commands and the tray/device monitor.
    lifecycle: Mutex<()>,
    monitor: Arc<Monitor>,
    #[cfg(target_os = "linux")]
    virtual_mic: Mutex<Option<safimic_audio::pipewire::VirtualMic>>,
}

#[derive(Serialize)]
struct Devices {
    inputs: Vec<String>,
    outputs: Vec<String>,
}

#[derive(Serialize)]
struct StatsJson {
    captured_frames: u64,
    played_frames: u64,
    capture_overflows: u64,
    playback_overflows: u64,
    playback_underruns: u64,
    processed_blocks: u64,
    device_errors: u64,
}

impl From<EngineSnapshot> for StatsJson {
    fn from(s: EngineSnapshot) -> Self {
        Self {
            captured_frames: s.captured_frames,
            played_frames: s.played_frames,
            capture_overflows: s.capture_overflows,
            playback_overflows: s.playback_overflows,
            playback_underruns: s.playback_underruns,
            processed_blocks: s.processed_blocks,
            device_errors: s.device_errors,
        }
    }
}

#[derive(Serialize)]
struct Status {
    running: bool,
    stats: StatsJson,
    in_peak: f32,
    out_peak: f32,
    mode: u8,
}

impl Default for Status {
    fn default() -> Self {
        Self {
            running: false,
            stats: StatsJson::from(EngineSnapshot::default()),
            in_peak: 0.0,
            out_peak: 0.0,
            mode: 0,
        }
    }
}

#[derive(Serialize)]
struct VirtualMicInfo {
    available: bool,
    created: bool,
    name: String,
    detail: String,
    platform: String,
}

fn make_denoiser(config: &DenoiseConfig) -> Box<dyn Denoiser> {
    match config.engine {
        DenoiseEngine::DeepFilterNet => {
            match DeepFilterNet::with_attenuation(config.attenuation_db) {
                Ok(denoiser) => Box::new(denoiser),
                Err(e) => {
                    eprintln!("warning: {e}; falling back to RNNoise");
                    Box::new(RnnNoise::new())
                }
            }
        }
        DenoiseEngine::RnnNoise => Box::new(RnnNoise::new()),
    }
}

fn peak(samples: &[f32]) -> f32 {
    samples.iter().fold(0.0f32, |m, s| m.max(s.abs()))
}

/// Builds the processor factory: the DSP chain is created on the audio worker.
fn chain_factory(config: ChainConfig, monitor: Arc<Monitor>) -> ProcessorFactory {
    Box::new(move || {
        let mut chain = DspChain::from_config_with_denoiser(&config, make_denoiser);
        let mut frame = AudioFrame::silent(0);
        let mut dry: Vec<f32> = Vec::new();
        let mut ab_samples = 0usize;
        let segment = (1.5 * SAMPLE_RATE as f32) as usize;
        Box::new(move |block: &mut [f32]| {
            let in_peak = peak(block);
            dry.clear();
            dry.extend_from_slice(block);
            if frame.len() != block.len() {
                frame = AudioFrame::silent(block.len());
            }
            frame.samples_mut().copy_from_slice(block);
            chain.process(&mut frame);
            let processed = frame.samples();
            monitor.in_peak.store(in_peak.to_bits(), Ordering::Relaxed);
            monitor
                .out_peak
                .store(peak(processed).to_bits(), Ordering::Relaxed);
            match monitor.mode.load(Ordering::Relaxed) {
                1 => block.copy_from_slice(&dry),
                2 => {
                    ab_samples += block.len();
                    if (ab_samples / segment) % 2 == 1 {
                        block.copy_from_slice(&dry);
                    } else {
                        block.copy_from_slice(processed);
                    }
                }
                _ => block.copy_from_slice(processed),
            }
        })
    })
}

fn settings_path(app: &AppHandle) -> Result<std::path::PathBuf, String> {
    let dir = app.path().app_config_dir().map_err(|e| e.to_string())?;
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    Ok(dir.join("settings.json"))
}

fn persist(app: &AppHandle, settings: &Settings) -> Result<(), String> {
    let path = settings_path(app)?;
    let text = serde_json::to_string_pretty(settings).map_err(|e| e.to_string())?;
    std::fs::write(path, text).map_err(|e| e.to_string())
}

/// Appends one line to `safimic.log` next to the settings file.
fn log(app: &AppHandle, message: &str) {
    eprintln!("{message}");
    let Ok(path) = settings_path(app) else { return };
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    if let Ok(mut file) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path.with_file_name("safimic.log"))
    {
        use std::io::Write;
        let _ = writeln!(file, "{stamp} {message}");
    }
}

fn load_settings(app: &AppHandle) -> Settings {
    settings_path(app)
        .ok()
        .and_then(|path| std::fs::read_to_string(path).ok())
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_default()
}

#[tauri::command]
fn list_devices() -> Devices {
    let mut inputs = Vec::new();
    let mut outputs = Vec::new();
    for line in safimic_audio::list_devices() {
        if let Some(name) = line.strip_prefix("input:  ") {
            inputs.push(name.to_string());
        } else if let Some(name) = line.strip_prefix("output: ") {
            outputs.push(name.to_string());
        }
    }
    Devices { inputs, outputs }
}

#[tauri::command]
fn get_settings(app: AppHandle) -> Settings {
    load_settings(&app)
}

#[tauri::command]
fn save_settings(app: AppHandle, settings: Settings) -> Result<(), String> {
    persist(&app, &settings)
}

fn start_with(state: &AppState, settings: &Settings) -> Result<(), String> {
    let _lifecycle = state.lifecycle.lock().map_err(|e| e.to_string())?;
    {
        let engine = state.engine.lock().map_err(|e| e.to_string())?;
        if engine.is_some() {
            return Ok(());
        }
    }
    #[cfg(target_os = "linux")]
    let output = {
        let mut virtual_mic = state.virtual_mic.lock().map_err(|e| e.to_string())?;
        if settings.virtual_mic {
            if virtual_mic.is_none() {
                let mic = safimic_audio::pipewire::VirtualMic::create(Box::new(
                    safimic_audio::pipewire::ShellRunner::default(),
                ))
                .map_err(|e| format!("cannot create the virtual microphone: {e}"))?;
                *virtual_mic = Some(mic);
            }
            // The engine plays into the default device; VirtualMic made the
            // SafiMic sink the default and restores the old one on close.
            None
        } else {
            *virtual_mic = None;
            settings.output_device.clone()
        }
    };
    #[cfg(not(target_os = "linux"))]
    let output = settings.output_device.clone();

    let backend = CpalBackend::with_devices(settings.input_device.clone(), output);
    let factory = chain_factory(settings.config.clone(), state.monitor.clone());
    let engine =
        AudioEngine::start(backend, EngineConfig::default(), factory).map_err(|e| e.to_string())?;
    *state.engine.lock().map_err(|e| e.to_string())? = Some(engine);
    Ok(())
}

fn stop_with(state: &AppState) -> Result<(), String> {
    let _lifecycle = state.lifecycle.lock().map_err(|e| e.to_string())?;
    let engine = state.engine.lock().map_err(|e| e.to_string())?.take();
    if let Some(engine) = engine {
        engine.stop();
    }
    #[cfg(target_os = "linux")]
    {
        *state.virtual_mic.lock().map_err(|e| e.to_string())? = None;
    }
    Ok(())
}

#[tauri::command]
fn start_engine(
    app: AppHandle,
    state: State<'_, AppState>,
    settings: Settings,
) -> Result<(), String> {
    start_with(&state, &settings)?;
    log(
        &app,
        &format!(
            "engine started (input {:?}, output {:?}, virtual mic {})",
            settings.input_device, settings.output_device, settings.virtual_mic
        ),
    );
    *state.settings.lock().map_err(|e| e.to_string())? = settings.clone();
    persist(&app, &settings)
}

#[tauri::command]
fn stop_engine(app: AppHandle, state: State<'_, AppState>) -> Result<(), String> {
    stop_with(&state)?;
    log(&app, "engine stopped");
    Ok(())
}

#[tauri::command]
fn restart_engine(
    app: AppHandle,
    state: State<'_, AppState>,
    settings: Settings,
) -> Result<(), String> {
    {
        let _lifecycle = state.lifecycle.lock().map_err(|e| e.to_string())?;
        let engine = state.engine.lock().map_err(|e| e.to_string())?.take();
        if let Some(engine) = engine {
            engine.stop();
        }
        #[cfg(target_os = "linux")]
        {
            *state.virtual_mic.lock().map_err(|e| e.to_string())? = None;
        }
    }
    start_with(&state, &settings)?;
    *state.settings.lock().map_err(|e| e.to_string())? = settings.clone();
    persist(&app, &settings)
}

#[tauri::command]
fn engine_status(state: State<'_, AppState>) -> Status {
    let engine = match state.engine.lock() {
        Ok(engine) => engine,
        Err(_) => return Status::default(),
    };
    let stats = engine.as_ref().map(|e| e.stats()).unwrap_or_default();
    Status {
        running: engine.is_some(),
        stats: StatsJson::from(stats),
        in_peak: f32::from_bits(state.monitor.in_peak.load(Ordering::Relaxed)),
        out_peak: f32::from_bits(state.monitor.out_peak.load(Ordering::Relaxed)),
        mode: state.monitor.mode.load(Ordering::Relaxed),
    }
}

#[tauri::command]
fn set_monitor_mode(state: State<'_, AppState>, mode: u8) -> Result<(), String> {
    state.monitor.mode.store(mode.min(2), Ordering::Relaxed);
    Ok(())
}

#[tauri::command]
fn apply_preset(
    app: AppHandle,
    state: State<'_, AppState>,
    preset: String,
) -> Result<ChainConfig, String> {
    let preset = match preset.as_str() {
        "meeting" => Preset::Meeting,
        "gaming" => Preset::Gaming,
        "podcast" => Preset::Podcast,
        "noisy-room" => Preset::NoisyRoom,
        other => return Err(format!("unknown preset: {other}")),
    };
    let config = ChainConfig::from_preset(preset);
    let mut settings = state.settings.lock().map_err(|e| e.to_string())?;
    settings.config = config.clone();
    persist(&app, &settings)?;
    Ok(config)
}

#[tauri::command]
fn set_stage(
    app: AppHandle,
    state: State<'_, AppState>,
    name: String,
    enabled: bool,
) -> Result<ChainConfig, String> {
    let mut settings = state.settings.lock().map_err(|e| e.to_string())?;
    if !settings.config.set_stage(&name, enabled) {
        return Err(format!("unknown stage: {name}"));
    }
    let config = settings.config.clone();
    persist(&app, &settings)?;
    Ok(config)
}

#[tauri::command]
fn set_strength(
    app: AppHandle,
    state: State<'_, AppState>,
    value: u8,
) -> Result<ChainConfig, String> {
    let mut settings = state.settings.lock().map_err(|e| e.to_string())?;
    settings.config.strength = value.min(100);
    let config = settings.config.clone();
    persist(&app, &settings)?;
    Ok(config)
}

#[tauri::command]
fn virtual_mic_info(state: State<'_, AppState>) -> VirtualMicInfo {
    let platform = std::env::consts::OS.to_string();
    #[cfg(target_os = "linux")]
    {
        let runner = safimic_audio::pipewire::ShellRunner::default();
        let available = safimic_audio::pipewire::server_running(&runner);
        let created = state
            .virtual_mic
            .lock()
            .map(|mic| mic.is_some())
            .unwrap_or(false);
        VirtualMicInfo {
            available,
            created,
            name: safimic_audio::pipewire::SOURCE_NAME.replace('_', " "),
            detail: if available {
                "PipeWire is running; SafiMic will create the virtual microphone when you turn it on."
                    .to_string()
            } else {
                "PipeWire/PulseAudio is not reachable (is pactl installed?). Install pipewire-pulse and try again."
                    .to_string()
            },
            platform,
        }
    }
    #[cfg(not(target_os = "linux"))]
    {
        let devices = list_devices();
        let playback = safimic_audio::virtual_device::find_playback(&devices.outputs);
        let recording = safimic_audio::virtual_device::find_recording(&devices.inputs);
        let available = playback.is_some() && recording.is_some();
        let detail = match (playback, recording) {
            (Some(_), Some(rec)) => format!("Applications should record from {}.", rec.name),
            _ => safimic_audio::virtual_device::DriverKind::VirtualAudioDriver
                .setup_hint()
                .to_string(),
        };
        VirtualMicInfo {
            available,
            created: false,
            name: recording
                .map(|r| r.name)
                .unwrap_or_else(|| "SafiMic Microphone".to_string()),
            detail,
            platform,
        }
    }
}

/// Watches the engine counters and restarts the audio engine when a device
/// disappears (an unplugged microphone or speaker bumps `device_errors`).
fn monitor_devices(app: AppHandle) {
    let mut last_errors = 0u64;
    loop {
        std::thread::sleep(std::time::Duration::from_secs(1));
        let state = app.state::<AppState>();
        let (running, errors) = {
            let Ok(engine) = state.engine.lock() else {
                continue;
            };
            match engine.as_ref() {
                Some(engine) => (true, engine.stats().device_errors),
                None => (false, 0),
            }
        };
        if !running {
            last_errors = 0;
            continue;
        }
        if errors > last_errors {
            let settings = state.settings.lock().map(|s| s.clone()).unwrap_or_default();
            log(&app, "audio device lost; restarting the engine");
            {
                let Ok(_lifecycle) = state.lifecycle.lock() else {
                    continue;
                };
                let engine = state.engine.lock().ok().and_then(|mut e| e.take());
                if let Some(engine) = engine {
                    engine.stop();
                }
            }
            std::thread::sleep(std::time::Duration::from_millis(500));
            match start_with(&state, &settings) {
                Ok(()) => {
                    log(&app, "engine restarted after the device change");
                    let _ = app.emit("device-restarted", ());
                }
                Err(e) => {
                    log(&app, &format!("cannot restart the engine: {e}"));
                    let _ = app.emit("device-lost", e);
                }
            }
            last_errors = 0;
        } else {
            last_errors = errors;
        }
    }
}

/// Runs the Tauri application.
pub fn run() {
    tauri::Builder::default()
        .manage(AppState::default())
        .setup(|app| {
            let toggle = MenuItem::with_id(app, "toggle", "Turn on/off", true, None::<&str>)?;
            let show = MenuItem::with_id(app, "show", "Show window", true, None::<&str>)?;
            let quit = MenuItem::with_id(app, "quit", "Quit SafiMic", true, None::<&str>)?;
            let menu = Menu::with_items(app, &[&toggle, &show, &quit])?;
            let mut builder = TrayIconBuilder::new()
                .menu(&menu)
                .show_menu_on_left_click(true)
                .on_menu_event(|app, event| match event.id.as_ref() {
                    "quit" => app.exit(0),
                    "show" => {
                        if let Some(window) = app.get_webview_window("main") {
                            let _ = window.show();
                            let _ = window.set_focus();
                        }
                    }
                    "toggle" => {
                        let _ = app.emit("tray-toggle", ());
                    }
                    _ => {}
                });
            if let Some(icon) = app.default_window_icon() {
                builder = builder.icon(icon.clone());
            }
            builder.build(app)?;
            let handle = app.handle().clone();
            std::thread::spawn(move || monitor_devices(handle));
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            list_devices,
            get_settings,
            save_settings,
            start_engine,
            stop_engine,
            restart_engine,
            engine_status,
            set_monitor_mode,
            apply_preset,
            set_stage,
            set_strength,
            virtual_mic_info
        ])
        .run(tauri::generate_context!())
        .expect("error while running SafiMic");
}
