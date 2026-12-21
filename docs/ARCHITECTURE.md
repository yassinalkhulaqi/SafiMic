# SafiMic Architecture

Status: v1 design, 2026-12-21.

## 1. System context

SafiMic is one desktop application plus one Android app. The desktop owns processing and
the virtual microphone; the phone is only a capture device.

```mermaid
flowchart LR
    subgraph Phone["Android phone"]
        AMIC[Microphone] --> AAPP[SafiMic Android<br/>capture + Opus encode]
    end
    subgraph Desktop["Desktop (Windows / Linux)"]
        DNET[Phone link receiver<br/>TLS + Opus decode]
        LMIC[Local microphone]
        CORE[SafiMic core<br/>DSP chain]
        VMIC[Virtual microphone]
        UI[Desktop UI<br/>Tauri]
    end
    subgraph Apps["Any app"]
        DISCORD[Discord / Zoom / OBS / browser]
    end
    AAPP -- "Wi-Fi / USB, TLS 1.3, Opus" --> DNET
    DNET --> CORE
    LMIC -- "48 kHz mono" --> CORE
    CORE -- "48 kHz mono" --> VMIC
    VMIC --> DISCORD
    UI -. "control + meters" .-> CORE
```

Trust boundaries: the network segment between phone and desktop (see `THREAT_MODEL.md`),
and the boundary between SafiMic and the third-party Windows audio driver.

## 2. Workspace layout (Rust)

```text
SafiMic/
├── Cargo.toml                # workspace
├── crates/
│   ├── safimic-core/         # pure DSP + config types, no I/O, no OS calls
│   ├── safimic-audio/        # cpal device I/O, ring buffers, virtual mic backends
│   ├── safimic-net/          # phone link protocol (TLS, Opus, jitter buffer, QR)
│   ├── safimic-cli/          # offline engine: WAV in/out, bench, soak
│   └── safimic-desktop/      # Tauri app (Rust backend + web UI)
├── android/                  # Kotlin app (Gradle)
├── vendor/deepfilternet/     # pinned DeepFilterNet v0.5.6 source + model
├── scripts/                  # benchmark + packaging helpers (Python allowed here only)
├── docs/
└── .github/workflows/
```

Rules:

- `safimic-core` must not perform I/O, allocate in `process()`, or depend on a platform crate.
- The real-time audio callback never locks, allocates, logs, or blocks. Communication uses
  lock-free ring buffers (`ringbuf`) and atomics; parameters arrive as atomically-swapped
  immutable snapshots.
- Python exists only in `scripts/` for metric evaluation, never in the real-time path.

## 3. Real-time audio path

```mermaid
flowchart LR
    CAP[Capture callback<br/>cpal / phone decoder] --> RING1{{SPSC ring<br/>input}}
    RING1 --> DSP[DSP worker thread<br/>48 kHz mono f32]
    DSP --> RING2{{SPSC ring<br/>output}}
    RING2 --> PLAY[Playback callback<br/>to virtual mic sink]
    PARAM[UI thread] -- "atomic config snapshot" --> DSP
    DSP -- "meters (atomics)" --> PARAM
```

- Two callbacks (capture, playback) and one DSP worker. The DSP worker does the heavy work so
  capture callbacks never miss deadlines.
- Block size 480 samples (10 ms) at 48 kHz; the phone path uses 20 ms Opus frames.
- Backpressure policy: if the output ring overruns, drop the **oldest** block and count an
  xrun; never block the callback.

## 4. DSP chain

Stage order (each stage toggleable; bypass is a true dry path):

```mermaid
flowchart LR
    IN[48 kHz mono] --> HPF[High-pass<br/>80 Hz]
    HPF --> DN[Denoise<br/>DFN3 / RNNoise]
    DN --> DR[De-reverb<br/>optional]
    DR --> GATE[Gate + VAD]
    GATE --> EQ[EQ preset]
    EQ --> DS[De-esser]
    DS --> COMP[Compressor]
    COMP --> AGC[AGC]
    AGC --> LIM[Limiter<br/>-1 dBTP]
    LIM --> OUT[48 kHz mono]
```

- Resampling (rubato) wraps the chain only when the device rate is not 48 kHz.
- Denoisers run at 48 kHz: RNNoise in 480-sample frames; DeepFilterNet3 in its native frames.
- Strength slider → denoise attenuation limit, gate threshold, and AGC drive.
- Every stage exposes `reset()` so preset changes do not click.

## 5. Latency budget

| Segment | Local mic budget | Phone budget |
|---|---|---|
| Capture buffer | 10 ms | 20 ms (Opus frame) |
| Network + jitter buffer | — | 40-60 ms (3 frames adaptive) |
| Denoise (DFN3) | 30 ms (measured 1440 samples) | 30 ms |
| Rest of chain | < 5 ms | < 5 ms |
| Playback buffer | 10 ms | 10 ms |
| **Total target** | **≤ 40 ms** | **≤ 120 ms** |

