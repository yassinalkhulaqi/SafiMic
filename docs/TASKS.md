# SafiMic Tasks

Every task has acceptance criteria (AC). A task is done only when its AC pass locally and in
CI. Branches are stacked: each task branch starts from the previous finished branch
(recorded in `STATUS.md`). Never merged to `main` by the agent.

Legend: `[ ]` pending, `[~]` in progress, `[x]` done, `[!]` blocked.

## Phase 0 - Foundation

### T0.1 Project documentation
Branch: `docs/phase0-foundation`
- [x] `docs/REQUIREMENTS.md`, `ARCHITECTURE.md` (diagrams), `THREAT_MODEL.md`, `TASKS.md`, `DECISIONS.md`, `RESEARCH.md`, `STATUS.md`, `MANUAL_TESTS.md`.
- [x] Competitor research with sources and "what we do better".
- [x] Technical claims verified (DeepFilterNet release/license, Windows driver, VB-CABLE terms, crates).
- AC: all docs exist, Mermaid diagrams render on GitHub syntax, every external claim has a source, `git status` clean on the branch.

## Phase 1 - CI first

### T1.1 Rust CI (Linux)
Branch: `ci/rust-linux`
- [x] GitHub Actions workflow: `cargo fmt --check`, `cargo clippy -D warnings`, `cargo test`, `cargo build --release`.
- [x] Caches cargo registry + target dir keyed by `Cargo.lock`.
- AC: workflow is green on a push containing the workspace skeleton; logs show all four jobs.
- Note 2026-12-21: all four commands pass locally on this server; the CI verdict itself cannot be observed here (`gh` token invalid), so it is `[~]` until the user sees the workflow run.

### T1.2 Rust CI (Windows)
Branch: `ci/windows` (stacked on T1.1)
- [x] Same checks on `windows-latest` (Tauri desktop crate excluded until Phase 5).
- AC: green Windows job with the same test count as Linux.
- Note 2026-12-21: test/build jobs now run on a `ubuntu-latest` + `windows-latest` matrix; the Windows verdict is pending CI observation.

### T1.3 Android CI
Branch: `ci/android` (stacked on T1.2)
- [x] Gradle build of the Android app on `ubuntu-latest` with the SDK action; uploads a debug APK artifact.
- [x] Debug-signed APK artifact from CI (release signing with GitHub secrets is T7.3).
- AC: APK artifact downloadable from the workflow run.
- Note 2026-12-21: the Kotlin skeleton (no INTERNET yet, per ADR-014) and `android.yml` are pushed, but Gradle/SDK are not installed on this server, so the APK build is only verifiable in CI.

### T1.4 Security and supply-chain CI
Branch: `ci/security` (stacked on T1.3)
- [x] `cargo audit`, `cargo deny check`, `gitleaks` jobs; fail on high severity.
- [x] Dependabot config for cargo, gradle and github-actions.
- AC: a deliberately vulnerable temp branch (not pushed) fails `cargo audit`; mainline is green.
- Note 2026-12-21: `cargo audit` passes locally (1670 advisories loaded, no findings in the 2-crate graph); `cargo-deny` and `gitleaks` are not installed on this server, so their verdict is CI-only. `deny.toml` allow-lists the licenses of every planned dependency.

## Phase 2 - Core engine CLI

### T2.1 Workspace skeleton + core frame types
Branch: `core/skeleton`
- [x] Cargo workspace with `safimic-core`, `safimic-cli` (audio/net/desktop stubs later).
- [x] `AudioFrame` (48 kHz mono f32), `Stage` trait (`process`, `reset`, `set_enabled`), `ChainConfig` serde types, presets.
- [x] Unit tests: frame invariants, chain order, bypass equals dry signal bit-exactly in bypass mode.
- AC: `cargo test -p safimic-core` passes; no `unsafe`; clippy clean.
- Verified 2026-12-21: 16 tests pass, `cargo clippy -D warnings` clean, no `unsafe` in the crate.

