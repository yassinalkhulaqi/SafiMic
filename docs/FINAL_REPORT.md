# SafiMic final report

2026-12-23, autonomous run on `yassin-vps` (Ubuntu 24.04, 2 vCPU, 3.8 GiB RAM).
Scope: the complete product - desktop (Linux + Windows) and the Android app - with the phone
as a normal audio source. The test environment has no microphone, speakers, display, phone or
Windows; Xvfb is used for the UI and everything audible or physical is a manual test.

## What works (verified on this server)

### Desktop

- **Core denoising**: DeepFilterNet3 (vendored, pinned) and RNNoise behind one trait, with the
  full toggleable DSP chain. On the pinned 45-case set (LibriSpeech x 5 degradation classes at
  5 dB SNR, ESC-50 noise): raw PESQ 1.342 / STOI 0.795 / DNSMOS OVR 1.75, DeepFilterNet3
  1.696 / 0.852 / 2.75, full chain 1.652 / 0.843 / 2.47 - see `docs/BENCHMARKS.md`.
- **Latency**: 10.0 ms (RNNoise), 30.0 ms (DFN3 and the tuned full chain), all inside the
  40 ms local budget.
- **CPU**: the full Noisy Room chain ran at 5.51x realtime in a 7 s unpaced release soak
  (~18.2% of one core, 9.1% of a core pair, on the 2-thread EPYC 7763 VM); the 8-hour run
  sustained 21x (~4.8% of one core).
- **Soak**: the 8-hour run (21:52-05:52 UTC) processed 168 hours of audio with 0 drift,
  0 non-finite samples and RSS 42.7 -> 43.6 MB (+0.91 MB).
- **Real-time engine**: cpal capture/playback, lock-free rings, xrun counters, device-error
  recovery, fake device for tests; the audio callbacks are allocation-free (counting
  allocator test).
- **Virtual microphone**: PipeWire sink/source lifecycle verified end to end (signal
  captured, processed, recorded back from `SafiMic_Microphone`); Windows uses a signed
  third-party driver detected by name.
- **Desktop app** (Tauri v2): power, source picker (microphone/phone), strength, meters,
  before/after, presets, stage toggles, EN/AR with RTL, dark/light, tray, wizard, persisted
  settings, plain-language errors, log file. 8 Playwright tests and axe-core pass.

### Phone link and Android app

- **Link protocol** (`safimic-net`): TLS 1.2/1.3 server with a self-signed certificate that
  the phone pins by SHA-256 fingerprint (from the QR), plus a 32-byte token compared in
  constant time. 20 ms PCM frames into an adaptive jitter buffer (60 ms target, 200 ms cap)
  exposed as a `CaptureSource`; newest connection wins; USB via `adb reverse`.
- **Measured buffering** (`cargo test -p safimic-net --test latency`, repeated 3x): median
  **0.37 ms**, p95 **0.42 ms** at steady state - the buffer adds no fixed cushion when the
  network is steady and only grows after underruns.
- **Android app** (Kotlin, minSdk 26, target 35): QR scan or pasted code, pinned TLS client,
  foreground service with a microphone-type notification, wake lock, mute, automatic
  reconnect with backoff, 48 kHz capture (44.1 kHz resampled when needed), level meter,
  connection state, USB switch, English/Arabic with RTL.
- **Android build**: 9 JVM unit tests pass, `lintDebug`/`lintRelease` pass (warnings only),
  release APK **301,021 bytes (0.29 MB)** - the 10 MB target is met with a large margin -
  debug APK 1.2 MB.
- **Desktop packaging**: `SafiMic_0.1.0_amd64.deb` (16.97 MiB, deps include
  `pulseaudio-utils`) and `SafiMic_0.1.0_amd64.AppImage` (91.33 MiB) built and smoke-tested
  under Xvfb.
- **Security**: `cargo audit` reports no vulnerabilities (6 allowed unmaintained/unsound
  warnings from the pinned tract/nnnoiseless trees, documented); the pairing parser survived
  50,000 deterministic random inputs.

### Test totals

141 Rust tests (core 64, net 38, audio 16, CLI 18, DFN 5) + 8 Playwright UI tests + 9 Android
JVM tests, all passing locally (`cargo test --workspace --all-targets -- --test-threads=1`;
serial execution avoids CPU contention between the real-time soak tests on a 2-core box -
see ADR-021). Local installers in `dist/` are accompanied by `dist/SHA256SUMS`.

