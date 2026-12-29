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

## ADR-017 - Presets follow the benchmark; strength scales the processing stages
2026-12-22 - Accepted
Context: the T2.6 benchmark showed the Noisy Room preset scoring below DeepFilterNet3 alone
(PESQ 1.343 vs 1.606, STOI 0.735 vs 0.852, DNSMOS OVR 1.97 vs 2.44, SI-SDR -0.36 vs 7.15 dB),
and the `strength` slider and `denoise.attenuation_db` were stored but never used (stubs).
A 15-case stage ablation (DFN plus one stage at a time) showed de-reverb the worst offender
(DNSMOS SIG 2.98 -> 2.40, STOI 0.871 -> 0.794), then heavy compression (PESQ 1.682 -> 1.479)
and AGC (1.564); de-esser was the only stage that raised PESQ (1.760), EQ and limiter were
neutral and the gate and high-pass slightly negative.
Decision: (1) Wire `attenuation_db` into DeepFilterNet's `atten_lim_db`, and map `strength`
0-100 onto the processing stages (attenuation cap, de-reverb amount, gate thresholds,
de-esser threshold, compressor ratio/makeup, AGC boost); tone stages, EQ and the limiter are
not scaled. (2) Noisy Room keeps denoise + gate + EQ + de-esser + limiter and turns de-reverb,
the compressor and AGC off by default; Meeting keeps a gentler AGC (6 dB max).
Measurement after the change (same pinned dataset, 45 cases): full chain SI-SDR 4.05 dB,
PESQ 1.652, STOI 0.843, DNSMOS SIG/BAK/OVR 2.76/3.67/2.47 versus DFN3 alone 7.17, 1.696, 0.852,
3.03/3.84/2.75 and raw 3.84, 1.342, 0.795, 2.57/1.75/1.75. The full chain now clearly beats
the raw input and is within 3% PESQ of DFN3 alone; the remaining gap comes from the tone/gate
stages, which are kept for usability (rumble guard, silence handling) and can be toggled off.
Consequences: every stage remains available and toggleable; the remaining difference must be
judged by ear (MT-11) before the defaults are frozen. The de-reverb stage stays in the code
and can be re-enabled per config; its ADR-016 measurement still holds for a pure reverb case.

## ADR-018 - Plain JavaScript UI, and T5.1+T5.2 delivered together
2026-12-22 - Accepted
Context: ADR-002 chose Tauri v2 with a "small vanilla TypeScript frontend", but the UI has no
Node build step in the product (the frontend is served straight from `desktop/ui`), and the
language switch is part of the main screen markup - splitting i18n into its own branch would
ship a dead language button.
Decision: Write the frontend as plain JavaScript modules (no bundler, no TypeScript). Deliver
T5.1 (shell + main screen) and T5.2 (EN/AR with RTL) on `ui/shell`, and T5.3 (wizard +
accessibility) on `ui/wizard`.
Consequences: Type checking is replaced by Playwright UI tests (`desktop/ui/ui.test.mjs`) and
careful review; there is no npm step in the release build. The TASKS entries record the split.

## ADR-019 - Phone link: pinned TLS with a pairing token, raw PCM instead of Opus
2026-12-23 - Accepted
Context: T6.2/T6.3 need an encrypted, authenticated link paired by QR code. The PROMPT
suggests "low-latency Opus"; Opus on Android means an NDK build of libopus (or a
MediaCodec encoder whose presence varies by device) and on the desktop the C libopus with
cmake - both against the "no cmake" dependency policy and the 10 MB APK target.
Decision: (1) The desktop is a rustls TLS server with a self-signed certificate; the QR code
carries the certificate's SHA-256 fingerprint plus a 32-byte random token. The phone pins the
fingerprint in its TrustManager (and re-checks it after the handshake) and proves the token in
the hello message; the server compares it in constant time. This gives encryption
(TLS 1.2/1.3) and mutual authentication without a CA or accounts. (2) Audio is 16-bit
mono PCM at 48 kHz in 20 ms frames over the TLS stream, with an adaptive jitter buffer
(60 ms target, 200 ms cap) on the desktop. TCP delivers frames in order and retransmits
losses, so no packet-loss concealment is needed; a 768 kbit/s stream is trivial for Wi-Fi
or USB. (3) USB mode is `adb reverse`, so the same TLS link runs on 127.0.0.1.
Measurement: the Rust loopback test streams 500 frames through a real PhoneServer and
checks ordering and the client name; the jitter buffer is unit-tested for overflow
trimming, wake-on-push and 0-sample timeouts. Wi-Fi latency is measured on a real phone
(MT-17).
Consequences: no audio compression, so bandwidth is higher than Opus (768 vs ~32 kbit/s)
but quality is lossless and the APK stays small (release APK 0.29 MB). Opus can be added
behind the same hello `codec` field later without changing pairing or TLS.

