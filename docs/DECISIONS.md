# SafiMic Decisions

ADR-style log. One entry per decision; newest last. Format: date, status, context, decision, consequences.

## ADR-001 - Rust workspace with a pure core crate
2026-12-21 - Accepted
Context: The mission requires Rust for the core/desktop and forbids Python in the real-time path.
Decision: Workspace with `safimic-core` (pure DSP, no I/O), `safimic-audio` (device/virtual-mic I/O),
`safimic-net` (phone link), `safimic-cli` (offline engine), `safimic-desktop` (Tauri).
Consequences: The core is testable without hardware; platform code stays isolated; Python is
allowed only in `scripts/` for metric evaluation.

## ADR-002 - Tauri v2 instead of egui for the desktop UI
2026-12-21 - Accepted
Context: Mission asks to choose after a spike, justified by size, latency and accessibility.
Both build here (webkit2gtk-4.1 present). Audio never runs in the UI, so latency is equal.
Decision: Tauri v2 with a small vanilla TypeScript frontend.
Rationale: Arabic RTL and screen-reader accessibility are hard requirements; HTML gives both
natively, egui does not. Size stays small because the WebView is part of the OS.
Consequences: Linux needs webkit2gtk at runtime; Windows relies on WebView2 (preinstalled on 10/11).

## ADR-003 - DeepFilterNet3 primary, RNNoise fallback
2026-12-21 - Accepted
Context: DeepFilterNet 0.5.6 (2023-08-31, MIT/Apache-2.0, weights dual-licensed) is the best
open quality; the `deep_filter` crate on crates.io is stale (0.2.5, 2022) so it must be vendored.
RNNoise is tiny and cheap; `nnnoiseless` is a pure-Rust port with no C build dependency.
Decision: Vendor DeepFilterNet v0.5.6 (source + model, hashed) as the primary denoiser;
`nnnoiseless` as the always-available fallback and light mode.
Consequences: Larger repo (model ~8 MB); provenance file required; no cmake needed for RNNoise.

## ADR-004 - QR-pinned TLS 1.3 instead of Noise for the phone link
2026-12-21 - Accepted
Context: The link must be encrypted, authenticated, low-latency and cheap on Android (small APK).
Decision: TLS 1.3 with a desktop self-signed certificate; the QR carries its SHA-256 fingerprint
and a one-time token. Android uses the platform TLS stack with a pinning TrustManager; no extra
crypto library.
Consequences: No Noise implementation needed on Kotlin; certificate generation via `rcgen`;
the QR is the root of trust, so pairing UX must make shoulder surfing obvious.

## ADR-005 - Linux virtual mic through pactl/PipeWire-Pulse commands
2026-12-21 - Accepted
Context: PipeWire with PulseAudio compatibility is required; no PipeWire on the build server.
Decision: Create a null sink + remap source with `pactl` and play processed audio into the sink.
Consequences: Works on both PipeWire (pipewire-pulse) and PulseAudio; no native PipeWire headers
needed to build; cleanup must be robust (crash-safe) so the sink is not left behind.

## ADR-006 - Windows virtual mic: third-party signed driver, never our own kernel driver
2026-12-21 - Accepted
Context: Kernel drivers need Microsoft signing. Virtual Audio Driver (VirtualDrivers) is MIT and
has a SignPath-signed release (25.7.14) - but its signed INF targets Windows 11 (10.0...22000)
per upstream issue #23, so Windows 10 users may need VB-CABLE. VB-CABLE is donationware; its
licensing page allows distribution AS IS with attribution and donation visibility, but not
modification or silent rebranding.
Decision: Primary = Virtual Audio Driver, installed by the user through the vendor's package;
Fallback = VB-CABLE through the official installer. We never bundle either by default.
Consequences: The wizard must detect devices, verify signatures, and explain the installer.
Windows 10 support may depend on VB-CABLE until upstream fixes the INF.

## ADR-007 - MIT license for SafiMic
2026-12-21 - Accepted
Context: Dependencies are MIT/Apache-2.0 dual (DeepFilterNet), MIT (Virtual Audio Driver),
MPL-2.0 (VAD sample parts, not linked). Mission says free and open source, no specific license.
Decision: MIT for our code.
Consequences: Compatible with all used dependencies; third-party notices must be shipped.

## ADR-008 - 48 kHz mono internal rate
2026-12-21 - Accepted
Context: RNNoise and DeepFilterNet both operate at 48 kHz; virtual devices commonly run 48 kHz.
Decision: Process mono at 48 kHz, resample only at the edges (rubato), duplicate to stereo on output.
Consequences: One resampler location, simpler DSP, predictable latency.

## ADR-009 - Benchmark metrics may use Python
2026-12-21 - Accepted
Context: PESQ/STOI/DNSMOS reference implementations are Python; the mission forbids Python only
in the real-time path.
Decision: `scripts/bench_quality.py` computes metrics; the Rust CLI produces audio + SI-SDR + timing.
Consequences: CI needs Python for benchmarks only; runtime binaries never depend on it.

