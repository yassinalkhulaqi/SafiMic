# SafiMic Status

Updated: 2026-12-21

## Current state

Phase 2 in progress on `core/latency` (T2.7): measured latency (speech-like probe
through each chain) is 10.0 / 30.0 / 35.3 ms for RNNoise / DFN3 / full chain, matching the
reported algorithmic latency and inside the 40 ms budget. The benchmark harness runs on a pinned
LibriSpeech + ESC-50 dataset and writes `docs/BENCHMARKS.md` with measured SI-SDR, PESQ-WB,
STOI and DNSMOS for raw, RNNoise, DeepFilterNet3 and the full chain (45 cases, two
consecutive runs byte-identical). The full chain currently scores below DFN3 alone; preset
tuning is T2.9. The CI runs themselves are still pending user verification. Nothing is
merged yet (the user merges).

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

## Next

T2.8 soak harness, T2.9 preset tuning (full chain currently scores below DFN3 alone),
then the Linux real-time engine.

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
