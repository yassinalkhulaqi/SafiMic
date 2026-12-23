# SafiMic Manual Tests

The build server has no microphone, no speakers, no display, no PipeWire, no phone and no
Windows. Everything in this file must be executed by a human on real hardware. Each test has
exact steps and expected results. Mark `PASS`/`FAIL` with the date and the machine.

## MT-01 - Linux virtual microphone in a real app

Setup: Linux desktop with PipeWire (pipewire-pulse) and Discord, Zoom or OBS installed.

1. Build and run: `cargo run -p safimic-cli -- linux-run --no-ui` (or the desktop app).
2. In the app, enable the virtual microphone.
3. Open `pavucontrol` → Recording tab. Expected: a monitor of the SafiMic sink is visible.
4. In Discord/Zoom, select "SafiMic Microphone" as input; speak.
Expected: the app's input meter moves only when you speak, background noise is suppressed.
5. Quit SafiMic. Expected: the virtual source disappears from the device list (no leftovers).

## MT-02 - Latency with a real microphone

Setup: laptop mic + headphones.

1. Run `safimic-cli latency --real` and follow the prompts (tap test: tap the mic while
   listening through headphones, measure round trip / 2).
2. Repeat 20 times.
Expected: median added latency ≤ 40 ms. Record the number.

## MT-03 - Windows virtual mic installation

Setup: Windows 10/11 x64.

1. Run the SafiMic installer, open the wizard.
2. Wizard offers the Virtual Audio Driver link; install it from the vendor package.
3. Reopen the wizard. Expected: it detects "Virtual Mic Driver".
4. Select the SafiMic virtual mic in Discord and speak.
Expected: audio flows and is cleaned. On Windows 10, if the driver is rejected, follow the
VB-CABLE path and confirm it is detected instead.
5. Verify the driver signature in Device Manager (signed publisher shown).

## MT-04 - Phone pairing over Wi-Fi

Setup: Android 8+ phone and desktop on the same Wi-Fi.

1. Desktop: enable "Phone microphone" → a QR appears.
2. Phone: open the app, scan the QR.
Expected: connection state becomes "connected" within 3 s; the phone level meter moves.
3. Speak 30 s; watch the desktop meter and listen in a recorder app.
Expected: intelligible voice, no dropouts.
4. Kill Wi-Fi on the phone for 5 s and restore. Expected: automatic reconnect.
5. Try scanning the QR with a phone that has the wrong app/token. Expected: connection refused.

## MT-05 - Phone pairing over USB (adb)

1. Enable USB debugging on the phone, connect the cable.
2. Desktop: choose the USB mode in the phone source panel.
Expected: the desktop runs `adb forward`, the phone connects to localhost, audio flows with
lower jitter than Wi-Fi.

## MT-06 - Android APK on a real device

1. Install the CI artifact APK (`adb install -r safimic-debug.apk`).
2. Check the system settings → Apps → SafiMic → Permissions.
Expected: microphone only, no internet permission. Check `About` → APK size < 10 MB.

## MT-07 - Arabic UI and RTL

1. Launch the desktop app, switch the language to Arabic.
Expected: layout mirrors (controls on the right), Arabic glyphs render correctly (no boxes),
all strings translated, numbers still readable.
2. Repeat on Android.

## MT-08 - Before/after listen

1. Play noise near the mic, then press and hold "Listen to before/after" with headphones.
Expected: a clear audible difference, no clicks when switching.

## MT-09 - 8-hour soak on a real desktop

1. Run `cargo run --release -p safimic-cli -- soak --hours 8`.
2. Leave the phone stream connected for at least 1 hour of it.
Expected: no crash, RSS growth < 20 MB, zero xruns in the final report; record the log.

## MT-10 - Preset listening test

1. Record 30 s of speech with fan noise.
2. Process it with each preset; listen blind.
Expected: Meeting/Podcast natural; Gaming aggressive but intelligible; Noisy Room maximum
suppression without "underwater" artifacts.

## MT-11 - De-reverb in a real room

Setup: a reverberant room (tiled bathroom or echoey office), laptop mic, headphones.

1. Record 20 s of speech in the room: `safimic-cli process room.wav room_clean.wav --preset noisy-room`.
2. Listen to `room.wav` and `room_clean.wav` back to back, then repeat with a JSON config that
   disables only the de-reverb stage (`--stage dereverb=off`).
Expected: the tail between words is clearly shorter with de-reverb on; the voice keeps its
natural body (no "phasey" or "underwater" sound); no pumping on sustained vowels.
3. Speak continuously for 30 s. Expected: no audible dropouts or level pumping.


## MT-12 - PipeWire virtual microphone on a real desktop

Setup: Linux desktop with PipeWire (PipeWire-Pulse installed), a microphone.

1. `safimic-cli listen --virtual-mic` (keep it running).
2. `pactl list short sources` should show `SafiMic_Microphone`.
3. In Discord/Zoom/OBS pick "SafiMic Microphone" as the input; speak.
Expected: the remote side hears the cleaned voice; `pactl list short sinks` shows the
`SafiMic` sink.
4. Press Ctrl+C. Expected: `SafiMic_Microphone` and the sink disappear.
5. `kill -9` the process, then start it again. Expected: the stale modules are unloaded at
   the next start (state file `/tmp/safimic-virtmic-modules`).

## MT-13 - Live path with a real microphone and speakers

Setup: laptop with a built-in mic and headphones (no echo cancellation yet, ADR-012).

1. `safimic-cli devices` to list the device names.
2. `safimic-cli listen --input "<mic>" --output "<headphones>" --preset meeting`.
3. Speak for 5 minutes, watch the per-second counters.
Expected: no capture overflows and no playback underruns after the first 2-3 blocks (warm-up);
the voice is clean and there is no audible echo or crackle; Ctrl+C exits cleanly.
4. Repeat with `--engine rnn-noise`. Expected: lighter CPU, a bit more residual noise.

## MT-14 - Windows live path and virtual microphone

Setup: Windows 10/11 x64, a microphone, headphones, and Virtual Audio Driver (or VB-CABLE)
installed from the official source.

1. `safimic-cli devices` - note the input and output endpoint names.
2. `safimic-cli virtual-device` - must detect the driver and print which endpoint applications
   should record from.
3. `safimic-cli listen --input "<microphone>" --output "<virtual speaker>"`, then pick the
   virtual microphone in Discord/Zoom/OBS and talk.
Expected: the remote side hears the cleaned voice; the stats show no capture overflows and no
playback underruns after warm-up; Ctrl+C exits cleanly.
4. Repeat with `--engine rnn-noise`; compare CPU in the task manager.

## MT-15 - Device unplug and sample-rate changes

1. Start `safimic-cli listen` (or the desktop app) with a USB microphone.
2. Unplug the microphone while it runs. Expected: within ~2 s the engine restarts (desktop
   log: "audio device lost; restarting the engine"), the UI shows a plain-language message,
   and plugging it back in resumes audio after pressing power again.
3. Set the system output to 44.1 kHz while the app runs. Expected: no pitch shift; if the
   input cannot follow the playback rate you get "This device cannot run at the required
   sample rate" instead of garbled audio.
4. Check `~/.config/io.safimic.desktop/safimic.log` for the lifecycle lines.