## What does not work or is not verified

- **CI/CD (verified 2026-12-24 via the public GitHub API)**: on `ci/fix-all` and tag `v0.2.4`,
  CI (fmt, clippy, Linux + Windows tests/builds, Playwright UI), Android (tests, lint, APKs),
  Security (audit, deny, gitleaks) and Release all completed **success**. The earlier main and
  v0.2.0-v0.2.3 runs failed (see ADR-022) and are superseded by v0.2.4.
- **Pre-release v0.2.4** (complete, verified): `SafiMic_0.1.0_x64-setup.exe` (13,234,559 bytes),
  `SafiMic-v0.2.4.apk` (301,021 bytes), `SafiMic_0.1.0_amd64.deb`,
  `SafiMic_0.1.0_amd64.AppImage` and `SHA256SUMS`. Copies are in `dist/` here and verify
  against `checksums/SHA256SUMS`. The incomplete v0.2.0-v0.2.3 pre-releases remain on GitHub
  for the maintainer to delete (needs an authenticated token).
- **Windows runtime**: the code is cross-platform and CI builds it; nothing can run on
  Windows here. The installer is CI-only.
- **A real phone**: the Android app was built, linted and unit-tested, never installed on a
  device. Wi-Fi latency, background survival and battery behavior are MT-16/MT-17.
- **Wi-Fi latency**: the 120 ms phone budget is unmeasured (only the 0.4 ms local buffering
  is measured); the network part needs a real phone (MT-17).
- **Fuzzing**: `cargo-fuzz` needs nightly, which is not installed; the deterministic
  50,000-input property test covers the pairing parser instead.
- The `AppImage` grew from 42 MB to 91 MB after the phone/TLS dependencies and the current
  Tauri bundler; it still starts.

## BLOCKED (and why)

| Item | Why | What unblocks it |
|---|---|---|
| Opening the PRs | `gh` token invalid; only SSH git works | The maintainer opens the PRs from the pushed branches |
| Merging `ci/fix-all` and deleting superseded pre-releases v0.2.0-v0.2.3 | `gh` token invalid for write operations (reads work via the public API, which is how the green runs above were verified) | Maintainer merges the PR from the pushed branch and deletes the old pre-releases |
| Real phone / Wi-Fi / Windows / audible tests | No hardware here | `docs/MANUAL_TESTS.md` (MT-04..MT-18) |

## Merge order (stacked, oldest first)

The earlier stack is already merged into `main` (PRs #29-#33). Only this run's stack remains:

1. `net/protocol` - encrypted phone link + desktop phone source
2. `android/app` - the Android app
3. `ci/phone-release` - UI tests in CI, APK in the release workflow, Playwright harness move
4. `docs/phone-final` - READMEs, manual tests, this report, `scripts/verify_done.sh`
5. `final/checks` - CPU figures, `dist/SHA256SUMS`, serialized soak tests, final README/report pass
6. `ci/fix-all` - CI/CD fixes (ADR-022) and the Windows phone-link fix; all CI green, v0.2.4 released

All stacked branches above (1-5) are merged into `main` and deleted; only `main`, `ci/fix-all`
and dependabot branches remain.

Merging `ci/fix-all` into `main` is the only step left for the maintainer. Never merged by the agent.

## Addendum 2026-12-24 - connection and virtual-mic fixes (v0.2.5)

Reported problems and code-level causes fixed on `fix/connections-vmic` (ADR-023):
the Linux virtual microphone now exists from app launch until quit (not only while cleaning),
Windows virtual-device detection covers Virtual Audio Cable / SteelSeries Sonar / generic
virtual endpoints with explicit output-selection guidance, the pairing QR code uses a ranked
physical LAN address (Docker/VM/VPN/CGNAT filtered) with a user picker in the phone panel, the
desktop attempts a Windows Firewall rule for the phone port with a plain-language hint, and the
Android client keeps a stream timeout so Wi-Fi drops reconnect in seconds. Verified locally
(workspace tests, Windows cross-check, Wine-era net tests unaffected, Android lint/tests,
Playwright incl. the picker, PipeWire launch E2E). Real Windows/phone checks: MT-19/MT-20.