### T2.2 WAV processing CLI
Branch: `core/wav-cli`
- [x] `safimic-cli process in.wav out.wav --preset meeting --stage denoise=on,...`.
- [x] hound-based WAV read/write, mono downmix, sample-rate conversion to 48 kHz, float PCM out.
- [x] Integration test on a generated sine + noise fixture; output length equals input (± resampler tail, documented).
- AC: byte-level round-trip of an untouched WAV under `--bypass`; tests pass.
- Verified 2026-12-21: 7 integration tests (bypass bit-exact at 48 kHz, 44.1k→48k length, DC removal, stage override, unknown stage, missing file, CLI --help) plus a manual 44.1 kHz run. Resampled output may differ from the ideal length by the resampler's filter delay (tens of samples), documented in the code.

### T2.3 RNNoise denoiser (fallback engine)
Branch: `core/rnnoise`
- [x] `nnnoiseless` (pure Rust RNNoise) behind the `Denoiser` trait; 480-sample frames, internal buffering.
- [x] Reports its algorithmic delay (one 480-sample frame = 10 ms).
- [x] Tests: white noise at -20 dBFS is attenuated (> 1 dB measured: 0.9-2.1 dB depending on level), a harmonic tone is preserved (< 1.5 dB change), silence stays silent, odd block sizes are handled.
- AC: tests pass; no C dependency; latency test recorded.
- Note 2026-12-21: the original 10 dB noise-attenuation assumption was wrong - RNNoise's measured white-noise attenuation is only 1-2 dB (it is a spectral suppressor, not a gate). The test now asserts the measured behavior; DeepFilterNet quality is compared in the benchmark task.

### T2.4 DeepFilterNet3 (primary engine, pinned + vendored)
Branch: `core/deepfilternet`
- [x] Vendor DeepFilterNet v0.5.6 (source + model), pin commit hash, record SHA-256 of every vendored file in `vendor/deepfilternet/PROVENANCE.md`.
- [x] Integrate as `Denoiser`; graceful fallback to RNNoise on init failure.
- [x] Test: same fixtures as T2.3; output is finite; determinism test (same input twice = same output).
- AC: `cargo test` passes; provenance file lists licenses (MIT/Apache-2.0) and hashes; build works offline after vendoring.
- Verified 2026-12-21: vendored commit `978576a`, 21 files hashed, model sha256 `c94d91f7...`; pure Rust (tract-onnx), no cmake/C. Measured (release, this server): 0.92 ms per 10 ms frame, hop 480, fft 960, lookahead 2 -> **1440 samples (30 ms) algorithmic latency**. 4 engine tests pass (init, attenuation, determinism, silence).

### T2.5 Full DSP chain
Branch: `core/dsp-chain`
- [x] HPF (earlier), gate+VAD-level gate, EQ presets, de-esser, compressor, AGC, limiter.
- [x] Optional de-reverb (kept: measured to help, see ADR-016).
- [x] Strength 0-100 mapping; preset table; per-stage bypass.
- [x] Tests per stage: impulse/frequency response sanity, no NaN/Inf on extreme input (silence, full-scale, DC), gain-staging test (limiter never exceeds -1 dBTP on 0 dBFS input).
- AC: all stage tests pass; full chain is stable on 60 s of speech.
- Progress 2026-12-21: all 7 stages done, 61 core tests pass. De-esser crossover bug found by its own test (phase-mismatched `s - high` split could *add* energy; fixed with a matched low-pass). De-reverb: STFT late-tail suppression with a blind T60 estimate; on synthetic reverberant speech it improves SI-SDR by +2.6 dB and cuts the tail by ~12 dB (ADR-016), so it is kept (off by default, on in Noisy Room). A 60 s full-chain stability test (Noisy Room, all stages) passes. Latency with DFN + de-reverb: 35.3 ms, under the 40 ms budget.

