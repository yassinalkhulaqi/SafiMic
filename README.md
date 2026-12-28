<p align="center">
  <img src="docs/logo.svg" width="96" alt="SafiMic logo" />
</p>

<h1 align="center">SafiMic</h1>

<p align="center">Make a cheap microphone sound clear - and use the result in any app.</p>

SafiMic is a free, open-source microphone cleaner for Windows, Linux and Android. It captures
your microphone - the computer's or your phone's - removes noise with a neural network
(DeepFilterNet3, with RNNoise as a light fallback), runs an optional DSP chain (high-pass,
gate, EQ, de-esser, compressor, AGC, limiter, de-reverb) and exposes the result as a
**virtual microphone** that Discord, Zoom, OBS, browsers and games can record from.

The **Android app** turns your phone into a wireless microphone: it streams the phone's mic to
the desktop over Wi-Fi (or USB), encrypted and paired by QR code, and the desktop treats it as
a normal input source.

No cloud, no account, no telemetry: everything runs on your machine and your local network.

<p align="center">
<a href="https://github.com/yassinalkhulaqi/SafiMic/releases/download/v0.2.6/SafiMic_0.2.6_x64-setup.exe"><img src="downloads/windows-download.png" width="110" alt="Download for Windows (.exe)"></a>
<a href="https://github.com/yassinalkhulaqi/SafiMic/releases/download/v0.2.6/SafiMic-v0.2.6.apk"><img src="downloads/android-download.png" width="110" alt="Download for Android (.apk)"></a><br>
<strong>Download SafiMic v0.2.6:</strong>
<a href="https://github.com/yassinalkhulaqi/SafiMic/releases/download/v0.2.6/SafiMic_0.2.6_x64-setup.exe">Windows (.exe)</a> ·
<a href="https://github.com/yassinalkhulaqi/SafiMic/releases/download/v0.2.6/SafiMic-v0.2.6.apk">Android (.apk)</a> ·
<a href="downloads/">All downloads</a>
</p>

| English, dark | English, light | Arabic (RTL) |
|---|---|---|
| ![Main screen, dark](docs/screenshots/main-dark.png) | ![Main screen, light](docs/screenshots/main-light.png) | ![Main screen, Arabic](docs/screenshots/main-arabic.png) |

| First-run wizard | Phone source (pairing) |
|---|---|
| ![First-run wizard](docs/screenshots/wizard-dark.png) | ![Phone pairing panel](docs/screenshots/phone-pairing.png) |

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
- **Phone as a microphone**: the Android app streams the phone mic over Wi-Fi or USB; pairing
  is a QR scan, the link is TLS-encrypted and token-authenticated, and the phone reconnects by
  itself. The Android app speaks English and Arabic too.
- **Modular input layer**: the engine's `Backend` trait feeds either a local device or the
  phone link, so the DSP and the virtual mic never change.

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
chain), without device buffers; the local-mic budget is 40 ms. **CPU**: the full Noisy Room
chain ran at **5.51x realtime** in a 7 s unpaced release soak on this 2-thread AMD EPYC 7763
VM, i.e. about **18% of one core** (9% of a core pair); the 8-hour run sustained 21x (~4.8%
of one core). A 1-hour soak processed 11.7 hours of audio with zero drift, zero non-finite
samples and no memory growth.

Phone link (localhost measurement, `cargo test -p safimic-net --test latency`): the jitter
buffer adds a median of **0.37 ms** (p95 0.42 ms) at steady state - it only builds a cushion
(60 ms target, 200 ms cap) when Wi-Fi jitter actually causes underruns. The phone budget of
120 ms therefore goes to the Wi-Fi round trip (measured on a real phone: MT-17) plus the 30 ms
DSP. The Android release APK is **0.29 MB**.

## Download and install

