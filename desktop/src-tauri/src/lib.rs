//! SafiMic desktop app: Tauri commands around the real-time audio engine.

use std::sync::atomic::{AtomicU32, AtomicU8, Ordering};
use std::sync::{Arc, Mutex};

use safimic_audio::engine::{AudioEngine, EngineConfig, EngineSnapshot, ProcessorFactory};
use safimic_audio::{CpalBackend, PhoneBackend};
use safimic_core::{
    AudioFrame, ChainConfig, DenoiseConfig, DenoiseEngine, Denoiser, DspChain, Preset, RnnNoise,
    SAMPLE_RATE,
};
use safimic_dfn::DeepFilterNet;
use safimic_net::{usb, Identity, LinkStatsSnapshot, PairingInfo, PhoneServer, DEFAULT_PORT};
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
    /// Audio input: `mic` (local microphone) or `phone`.
    pub source: String,
    /// TCP port of the phone link.
    pub phone_port: u16,
    /// Pair over USB (`adb reverse`) instead of Wi-Fi.
    pub phone_usb: bool,
    /// Preferred LAN address for the pairing QR code (empty = auto-detect).
    pub phone_host: String,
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
            source: "mic".to_string(),
            phone_port: DEFAULT_PORT,
            phone_usb: false,
            phone_host: String::new(),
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
    phone: Mutex<Option<PhoneRuntime>>,
}

/// A running phone link plus what the UI needs to show its QR code.
struct PhoneRuntime {
    server: PhoneServer,
    pairing: PairingInfo,
    identity: Identity,
    usb: bool,
    qr_svg: String,
    /// Last USB/adb outcome, shown in the UI.
    detail: String,
    /// Authorized adb devices at the time the link started.
    adb_devices: Vec<String>,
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

/// Directory holding the settings, log and phone pairing files.
fn config_dir(app: &AppHandle) -> Result<std::path::PathBuf, String> {
    let dir = app.path().app_config_dir().map_err(|e| e.to_string())?;
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    Ok(dir)
}

/// The machine name shown on the phone.
fn hostname() -> String {
    std::fs::read_to_string("/etc/hostname")
        .ok()
        .map(|name| name.trim().to_string())
        .filter(|name| !name.is_empty())
        .or_else(|| std::env::var("COMPUTERNAME").ok())
        .or_else(|| std::env::var("HOSTNAME").ok())
        .unwrap_or_else(|| "SafiMic desktop".to_string())
}

/// Loads the TLS identity, creating it on the first run.
fn load_or_create_identity(app: &AppHandle) -> Result<Identity, String> {
    let dir = config_dir(app)?;
    let cert = dir.join("phone-identity.pem");
    let key = dir.join("phone-identity.key");
    if let (Ok(cert), Ok(key)) = (
        std::fs::read_to_string(&cert),
        std::fs::read_to_string(&key),
    ) {
        if let Ok(identity) = Identity::from_pem(&cert, &key) {
            return Ok(identity);
        }
    }
    let identity = Identity::generate(&["localhost".to_string(), "safimic.local".to_string()])?;
    let (cert_pem, key_pem) = identity.to_pem();
    std::fs::write(&cert, cert_pem).map_err(|e| e.to_string())?;
    std::fs::write(&key, key_pem).map_err(|e| e.to_string())?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&key, std::fs::Permissions::from_mode(0o600));
    }
    Ok(identity)
}

/// Loads the pairing token, creating it on the first run.
fn load_or_create_pairing(app: &AppHandle) -> Result<PairingInfo, String> {
    let path = config_dir(app)?.join("phone-pairing.json");
    if let Ok(text) = std::fs::read_to_string(&path) {
        if let Ok(pairing) = serde_json::from_str::<PairingInfo>(&text) {
            return Ok(pairing);
        }
    }
    let pairing = PairingInfo::generate("127.0.0.1", DEFAULT_PORT, String::new(), hostname());
    save_pairing(app, &pairing)?;
    Ok(pairing)
}

