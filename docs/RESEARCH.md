# SafiMic Research

Phase 0 research: existing tools, verified technical claims, and what SafiMic does better.
All claims below were checked against the listed source on 2026-12-21.

## 1. Existing tools

| Tool | Platform | Cleanup | Virtual mic | Phone as mic | Price / source | Notes |
|---|---|---|---|---|---|---|
| [NoiseTorch](https://github.com/noisetorch/NoiseTorch) | Linux | RNNoise only | Yes (Pulse/PipeWire) | No | Free, open source | Single effect, one mic at a time, no EQ/compressor/AGC; ~10 ms input latency; no echo cancellation. |
| [EasyEffects](https://github.com/wwmm/easyeffects) | Linux (PipeWire) | RNNoise + DeepFilterNet + many plugins | Yes (PipeWire source) | No | Free, GPL-3.0 | Very powerful but a full effects rack: steep learning curve; not aimed at non-technical users. |
| [SteelSeries Sonar](https://steelseries.com/gg/sonar) | Windows | ClearCast AI NC | Yes | No | Free with GG, account required | Windows only; requires the SteelSeries GG app and an account; mixer-focused. |
| [Dolby On](https://www.dolby.com/apps/dolby-on) | Android/iOS | Noise reduction + EQ/comp/limiter | No (recorder) | No | Free, proprietary | Records on the phone; does not expose a live microphone to the PC. |
| [WO Mic](https://wolicheng.com/womic/) | Android/iOS + Windows | None | Yes (Windows kernel device) | Yes | Free, ad-supported, closed source | Phone as mic over USB/BT/Wi-Fi; 48 kHz 16-bit mono; no audio cleanup; no documented encryption. |

## 2. What SafiMic does better

1. **All-in-one on desktop and phone.** A full cleanup chain plus a virtual microphone on
   Linux *and* Windows, and the phone as a first-class source - none of the five does all three.
2. **A real DSP chain, not one effect.** High-pass, denoise, de-reverb, gate, EQ, de-esser,
   compressor, AGC, limiter, each toggleable, with four presets for non-technical users.
3. **Private by construction.** No account, no telemetry, no cloud, no ads; the phone link is
   encrypted and authenticated (TLS 1.3, QR-pinned) - unlike WO Mic's undocumented link.
4. **Open source and free.** No proprietary driver required; the Windows driver is MIT
   (SignPath-signed) with a clearly explained official installer fallback.
5. **Bilingual Arabic/English UI with true RTL.** No competitor ships an Arabic-first UI.
6. **Measured quality, not marketing.** PESQ/STOI/SI-SDR/DNSMOS benchmarks with a pinned
   dataset are published in the repository and reproducible.
7. **Simplicity.** One screen with a big on/off button and a wizard, versus EasyEffects'
   routing and plugin concepts.

## 3. Verified technical facts

### DeepFilterNet
- Latest release **v0.5.6**, published 2023-08-31. Source: GitHub releases page.
- Code and model weights are **dual-licensed MIT / Apache-2.0**. Source: `LICENSE` at v0.5.6
  and the README's license section (weights included per the 2026 README clarification).
- The Rust crate in the repo is `deep_filter` (lib name `df`). The crates.io copy is stale
  (`deep_filter` 0.2.5, 2022-07-28), so SafiMic vendors v0.5.6 instead of trusting the registry.
- **It is pure Rust** (rustfft + tract-onnx): no C toolchain, no cmake. Verified by building the
  vendored crate here.
- Measured on this server (release build): hop 480, fft 960, lookahead 2 ->
  **30 ms algorithmic latency**; 0.92 ms of CPU per 10 ms frame (~9% of one core).
- EasyEffects wraps it as a LADSPA plugin; that is not how SafiMic integrates it.
- Consequence: pin v0.5.6, vendor source + model, record SHA-256 hashes.

### RNNoise
- `nnnoiseless` 0.5.2 (2025-12-18) is a pure-Rust port of Xiph's RNNoise (no C toolchain).
- Operates at 48 kHz with 480-sample frames, which fits our 10 ms block size exactly.
- Consequence: use it as the fallback/light engine with zero build dependencies.

### Windows virtual audio driver
- [VirtualDrivers/Virtual-Audio-Driver](https://github.com/VirtualDrivers/Virtual-Audio-Driver):
  original code **MIT**; Microsoft Sysvad sample parts **MS-PL**.
- Latest release 25.7.14 is **signed via SignPath**. But the signed INF targets
  `NTamd64.10.0...22000` (Windows 11); Windows 10 installs are rejected (upstream issue #23).
- Consequence: Windows 11 works with the signed driver; Windows 10 needs VB-CABLE until fixed.

### VB-CABLE
- Proprietary **donationware** by VB-Audio. The licensing page allows distributing the
  package **AS IS** with attribution and donation visibility; professional deployments need
  purchased licenses; modifying/rebranding is not allowed.
- Consequence: never bundle by default; link the official installer and explain donations.

### Other crates (crates.io, 2026-12-21)
- `cpal` 0.18.2 (cross-platform device I/O), `opus` 0.4.0 (libopus bindings),
  `rubato` 5.1.1 (resampling), `ringbuf` 0.6.0 (lock-free SPSC).

## 4. Build-environment findings (this server)

- Rust 1.100.1, Node 22, Java 17 present; no Gradle/SDK/adb, no PipeWire, no mic, no display.
- webkit2gtk-4.1 and ALSA dev headers are present, so Tauri and cpal compile here.
- crates.io and github.com are reachable; `gh` token is invalid (no PRs from here).
- Consequence: CI covers Windows/Android builds, hardware behavior is manual-tested.