Installers are built by GitHub Actions on a version tag and published as a pre-release on the
[Releases page](https://github.com/yassinalkhulaqi/SafiMic/releases). Each release includes a
`SHA256SUMS` file - verify your download before installing.

**Click an icon to download that version directly** (v0.2.6 binaries are also committed in
[`downloads/`](downloads/) with their checksums):

<p>
<a href="https://github.com/yassinalkhulaqi/SafiMic/releases/download/v0.2.6/SafiMic_0.2.6_x64-setup.exe"><img src="downloads/windows-download.png" width="150" alt="Download for Windows (.exe)"></a>
<a href="https://github.com/yassinalkhulaqi/SafiMic/releases/download/v0.2.6/SafiMic-v0.2.6.apk"><img src="downloads/android-download.png" width="150" alt="Download for Android (.apk)"></a>
</p>

### Linux (x64)

- **`.deb`** (Debian/Ubuntu): `sudo apt install ./SafiMic_0.2.6_amd64.deb`
- **AppImage**: `chmod +x SafiMic_0.2.6_amd64.AppImage && ./SafiMic_0.2.6_amd64.AppImage`

The virtual microphone needs PipeWire with PipeWire-Pulse (`pipewire-pulse` and
`pulseaudio-utils` provide `pactl`).

### Windows (10/11, x64)

Run `SafiMic_0.2.6_x64-setup.exe` (per-user install, no admin needed). For the virtual
microphone, install a signed virtual audio driver first:

1. [Virtual Audio Driver](https://github.com/VirtualDrivers/Virtual-Audio-Driver) (MIT, signed)
   - recommended; on Windows 10 use VB-CABLE if the driver does not install.
2. [VB-CABLE](https://vb-audio.com/Cable/) from the official site (SafiMic never bundles it).

Then reboot and open SafiMic; the wizard detects the driver.

### Android (8.0+, `minSdk 26`)

Download `SafiMic-<tag>.apk` from the same release and install it
(`adb install -r SafiMic-<tag>.apk`, or open the file on the phone and allow installs from
that app). Releases without signing secrets are **debug-signed** - Android will show that in
the installer; it still installs and works. The app asks for the microphone, camera (only for
the QR scan) and notification permissions.

## Pair your phone

1. On the desktop, press power (or not - the link runs independently), choose **Phone** as
   the source and keep the QR code visible.
2. Install the SafiMic Android app, open it, press **Scan QR code** and point it at the code
   (or paste the link under "Enter code"). The QR contains the desktop address, the
   certificate fingerprint and a one-time pairing token.
3. The phone shows **Connected** and its level meter, the desktop lists the phone name.
   Speak: the audio arrives in the DSP chain and out through the virtual mic.
4. The phone reconnects automatically after Wi-Fi drops. Press **New code** on the desktop
   to invalidate an old pairing (the phone must scan again).
5. USB instead of Wi-Fi: enable USB debugging, plug the cable, press **USB cable** on the
   desktop (it runs `adb reverse`) and switch the phone app to USB mode.

**Not connecting?** Make sure phone and desktop are on the same Wi-Fi network; if the computer
has VPN/Docker/VM adapters, pick the right **Computer address** in the phone panel and re-scan;
on Windows, allow SafiMic through Windows Firewall for inbound TCP port 47820 (the panel tells
you when the automatic rule could not be added). If no virtual microphone appears in your
recording apps on Windows, install the signed virtual audio driver (see the Windows install
steps above), reboot, and select its speaker as SafiMic's output device.

## Use it with Discord, Zoom or OBS

1. Start SafiMic and press the big power button.
2. In the other app, choose **SafiMic Microphone** as the input device
   (on Windows: the recording endpoint of your virtual driver, e.g. "CABLE Output").
3. Keep SafiMic's output on the virtual speaker (SafiMic selects it automatically on Linux).

For OBS, add an "Audio Input Capture" source and pick the same device. If you hear echo, wear
headphones: there is no echo cancellation yet (by design, v1).

## Troubleshooting

### No "SafiMic Microphone" in OBS / Discord / Zoom (Linux)

- Make sure SafiMic is running and **Virtual microphone** is enabled (Setup). The device is
  created when the app starts and removed when it exits.
- In the other app pick **SafiMic Microphone** (a source), not "Monitor of SafiMic" and not a
  speaker/output device.
- PipeWire with PulseAudio compatibility must be running: `pactl info` should work and
  `pactl list short sources` should show `SafiMic_Microphone`. Install if needed:
  `sudo apt install pipewire-pulse pulseaudio-utils`.
- Flatpak/Snap apps may not see host Pulse/PipeWire sources. Use the native OBS/Discord
  package, or grant the app access to the PipeWire/Pulse socket.
- If you hear silence: confirm the SafiMic input meter moves (the real mic is selected) and
  that you pressed power. SafiMic v0.2.6 fixes a case where the virtual device could capture
  its own output and produce silence.

### No sound / no virtual mic (Windows)

- SafiMic does not ship a kernel audio driver. Install a signed virtual audio driver first
  ([Virtual Audio Driver](https://github.com/VirtualDrivers/Virtual-Audio-Driver), or
  VB-CABLE from the official site), then reboot.
- In SafiMic, enable **Virtual microphone** and select the driver's *playback/speaker*
  endpoint as SafiMic output (VB-CABLE: **CABLE Input (VB-Audio Virtual Cable)**).
- In OBS/Discord/Zoom, select the driver's *recording/microphone* endpoint as input
  (VB-CABLE: **CABLE Output (VB-Audio Virtual Cable)**). Do not select the speaker endpoint.
- Windows Settings → Privacy & security → Microphone: allow microphone access and allow desktop
  apps. If OBS still shows nothing, also check that the device is enabled in Sound settings.
- Use the in-app **Check setup** diagnostics and copy the report when reporting an issue.

### Phone QR scan does not open the camera (Android)

- Allow the **Camera** permission when prompted. If you denied it permanently: Android Settings
  → Apps → SafiMic → Permissions → Camera → Allow.
- If scanning still fails, use **Enter code** and paste the pairing link shown by the desktop
  app (the link starts with `safimic://pair?`).
- The camera is only used for the QR scan; no photos are stored.

### Phone does not connect

- Phone and desktop must be on the **same Wi-Fi/network** (not mobile data, not guest isolation).
- In the desktop phone panel pick the correct **Computer address** (avoid VPN/Docker/VM
  addresses) and scan a fresh QR code.
- Windows Firewall: allow SafiMic inbound TCP on the phone port (default **47820**). The desktop
  app tries to add this rule; if it cannot, add it manually.
- If pairing was regenerated, the old QR/token is invalid — press **New code** and scan again.
- USB mode: enable USB debugging, connect the cable, press **USB cable** on desktop (runs
  `adb reverse`) and switch the phone to USB mode.
- Certificate/token errors: the phone pins the desktop certificate. Re-scan the current QR code.

### Getting a useful bug report

- Desktop: **Check setup** → **Copy diagnostics**, and attach the log from **Open logs folder**
  (`safimic.log`). Diagnostics are redacted (no pairing token).
- Android: **Diagnostics** → **Copy diagnostics** / **Share logs**.

## Build from source

Requirements: Rust 1.87+, and on Linux `libwebkit2gtk-4.1-dev`, `libasound2-dev`,
`libayatana-appindicator3-dev`, `librsvg2-dev`, `patchelf`. For the Android app: JDK 17,
Android SDK 35 and Gradle 8.11 (the committed wrapper downloads it).

```sh
git clone https://github.com/yassinalkhulaqi/SafiMic
cd SafiMic
cargo build --release -p safimic-cli     # the engine CLI
cargo tauri build --bundles deb,appimage # the desktop app (from desktop/src-tauri)
cargo test --workspace                   # Rust tests

cd desktop/uitest && npm install && npm test   # UI tests (Playwright)

cd android && ./gradlew :app:assembleRelease   # the Android app
```

The Android release is signed with the debug key unless `SAFIMIC_KEYSTORE`,
`SAFIMIC_KEYSTORE_PASSWORD`, `SAFIMIC_KEY_ALIAS` and `SAFIMIC_KEY_PASSWORD` are set.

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
- **Phone link**: raw 16-bit PCM over TLS (no Opus yet), so it uses ~768 kbit/s - fine on Wi-Fi
  and USB, not meant for mobile data. Wi-Fi latency on a real phone is a manual test
  (MT-17); the in-process measurement covers only the buffering.
- **Android app**: the release APK is debug-signed unless signing secrets are configured;
  it is built and linted but not run on a physical phone here (MT-16).
- **Objective metrics only**: PESQ/STOI/DNSMOS are proxies; how it sounds with your mic and
  ears still needs a listening test (see `docs/MANUAL_TESTS.md`).
- The full DSP chain scores slightly below DeepFilterNet3 alone on the objective set; the
  presets keep the losing stages off by default (see `docs/DECISIONS.md`, ADR-017).
- Windows virtual audio needs a third-party signed driver; SafiMic does not ship one.

## Security notes

- The phone link is TLS 1.2/1.3 with a self-signed desktop certificate **pinned** by
  fingerprint (delivered in the QR code) and a 32-byte random token checked in constant time;
  no CA, no cloud, no accounts. An attacker on the LAN cannot impersonate the desktop without
  the pinned certificate, nor stream audio without the token.
- The pairing token and the TLS key live in the user's config directory (`phone-pairing.json`,
  `phone-identity.key`, mode 0600). Anyone who can read them can connect - they are user
  secrets, like an SSH key.
- The Android app requests microphone, camera (QR only), foreground-service, notification and
  wake-lock permissions; it has no analytics and no network code other than the link.
- The desktop listens on all interfaces on port 47820 by default; the token is the access
  control. Change the port in the config if you need to.

## License

MIT - see [LICENSE](LICENSE). The vendored DeepFilterNet3 model and code are MIT/Apache-2.0
(see `vendor/deepfilternet/PROVENANCE.md`).
