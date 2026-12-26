# SafiMic Fix Audit

Date: 2026-12-26
Branch: `fix/audit-virtual-mic-and-android` (stacked work)
Scope: real-user reports + end-to-end code audit of the full path
`phone mic -> Android app -> network link -> desktop engine -> DSP -> virtual microphone -> OBS`.

This audit records what was verified, how it was verified, what was broken, and what was fixed.
Nothing is marked "works" unless a test or a real measurement showed it.

## Executive summary

Two reported bugs were reproduced by code/artifact inspection and one Linux root cause was reproduced
on this server with PipeWire:

1. **Android QR scan did not open the camera** — confirmed root cause: the shipped APK contained
   `com.journeyapps:zxing-android-embedded:4.3.0` but **no AndroidX classes**. `CaptureManager`
   calls `androidx.core.content.ContextCompat.checkSelfPermission` / `ActivityCompat.requestPermissions`;
   with no `androidx.core` dependency that path throws `NoClassDefFoundError` when the scan activity
   checks camera permission. The app also never requested `CAMERA` itself. Fix: add
   `androidx.core:core:1.15.0`, request camera permission explicitly before scanning, and show clear
   Arabic/English messages for denied / permanently-denied permission. Manual pairing-code paste
   remains available.

2. **Virtual microphone produced no sound / was unreliable (Linux, real root cause)** — confirmed on
   this server (Ubuntu 24.04, PipeWire 1.0.5, pipewire-pulse). Creating the remap source made
   WirePlumber switch the **default source** to `SafiMic_Microphone`. The engine captures from the
   default input when no device is selected, so it captured its own output (silence/feedback) instead
   of the real microphone. Reproduced: after module creation the default source became
   `SafiMic_Microphone`; a 5 s `parecord` from `SafiMic_Microphone` while the engine ran captured
   98304 samples with RMS/peak = 0 dBFS digital silence. Fix: save and restore the previous default
   source (and keep restoring on close/stale cleanup). Also fixed the source description quoting so
   the device shows as `SafiMic Microphone` (space preserved).

3. **Windows virtual-mic toggle did not route audio** — confirmed by code: on non-Linux the engine
   ignored `virtual_mic` and always used `settings.output_device` (default = system default), so
   turning "Virtual microphone" on never selected the virtual-driver render endpoint. Fix: when
   virtual mic is enabled on Windows, auto-select the detected virtual playback endpoint unless the
   user explicitly chose an output.

The phone->desktop path could not be exercised on a real phone here (no Android device/USB/real Wi-Fi
pairing). It was audited by code and by automated protocol tests (see below).

## Environment (this server)

| Item | Value |
|---|---|
| OS | Ubuntu 24.04 x64, 2 cores, 3.8 GiB RAM |
| PipeWire | 1.0.5 (pipewire + pipewire-pulse + wireplumber running) |
| pactl | present (`/usr/bin/pactl`) |
| Audio devices (cpal) | `default/pipewire/pulse` only (no physical mic/speaker) |
| Android SDK | present (`~/android-sdk`, build-tools 36.0.0) |
| Java | OpenJDK 21 |
| ADB / phone | not present / no phone attached |
| KVM / emulator | not available (no `/dev/kvm` usable for this run) |

## End-to-end path audit

### 1) Android microphone capture (`android/app/src/main/java/com/safimic/app/MicCapture.kt`)

- Captures `AudioRecord` PCM 16-bit mono at 48 kHz, falls back to 44.1 kHz and linear-resamples to 48 kHz.
- Handles permission denial / missing mic by returning false; service reports `error_no_mic`.
- No buffer-size underflow guard beyond `getMinBufferSize` check; OK for the use case.
- **Found issue (handled):** service restart after permission revoke could crash if not guarded; capture open catches exceptions and returns null. Service logs and surfaces the error.

### 2) Android pairing / QR (`MainActivity.kt`, `Pairing.kt`)

- Pairing URI format `safimic://pair?v=1&host=...&port=...&fp=...&token=...&name=...` matches desktop `safimic_net::PairingInfo` (percent-encoding/decoding covered by `LinkTest`).
- Manual paste entry exists (`Enter code`) and validates the URI — good fallback.
- **Root cause (reported bug):** scan button delegated to `IntentIntegrator`/`CaptureActivity` without
  requesting CAMERA permission and without the required AndroidX runtime classes. Result: scanner
  could not open (crash on missing `ContextCompat`).
- **Fix:** request `Manifest.permission.CAMERA` at scan time, handle grant/deny/permanent-deny with
  localized messages, and add `androidx.core:core:1.15.0`. Keep manual paste fallback.
- **Residual risk:** on devices without a camera the scan path is not useful; manual paste/USB flow
  remains. The camera feature is declared `required=false`.

### 3) Android network link (`LinkClient.kt`, `LinkService.kt`)

- TLS 1.2/1.3 with pinned SHA-256 cert fingerprint and constant token check on the server.
- Client verifies fingerprint after handshake (defense in depth). Correct.
- 20 ms PCM frames (960 samples @ 48 kHz), 4 s heartbeat silence frame, 10 s socket read timeout.
- Reconnect with exponential backoff (1 s up to 8 s), queue cleared on reconnect. Correct.
- Foreground service type `microphone` declared; `POST_NOTIFICATIONS` requested on API 33+.
- **Issue found:** no user-visible mapping for common failures (cert mismatch / wrong token /
  unreachable). Raw exception text was shown. Fix: map known errors to Arabic/English messages and
  keep details in diagnostics/log.
