# SafiMic Final Fix Report

Date: 2026-12-26
Workspace: `/home/azureuser/project/SafiMic`
Active stacked fix branches (pushed, PRs not merged by agent): 
1. `fix/audit-virtual-mic-and-android` (base `main`) — PR: https://github.com/yassinalkhulaqi/SafiMic/pull/new/fix/audit-virtual-mic-and-android
2. `fix/e2e-tests-and-hygiene` (stacked on 1) — PR: https://github.com/yassinalkhulaqi/SafiMic/pull/new/fix/e2e-tests-and-hygiene

`gh pr create` failed with HTTP 401 (bad token in environment); branches are pushed and PR links above are the GitHub-provided create URLs.

## Reported bugs and root causes

### 1) "The cleaned microphone does not appear / produces no sound in OBS (and likely in other apps) when the phone or a mic is connected to the desktop app"

**Root cause A (Linux, reproduced and measured):** creating the PipeWire virtual source made WirePlumber
switch the default capture source to `SafiMic_Microphone`. SafiMic's engine captures the default input
when no explicit input is selected, so it captured its own virtual-mic output (silence/feedback) instead
of the real microphone. 
- Reproduced on Ubuntu 24.04 / PipeWire 1.0.5 / wireplumber.
- Evidence: after creating the remap source, `pactl get-default-source` became `SafiMic_Microphone`.
- Evidence: a 5 s recording from `SafiMic_Microphone` while the engine ran contained 98304 samples with
  peak=0, RMS=0.000000 (-240 dBFS) — pure silence.

**Fix A:** save the previous default source before creating the virtual mic, restore it after creation,
restore on close, and restore during stale-module cleanup (backward-compatible state file). Added unit
tests for restore + stale cleanup + quoted description.

**Root cause B (Linux, confirmed):** remap-source description property was passed without quoting for
spaces (`device.description=SafiMic Microphone`), so PipeWire exposed description `SafiMic`.
**Fix B:** quote the module-arg property (`device.description='SafiMic Microphone'`).

**Root cause C (Windows, confirmed by code):** the virtual-mic toggle was ignored in the non-Linux
start path (`ensure_virtual_mic` was a no-op and output stayed `settings.output_device`/default), so
audio was never routed to the virtual-driver render endpoint.
**Fix C:** when virtual mic is enabled on Windows, auto-select the detected virtual playback endpoint
(unless a user output is already chosen).

**Root cause D (phone path):** the Android QR scan bug (below) prevented real phone pairing, so the
"phone connected to desktop app" scenario could not deliver audio. The desktop/network path itself
passes protocol tests (TLS pinning, wrong token, reconnect after drop, loopback stream).

**What was verified automatically:** `scripts/e2e_virtual_mic_linux.sh` (PipeWire+pipewire-pulse) plays
a synthetic noisy tone into a null input, runs `safimic-cli listen --virtual-mic`, records from
`SafiMic_Microphone` with `parecord`, and asserts non-silent captured audio and no default-source hijack.
Result: PASS (98304 samples, peak 16074, RMS 0.252216, -11.96 dBFS, default source remained the real
input during run).

### 2) "The Android app does not open the camera to scan the QR code"

**Root cause (confirmed by APK/code inspection):** the app used `zxing-android-embedded:4.3.0` but did
not include `androidx.core`. The APK contained no AndroidX classes, while `CaptureManager` calls
`androidx.core.content.ContextCompat.checkSelfPermission` / `ActivityCompat.requestPermissions`. This
causes `NoClassDefFoundError` when the scan activity checks camera permission (crash / camera never
opens). The app also did not request CAMERA permission itself.

**Fix:** add `androidx.core:core:1.15.0` (required by the embedded scanner), request CAMERA permission
explicitly before launching the scanner, show clear Arabic/English messages for denied and
permanently-denied permission, keep manual pairing-code paste (`Enter code`) as fallback, add a
Diagnostics screen with permission/network/link/last-error/mic-level and copy/share logs.

**What was verified automatically:** Android `:app:assembleDebug`, `:app:testDebugUnitTest`, and
`:app:lint` pass. Existing pairing/protocol unit tests pass. (No Android emulator/KVM available on this
server for camera UI automation.)

## Other fixes / hygiene

- Desktop "Check my setup" diagnostics dialog with pass/fail checks, plain-language fixes, "Copy
  diagnostics" (redacted) and "Open logs folder" (`safimic.log`).
- Android structured rotating log file (`safimic.log`, 256 KB rotation) + diagnostics/share.
- Localized Android error mapping for cert mismatch / wrong token / unreachable / network errors.
- Reconnect-after-drop network test added (`crates/safimic-net/tests/loopback.rs`).
- Version bump to 0.2.6 (workspace/tauri/android) for consistent naming.
- Removed committed installer/APK binaries from `downloads/` to stop tree bloat; kept icons/checksum
  pointers; README download links point to GitHub Release assets.
- Added troubleshooting sections to README.md and README.ar.md.

## Automated verification (what I actually ran)

- `cargo fmt --all -- --check` — PASS
- `cargo clippy -p safimic-audio -p safimic-core -p safimic-net -p safimic-cli -- -D warnings` — PASS
- `cargo check -p safimic-desktop` — PASS
- `cargo test -p safimic-audio -p safimic-core -p safimic-net` — PASS (includes pipewire restore/cleanup
  tests and net loopback wrong-token/wrong-fingerprint/reconnect)
- `node --check desktop/ui/app.js` — PASS
- Android `./gradlew :app:testDebugUnitTest :app:lint :app:assembleDebug` — PASS
- `scripts/e2e_virtual_mic_linux.sh` — PASS (real PipeWire virtual-mic loopback, non-silence)

`scripts/verify_done.sh` runs the same checks and is the gate for `SAFIFIX_DONE`.

## Not verified by me (needs real hardware / real user)

- Real Android phone camera scan UX on Android 8-15, OEM camera permission behavior, "don't ask again".
- Real phone -> desktop Wi-Fi audio quality/latency and USB (`adb reverse`) flow.
- Real Windows 10/11 with VB-CABLE/Virtual Audio Driver: endpoint routing, OBS/Discord capture, privacy
  settings behavior.
- Real OBS (native and Flatpak/Snap) on a desktop session.
- Audio quality by ear.

See `docs/MANUAL_TESTS.md` (includes MT-OBS1/2, MT-QR1/2, MT-DIAG1).

## Remaining risks

- Android scanner still uses zxing-android-embedded (now with required AndroidX dep). Camera behavior
  varies by OEM; manual code paste is the fallback. No emulator camera test was run (no KVM).
- Windows virtual-audio driver install is third-party and cannot be fully automated on CI; the code now
  routes to the detected playback endpoint, but real endpoint names vary by driver.
- Linux Flatpak/Snap OBS isolation can hide host PipeWire sources; documented.
- The E2E test validates the virtual-mic path and non-silence with a synthetic source; it does not
  prove subjective denoise quality.
- `gh` token is invalid in this environment, so PRs were not opened via API (branches pushed). 
- Pre-release tag/build not executed by this agent (needs CI/release workflow run); version is bumped and
  workflow is ready.

## PR merge order

1. `fix/audit-virtual-mic-and-android` -> `main`
2. `fix/e2e-tests-and-hygiene` -> `fix/audit-virtual-mic-and-android` (or rebase onto main after 1 merges)

Do not merge to main automatically.