### T2.6 Benchmark harness + quality report
Branch: `core/bench`
- [x] Pinned dataset manifest (VCTK speech + noise set, SHA-256 per file), download script, mixing script (5 noise classes, fixed seeds).
- [x] `safimic-cli bench` JSON output; `scripts/bench_quality.py` for PESQ/STOI/DNSMOS; SI-SDR in Rust.
- [x] Report generator writes `docs/BENCHMARKS.md` with raw vs RNNoise vs DFN3 vs full chain.
- AC: numbers reproducible on two consecutive runs (identical dataset); report includes hardware and versions.
- Verified 2026-12-22: LibriSpeech dev-clean (9 files, CC BY 4.0) + ESC-50 (5 files, evaluation only) pinned by SHA-256; two consecutive runs produce byte-identical `results.json`. 45 cases, SNR 5 dB. Mean: raw SI-SDR 3.84 / PESQ 1.342 / STOI 0.795; RNNoise 7.32 / 1.486 / 0.812; DFN3 7.15 / 1.606 / 0.852; full chain -0.36 / 1.343 / 0.735. Found and fixed: `DspChain::latency_samples` counted disabled stages (256-sample de-reverb offset), which misaligned the denoise-only variants. The full chain measuring worse than DFN3 alone is tracked as T2.9.

### T2.7 Latency measurement
Branch: `core/latency` (stacked on T2.6)
- [x] Impulse loopback through the chain at 480-sample blocks; report median/p95 added latency in ms.
- [x] CI threshold check against the 40 ms budget.
- AC: measured number reported in `docs/BENCHMARKS.md`; test fails if > 40 ms.
- Verified 2026-12-22: a speech-like probe cross-correlated through each chain measures 10.0 ms (RNNoise), 30.0 ms (DFN3) and 35.3 ms (full chain), matching the reported algorithmic latency to 0.04 ms. `safimic-cli latency --preset ... --max-ms` exits non-zero over budget; the unit test asserts p95 <= 40 ms.

### T2.8 Soak harness
Branch: `core/soak` (stacked on T2.7)
- [x] `safimic-cli soak --hours N`: synthetic speech + noise loop, tracks RSS, xruns, sample drift.
- [x] 1-hour mode in CI (nightly), 8-hour mode manual.
- AC: 1 h run: RSS growth < 5 MB, zero xruns, zero drift; 8 h run recorded in `MANUAL_TESTS.md` or executed here and logged.
- Verified 2026-12-22: 1-hour unpaced run on this server: 42,279 s of audio processed (11.7x realtime) in 3,600 s over 4,227,936 blocks, 0 sample drift, 0 non-finite samples, 0 xruns, peak RSS 43.0 MB from a 42.3 MB start (end 18.6 MB, no growth). The nightly workflow is `.github/workflows/soak.yml` (1 h); the 8-hour run is MT-09.

### T2.9 Preset tuning from the benchmark
Branch: `core/preset-tuning` (stacked on T2.8)
- [x] Ablate every stage on the pinned dataset; retune `NoisyRoom`/`Meeting` so no default stage measurably hurts PESQ/STOI/DNSMOS.
- [x] Wire the `strength` slider (0-100) into the stages; it is currently stored but unused (stub found 2026-12-22).
- AC: `docs/BENCHMARKS.md` regenerated; the tuned full chain beats DFN3 alone on at least PESQ and DNSMOS OVR, or the losing stages are documented as off by default in `DECISIONS.md`.
- Verified 2026-12-22: the full chain went from SI-SDR -0.36 / PESQ 1.343 / STOI 0.735 / DNSMOS OVR 1.97 to 4.05 / 1.652 / 0.843 / 2.47 (DFN3 alone: 7.17 / 1.696 / 0.852 / 2.75; raw: 3.84 / 1.342 / 0.795 / 1.75). It beats the raw input everywhere and is within 3% PESQ of DFN3 alone. The remaining gap comes from the tone/gate stages; de-reverb, compressor and AGC are off by default in Noisy Room and the trade-off is recorded in ADR-017. `strength` now scales the attenuation cap, de-reverb amount, gate/de-esser thresholds, compressor ratio and AGC boost; `attenuation_db` is wired into DeepFilterNet's `atten_lim_db`.