Measured fact (2026-12-21): DeepFilterNet3 alone adds 1440 samples (30 ms) of algorithmic
latency (STFT delay 480 + 2 frames of lookahead). With 10 ms capture and playback buffers the
local path is ~50 ms, so meeting the 40 ms target needs ≤ 5 ms device buffers, RNNoise
(1 frame, ~10 ms), or the DeepFilterNet3 low-latency model. The real numbers are measured and
reported; the budget is a design constraint, not a claim. Real numbers: `docs/BENCHMARKS.md`.

## 6. Phone link protocol

```mermaid
sequenceDiagram
    participant D as Desktop
    participant P as Phone
    D->>D: generate self-signed cert (rcgen), fingerprint SHA-256
    D->>P: QR: safimic://pair?v=1&host=..&port=..&fp=..&token=..
    P->>P: user scans QR (zxing-core)
    P->>D: TCP connect (Wi-Fi or adb-forwarded port)
    P->>D: TLS 1.3 handshake, certificate pinned to fp from QR
    P->>D: HELLO {token, device name, codecs}
    D->>P: OK {session id, frame size}
    loop every 20 ms
        P->>D: AUDIO {seq, capture timestamp, Opus frame}
    end
    D->>P: STATS {rtt, loss} (every second)
```

- Transport: TLS 1.3 with a self-signed certificate; the QR-embedded fingerprint pins it, and
  the one-time token authenticates the first session. This gives encryption + authentication
  with zero extra crypto libraries on Android.
- Codec: Opus, 48 kHz mono, 20 ms frames, VBR 24-48 kbps; Opus PLC hides packet loss.
- Framing: `u16 length | u8 type | payload`; seq + capture timestamp for jitter/drift stats.
- USB mode: the desktop runs `adb forward tcp:<port> tcp:<port>`; the phone connects to
  `127.0.0.1:<port>` with the same protocol.

## 7. Virtual microphone strategy

| OS | Primary | Fallback | Mechanism |
|---|---|---|---|
| Linux | PipeWire via `pactl` (pipewire-pulse) | PulseAudio same commands | `module-null-sink` + `module-remap-source`; we write to the sink, apps read the remapped source. |
| Windows | Virtual Audio Driver (VirtualDrivers, MIT, signed) | VB-CABLE, user-installed from the official site | We render processed audio into the driver's virtual speaker; apps record from its virtual mic. |

We never write or sign a kernel driver. On Windows the wizard detects the driver, links to the
official installer, and verifies devices afterwards. VB-CABLE is never bundled unless its
license terms allow it (they require attribution/donation terms); the default is to guide the
user to the official installer.

## 8. Desktop UI

Decision: **Tauri v2** with a small vanilla TypeScript frontend (no React).

| Criterion | Tauri | egui |
|---|---|---|
| Size | App binary ~5-10 MB, system WebView | ~5 MB, self-contained |
| Audio latency | Same (audio never touches the UI) | Same |
| Arabic RTL | Native HTML `dir="rtl"` + text shaping | No RTL layout, manual shaping |
| Accessibility | Real DOM semantics, screen readers, keyboard | Immediate-mode, no accessibility tree |
| Dev speed | HTML/CSS/Tailwind-like, i18n via JSON | Custom widgets per control |

Accessibility and Arabic RTL are hard requirements (FR-D13, NFR-A1), so Tauri wins. On Windows
the WebView2 runtime ships with Windows 10/11; on Linux webkit2gtk is a package dependency.

## 9. Build and packaging

| Artifact | Tool |
|---|---|
| CLI | `cargo build --release -p safimic-cli` |
| Desktop Windows | Tauri bundler → NSIS `.exe` installer |
| Desktop Linux | Tauri → `.deb` + AppImage |
| Android | Gradle → debug-signed `.apk` when no signing secrets are present |

CI builds Linux, Windows and Android on every push (see Phase 1). Releases are GitHub
pre-releases tagged from the latest branch.

## 10. Benchmark harness

- `safimic-cli bench`: Rust side; decodes WAVs, runs each engine/full chain, writes per-file
  SI-SDR and timing to JSON.
- `scripts/bench_quality.py`: computes PESQ (`pesq`), STOI (`pystoi`) and DNSMOS (ONNX model)
  from the CLI outputs, merges with the Rust JSON, emits a Markdown table.
- Dataset manifest is pinned (file list + SHA-256) so numbers are reproducible.

## 11. Failure handling

- Denoiser error or timeout → switch to RNNoise, show a warning, keep audio flowing.
- Device unplugged → pause, wait for hotplug, auto-resume on the same or default device.
- Virtual mic missing → app still runs and meters, wizard offers repair steps.
- Phone disconnect → jitter buffer drains, then fall back to local mic if configured.
