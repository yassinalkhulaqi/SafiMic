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

1. Desktop app: choose **Phone** as the source; a QR code appears.
2. Phone: open the app, press **Scan QR code**, scan it (or paste the link under "Enter code").
Expected: the phone shows "Connected" within 3 s; the phone level meter moves when you speak;
the desktop phone chip turns green and shows the phone model.
3. Speak 30 s; watch the desktop meter.
Expected: intelligible voice, no dropouts.
4. Turn Wi-Fi off on the phone for 5 s and on again. Expected: automatic reconnect (the
   phone shows "Reconnecting" then "Connected").
5. Press **New code** on the desktop. Expected: the old phone connection drops and cannot
   reconnect; scanning the new QR works again.

## MT-05 - Phone pairing over USB (adb)

1. Enable USB debugging on the phone, connect the cable, accept the RSA prompt.
2. Desktop: press **USB cable** in the phone panel.
Expected: the panel says "USB ready: adb reverse ...", the phone (USB mode on) connects to
127.0.0.1 and audio flows with lower jitter than Wi-Fi.
3. Unplug the cable. Expected: the phone retries; on replug it reconnects (press USB again if
   the reverse forward was lost).

## MT-06 - Android APK on a real device

1. Install the release APK (`adb install -r SafiMic-<tag>.apk`; debug-signed unless release
   secrets are configured).
2. Settings -> Apps -> SafiMic -> Permissions. Expected: microphone, camera (QR only),
   notifications (Android 13+); no location, contacts or storage.
3. Check the download size. Expected: release APK < 10 MB (measured 0.29 MB here).
4. Open the app in English and in Arabic (language button). Expected: Arabic lays out RTL,
   every string is translated, no missing resources.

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

## MT-16 - Android background streaming

Setup: paired phone and desktop.

1. Start the microphone in the app, then press Home (or lock the screen) for 10 minutes.
Expected: the notification shows "Sending to <desktop>", the desktop keeps receiving audio
(the meter moves when you speak), and the process survives.
2. Swipe the app away (recents). Expected: the service keeps running (the notification
   remains), or restarts within a few seconds.
3. Press Stop in the notification. Expected: streaming stops, the notification disappears.
4. On a Xiaomi/Samsung/Huawei phone, disable battery optimization for SafiMic if step 1
   fails; record the model and what was needed.

## MT-17 - Phone latency and audio quality over Wi-Fi

Setup: phone, desktop, speakers with the virtual mic in a recorder, same Wi-Fi.

1. Make a sharp sound (clap) near the phone while recording the desktop's virtual mic output
   and the phone directly. Measure the offset between the two recordings.
Expected: round trip <= 120 ms (the DSP alone is 30 ms; the jitter buffer measured 0.4 ms
on localhost).
2. Walk 5 m away from the router with the phone. Expected: occasional underruns are absorbed
   by the growing jitter cushion (the UI shows buffered ms), no robotic artifacts.
3. Speak for 30 min. Expected: no crash, stable level, no growing delay.

## MT-18 - Phone link security

1. With the phone paired, press **New code** and try to reconnect from the old phone state.
Expected: refused ("unauthorized" in the desktop log).
2. Scan the QR with a generic QR reader. Expected: it only shows the `safimic://pair` link
   (the token is visible in it - treat the code like a password while it is on screen).
3. Check the desktop log after a wrong-token attempt. Expected: "rejected ... wrong pairing
   token" and an increasing auth_failures counter.

## MT-19 - Windows: virtual device missing / phone blocked by Firewall

1. Install the signed virtual audio driver (Virtual Audio Driver or VB-CABLE from the official
   site) and reboot. In Windows Settings > Sound > Recording, confirm a virtual microphone
   endpoint exists (e.g. "Microphone (Virtual Audio Driver)" or "CABLE Output").