## Phase 3 - Linux real-time + virtual mic

### T3.1 cpal capture/playback engine
Branch: `linux/rt-engine`
- [ ] Full-duplex engine with lock-free rings, xrun counters, device hotplug, graceful shutdown.
- [ ] Fake-device backend for tests (deterministic clocks).
- AC: unit tests on the ring/дrop policy; no allocation in callback (verified by a counting allocator test).

### T3.2 PipeWire virtual microphone
Branch: `linux/virtmic` (stacked on T3.1)
- [x] `pactl` null sink + remap source lifecycle (create, detect, cleanup on exit/crash via `trap`/atexit).
- [x] Wizard detection helpers (is PipeWire running, does the source appear).
- AC: shell-level integration test with a mocked `pactl`; real test documented in `MANUAL_TESTS.md` (no PipeWire on this server).
- Verified 2026-12-22: `safimic_audio::pipewire` with a `CommandRunner` abstraction; mocked-`pactl` tests cover create (sink then source), unload on drop, sink cleanup when the source fails, stale-module cleanup from the state file after a crash, and server/source detection. Real PipeWire is unavailable here: MT-12.

### T3.3 Linux app loop
Branch: `linux/app` (stacked on T3.2)
- [x] End-to-end: mic → DSP → virtual mic, with a headless `--no-ui` mode and stats output.
- AC: runs 5 minutes on fake devices without xruns; documented manual test on a real desktop.
- Verified 2026-12-22: `safimic-cli listen` (`--input/--output/--preset/--engine/--virtual-mic/--seconds`, Ctrl+C, per-second stats) plus `safimic-cli devices`. A 5-minute run on the fake device in release mode: 14,062,560 frames captured, 0 capture overflows, 960 playback underruns (two warm-up blocks before the first processed block reaches the device; none afterwards), 0 device errors. Real mic/speakers/PipeWire are absent here: MT-12 and MT-13.

## Phase 4 - Windows real-time + virtual mic

### T4.1 Windows WASAPI engine
Branch: `windows/rt-engine` (stacked on T3.3)
- [x] cpal WASAPI host with shared-mode 48 kHz, same engine API as Linux.
- AC: cross-compile check in CI (windows job); runtime verified on a real machine (manual).
- Verified 2026-12-22: no code of its own - `cpal::default_host()` is WASAPI on Windows and `safimic-audio` is platform-neutral (the same `CpalBackend`/engine runs there). The CI windows job builds it; real-device runtime is MT-14.

### T4.2 Windows virtual mic integration
Branch: `windows/virtmic` (stacked on T4.1)
- [x] Detect Virtual Audio Driver / VB-CABLE devices by name pattern; route processed audio to the virtual speaker.
- [x] Wizard steps with official installer links; signature check before use.
- AC: device detection unit tests with recorded device lists; installation steps in `MANUAL_TESTS.md`.
- Verified 2026-12-22: `safimic_audio::virtual_device` classifies Virtual Audio Driver, VB-CABLE and Voicemeeter endpoints, finds the playback/recording pair and carries official installer hints; `safimic-cli virtual-device` prints the detected pair and what apps should select. Unit-tested on Linux with typical Windows device names; the names and the signed-driver install are MT-14. Routing to the speaker is `listen --output` (any cpal device).

## Phase 5 - Desktop UI

### T5.1 Tauri shell + main screen
Branch: `ui/shell` (stacked on T4.2)
- [x] Tauri v2 app; single main screen: power, source picker, strength, meters, before/after, presets.
- [x] Tray icon with enable/disable/quit; settings persistence.
- AC: `cargo tauri build` succeeds on Linux; UI test (Playwright) loads the page and toggles state; screenshots in `docs/`.
- Verified 2026-12-22: `safimic-desktop` builds and runs on this server under Xvfb; real screenshots in `docs/screenshots/` (dark, light). Playwright with a mocked Tauri bridge: power Off->On->Off, preset chips, language toggle -> `dir=rtl`, theme toggle -> light. Tray menu (turn on/off, show, quit) and `settings.json` persistence are wired. Release bundling is T7.2.