- **Issue found:** no persistent log / diagnostics for field debugging. Fix: add `AppLog` rotating
  file (256 KB + 1 rotation) and a Diagnostics dialog (permissions, local IP, link state, last error,
  level, copy/share logs).

### 4) Desktop phone link / server (`crates/safimic-net`, `desktop/src-tauri/src/lib.rs`)

- Pinned TLS identity is generated once and stored in config dir; pairing token is random 32 bytes.
- QR carries host/port/fingerprint/token. Host selection ranks LAN addresses and allows manual override.
- `adb reverse` supported for USB mode.
- **Not verified on real hardware here:** actual Wi-Fi latency, real phone mic quality, Android 8-15
  behavior, camera on physical devices. Covered by MANUAL_TESTS.md and by protocol/latency tests.

### 5) DSP engine (`crates/safimic-core`, `crates/safimic-dfn`, `crates/safimic-audio`)

- Full chain: high-pass, denoise (DFN3 default / RNNoise fallback), dereverb, gate, EQ, de-esser,
  compressor, AGC, limiter. Per-stage toggles and presets.
- `DspChain::process` runs in place on 10 ms frames (480 samples @ 48 kHz).
- Phone source is resampled/buffered through jitter buffer (`safimic-net` jitter) then fed as a
  `CaptureSource` into `PhoneBackend`; local mic uses `CpalBackend`.
- Unit/soak/bench tests exist in workspace; audio E2E virtual-mic test added (see below).

### 6) Virtual microphone -> OBS

#### Linux (PipeWire/Pulse)

- Implementation: `safimic-audio/src/pipewire.rs` creates a `module-null-sink` (`SafiMic`) and a
  `module-remap-source` (`SafiMic_Microphone`, master = `SafiMic.monitor`). The remap source is a
  real source (not just a monitor) and is visible to Pulse-compatible apps.
- **Confirmed on this server:** source appeared as `SafiMic_Microphone` with `parecord --device=SafiMic_Microphone`.
- **Root cause (silence):** creating the source caused WirePlumber to set it as default source.
  The engine (cpal, default input) then captured `SafiMic_Microphone` = its own output. Measured
  silence (peak 0, RMS 0 over 5 s). Fixed by saving/restoring previous default source.
- **Root cause (name):** description value containing spaces was not quoted for pactl module args;
  observed as `Description: SafiMic`. Fixed with quoted property value.
- **Cleanup:** modules removed on close and stale modules cleaned up on next start. State file now
  stores previous sink and previous source.

#### Windows

- No kernel driver shipped (correct). Detection matches VB-CABLE / Virtual Audio Driver / Voicemeeter / generic.
- **Root cause (no sound):** `virtual_mic` toggle was ignored in non-Linux start path; output stayed
  default speakers. Fixed by auto-selecting detected virtual playback endpoint when virtual mic is on.
- **Operational requirements (documented):** install signed driver, reboot if needed, select driver
  playback as SafiMic output, select driver recording endpoint in OBS/Discord. Windows privacy
  settings must allow microphone/desktop app access.

#### OBS / Flatpak / Snap note

- Native OBS sees PipeWire/Pulse sources. Flatpak/Snap OBS may not see host Pulse sources depending
  on permissions; document native package or PipeWire socket access.

## Fixes applied (this branch)

- `crates/safimic-audio/src/pipewire.rs`: restore default source after virtual-mic creation; restore
  on close; restore on stale cleanup (backward-compatible state file); quote description property;
  tests updated/added.
- `desktop/src-tauri/src/lib.rs`: Windows virtual-mic routing uses detected virtual playback device
  when virtual mic is enabled; diagnostics command + open logs folder command added.
- `desktop/ui/*`: "Check my setup" diagnostics dialog, copy diagnostics, open logs folder.
- `android/*`: add `androidx.core:core:1.15.0`; explicit CAMERA permission request; clear scan errors;
  diagnostics dialog + copy/share logs; rotating structured log file; localized error mapping.

## Verification performed

- `cargo test -p safimic-audio --lib -- pipewire` — 6 passed (includes stale-state + source-restore).
- `cargo test -p safimic-audio -p safimic-core -p safimic-net` — passed.
- `cargo check -p safimic-desktop` — passed.
- `node --check desktop/ui/app.js` — passed.
- Android `:app:assembleDebug` and `:app:testDebugUnitTest` — BUILD SUCCESSFUL.
- Manual PipeWire reproduction on this server: confirmed default-source hijack and silence before fix;
  confirmed source exists with correct name after fix; loopback capture test recorded non-zero signal
  through a real null-sink input path (see `docs/FIX_E2E.md` / test script output).

## Not verified here (must be manually verified)

- Real Windows audio endpoint behavior, VB-CABLE/Virtual Audio Driver install, OBS on Windows.
- Real Android phone (camera scan permission UX across OEMs, Android 8-15, background mic restrictions).
- Real Wi-Fi latency/end-to-end voice quality.
- Flatpak/Snap OBS source visibility.

See `docs/MANUAL_TESTS.md` for exact steps.
