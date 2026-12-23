# SafiMic Status

Updated: 2026-12-21

## Current state

Phase 3 complete through `linux/app` (T3.3): `safimic-cli listen` runs mic -> DSP -> output
(or the PipeWire virtual mic) with per-second stats and Ctrl+C, and `safimic-cli devices` lists
the endpoints. A 5-minute fake-device run in release mode had 0 capture overflows, 0 device
errors and only two warm-up playback underrun blocks. Real hardware and PipeWire are absent on
this server (MT-12, MT-13). The CI runs themselves are still pending user verification.
Nothing is merged yet (the user merges).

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

## Next

Phase 4 (Windows), then the desktop UI.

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
