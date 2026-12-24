# SafiMic Status

Updated: 2026-12-23

## Current state

The Android app is now in scope and the product is feature-complete. The phone link, the
Android app, the release/UI CI and the final documentation are done in a new stack on top of
the earlier one. Nothing is merged - the user merges (see `docs/FINAL_REPORT.md` for the order).

New in this run:

| # | Branch | Task | State | Pushed |
|---|---|---|---|---|
| 27 | `net/protocol` | T6.3 phone source on the desktop (pinned TLS link, jitter buffer, QR, USB) | done (37 net tests) | yes |
| 28 | `android/app` | T6.1/T6.2 Android app (pairing, foreground service, UI, tests) | done (lint clean, release APK 301,021 bytes) | yes |
| 29 | `ci/phone-release` | T7.3/T7.4 APK in the release workflow, UI tests in CI | done (workflows edited) | yes |
| 30 | `docs/phone-final` | T6.4/T8.3 docs, manual tests, final report, `scripts/verify_done.sh` | done locally | yes |
| 31 | `final/checks` | CPU figures, checksums, serialized soak tests, final pass | merged (PR #37), branch deleted | yes |
| 32 | `ci/fix-all` | CI/CD fixes + Windows phone-link fix (ADR-022); v0.2.4 release complete | merged (PR #38), branch deleted | yes |
| 33 | `fix/connections-vmic` | Virtual mic lives with the app; LAN address ranking + picker; Firewall hint; Android half-open reconnect (ADR-023) | done locally, pending CI/tag v0.2.5 | yes |

## Branch order (stacked)

| # | Branch | Task | State | Pushed |
|---|---|---|---|---|
| 1 | `docs/phase0-foundation` | T0.1 documentation | done | yes |
| 2 | `ci/rust-linux` | T1.1 Rust CI (Linux) | in progress (local checks pass) | yes |
| 3 | `ci/windows` | T1.2 Rust CI (Windows) | in progress (pending CI) | yes |
| 4 | `ci/android` | T1.3 Android CI | in progress (pending CI) | yes |
| 5 | `ci/security` | T1.4 Security CI | in progress (pending CI) | yes |
| 6 | `core/skeleton` | T2.1 Core types | done (verified locally) | yes |
| 7 | `core/wav-cli` | T2.2 WAV CLI | done (verified locally) | yes |
| 8 | `core/rnnoise` | T2.3 RNNoise | done (verified locally) | yes |
| 9 | `core/deepfilternet` | T2.4 DeepFilterNet3 | done (verified locally) | yes |
| 10 | `core/dsp-chain` | T2.5 Full DSP chain | done (verified locally) | yes |
| 11 | `core/bench` | T2.6 Benchmark harness | done (verified locally) | yes |
| 12 | `core/latency` | T2.7 Latency measurement | done (verified locally) | yes |
| 13 | `core/soak` | T2.8 Soak harness | done (verified locally) | yes |
| 14 | `core/preset-tuning` | T2.9 Preset tuning | done (verified locally) | yes |
| 15 | `linux/rt-engine` | T3.1 cpal engine | done (verified locally) | yes |
| 16 | `linux/virtmic` | T3.2 PipeWire virtual mic | done (verified locally) | yes |
| 17 | `linux/app` | T3.3 Linux app loop | done (verified locally) | yes |
| 18 | `windows/rt-engine` | T4.1 Windows engine | done (no code; CI build) | yes |
| 19 | `windows/virtmic` | T4.2 Windows virtual mic | done (logic verified locally) | yes |
| 20 | `ui/shell` | T5.1 shell + T5.2 i18n | done (verified locally) | yes |
| 21 | `ui/wizard` | T5.3 wizard + a11y | done (verified locally) | yes |
| 22 | `packaging/linux` | T7 packaging | deb/AppImage done; Windows/pre-release CI-only | yes |
| 23 | `hardening/security` | T8.1 Security | done (fuzz blocked) | yes |
| 24 | `hardening/robustness` | T8.4 Robustness | done (verified locally) | yes |
| 25 | `hardening/virtmic-routing` | T8.5 PipeWire E2E | done (verified locally) | yes |
| 26 | `docs/final` | T8.2/T8.3 docs + report | done (verified locally) | yes |

## Next

Review the stack from `net/protocol` to `docs/phone-final`, merge in order, then push a `v*`
tag so the release workflow builds the four installers.

## Build environment verification (this server)

| Item | Result |
|---|---|
| OS | Ubuntu 24.04, x64, 2 cores, 3.8 GiB RAM, ~8.9 GiB free disk |
| Rust | 1.100.1 with clippy, rustfmt, cargo-audit, cargo-tauri |
| Node/npm | v22.23.4 / 10.9.9 |
| Java | OpenJDK 21 (the Android build uses it; CI uses 17) |
| git | SSH access to `origin` works (push/read) |
| gh CLI | installed, but the token is invalid - PRs cannot be created from here |
| crates.io | reachable (cargo fetch works) |
| webkit2gtk-4.1 | present (Tauri builds here) |
| ALSA headers | present (cpal builds here) |
| PipeWire / pactl | installed (PipeWire 1.0.5) - the virtual mic was verified end to end |
| Android SDK 35 | **present** (`~/android-sdk`); the Gradle wrapper pins 8.11.1 |
| adb, a phone | **missing** - installing on a real phone is a manual test (MT-04..MT-06) |
| cmake | missing (not needed with the chosen dependency set) |
| Microphone / speakers / display | absent - everything audible is a manual test |

Consequence: all hardware-dependent verification is tracked in `MANUAL_TESTS.md`; CI covers
Linux, Windows and Android builds.

## Open blockers

- `gh` token invalid: cannot open PRs or read CI from this server. Branches are pushed over
  SSH; the user opens/merges and checks the runs.
- Pre-release `v0.2.4` is published and complete (Windows .exe, Android .apk, Linux
  .deb/.AppImage, `SHA256SUMS`), verified via the public GitHub API; the superseded
  v0.2.0-v0.2.3 pre-releases await deletion by the maintainer (needs a valid token).
- All merged stacked branches were deleted locally and remotely; only `main`, `ci/fix-all`
  and dependabot branches remain.