## ADR-020 - Android app: classic Views, in-app language switch, debug-signed fallback
2026-12-23 - Accepted
Context: the app must be complete, bilingual (EN/AR with RTL), reconnect on its own and stay
under 10 MB. Choices: Compose vs Views, AndroidX vs not, QR scanning library, signing.
Decision: (1) Classic Android Views (a single ScrollView layout, no Compose) - Compose adds
several MB and none of its benefits matter on one screen. (2) `android.useAndroidX=true`
exists only because zxing-android-embedded needs it; there is no AppCompat/Material
dependency and the activity extends `android.app.Activity`. (3) QR scanning uses
com.journeyapps:zxing-android-embedded (the camera activity plus zxing-core; a manual paste
field is kept as a fallback). (4) The language switch is an in-app toggle implemented with
`attachBaseContext` + `createConfigurationContext`, so no AppCompat locale APIs are needed;
resource files are `values/` and `values-ar/`. (5) Streaming runs in a foreground service
(`microphone` type, low-importance notification, partial wake lock) so Android does not kill
it; START_STICKY plus an exponential-backoff reconnect loop in the client handle recovery.
(6) The release build is signed with the debug key unless a keystore is supplied through
SAFIMIC_KEYSTORE* environment variables (CI secrets), so `assembleRelease` is always
installable; the README marks such builds as debug-signed. (7) A Gradle wrapper pinned to
8.11.1 (the AGP 8.7.3-supported version) is committed so the app builds without a local
Gradle.
Measurement: release APK (R8 + resource shrinking) is 0.29 MB (301,021 bytes), debug 1.2 MB,
against the 10 MB target; `lintDebug`/`lintRelease` pass with warnings only; 9 JVM unit tests
cover the pairing parser, wire helpers, level math and the resampler.
Consequences: the UI is plain but fast and small; adding Compose later would be a rewrite.
The zxing scanner brings a camera permission that is only used for pairing.

## ADR-021 - Serialize the CPU-sensitive soak unit tests
2026-12-23 - Accepted
Context: `soak::tests::short_soak_is_stable` and `paced_soak_counts_no_xruns_on_a_light_chain`
measure wall-clock speed and real-time deadline misses. In an unoptimized `cargo test` build on a
2-core VM, running test binaries in parallel makes the DSP miss its deadline even though the
correctness criteria (zero drift, zero non-finite, bounded RSS) hold. Weakening or removing these
assertions would hide real regressions.
Decision: keep every assertion unchanged and run the suite with `-- --test-threads=1` in
`.github/workflows/ci.yml` and `scripts/verify_done.sh`. The three-attempt retry in `soak.rs`
covers transient host jitter without accepting a slow or xrun-producing chain.
Consequences: the full workspace suite takes ~90 s instead of ~40 s on 2 cores, and the timing
verdict is meaningful on small runners.

