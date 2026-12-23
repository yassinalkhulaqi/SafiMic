# SafiMic overnight run - final report

2026-12-22/23, autonomous run on `yassin-vps` (Ubuntu 24.04, 2 vCPU, 7.9 GiB RAM).
Scope: the whole desktop product (Linux + Windows), no Android work.
The test environment has no microphone, speakers or display; Xvfb was used for the UI, PipeWire was
installed to test the virtual microphone, and everything audible stays a manual test.

## What works (verified on this server)

- **Core denoising**: DeepFilterNet3 (vendored, pinned) and RNNoise behind one trait, with the full
  toggleable DSP chain. Benchmarked on a pinned 45-case set (LibriSpeech dev-clean x 5 degradation
  classes at 5 dB SNR, ESC-50 noise): raw PESQ 1.342 / STOI 0.795 / DNSMOS OVR 1.75, DeepFilterNet3
  1.696 / 0.852 / 2.75, full chain 1.652 / 0.843 / 2.47 - see `docs/BENCHMARKS.md`.
- **Latency**: measured by cross-correlation through each chain: 10.0 ms (RNNoise), 30.0 ms (DFN3),
  30.0 ms (tuned full chain) - all inside the 40 ms local budget.
- **Soak**: 1-hour run processed 11.7 hours of audio with zero drift, zero non-finite samples and no
  RSS growth (43.0 MB peak from 42.3 MB). The 8-hour run (21:52-05:52 UTC) processed 168 hours of
  audio (21x realtime): 0 drift, 0 non-finite samples, RSS 42.7 -> 43.6 MB (+0.91 MB).
- **Real-time engine** (`safimic-audio`): cpal capture/playback, lock-free rings, xrun counters,
  device-error recovery, graceful shutdown, fake device for tests; the audio callbacks are proven
  allocation-free by a counting-allocator test.
- **Linux virtual microphone**: created/cleaned up through `pactl` with crash-safe state, and
  verified end to end on real PipeWire 1.0.5 - a signal was captured, processed and recorded back
  from `SafiMic_Microphone` (RMS -24 dBFS, dominant 157 Hz matching the source).
- **Desktop app** (Tauri v2): one main screen (power, devices, strength, meters, before/after,
  presets, stage toggles), English/Arabic with RTL, dark/light, tray menu, persisted settings,
  first-run wizard. Real screenshots in `docs/screenshots/`; Playwright tests (mocked bridge) and
  axe-core (no serious violations) pass.
- **Packaging**: `SafiMic_0.1.0_amd64.deb` (16.2 MiB) and `SafiMic_0.1.0_amd64.AppImage` (42 MB) built
  locally; the AppImage starts on Xvfb. `.github/workflows/release.yml` builds Linux + Windows
  installers on a `v*` tag, publishes a draft pre-release and uploads `SHA256SUMS`.
- **Security**: `cargo audit` clean after the ringbuf upgrade; the unreachable tract-nnef advisory is
  documented.
- **README.md and README.ar.md** with the logo, real screenshots, install steps, app usage,
  measured results and limitations.

## What does not work or is not done

- **Phone as a microphone**: not implemented (the Android app was out of scope). The audio input
  layer is a trait (`Backend`), so it can be added without touching the DSP.
- **Windows-specific runtime behavior**: the code is cross-platform and CI builds it, but nothing
  can be run on Windows from here. The Windows installer is only built by CI. The virtual-mic
  detection logic is unit-tested with typical device names, not real ones.
- **The pre-release**: no tag was pushed. The workflow is ready; the maintainer should review the
  CI builds first (the `gh` token on this server is invalid, so no PR was opened either).
- **Fuzzing the link parser**: blocked - there is no link parser yet.
- **CI verdicts**: workflows were updated but cannot be observed from this server.

## What you must test (see `docs/MANUAL_TESTS.md`)

Listen to it with a real microphone (MT-13), check the virtual mic in Discord/Zoom/OBS on a real
desktop (MT-12), install the Windows driver and run the app on Windows (MT-14), unplug devices while
it runs (MT-15), and judge the presets by ear (MT-10, MT-11). The 8-hour soak on a real desktop is
MT-09.

## Merge order (oldest first)

Previous run (still unmerged): `docs/phase0-foundation`, `ci/rust-linux`, `ci/windows`, `ci/android`,
`ci/security`, `core/skeleton`, `core/wav-cli`, `core/rnnoise`, `core/deepfilternet`,
`core/dsp-chain`.

This run: `core/bench`, `core/latency`, `core/soak`, `core/preset-tuning`, `linux/rt-engine`,
`linux/virtmic`, `linux/app`, `windows/rt-engine`, `windows/virtmic`, `ui/shell`, `ui/wizard`,
`packaging/linux`, `hardening/security`, `hardening/robustness`, `hardening/virtmic-routing`,
`docs/final`.

Every branch is stacked on the previous one; merge them in that order (or merge `docs/final` and
fast-forward everything). Never merged by the agent.