fn save_pairing(app: &AppHandle, pairing: &PairingInfo) -> Result<(), String> {
    let path = config_dir(app)?.join("phone-pairing.json");
    let text = serde_json::to_string_pretty(pairing).map_err(|e| e.to_string())?;
    std::fs::write(&path, text).map_err(|e| e.to_string())?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600));
    }
    Ok(())
}

/// The address the phone should connect to for the chosen transport: the
/// user's picked LAN address when set, otherwise the best auto-detected one.
fn pairing_host(usb: bool, preferred: &str) -> String {
    if usb {
        return "127.0.0.1".to_string();
    }
    if !preferred.is_empty()
        && safimic_net::local_addresses()
            .iter()
            .any(|a| a == preferred)
    {
        return preferred.to_string();
    }
    safimic_net::primary_address().unwrap_or_else(|| "127.0.0.1".to_string())
}

/// Creates the Linux virtual microphone if enabled, drops it if disabled.
/// The device must exist whenever the app runs (tray included), not only
/// while the engine processes audio — otherwise it vanishes from the
/// system's recording settings the moment the user presses stop.
#[cfg(target_os = "linux")]
fn ensure_virtual_mic(state: &AppState, enabled: bool) -> Result<(), String> {
    let mut guard = state.virtual_mic.lock().map_err(|e| e.to_string())?;
    if enabled {
        if guard.is_none() {
            let mic = safimic_audio::pipewire::VirtualMic::create(Box::new(
                safimic_audio::pipewire::ShellRunner::default(),
            ))
            .map_err(|e| format!("cannot create the virtual microphone: {e}"))?;
            *guard = Some(mic);
        }
    } else {
        *guard = None;
    }
    Ok(())
}

#[cfg(not(target_os = "linux"))]
fn ensure_virtual_mic(_state: &AppState, _enabled: bool) -> Result<(), String> {
    Ok(())
}

/// Starts (or restarts) the phone link for the given transport.
fn start_phone(
    app: &AppHandle,
    state: &AppState,
    port: u16,
    usb: bool,
    preferred_host: &str,
) -> Result<PhoneInfo, String> {
    let mut guard = state.phone.lock().map_err(|e| e.to_string())?;
    let chosen_host = pairing_host(usb, preferred_host);
    let restart = match guard.as_ref() {
        Some(runtime) => {
            runtime.usb != usb
                || runtime.server.port() != port
                || runtime.pairing.host != chosen_host
        }
        None => true,
    };
    if restart {
        if let Some(old) = guard.take() {
            if old.usb {
                let _ = usb::adb_reverse_remove(&usb::SystemRunner, old.server.port());
            }
            drop(old);
        }
        let identity = load_or_create_identity(app)?;
        let mut pairing = load_or_create_pairing(app)?;
        let server = PhoneServer::start(&identity, pairing.token.clone(), port)?;
        pairing.host = chosen_host;
        pairing.port = server.port();
        pairing.fingerprint = identity.fingerprint();
        pairing.name = hostname();
        save_pairing(app, &pairing)?;
        let qr_svg = safimic_net::qr_svg(&pairing.to_uri())?;
        let mut detail = "Wi-Fi mode.".to_string();
        #[cfg(windows)]
        if !usb {
            // Best effort: an elevated run adds the inbound rule silently;
            // otherwise tell the user exactly what to allow.
            let rule = std::process::Command::new("netsh")
                .args([
                    "advfirewall",
                    "firewall",
                    "add",
                    "rule",
                    &format!(
                        "name=SafiMic phone link dir=in action=allow protocol=TCP localport={port}"
                    ),
                ])
                .output();
            match rule {
                Ok(out) if out.status.success() => {}
                _ => detail.push_str(&format!(
                    " If the phone cannot connect, allow SafiMic through Windows Firewall \
                     (inbound TCP port {port})."
                )),
            }
        }
        let mut adb_devices = Vec::new();
        if usb {
            match usb::adb_reverse(&usb::SystemRunner, server.port()) {
                Ok(()) => {
                    detail = format!(
                        "USB ready: adb reverse tcp:{} tcp:{}.",
                        server.port(),
                        server.port()
                    );
                    adb_devices = usb::adb_devices(&usb::SystemRunner).unwrap_or_default();
                }
                Err(e) => detail = format!("USB failed: {e}"),
            }
        }
        *guard = Some(PhoneRuntime {
            server,
            pairing,
            identity,
            usb,
            qr_svg,
            detail,
            adb_devices,
        });
    }
    let settings = state.settings.lock().map(|s| s.clone()).unwrap_or_default();
    Ok(phone_snapshot(guard.as_ref(), &settings))
}