## ADR-022 - Make CI/CD actually green: Windows compile, action bumps, deny schema, bundles
2026-12-24 - Accepted
Context: after the stack merged to main (PRs #29-#37) every workflow on main failed: CI clippy
(missing WebKit/ALSA dev packages in the clippy job), CI Windows build/test and the Release
Windows job (E0382 use of moved value `recording` in the non-Linux cfg branch of
`virtual_mic_info`, only compiled off Linux), Android + Release android job
(`android-actions/setup-android@v3` no longer resolves; v4 works), Security gitleaks
(`taiki-e/install-action@gitleaks` cannot resolve version `gitleaks`) and cargo-deny (config
written for the pre-0.19 schema: `vulnerability`/`unmaintained`/`unsound` severity keys removed).
The v0.2.0 pre-release consequently contained only the Linux .deb/.AppImage.
Decision: (1) fix the moved-value bug and rename the unused-on-Windows state parameter;
verified with `cargo check --target x86_64-pc-windows-gnu`. (2) Install the same apt
dependencies in the clippy job as in test/build. (3) Bump setup-android to v4 in android.yml and
release.yml. (4) Install a pinned gitleaks v8.30.1 binary directly in the security workflow.
(5) Migrate deny.toml to the current schema (scope-based unmaintained/unsound, one documented
ignore for the unmaintained rustls-pemfile used only on our own PEM files) and mark workspace
crates `publish = false` so path dependencies are not flagged as wildcards. (6) Remove the
Linux-only `bundle.targets` from tauri.conf.json and pass explicit `--bundles` (nsis on
Windows, deb+appimage on Linux) in release.yml so the Windows setup .exe is built.
Consequences: CI, Android, Security and Release are expected green on the fix branch and on a
new v0.2.1 tag; all feature branches merged to main were deleted locally and remotely.
Release follow-up (same day): the v0.2.1 tag built the Windows .exe but its Android job failed
because GitHub Actions passes unset secrets as empty strings, so `SAFIMIC_KEYSTORE=""` created
an invalid signing config; the Gradle check now treats blank as absent. v0.2.2 is tagged from
the fix commit for a complete release (exe + apk + deb + AppImage + SHA256SUMS).
The v0.2.2 Android release job still failed before Gradle output while the identical Android CI
job passed, pointing at the signing-secret env handling; the release job now decodes the secret
only if `keytool -list` accepts it and otherwise falls back to debug signing with a warning, so
a malformed secret can never break the release again (v0.2.3).
Windows phone-link hang (same day, found via Wine): accepted sockets inherit the listener's
non-blocking mode on Windows, so every phone connection failed its handshake with WouldBlock
and the client waited forever (the latency test had no read timeout, hanging the CI Windows
test job). The accept loop now forces accepted streams blocking, `local_addresses` no longer
shells out to `hostname -I` off Unix (UDP routing lookup fallback), and the latency test client
uses a 10 s read timeout. All net tests pass under Wine on the Windows build; v0.2.4 carries
the fix to the downloadable Windows .exe.

## ADR-023 - Virtual mic lives with the app; pairing picks a reachable LAN address
2026-12-24 - Accepted
Context: users reported (a) no SafiMic device in recording settings and (b) phone pairing
failures. Causes in code: the Linux virtual microphone was created only inside engine-start and
destroyed on engine-stop, so with the app open but cleaning off there was no device to select;
`primary_address()` used `hostname -I` enumeration order, which on Docker/VM/VPN machines puts
an unreachable virtual IP in the QR code; on Windows nothing attempted a Firewall rule for the
phone port; the Android client disabled its socket timeout after handshake, so a half-open
(first Wi-Fi drop) connection never triggered reconnect.
Decision: (1) Decouple the virtual mic from the engine on Linux: create it at app launch when
enabled in settings, keep it for the app's lifetime (tray included), apply toggles immediately
(restarting a running engine whose output route changes). Windows cannot ship a driver, so
detection was broadened (Virtual Audio Cable, SteelSeries Sonar, generic virtual endpoints) and
the guidance now names the output-device selection step. (2) Rank LAN addresses by physical
interface (Wi-Fi/Ethernet first; Docker/VM/VPN/CGNAT excluded) via `ip addr` parsing with
fallbacks, and let the user pick the computer address in the phone panel; the QR code follows
the choice. (3) Best-effort `netsh` Firewall rule for the phone port on Windows with a plain-
language hint when it cannot be added. (4) Android keeps a 10 s stream timeout so half-open
links reconnect within seconds.
Measurement: PipeWire E2E on this server - launching the desktop app with the engine off now
creates `SafiMic` sink + `SafiMic_Microphone` source ("virtual microphone ready" in the log);
net ranking unit tests, all workspace tests, Windows cross-check, Android lint/tests and the
Playwright UI tests (including the address picker) pass. Real Windows/phone behaviour remains
MT-19/MT-20.

## ADR-024 - Fix real-user failures: virtual-mic default-source hijack, Android QR scan, Windows routing
2026-12-26 - Accepted
Context: real-user report: (1) cleaned microphone does not appear / produces no sound in OBS when
phone or mic is connected to the desktop app; (2) Android app does not open the camera to scan the
QR code. Audit confirmed three root causes. (A) Linux/PipeWire: creating the remap source caused
WirePlumber to make `SafiMic_Microphone` the default capture source; the engine captured the
default input and therefore recorded its own output (silence). Reproduced on this server: default
source became `SafiMic_Microphone`, and a 5 s capture from the virtual mic was digital silence.
(B) Android: `zxing-android-embedded` CaptureManager calls AndroidX ContextCompat/ActivityCompat,
but the app shipped no `androidx.core` dependency and requested no CAMERA permission itself, so the
scanner crashed on permission check (NoClassDefFoundError / missing class in APK). (C) Windows:
the virtual-mic toggle did not route output to the virtual-driver playback endpoint.
Decision: (A) save previous default source before creating the virtual mic, restore after creation
and on close/stale cleanup; quote module-arg description so the device name keeps spaces. (B) add
`androidx.core:core:1.15.0`, request CAMERA permission explicitly, show clear Arabic/English
denied/permanent-deny messages, keep manual pairing-code paste, add diagnostics/log screen. (C)
auto-select the detected virtual playback endpoint on Windows when virtual mic is enabled.
Evidence: pipewire unit tests (source-restore + stale cleanup + quoted description) pass; Linux
E2E script (`scripts/e2e_virtual_mic_linux.sh`) recorded 98304 non-silent samples (RMS -12 dBFS)
from `SafiMic_Microphone` while default source stayed the real input; Android debug build + unit
tests pass; cargo check/test/clippy for touched Rust crates pass.
Residual: real Windows audio endpoint behavior and real Android camera/phone-network behavior remain
manual (MT-OBS2, MT-QR1, MT-QR2 in MANUAL_TESTS.md).

## ADR-025 - Version bump and binary hygiene for the fix release
2026-12-26 - Accepted
Context: versions were inconsistent (workspace/tauri 0.1.0, android 0.2.0, READMEs referenced v0.2.5
and 0.1.0 artifact names) and large installer binaries were committed in `downloads/`.
Decision: bump workspace/tauri/android to 0.2.6 (versionCode 6); update READMEs to release-asset
links and consistent names; remove committed installer/APK binaries from the git tree (keep small
PNG icons and checksums) and point downloads to GitHub Releases. Do not rewrite history.
Consequence: next tag `v0.2.6` will produce consistently named assets; old raw-download links are
replaced by release links.

## ADR-026 - DSP quality pass: fix the de-esser notch, gate chopping and pre-DFN high-pass
2026-12-28 - Accepted
Context: the full chain scored far below DeepFilterNet3 alone on the pinned benchmark
(SI-SDR 4.05 vs 7.17 dB). A staged ablation on the pinned 45-case set (15-case subset,
post-DFN application plus live-chain isolation, SI-SDR + PESQ-WB) attributed the gap:
the 80 Hz high-pass ahead of the denoiser cost 4.0 dB SI-SDR / 0.023 PESQ; the Voice EQ
cost 0.7 dB SI-SDR; the hard gate cost 0.045 PESQ by chopping soft speech; and the
de-esser's parallel LP+HP crossover summed to a perfect notch at 6.5 kHz even at unity
gain (the two Butterworth sections are 180 degrees apart there), removing 5-8 kHz
presence whenever the stage was enabled. The limiter never engaged on the set.
Decision: (1) de-esser crossover becomes subtractive (`low + (x - low) * gain`), exact
at unity gain by construction; (2) the gate becomes a downward expander (-16 dB floor,
100 ms hold, per-block pre-scan open at zero latency, linear-domain thresholds);
(3) the limiter ramps a block-peak gain across each block instead of modulating per
sample into a hard clamp; (4) compressor drops its second smoothing stage, AGC gets a
symmetric clamp (max_gain 0 = identity) and relaxes to unity in pauses, de-reverb at
amount 0 is now an exact identity; (5) default high-pass cutoff 80 -> 40 Hz (PESQ-neutral
in the ablation, still removes DC/rumble); (6) robustness: finite-or clamping in every
stage constructor, non-finite sanitization at chain entry and in both denoiser
adapters, dry passthrough (not a silence hole) on DFN inference error, no panics on
wrong frame sizes, lazy denoise stage that can be enabled at runtime with queued audio
flushed on toggle, strict config JSON (unknown fields rejected, gate hysteresis
validated), and `safimic-cli process` flushes the chain latency at EOF instead of
truncating the last ~30 ms of every file.
Evidence: 15-case subset, full NoisyRoom chain before -> after: SI-SDR 2.81 -> 5.13 dB,
PESQ-WB 1.680 -> 1.677 (unchanged); post-DFN stage ablation now at PESQ parity with
DFN3 alone (gate -0.045 -> -0.006 PESQ, de-esser -0.06 dB SI-SDR at +0.008 PESQ).
Workspace tests grow from 64 to 77 in safimic-core with transparency, NaN-recovery,
onset, slew and identity tests per stage. The remaining SI-SDR gap to DFN3 alone is the
high-pass/EQ timbre shaping itself (phase-sensitive metric; PESQ-neutral), accepted as
the ADR-017 trade-off, now smaller. Full 45-case regeneration happens with the v0.2.7
benchmark run.
Addendum (attenuation sweep, same 15-case subset, DFN-only, attenuation limit varied):
25 dB -> SI-SDR 8.13 / PESQ 1.817 / DNSMOS OVR 2.80 (SIG 3.44, BAK 3.23);
50 dB -> 7.93 / 1.760 / 2.91 (SIG 3.23, BAK 3.86);
85 dB -> 7.91 / 1.684 / 2.84;
100 dB -> 7.91 / 1.682 / 2.62.
About 50 dB effective is the balance point (best DNSMOS OVR, PESQ within 0.06 of the
gentlest setting, strongest background suppression). Preset caps now land there after
strength scaling: Meeting 100*0.50=50 (unchanged), Gaming 75*0.65~=49, NoisyRoom
60*0.85~=51, Podcast 100*0.35=35 (deliberately gentle). Previously NoisyRoom ran at
85 dB effective, which cost about 0.08 PESQ against the DFN-only variant in the live
isolation - the last measured piece of the full-chain gap.
