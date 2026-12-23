<p align="center">
  <img src="docs/logo.svg" width="96" alt="SafiMic logo" />
</p>

<h1 align="center">SafiMic</h1>

<p align="center">Make a cheap microphone sound clear - and use the result in any app.</p>

SafiMic is a free, open-source microphone cleaner for Windows and Linux. It captures your
microphone, removes noise with a neural network (DeepFilterNet3, with RNNoise as a light
fallback), runs an optional DSP chain (high-pass, gate, EQ, de-esser, compressor, AGC,
limiter, de-reverb) and exposes the result as a **virtual microphone** that Discord, Zoom,
OBS, browsers and games can record from.

No cloud, no account, no telemetry: everything runs on your machine.

| English, dark | English, light | Arabic (RTL) |
|---|---|---|
| ![Main screen, dark](docs/screenshots/main-dark.png) | ![Main screen, light](docs/screenshots/main-light.png) | ![Main screen, Arabic](docs/screenshots/main-arabic.png) |

![First-run wizard](docs/screenshots/wizard-dark.png)

## What it does

- **Real denoising**: DeepFilterNet3 (vendored, pinned) by default, RNNoise for low CPU.
- **One clean screen**: on/off, microphone and output pickers, strength slider, input/output
  meters, before/after A/B, presets (Meeting, Gaming, Podcast, Noisy room) and per-stage
  toggles.
- **Virtual microphone**: created automatically with PipeWire on Linux; on Windows it uses a
  signed third-party virtual audio driver that you install yourself (SafiMic never bundles a
  driver).
- **English and Arabic** (full RTL layout), dark and light themes, system tray, first-run
  wizard.
- **Modular input layer**: the engine's `Backend` trait is where a phone source can be added
  later.

## Measured results

From [`docs/BENCHMARKS.md`](docs/BENCHMARKS.md) (45 cases: 9 LibriSpeech dev-clean files x 5
degradations - keyboard, fan, street, babble, reverb - at 5 dB SNR; objective metrics only):

| Variant | SI-SDR (dB) | PESQ-WB | STOI | DNSMOS OVR | Latency (ms) |
|---|---|---|---|---|---|
| Raw (degraded input) | 3.84 | 1.342 | 0.795 | 1.75 | 0.0 |
| RNNoise | 7.32 | 1.486 | 0.812 | 2.37 | 10.0 |
| DeepFilterNet3 | 7.17 | 1.696 | 0.852 | 2.75 | 30.0 |
| Full chain (DFN3 + DSP) | 4.05 | 1.652 | 0.843 | 2.47 | 30.0 |

Higher is better. Latency is the measured algorithmic delay (cross-correlated through the
chain), without device buffers; the local-mic budget is 40 ms. A 1-hour soak processed 11.7 hours
of audio with zero drift, zero non-finite samples and no memory growth.

## Download and install

Installers are built by GitHub Actions on a version tag and published as a pre-release on the
[Releases page](https://github.com/yassinalkhulaqi/SafiMic/releases). Each release includes a
`SHA256SUMS` file - verify your download before installing.

### Linux (x64)

- **`.deb`** (Debian/Ubuntu): `sudo apt install ./SafiMic_0.1.0_amd64.deb`
- **AppImage**: `chmod +x SafiMic_0.1.0_amd64.AppImage && ./SafiMic_0.1.0_amd64.AppImage`

The virtual microphone needs PipeWire with PipeWire-Pulse (`pipewire-pulse` and
`pulseaudio-utils` provide `pactl`).

### Windows (10/11, x64)

Run `SafiMic_0.1.0_x64-setup.exe` (per-user install, no admin needed). For the virtual
microphone, install a signed virtual audio driver first:

1. [Virtual Audio Driver](https://github.com/VirtualDrivers/Virtual-Audio-Driver) (MIT, signed)
   - recommended; on Windows 10 use VB-CABLE if the driver does not install.
2. [VB-CABLE](https://vb-audio.com/Cable/) from the official site (SafiMic never bundles it).

Then reboot and open SafiMic; the wizard detects the driver.

## Use it with Discord, Zoom or OBS

1. Start SafiMic and press the big power button.
2. In the other app, choose **SafiMic Microphone** as the input device
   (on Windows: the recording endpoint of your virtual driver, e.g. "CABLE Output").
3. Keep SafiMic's output on the virtual speaker (SafiMic selects it automatically on Linux).

For OBS, add an "Audio Input Capture" source and pick the same device. If you hear echo, wear
headphones: there is no echo cancellation yet (by design, v1).

## Build from source

Requirements: Rust 1.87+, and on Linux `libwebkit2gtk-4.1-dev`, `libasound2-dev`,
`libayatana-appindicator3-dev`, `librsvg2-dev`, `patchelf`.

```sh
git clone https://github.com/yassinalkhulaqi/SafiMic
cd SafiMic
cargo build --release -p safimic-cli     # the engine CLI
cargo tauri build --bundles deb,appimage # the desktop app (from desktop/src-tauri)
cargo test --workspace                   # tests
```

Useful CLI commands:

```sh
safimic-cli process in.wav out.wav --preset meeting   # clean a file
safimic-cli listen --virtual-mic                      # live path + virtual mic
safimic-cli devices                                  # list audio endpoints
safimic-cli bench                                    # quality benchmark
safimic-cli latency --preset noisy-room               # measured latency
safimic-cli soak --hours 1                            # stability run
```

## Limitations

- **No echo cancellation**: use headphones when monitoring through speakers.
- **Phone as a microphone is not implemented yet**; the audio input layer is a trait so it can
  be added without touching the DSP.
- **Objective metrics only**: PESQ/STOI/DNSMOS are proxies; how it sounds with your mic and
  ears still needs a listening test (see `docs/MANUAL_TESTS.md`).
- The full DSP chain scores slightly below DeepFilterNet3 alone on the objective set; the
  presets keep the losing stages off by default (see `docs/DECISIONS.md`, ADR-017).
- Windows virtual audio needs a third-party signed driver; SafiMic does not ship one.
- The Android app is not part of this release.

## License

MIT - see [LICENSE](LICENSE). The vendored DeepFilterNet3 model and code are MIT/Apache-2.0
(see `vendor/deepfilternet/PROVENANCE.md`).
