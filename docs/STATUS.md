# SafiMic Status

Updated: 2026-12-21

## Current state

Phase 8 in progress on `hardening/virtmic-routing` (T8.5): with PipeWire installed on this
server, the full path source -> DSP -> `SafiMic_Microphone` was recorded and verified end to end
(the processed signal came back with the source's harmonics), and the virtual mic modules plus
the previous default sink were cleaned up on exit. Routing now sets the SafiMic sink as the
default (ALSA exposes a single PCM), and command execution has a timeout after `pactl info`
proved able to hang. The physical hotplug test is MT-15. The CI runs themselves are still
pending user verification. Nothing is merged yet (the user merges).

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

## Next

The 8-hour soak result, the README and the final report.

## Build environment verification (this server)

| Item | Result |
|---|---|
| OS | Ubuntu 24.04, x64, 2 cores, 3.8 GiB RAM, ~8.9 GiB free disk |
| Rust | 1.100.1 with clippy, rustfmt, cargo-audit, cargo-tauri |
| Node/npm | v22.23.4 / 10.9.9 |
| Java | OpenJDK 17 |
| git | SSH access to `origin` works (push/read) |
| gh CLI | installed, but the token is invalid - PRs cannot be created from here |
| crates.io | reachable (cargo fetch works) |
| webkit2gtk-4.1 | present (Tauri builds here) |
| ALSA headers | present (cpal builds here) |
| PipeWire / pactl | **missing** - real virtual-mic tests are manual |
| adb, Gradle, Android SDK | **missing** - Android builds run in CI; local APK tests are manual |
| cmake | missing (not needed with the chosen dependency set) |
| Microphone / speakers / display | absent - everything audible is a manual test |

Consequence: all hardware-dependent verification is tracked in `MANUAL_TESTS.md`; CI covers
Linux, Windows and Android builds.

## Open blockers

- `gh` token invalid: cannot open PRs. Branches are pushed; the user merges.