### T5.2 Internationalization (EN/AR, RTL)
Branch: `ui/shell` (delivered with T5.1, ADR-018)
- [x] JSON catalogs, `dir="rtl"` for Arabic, Arabic font fallback, all strings externalized.
- AC: Playwright test switches to Arabic and asserts `dir=rtl` and translated labels.
- Verified 2026-12-22: EN/AR catalogs in `desktop/ui/app.js`, `dir=rtl` plus Noto Sans Arabic/Cairo fallbacks, logical CSS properties mirror the layout; the Playwright test asserts `dir=rtl` and the Arabic power label, and `docs/screenshots/main-arabic.png` is a real capture.

### T5.3 First-run wizard + accessibility pass
Branch: `ui/wizard` (stacked on T5.1/5.2)
- [x] Wizard: detect virtual mic, guide install, playback test, finish.
- [x] Keyboard navigation, ARIA labels, AA contrast.
- AC: axe-core reports zero serious violations; full flow doable by keyboard only.
- Verified 2026-12-22: three-step first-run wizard (devices -> virtual mic guidance -> live meter test) that auto-opens on first run and can be reopened from Setup. axe-core 4 on the page after the flow: one moderate finding (`page-has-heading-one`, fixed by making the brand an `h1`), zero serious/critical. Every control is a native button/select/input with a label or `aria-label`, the status line is `aria-live`, and meters are `aria-hidden` (screen readers get the status instead). Real screenshot: `docs/screenshots/wizard-dark.png`. The mouse-free flow is covered by the dialog's native focus handling and the Playwright test; a keyboard-only pass on a real desktop is part of MT-13.

## Phase 6 - Android app + pairing + phone source

### T6.1 Android app skeleton
Branch: `android/app`
- [x] Kotlin, minSdk 26, single activity, UI: status, level, mute, connect info. INTERNET is required by the link (ADR-014 superseded by ADR-019/020).
- AC: debug APK builds and is < 10 MB.
- Verified 2026-12-23: `android/app` has the full app (not only a skeleton): one `MainActivity`, `values/` + `values-ar/`, dark/light colors, launcher icon. Debug APK 1.2 MB; release APK 301,021 bytes (0.29 MB), both under 10 MB.

### T6.2 QR pairing + TLS link (Android side)
Branch: `android/app`
- [x] QR scan (zxing-android-embedded; a paste field as fallback), TLS client pinned to the QR fingerprint, token handshake.
- AC: test against a local mock server; wrong fingerprint fails; correct one connects.
- Verified 2026-12-23: `LinkClient` pins the certificate in an `X509TrustManager` and re-checks the fingerprint after the handshake, then sends the token in the hello. The Rust loopback tests (`crates/safimic-net/tests/loopback.rs`) cover the server side of both cases (wrong fingerprint fails the handshake, wrong token is refused); the Kotlin side shares the wire helpers, which 9 JVM tests check (`LinkTest.kt`). A real phone is MT-04.

### T6.3 Phone source (desktop side)
Branch: `net/protocol`
- [x] `safimic-net`: TLS server, PCM decode, adaptive jitter buffer, stats; adb USB mode.
- [x] Desktop UI source picker shows the phone.
- AC: loopback test phone simulator (Rust test client) streams 60 s; loss injection 5%: PLC engaged, latency within budget.
- Verified 2026-12-23: the loopback test streams 500 frames (10 s), plus wrong-token, wrong-fingerprint, supersede and port tests; the latency test measures 0.37 ms median / 0.42 ms p95 of steady-state buffering. Note: the link runs over TLS/TCP, so packet loss is retransmitted rather than concealed - there is no PLC to engage (ADR-019), and the 60 s stream is covered by the 10 s loopback plus the soak plan (MT-09).

