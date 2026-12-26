#!/usr/bin/env bash
set -euo pipefail

# Real end-to-end proof for Linux virtual mic path:
# synthetic noisy tone -> null input source -> safimic-cli --virtual-mic
# -> record from SafiMic_Microphone (the source OBS/apps see) -> assert non-silence.
#
# Requirements: pipewire, pipewire-pulse (pactl), parecord (pulseaudio-utils),
# python3. The safimic-cli binary must be built.

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
CLI="${CLI:-$ROOT/target/debug/safimic-cli}"
WORK="${WORK:-$(mktemp -d /tmp/safimic-e2e.XXXXXX)}"
KEEP="${KEEP:-0}"

cleanup() {
  set +e
  [[ -n "${CLI_PID:-}" ]] && kill "$CLI_PID" 2>/dev/null || true
  [[ -n "${PAPLAY_PID:-}" ]] && kill "$PAPLAY_PID" 2>/dev/null || true
  [[ -n "${TONE_SINK_ID:-}" ]] && pactl unload-module "$TONE_SINK_ID" 2>/dev/null || true
  [[ -n "${OLD_DEFAULT_SOURCE:-}" ]] && pactl set-default-source "$OLD_DEFAULT_SOURCE" 2>/dev/null || true
  [[ -n "${OLD_DEFAULT_SINK:-}" ]] && pactl set-default-sink "$OLD_DEFAULT_SINK" 2>/dev/null || true
  if [[ "$KEEP" != "1" ]]; then rm -rf "$WORK"; fi
}
trap cleanup EXIT

need() { command -v "$1" >/dev/null 2>&1 || { echo "missing required command: $1" >&2; exit 2; }; }
need pactl
need parecord
need python3
need pw-cli || true

if [[ ! -x "$CLI" ]]; then
  echo "building safimic-cli..." >&2
  (cd "$ROOT" && cargo build -p safimic-cli >/dev/null)
fi

echo "== SafiMic Linux virtual-mic E2E =="
echo "workdir: $WORK"
echo "cli: $CLI"

# Ensure a PipeWire/Pulse server is reachable.
pactl info >/dev/null

# Generate a deterministic noisy tone (speech-like mix + noise) as input.
python3 - "$WORK/tone.wav" <<'PY'
import wave, struct, math, random, sys
out = sys.argv[1]
sr=48000; dur=40
random.seed(7)
w=wave.open(out,'wb'); w.setnchannels(1); w.setsampwidth(2); w.setframerate(sr)
buf=bytearray()
for i in range(sr*dur):
    t=i/sr
    v=0.35*math.sin(2*math.pi*220*t)+0.20*math.sin(2*math.pi*440*t)+0.10*math.sin(2*math.pi*880*t)
    v+=random.gauss(0,0.03)
    buf+=struct.pack('<h', int(max(-1,min(1,v))*28000))
w.writeframes(bytes(buf)); w.close()
PY

# Create an input sink and make its monitor the default source. The fixed
# virtual-mic code must restore this default source (not hijack it).
TONE_SINK_ID=$(pactl load-module module-null-sink sink_name=SafiMicE2EInput sink_properties=device.description=SafiMicE2EInput)
OLD_DEFAULT_SOURCE=$(pactl get-default-source)
OLD_DEFAULT_SINK=$(pactl get-default-sink)
pactl set-default-source SafiMicE2EInput.monitor
echo "default source before: $OLD_DEFAULT_SOURCE"
echo "capture source forced to: $(pactl get-default-source)"

paplay --device=SafiMicE2EInput "$WORK/tone.wav" >"$WORK/paplay.log" 2>&1 &
PAPLAY_PID=$!

"$CLI" listen --virtual-mic --seconds 18 >"$WORK/cli.log" 2>&1 &
CLI_PID=$!

FOUND=0
for i in $(seq 1 60); do
  if pactl list short sources 2>/dev/null | awk '{print $2}' | grep -qx SafiMic_Microphone; then
    FOUND=1
    echo "virtual source visible after ${i} polls"
    break
  fi
  sleep 0.5
done
if [[ "$FOUND" != "1" ]]; then
  echo "FAIL: SafiMic_Microphone source never appeared" >&2
  echo "--- cli log ---" >&2
  tail -40 "$WORK/cli.log" >&2 || true
  exit 1
fi

DURING_SOURCE=$(pactl get-default-source)
DURING_SINK=$(pactl get-default-sink)
echo "default source during run: $DURING_SOURCE"
echo "default sink during run: $DURING_SINK"

# Give the engine a moment to produce steady output, then record as OBS would.
sleep 2
timeout 6 parecord --device=SafiMic_Microphone --format=s16le --rate=48000 --channels=1 --file-format=raw "$WORK/cap.raw" 2>"$WORK/parec.err" || true

wait "$CLI_PID" || true
CLI_PID=""
kill "$PAPLAY_PID" 2>/dev/null || true
PAPLAY_PID=""

python3 - "$WORK/cap.raw" "$WORK/cli.log" "$DURING_SOURCE" <<'PY'
import struct, math, sys
cap, cli_log, during_source = sys.argv[1], sys.argv[2], sys.argv[3]
d=open(cap,'rb').read()
n=len(d)//2
s=struct.unpack('<%dh'%n, d[:n*2]) if n else []
if not s:
    print('FAIL: no samples captured'); raise SystemExit(3)
peak=max(abs(x) for x in s)
rms=math.sqrt(sum((x/32768.0)**2 for x in s)/len(s))
db=20*math.log10(rms+1e-12)
print(f'captured_samples={n} peak={peak} rms={rms:.6f} rms_dbfs={db:.2f}')
if rms < 0.001:
    print('FAIL: captured audio is silence'); raise SystemExit(4)
# The virtual mic must not hijack the default source.
if during_source == 'SafiMic_Microphone':
    print('FAIL: default source was hijacked to SafiMic_Microphone'); raise SystemExit(5)
print('PASS: virtual microphone produced non-silent audio and did not hijack default source')
PY

echo "== E2E PASS =="