2. Open SafiMic, choose that driver device as SafiMic's **output** (Settings / Output picker),
   press power, then select the companion recording device in Discord/Zoom/OBS.
3. Phone pairing: if the phone shows reconnecting forever, allow SafiMic through Windows
   Defender Firewall (inbound TCP 47820) - the phone panel says so when the automatic rule
   could not be added. Re-scan the QR code afterwards.

## MT-20 - Wrong computer address in the QR code (VPN/Docker/VM machines)

Setup: desktop has Docker, a VM adapter, VPN or multiple NICs; phone cannot connect although
the QR scans.

1. Desktop phone panel: open the **Computer address** picker. Expected: physical Wi-Fi/Ethernet
   addresses are listed first; Docker/VM/VPN addresses are excluded.
2. Pick the address of the network the phone is on (same Wi-Fi/LAN), re-scan the QR.
Expected: the phone connects within seconds and the desktop chip turns green.


## Real-user regression checks (added by fix audit)

### MT-OBS1 - Linux: virtual mic visible in OBS
- Prereqs: Linux + PipeWire/PulseAudio, SafiMic running, Virtual microphone enabled.
- Steps:
  1. Start SafiMic (do not even turn power on yet) and run `pactl list short sources | grep SafiMic`.
  2. Open OBS → Settings → Audio (or add Audio Input Capture) and open the device list.
  3. Select **SafiMic Microphone**.
  4. Press power in SafiMic, speak into the real mic.
- Expected:
  - Step 1 shows `SafiMic_Microphone` (a source). It is present while SafiMic runs.
  - OBS lists **SafiMic Microphone** (not only "Monitor of SafiMic").
  - OBS meter moves when you speak; no silence.
- If OBS is Flatpak/Snap and device is missing, repeat with native OBS and record the result.

### MT-OBS2 - Windows: virtual mic audible in OBS/Discord
- Prereqs: Windows 10/11, signed virtual audio driver installed (VB-CABLE or Virtual Audio Driver), rebooted.
- Steps:
  1. In SafiMic enable Virtual microphone and select the driver's **playback** endpoint as output
     (VB-CABLE: `CABLE Input (VB-Audio Virtual Cable)`).
  2. Start SafiMic power.
  3. In OBS/Discord select the driver's **recording** endpoint as input
     (VB-CABLE: `CABLE Output (VB-Audio Virtual Cable)`).
  4. Speak and confirm meters/audio.
- Expected: OBS/Discord receives cleaned audio (not silence, not the raw room mic unless bypassed).
  Selecting the wrong endpoint gives silence - confirm by swapping.

### MT-QR1 - Android: camera QR scan permission flow
- Prereqs: Android 8+ phone, desktop showing QR code.
- Steps:
  1. Fresh install/open SafiMic Android app.
  2. Tap **Scan QR code**.
  3. When prompted, deny camera permission once.
  4. Tap **Scan QR code** again; allow permission.
  5. Scan the desktop QR code.
  6. (Optional) Deny permanently and confirm app shows the "enable in Settings / paste code" message.
- Expected:
  - A real camera permission prompt appears (not a crash, not "no camera app").
  - After allow, camera preview opens and scans the QR.
  - On deny, a clear message is shown and **Enter code** still works.
  - After scan, pairing is saved and connection starts.

### MT-QR2 - Android: manual pairing fallback
- Steps: on desktop copy/show pairing link; in Android app tap **Enter code**; paste the `safimic://pair?...` link; save.
- Expected: pairing saved and phone connects (same network). Invalid code shows a clear error.

### MT-DIAG1 - Diagnostics export
- Desktop: open **Check setup**, run checks, click **Copy diagnostics** and **Open logs folder**.
  Expected: report contains pass/fail checks and versions, no pairing token; log file opens.
- Android: open **Diagnostics**, **Copy diagnostics**, **Share logs**.
  Expected: report shows permission states, local IP, link state, last error; shared log contains recent events.