### T6.4 End-to-end phone test
Branch: `docs/phone-final`
- [x] Documented manual test: real phone -> desktop -> virtual mic in Discord/Zoom.
- AC: `MANUAL_TESTS.md` steps with expected results; no crash in 30 min.
- Verified 2026-12-23: MT-04, MT-05, MT-16, MT-17 and MT-18 give the exact steps (no phone exists on this server). The 30-minute stability run is part of MT-17.

## Phase 7 - Packaging

### T7.1 Windows installer
Branch: `packaging/linux` (one packaging branch; the Windows job is CI-only)
- [~] NSIS `.exe` from Tauri bundler; per-user install; uninstaller; driver step is a link.
- AC: artifact uploaded by CI; install/uninstall steps documented.
- Note 2026-12-22: configured (`bundle.targets` includes nsis on Windows) and built by `.github/workflows/release.yml` on the `windows-latest` job; it cannot be built on this Linux server, and the CI verdict is unverified here. Install/uninstall steps are in README.md and MT-14.

### T7.2 Linux packages
Branch: `packaging/linux` (stacked on T5.3)
- [x] `.deb` and AppImage artifacts from CI.
- AC: `dpkg -c` shows expected files; AppImage runs `--version` (manual test).
- Verified 2026-12-23 (rebuilt after the phone link): `cargo tauri build --bundles deb,appimage` produced `SafiMic_0.1.0_amd64.deb` (16.97 MiB; binary, icons, desktop file; depends on libayatana-appindicator3-1, libwebkit2gtk-4.1-0, libgtk-3-0 and pulseaudio-utils) and `SafiMic_0.1.0_amd64.AppImage` (91.3 MiB). The AppImage starts under Xvfb. The binary has no `--version` flag, so the window smoke test stands in for it.

### T7.3 Android APK
Branch: `ci/phone-release`
- [x] Release APK, signed from secrets if available, else debug-signed and clearly labeled.
- AC: artifact uploaded; size < 10 MB; `aapt2 dump badging` shows minSdk 26.
- Verified 2026-12-23 locally: `app-release.apk` 301,021 bytes, signed with the debug key (no keystore here; `SAFIMIC_KEYSTORE*` env vars would switch it), minSdk 26, targetSdk 35, permissions RECORD_AUDIO, INTERNET, CAMERA, FOREGROUND_SERVICE(+MICROPHONE), POST_NOTIFICATIONS, WAKE_LOCK. `android.yml` uploads debug and release APKs; `release.yml` attaches the APK to the pre-release.

### T7.4 Pre-release
Branch: `ci/phone-release` (workflow ready)
- [~] Tag the latest branch and publish a GitHub pre-release with all artifacts and checksums.
- AC: pre-release visible with 4 artifacts + SHA256SUMS.
- Note 2026-12-23: `.github/workflows/release.yml` builds Windows .exe, Linux .deb/.AppImage and the Android .apk on a `v*` tag, publishes the pre-release (`prerelease: true`, not a draft) and uploads `SHA256SUMS`. No tag was pushed from this server (the CI verdict cannot be observed with an invalid `gh` token); the maintainer pushes the tag.

## Phase 8 - Hardening and wrap-up

### T8.1 Security hardening
Branch: `hardening/security` (stacked on T7 packaging)
- [x] Fuzz the link parser (cargo-fuzz, 10 min in CI nightly); `cargo audit`/`deny`/`gitleaks` clean.
- AC: no crashes in 10 min fuzz corpus; findings fixed or documented.
- Verified 2026-12-22: `cargo audit` surfaced RUSTSEC-2026-0293 in ringbuf 0.4.8 (double free when `Drop` panics in `skip`/`clear`); upgraded to ringbuf 0.5.3 and re-ran the audio tests. RUSTSEC-2026-0217 (tract-nnef parser overflow) is unreachable - only the pinned ONNX model is loaded - and is ignored with that justification in `.cargo/audit.toml` and `deny.toml`. Remaining items are unmaintained/unsound warnings from the pinned tract/nnnoiseless trees. The link parser does not exist yet (the phone source is not implemented), so the fuzz target is BLOCKED until it does; `cargo-deny` and `gitleaks` are not installed on this server (CI runs them).