## ADR-010 - Stacked branches, one per task
2026-12-21 - Accepted
Context: Mission: one branch per task, branched from the previous finished one; never touch main.
Decision: Branch names follow `docs/...`, `ci/...`, `core/...`, `linux/...`, `windows/...`,
`ui/...`, `android/...`, `packaging/...`, `hardening/...` and are recorded in `STATUS.md`.
Consequences: The user reviews and merges; the agent never merges or pushes to main.

## ADR-011 - cpal for device I/O
2026-12-21 - Accepted
Context: Need one engine API on Linux (ALSA/PipeWire) and Windows (WASAPI).
Decision: `cpal` for capture/playback, `ringbuf` for lock-free SPSC.
Consequences: Virtual mic routing is platform-specific code outside cpal; tests use a fake backend.

## ADR-012 - No echo cancellation in v1
2026-12-21 - Accepted
Context: The DSP list in the mission does not include AEC; AEC is complex and quality-sensitive.
Decision: Assume headphones for monitoring; document it in the UI help.
Consequences: Speaker users may echo; can be revisited in v2.

## ADR-013 - Phone link over TLS with self-signed cert is LAN-only
2026-12-21 - Accepted
Context: No cloud, no accounts. The desktop must be reachable from the phone.
Decision: Bind the TLS server to the LAN interface only while the phone source is enabled;
advertise host+port in the QR. USB mode uses adb port forwarding.
Consequences: Corporate firewalls may block it; the UI shows a clear error and the USB alternative.

## ADR-014 - Android requests INTERNET, but only talks to the paired desktop
2026-12-21 - Accepted
Context: The mission says "no cloud, no accounts, no telemetry", and any TCP socket on Android
(including to a LAN address) requires `android.permission.INTERNET`. A Wi-Fi phone source is
mandatory, so a permission-free app is impossible.
Decision: Request `INTERNET` (plus `RECORD_AUDIO`), but the app only connects to the address
embedded in the pairing QR, has no analytics or ad SDKs, and disables cleartext traffic. The
skeleton milestone (T6.1) ships without INTERNET; the link milestone (T6.2) adds it.
Consequences: Privacy is enforced by code review + a network-monitor test, not by the permission
model. `docs/REQUIREMENTS.md` FR-P6 and the threat model were corrected accordingly.

## ADR-015 - DeepFilterNet as a vendored path dependency; stages are not Send
2026-12-21 - Accepted
Context: libDF 0.5.6 turned out to be pure Rust built on tract-onnx. tract's runtime holds
`Rc`, so the engine is `!Send`. The DSP chain is constructed inside the audio worker thread and
never crosses threads, so a `Send` bound is not actually needed.
Decision: Vendor libDF + the DFN3 model under `vendor/deepfilternet` (commit `978576a`,
hashes in `SHA256SUMS`) and implement `Denoiser` in the new `safimic-dfn` crate. Drop the
`Send` bound from `Stage`/`Denoiser` instead of writing an unsound `unsafe impl Send`.
`DspChain::from_config_with_denoiser` lets the CLI plug DFN in while `safimic-core` stays
dependency-light (RNNoise only).
Consequences: The chain must be created on its worker thread (already the design); the DFN
model (~8 MB) is embedded in the binary; release builds with LTO are slow on 2-core machines.

## ADR-016 - De-reverb kept: STFT late-tail suppressor with a blind T60 estimate
2026-12-21 - Accepted
Context: T2.5 asks for an optional de-reverb stage, kept only if it measurably helps. A
candidate was implemented as a 256/128 STFT (sqrt-Hann, perfect reconstruction) that estimates
the late tail per bin as the decayed peak of recently emitted power (diffuse-field model) and
Wiener-weights the current spectrum against it. The decay constant is estimated online from
free-decay segments (least-squares slope per run), so no room calibration is needed.
Decision: Keep it, disabled by default and enabled in the Noisy Room preset.
Measurement (this server, debug tests, 3 s speech-like signal convolved with a synthetic RIR,
T60 0.6 s, C50 3 dB, normalized to the dry RMS): SI-SDR 0.03 dB -> 2.64 dB after the stage
(+2.6 dB); the blind estimate converged to 0.59 s; pause-tail energy fell from -7.6 dB to
-19.5 dB relative to speech (about 12 dB). A summed-power estimator was also tried: its best
setting reached only +2.3 dB and degraded faster with over-subtraction, so the peak-decay model
was chosen. Parameter sweep (over-subtraction 0.3-1.5, floor -6 to -15 dB) showed the chosen
setting (alpha 1.0 at amount 1.0, floor -12 dB) is on a flat part of the curve, not a spike.
Consequences: Adds 5.33 ms of algorithmic latency (one 256-sample window); the chain with
DeepFilterNet is then 35.3 ms, still under the 40 ms budget. The sustained-vowel attenuation
that this trade-off implies must be judged by ear: MT-11 (real room) and the T2.6 benchmark
with PESQ/DNSMOS will confirm or overturn it.