fn stop_phone(state: &AppState) -> PhoneInfo {
    if let Ok(mut guard) = state.phone.lock() {
        if let Some(runtime) = guard.take() {
            if runtime.usb {
                let _ = usb::adb_reverse_remove(&usb::SystemRunner, runtime.server.port());
            }
            drop(runtime);
        }
    }
    let settings = state.settings.lock().map(|s| s.clone()).unwrap_or_default();
    phone_snapshot(None, &settings)
}

/// What the phone panel shows.
#[derive(Serialize)]
struct PhoneInfo {
    running: bool,
    port: u16,
    usb: bool,
    connected: bool,
    client: Option<String>,
    address: Option<String>,
    buffered_ms: f32,
    stats: LinkStatsSnapshot,
    qr_svg: String,
    uri: String,
    detail: String,
    adb_available: bool,
    adb_devices: Vec<String>,
}

fn phone_snapshot(runtime: Option<&PhoneRuntime>, settings: &Settings) -> PhoneInfo {
    match runtime {
        Some(runtime) => {
            let status = runtime.server.status();
            PhoneInfo {
                running: true,
                port: runtime.server.port(),
                usb: runtime.usb,
                connected: status.connected,
                client: status.client,
                address: status.address,
                buffered_ms: status.buffered_ms,
                stats: status.stats,
                qr_svg: runtime.qr_svg.clone(),
                uri: runtime.pairing.to_uri(),
                detail: runtime.detail.clone(),
                adb_available: !runtime.adb_devices.is_empty()
                    || usb::adb_available(&usb::SystemRunner),
                adb_devices: runtime.adb_devices.clone(),
            }
        }
        None => PhoneInfo {
            running: false,
            port: settings.phone_port,
            usb: settings.phone_usb,
            connected: false,
            client: None,
            address: None,
            buffered_ms: 0.0,
            stats: LinkStatsSnapshot::default(),
            qr_svg: String::new(),
            uri: String::new(),
            detail: String::new(),
            adb_available: usb::adb_available(&usb::SystemRunner),
            adb_devices: Vec::new(),
        },
    }
}

#[tauri::command]
fn phone_start(
    app: AppHandle,
    state: State<'_, AppState>,
    usb_mode: bool,
) -> Result<PhoneInfo, String> {
    let (port, phone_host) = {
        let mut settings = state.settings.lock().map_err(|e| e.to_string())?;
        settings.phone_usb = usb_mode;
        persist(&app, &settings)?;
        (settings.phone_port, settings.phone_host.clone())
    };
    let info = start_phone(&app, &state, port, usb_mode, &phone_host)?;
    log(
        &app,
        &format!("phone link started (usb: {usb_mode}, port {port})"),
    );
    Ok(info)
}

#[tauri::command]
fn phone_stop(app: AppHandle, state: State<'_, AppState>) -> PhoneInfo {
    log(&app, "phone link stopped");
    stop_phone(&state)
}

/// LAN addresses the pairing QR code can point at, best candidate first.
#[tauri::command]
fn phone_addresses() -> Vec<String> {
    safimic_net::local_addresses()
}

#[tauri::command]
fn phone_info(state: State<'_, AppState>) -> PhoneInfo {
    let settings = state.settings.lock().map(|s| s.clone()).unwrap_or_default();
    let guard = state.phone.lock().ok();
    phone_snapshot(guard.as_ref().and_then(|g| g.as_ref()), &settings)
}

