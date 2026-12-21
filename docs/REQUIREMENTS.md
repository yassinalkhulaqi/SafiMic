# SafiMic Requirements

Status: v1 scope, agreed 2026-12-21. Changes go through `docs/DECISIONS.md`.

## 1. Vision

SafiMic (صفيميك) is a free, open-source microphone cleanup tool. It makes speech from a
cheap laptop mic or a phone sound clear and natural, and exposes the result to any app
(Discord, Zoom, OBS, browsers) as a normal microphone. It runs entirely on the user's own
machines: no cloud, no account, no telemetry.

## 2. Users

| Persona | Situation | Needs |
|---|---|---|
| Casual caller | Noisy room, laptop mic | One button, phone-as-mic option, Arabic UI |
| Gamer/streamer | Mechanical keyboard, fan | Clean mic for Discord/OBS, low latency |
| Podcaster | Wants natural voice | EQ/compressor/de-esser, before/after listen |
| Phone-only user | Laptop has no good mic | Pair phone in seconds, no cable |

## 3. Product goals

- G1 Clean speech in real time from a cheap mic.
- G2 Publish a virtual microphone every app can use.
- G3 Use an Android phone as microphone over Wi-Fi or USB.
- G4 Simple enough for a non-technical user (one main screen + wizard).
- G5 Private by construction: local processing only.
- G6 Bilingual UI: Arabic (RTL) and English.

## 4. Non-goals (v1)

- macOS desktop build (Tauri supports it; not required by the mission).
- Acoustic echo cancellation (the DSP chain assumes headphones; documented in UI help).
- Music production features or multi-track editing.
- Writing our own Windows kernel audio driver.
- Any cloud service, account system or telemetry.
- iOS app.

## 5. Functional requirements

### 5.1 Desktop app (Windows 10/11 x64, Linux x64)

| ID | Requirement |
|---|---|
| FR-D1 | Pick a local microphone as input; survive hotplug. |
| FR-D2 | Pick a paired Android phone as input (Wi-Fi or USB). |
| FR-D3 | Expose processed audio as a virtual microphone. |
| FR-D4 | Master on/off that stops processing and releases devices gracefully. |
| FR-D5 | Strength slider (0-100) mapped to denoise attenuation and gate/VAD aggressiveness. |
| FR-D6 | Input and output level meters (peak + RMS, dBFS). |
| FR-D7 | Before/after listen button (A/B processed vs bypass) for headphones. |
| FR-D8 | Presets: Meeting, Gaming, Podcast, Noisy Room; each a full chain config. |
| FR-D9 | Per-stage toggles: high-pass, denoise, de-reverb, gate, EQ preset, de-esser, compressor, AGC, limiter. |
| FR-D10 | First-run wizard: detect virtual mic, guide installation, playback test. |
| FR-D11 | System tray: enable/disable, show/hide, quit. |
| FR-D12 | Persist settings between runs. |
| FR-D13 | UI localized in English and Arabic with correct RTL layout. |
| FR-D14 | Clear degradation: fall back to RNNoise if DeepFilterNet fails; warn if the virtual mic is missing. |

### 5.2 Android app (Android 8+)

| ID | Requirement |
|---|---|
| FR-P1 | Pair with the desktop by scanning a QR code. |
| FR-P2 | Stream the microphone over Wi-Fi using Opus inside an encrypted and authenticated channel. |
| FR-P3 | USB mode through adb (same protocol over a forwarded port). |
| FR-P4 | Reconnect automatically after network glitches. |
| FR-P5 | Minimal UI: connection state, level meter, mute, server info. |
| FR-P6 | No cloud, accounts or telemetry. The only network destination is the paired desktop; `INTERNET` is unavoidable for LAN sockets but no other host is ever contacted. |
| FR-P7 | Release APK under 10 MB. |
| FR-P8 | (Last milestone) optional local recording of cleaned audio. |

### 5.3 CLI core engine

| ID | Requirement |
|---|---|
| FR-C1 | `safimic-cli process in.wav out.wav --preset <name>` WAV in, clean WAV out. |
| FR-C2 | `safimic-cli bench` runs the quality benchmark and writes a machine-readable report. |
| FR-C3 | `safimic-cli soak --hours 8` long run with xrun/RSS/drift accounting. |
| FR-C4 | Every DSP stage independently toggleable from the CLI. |

## 6. Non-functional requirements

These are the measurable targets from the mission. Each has one canonical measurement method.

| ID | Target | Measurement method |
|---|---|---|
| NFR-L1 | Added latency, local mic ≤ 40 ms | Impulse-response loopback through the real pipeline on this machine, plus manual mic loopback on a real desktop. Reported as median of 20 runs. |
| NFR-L2 | Added latency, phone over Wi-Fi ≤ 120 ms | Capture-to-playback timestamp difference in the app, verified on a real phone (manual test), plus a network simulator run here. |
| NFR-C1 | CPU < 15% of one core pair on a mid-range laptop | 60 s of 48 kHz speech through the full chain; CPU time / audio time; 15% of a core pair = 30% of one core on a 2-core machine. Hardware caveat recorded with every number. |
| NFR-Q1 | Quality: PESQ, STOI, SI-SDR, DNSMOS on a public noisy-speech set (keyboard, fan, street, babble, reverb) comparing raw vs RNNoise vs DeepFilterNet3 vs full chain | `scripts/bench_quality.py` + `safimic-cli bench`; fixed dataset manifest, fixed seeds, fixed model files. |
| NFR-S1 | 8-hour soak, no crash, no drift, no memory growth | `safimic-cli soak --hours 8`: output sample count must equal input, RSS growth < 20 MB, zero xruns. |
| NFR-X1 | APK < 10 MB | `ls -l` on the release APK in CI. |
| NFR-X2 | No Python in the real-time path | Code review + dependency check: RT crates never link Python. |
| NFR-P1 | Privacy: no network egress except the phone link | Integration test with a network namespace; manual firewall test. |
| NFR-P2 | Security: phone link is encrypted and authenticated | Protocol test suite: MITM with wrong fingerprint must fail; replay must fail. |
| NFR-A1 | Accessibility: full keyboard operation, screen-reader labels, AA contrast, RTL | Playwright + axe checks in CI; manual screen-reader test. |

## 7. Quality presets

| Preset | Intent |
|---|---|
| Meeting | Speech intelligibility first, moderate noise suppression, gentle compression. |
| Gaming | Aggressive noise/gate, low latency, punchy EQ. |
| Podcast | Natural voice, de-esser, compressor, mild AGC. |
| Noisy Room | Maximum denoise + de-reverb, stronger gate, conservative EQ. |

## 8. Supported platforms

| Component | Platforms |
|---|---|
| Desktop | Windows 10/11 x64, Linux x64 (PipeWire, PulseAudio compatibility) |
| Phone | Android 8.0+ (arm64-v8a) |

## 9. Constraints

- Core and desktop in Rust; no Python in the real-time path.
- DeepFilterNet3 pinned to v0.5.6 and vendored; RNNoise (`nnnoiseless`) as the light fallback.
- Windows virtual mic uses a signed third-party driver; we never write a kernel driver.
- No secrets or signing keys in the repository.