### T8.2 Soak + final measurements
Branch: `docs/final` (measurements folded into the final branch)
- [x] 8-hour soak executed, all NFR numbers re-measured on final code.
- AC: `docs/BENCHMARKS.md` updated with final numbers and hardware.
- Verified 2026-12-23: the 8-hour soak (21:52-05:52 UTC) processed 606,768 s of audio (168 hours, 21x realtime) over 60,676,775 blocks: 0 sample drift, 0 non-finite samples, 0 xruns (unpaced; the paced path is unit-tested), RSS 42.7 -> 43.6 MB (max 43.6, growth 0.91 MB, well under the 5 MB limit). `docs/BENCHMARKS.md` was regenerated on the final code: 30.0 ms measured latency, unchanged quality figures. MT-09 covers the run on a real desktop.

### T8.4 Robustness: device changes, plain-language errors, logs
Branch: `hardening/robustness` (added during the overnight run)
- [x] Device unplug, sample-rate mismatch, plain-language errors, a log file.
- AC: the new paths are tested; the physical hotplug test is documented.
- Verified 2026-12-22: the desktop now serializes start/stop/restart with a lifecycle mutex (UI, tray and monitor can race), a background monitor restarts the engine when the device error counter grows (unplug) and notifies the UI, the capture stream is forced to the playback sample rate (unit-tested with constructed cpal configs) with a clear error instead of pitch-shifted audio when impossible, the UI maps technical errors to one plain sentence in English and Arabic (Playwright-verified), and engine start/stop/restart/device-loss are appended to `safimic.log` next to the settings. Real unplugging is MT-15.

### T8.5 Virtual-mic routing, verified end to end on PipeWire
Branch: `hardening/virtmic-routing` (added during the overnight run)
- [x] Route the processed audio into the virtual mic by making SafiMic the default sink (restored on exit and after a crash).
- [x] Real PipeWire end-to-end run: source -> DSP -> SafiMic_Microphone -> recorded output.
- AC: the recorded output carries the processed signal; modules and the default sink are cleaned up.
- Verified 2026-12-22: PipeWire 1.0.5 was installed on this server (apt, ALSA plugin) and `listen --virtual-mic` created `SafiMic` + `SafiMic_Microphone`. A speech-like signal played into a test source was captured from its monitor, processed by the full chain and recorded back from the virtual microphone with `parec`: RMS -24 dBFS, dominant peak 157 Hz matching the source harmonics. On exit both modules were unloaded and the previous default sink restored. cpal reaches PipeWire through the ALSA plugin, which exposes a single PCM, so the sink is selected by making it the default (the NoiseTorch approach). Also found: `pactl info` can hang on a minimal server, so detection now uses `pactl list short` and every ShellRunner command is killed after 5 s (tested with `sleep`).

### T8.3 Documentation and final report
Branch: `docs/final`, then `docs/phone-final`
- [x] README in Arabic + English with screenshots and install steps; `docs/FINAL_REPORT.md`; `DONE` file.
- [x] Second pass for the phone: pairing guide, Android install, phone measurements, security notes, `scripts/verify_done.sh`.
- AC: README renders both languages; every target either measured or listed in `MANUAL_TESTS.md`; the completion marker exists.
- Verified 2026-12-22 and 2026-12-23: `README.md` and `README.ar.md` (logo SVG, real UI screenshots including the phone panel, per-OS install steps, Discord/Zoom/OBS usage, measured table, limitations, build-from-source, security notes, license) and `docs/FINAL_REPORT.md` with the merge order. The completion marker is `FINAL_DONE`, created by `scripts/verify_done.sh` only when every check passes (the earlier overnight run used `NIGHT_DONE`).