#[tauri::command]
fn phone_new_pairing(app: AppHandle, state: State<'_, AppState>) -> Result<PhoneInfo, String> {
    let (port, usb, phone_host) = {
        let settings = state.settings.lock().map_err(|e| e.to_string())?;
        (
            settings.phone_port,
            settings.phone_usb,
            settings.phone_host.clone(),
        )
    };
    let identity = match state
        .phone
        .lock()
        .ok()
        .and_then(|g| g.as_ref().map(|r| r.identity.clone()))
    {
        Some(identity) => identity,
        None => load_or_create_identity(&app)?,
    };
    let pairing = PairingInfo::generate(
        pairing_host(usb, &phone_host),
        port,
        identity.fingerprint(),
        hostname(),
    );
    save_pairing(&app, &pairing)?;
    stop_phone(&state);
    let info = start_phone(&app, &state, port, usb, &phone_host)?;
    log(&app, "new pairing code generated");
    Ok(info)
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
fn save_settings(
    app: AppHandle,
    state: State<'_, AppState>,
    settings: Settings,
) -> Result<(), String> {
    let previous = load_settings(&app);
    persist(&app, &settings)?;
    *state.settings.lock().map_err(|e| e.to_string())? = settings.clone();
    #[cfg(target_os = "linux")]
    if previous.virtual_mic != settings.virtual_mic {
        let running = state.engine.lock().map(|e| e.is_some()).unwrap_or(false);
        if running {
            // The output route changes with the toggle, so restart cleanly.
            {
                let _lifecycle = state.lifecycle.lock().map_err(|e| e.to_string())?;
                let engine = state.engine.lock().map_err(|e| e.to_string())?.take();
                if let Some(engine) = engine {
                    engine.stop();
                }
            }
            start_with(&app, &state, &settings)?;
        } else {
            ensure_virtual_mic(&state, settings.virtual_mic)?;
        }
        log(
            &app,
            &format!(
                "virtual microphone {}",
                if settings.virtual_mic {
                    "enabled"
                } else {
                    "disabled"
                }
            ),
        );
    }
    #[cfg(not(target_os = "linux"))]
    let _ = previous;
    Ok(())
}

fn start_with(app: &AppHandle, state: &AppState, settings: &Settings) -> Result<(), String> {
    let _lifecycle = state.lifecycle.lock().map_err(|e| e.to_string())?;
    {
        let engine = state.engine.lock().map_err(|e| e.to_string())?;
        if engine.is_some() {
            return Ok(());
        }
    }
    #[cfg(target_os = "linux")]
    let output = {
        ensure_virtual_mic(state, settings.virtual_mic)?;
        if settings.virtual_mic {
            // The engine plays into the default device; VirtualMic made the
            // SafiMic sink the default and restores the old one on close.
            None
        } else {
            settings.output_device.clone()
        }
    };
    #[cfg(not(target_os = "linux"))]
    let output = if settings.virtual_mic {
        if let Some(chosen) = settings.output_device.clone().filter(|n| !n.is_empty()) {
            Some(chosen)
        } else {
            // Route audio into the virtual driver's speaker so apps can record
            // from its microphone endpoint. Without this the "virtual mic"
            // toggle did nothing on Windows.
            let devices = list_devices();
            safimic_audio::virtual_device::find_playback(&devices.outputs)
                .map(|d| d.name)
                .or(settings.output_device.clone())
        }
    } else {
        settings.output_device.clone()
    };

    let phone_source = if settings.source == "phone" {
        start_phone(
            app,
            state,
            settings.phone_port,
            settings.phone_usb,
            &settings.phone_host,
        )?;
        state
            .phone
            .lock()
            .map_err(|e| e.to_string())?
            .as_ref()
            .map(|runtime| runtime.server.source())
    } else {
        None
    };
    let factory = chain_factory(settings.config.clone(), state.monitor.clone());
    let engine = if let Some(source) = phone_source {
        AudioEngine::start(
            PhoneBackend::new(source, output),
            EngineConfig::default(),
            factory,
        )
    } else {
        let backend = CpalBackend::with_devices(settings.input_device.clone(), output);
        AudioEngine::start(backend, EngineConfig::default(), factory)
    }
    .map_err(|e| e.to_string())?;
    *state.engine.lock().map_err(|e| e.to_string())? = Some(engine);
    Ok(())
}

fn stop_with(state: &AppState) -> Result<(), String> {
    let _lifecycle = state.lifecycle.lock().map_err(|e| e.to_string())?;
    let engine = state.engine.lock().map_err(|e| e.to_string())?.take();
    if let Some(engine) = engine {
        engine.stop();
    }
    // The virtual microphone deliberately stays alive while the app runs
    // (tray included) so it remains selectable in other apps' settings
    // even with the cleaning engine stopped.
    Ok(())
}

#[tauri::command]
fn start_engine(
    app: AppHandle,
    state: State<'_, AppState>,
    settings: Settings,
) -> Result<(), String> {
    start_with(&app, &state, &settings)?;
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
        // Keep the virtual microphone across restarts; start_with re-ensures it.
    }
    start_with(&app, &state, &settings)?;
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

#[derive(Serialize)]
struct DiagCheck {
    id: String,
    ok: bool,
    detail: String,
    fix: String,
}

#[derive(Serialize)]
struct DiagReport {
    checks: Vec<DiagCheck>,
    text: String,
}

fn diag(id: &str, ok: bool, detail: impl Into<String>, fix: impl Into<String>) -> DiagCheck {
    DiagCheck {
        id: id.to_string(),
        ok,
        detail: detail.into(),
        fix: fix.into(),
    }
}

fn local_log_path(app: &AppHandle) -> Option<std::path::PathBuf> {
    settings_path(app)
        .ok()
        .map(|p| p.with_file_name("safimic.log"))
}

#[tauri::command]
fn open_logs_folder(app: AppHandle) -> Result<String, String> {
    let path = config_dir(&app)?;
    #[cfg(target_os = "linux")]
    {
        let _ = std::process::Command::new("xdg-open").arg(&path).spawn();
    }
    #[cfg(target_os = "windows")]
    {
        let _ = std::process::Command::new("explorer").arg(&path).spawn();
    }
    #[cfg(target_os = "macos")]
    {
        let _ = std::process::Command::new("open").arg(&path).spawn();
    }
    Ok(path.display().to_string())
}

#[tauri::command]
fn diagnostics_report(app: AppHandle, state: State<'_, AppState>) -> DiagReport {
    let mut checks: Vec<DiagCheck> = Vec::new();
    let settings = state.settings.lock().map(|s| s.clone()).unwrap_or_default();
    let running = state.engine.lock().map(|e| e.is_some()).unwrap_or(false);

    // Audio backend / devices.
    let devices = list_devices();
    checks.push(diag(
        "audio_backend",
        !devices.inputs.is_empty() || !devices.outputs.is_empty(),
        format!("{} input(s), {} output(s)", devices.inputs.len(), devices.outputs.len()),
        "Check that your audio system is running (PipeWire/PulseAudio on Linux, audio service on Windows).",
    ));

    // Virtual mic / driver.
    #[cfg(target_os = "linux")]
    {
        let runner = safimic_audio::pipewire::ShellRunner::default();
        let server = safimic_audio::pipewire::server_running(&runner);
        let pipewire = safimic_audio::pipewire::is_pipewire(&runner);
        checks.push(diag(
            "audio_server",
            server,
            if pipewire { "PipeWire is running (PulseAudio compatible)." } else if server { "PulseAudio is running." } else { "No PipeWire/PulseAudio server found." }.to_string(),
            "Install pipewire-pulse and pulseaudio-utils, then log out/in: sudo apt install pipewire-pulse pulseaudio-utils",
        ));
        let source_ok =
            safimic_audio::pipewire::source_exists(&runner, safimic_audio::pipewire::SOURCE_NAME);
        checks.push(diag(
            "virtual_mic_source",
            source_ok,
            if source_ok { format!("{} source is visible to apps.", safimic_audio::pipewire::SOURCE_NAME.replace('_', " ")) } else { "SafiMic Microphone source not found.".to_string() },
            "Turn Virtual microphone on in SafiMic settings, then restart SafiMic. If it still fails, check that pactl is installed.",
        ));
    }
    #[cfg(not(target_os = "linux"))]
    {
        let playback = safimic_audio::virtual_device::find_playback(&devices.outputs);
        let recording = safimic_audio::virtual_device::find_recording(&devices.inputs);
        checks.push(diag(
            "virtual_driver",
            playback.is_some() && recording.is_some(),
            match (&playback, &recording) {
                (Some(p), Some(r)) => format!("Driver output: {}; recording endpoint: {}", p.name, r.name),
                (Some(p), None) => format!("Driver output found ({}) but recording endpoint not found.", p.name),
                _ => "No virtual audio driver detected.".to_string(),
            },
            "Install the signed Virtual Audio Driver (https://github.com/VirtualDrivers/Virtual-Audio-Driver), reboot, then select its speaker as SafiMic's output and its microphone in OBS/Discord.",
        ));
    }

    // Output routing.
    let output_name = settings
        .output_device
        .clone()
        .unwrap_or_else(|| "(system default)".to_string());
    #[cfg(target_os = "linux")]
    let output_ok = if settings.virtual_mic {
        true
    } else {
        settings.output_device.is_some() || !devices.outputs.is_empty()
    };
    #[cfg(not(target_os = "linux"))]
    let output_ok = settings.output_device.is_some()
        || safimic_audio::virtual_device::find_playback(&devices.outputs).is_some();
    checks.push(diag(
        "output_selected",
        output_ok,
        format!("Output: {output_name}; virtual mic enabled: {}", settings.virtual_mic),
        "Select an output device. On Windows, select the virtual driver's speaker (e.g. CABLE Input). On Linux, enable Virtual microphone and SafiMic routes audio automatically.",
    ));

    // Engine / input level.
    let snapshot = state
        .engine
        .lock()
        .ok()
        .and_then(|e| e.as_ref().map(|en| en.stats()));
    let in_peak = f32::from_bits(state.monitor.in_peak.load(Ordering::Relaxed));
    let out_peak = f32::from_bits(state.monitor.out_peak.load(Ordering::Relaxed));
    checks.push(diag(
        "engine",
        running,
        if running {
            format!(
                "Engine running. Input peak {:.3}, output peak {:.3}, processed blocks {}.",
                in_peak,
                out_peak,
                snapshot.map(|s| s.processed_blocks).unwrap_or(0)
            )
        } else {
            "Engine is off.".to_string()
        },
        "Press the power button to start cleaning. Speak and confirm the input meter moves.",
    ));
    checks.push(diag(
        "signal",
        !running || in_peak > 0.001,
        if !running { "Engine off (signal not checked).".to_string() } else { format!("Input peak {:.4}, output peak {:.4}.", in_peak, out_peak) },
        "Select the correct microphone input. On Linux, make sure SafiMic is not capturing its own virtual microphone.",
    ));

    // Phone link.
    let (phone_running, phone_connected, phone_detail, phone_port) = {
        let guard = state.phone.lock().ok();
        let settings_port = settings.phone_port;
        match guard.as_ref().and_then(|g| g.as_ref()) {
            Some(rt) => {
                let st = rt.server.status();
                (true, st.connected, rt.detail.clone(), rt.server.port())
            }
            None => (false, false, String::new(), settings_port),
        }
    };
    checks.push(diag(
        "phone_link",
        !settings.source.eq("phone") || phone_connected,
        if settings.source != "phone" { "Phone source not selected.".to_string() } else if phone_connected { "Phone connected.".to_string() } else if phone_running { format!("Phone link waiting on port {phone_port}. {phone_detail}") } else { "Phone source selected but link is not started.".to_string() },
        "Use the same Wi-Fi network, pick the right Computer address, allow the port through Windows Firewall, or use USB mode. If it still fails, press New code and scan again.",
    ));

    // Firewall / port bind (best-effort).
    let port_bindable = std::net::TcpListener::bind(("0.0.0.0", settings.phone_port)).is_ok()
        || std::net::TcpListener::bind(("127.0.0.1", 0)).is_ok();
    checks.push(diag(
        "network_port",
        port_bindable,
        format!("Phone port {} {}.", settings.phone_port, if port_bindable { "is available/bindable" } else { "could not be bound" }),
        "If the phone cannot connect, allow SafiMic through Windows Firewall (inbound TCP port 47820) or choose a different port.",
    ));

    // Build copyable text (redacted: no tokens, no pairing URI).
    let mut text = String::new();
    text.push_str("SafiMic diagnostics\n");
    text.push_str(&format!("version: {}\n", env!("CARGO_PKG_VERSION")));
    text.push_str(&format!(
        "os: {} {}\n",
        std::env::consts::OS,
        std::env::consts::ARCH
    ));
    text.push_str(&format!("running: {running}\n"));
    text.push_str(&format!("source: {}\n", settings.source));
    text.push_str(&format!("virtual_mic_setting: {}\n", settings.virtual_mic));
    text.push_str(&format!(
        "selected_input: {}\n",
        settings.input_device.clone().unwrap_or_default()
    ));
    text.push_str(&format!(
        "selected_output: {}\n",
        settings.output_device.clone().unwrap_or_default()
    ));
    text.push_str(&format!(
        "phone_port: {} usb: {}\n",
        settings.phone_port, settings.phone_usb
    ));
    for c in &checks {
        text.push_str(&format!(
            "- [{}] {}: {}{}\n",
            if c.ok { "OK" } else { "FAIL" },
            c.id,
            c.detail,
            if c.fix.is_empty() {
                "".to_string()
            } else {
                format!(" | fix: {}", c.fix)
            }
        ));
    }
    if let Some(log) = local_log_path(&app) {
        text.push_str(&format!("log: {}\n", log.display()));
    }
    DiagReport { checks, text }
}

#[tauri::command]
fn virtual_mic_info(_state: State<'_, AppState>) -> VirtualMicInfo {
    let platform = std::env::consts::OS.to_string();
    #[cfg(target_os = "linux")]
    {
        let runner = safimic_audio::pipewire::ShellRunner::default();
        let available = safimic_audio::pipewire::server_running(&runner);
        let created = _state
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
        let recording_name = recording
            .as_ref()
            .map(|r| r.name.clone())
            .unwrap_or_else(|| "SafiMic Microphone".to_string());
        let detail = match (playback, recording) {
            (Some(_), Some(rec)) => format!("Applications should record from {}.", rec.name),
            _ => safimic_audio::virtual_device::DriverKind::VirtualAudioDriver
                .setup_hint()
                .to_string(),
        };
        VirtualMicInfo {
            available,
            created: false,
            name: recording_name,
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
            match start_with(&app, &state, &settings) {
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
            // Create the virtual microphone up front (when enabled) so it is
            // visible in other apps' recording settings even before the
            // cleaning engine is turned on.
            let handle = app.handle().clone();
            std::thread::spawn(move || {
                let state = handle.state::<AppState>();
                let settings = load_settings(&handle);
                match ensure_virtual_mic(&state, settings.virtual_mic) {
                    Ok(()) => log(
                        &handle,
                        &format!(
                            "virtual microphone {}",
                            if settings.virtual_mic {
                                "ready"
                            } else {
                                "disabled in settings"
                            }
                        ),
                    ),
                    Err(e) => log(
                        &handle,
                        &format!("cannot create the virtual microphone: {e}"),
                    ),
                }
            });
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
            virtual_mic_info,
            diagnostics_report,
            open_logs_folder,
            phone_start,
            phone_stop,
            phone_info,
            phone_addresses,
            phone_new_pairing
        ])
        .run(tauri::generate_context!())
        .expect("error while running SafiMic");
}
