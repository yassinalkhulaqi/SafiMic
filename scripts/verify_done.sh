#!/usr/bin/env bash
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT"

fail() { echo "VERIFY FAIL: $*" >&2; exit 1; }
ok() { echo "VERIFY OK: $*"; }

echo "== SafiMic verify_done =="

# --- required files ---
for f in docs/FIX_AUDIT.md docs/FINAL_REPORT.md docs/MANUAL_TESTS.md README.md README.ar.md scripts/e2e_virtual_mic_linux.sh; do
  [[ -f "$f" ]] || fail "missing $f"
done
ok "required files exist"

# troubleshooting sections
grep -q "^## Troubleshooting" README.md || fail "README.md missing Troubleshooting section"
grep -q "^## حل المشكلات" README.ar.md || fail "README.ar.md missing Arabic troubleshooting section"
ok "troubleshooting sections present"

# version consistency
WORKSPACE_VER=$(python3 -c 'import tomllib,sys; print(tomllib.load(open("Cargo.toml","rb"))["workspace"]["package"]["version"])')
TAURI_VER=$(python3 -c 'import json; print(json.load(open("desktop/src-tauri/tauri.conf.json"))["version"])')
ANDROID_NAME=$(python3 -c 'import re; s=open("android/app/build.gradle.kts").read(); m=re.search(r"versionName\s*=\s*\"([^\"]+)\"",s); print(m.group(1))')
ANDROID_CODE=$(python3 -c 'import re; s=open("android/app/build.gradle.kts").read(); m=re.search(r"versionCode\s*=\s*(\d+)",s); print(m.group(1))')
echo "versions: workspace=$WORKSPACE_VER tauri=$TAURI_VER android=$ANDROID_NAME code=$ANDROID_CODE"
[[ "$WORKSPACE_VER" == "$TAURI_VER" ]] || fail "workspace/tauri version mismatch"
[[ "$WORKSPACE_VER" == "$ANDROID_NAME" ]] || fail "workspace/android version mismatch"
grep -q "v$WORKSPACE_VER" README.md || fail "README.md does not mention v$WORKSPACE_VER"
grep -q "v$WORKSPACE_VER" README.ar.md || fail "README.ar.md does not mention v$WORKSPACE_VER"
ok "versions match ($WORKSPACE_VER)"

# no committed installer binaries
if git ls-files | grep -E '\.(exe|apk|AppImage|deb)$' | grep -v '^vendor/'; then
  fail "installer binaries are tracked in git (remove from tree; publish as release assets)"
fi
ok "no installer binaries tracked"

# formatting
cargo fmt --all -- --check
ok "cargo fmt"

# clippy (core crates touched; desktop checked separately as compile)
cargo clippy -p safimic-audio -p safimic-core -p safimic-net -p safimic-cli -- -D warnings
ok "clippy (core/cli)"

# desktop compiles
cargo check -p safimic-desktop
ok "desktop compiles"

# tests
cargo test -p safimic-audio -p safimic-core -p safimic-net
ok "rust tests (audio/core/net)"

# UI tests
if [[ -d desktop/uitest ]]; then
  (cd desktop/uitest && npm test)
  ok "UI tests"
else
  fail "desktop/uitest missing"
fi

# Android build + lint + unit tests
if [[ -d android ]]; then
  (cd android && ANDROID_HOME="${ANDROID_HOME:-$HOME/android-sdk}" ./gradlew :app:testDebugUnitTest :app:lint :app:assembleDebug --console=plain >/tmp/safimic-gradle-verify.log 2>&1) || { tail -60 /tmp/safimic-gradle-verify.log >&2; fail "android build/lint/tests failed"; }
  ok "android build/lint/tests"
fi

# Linux end-to-end virtual mic
if command -v pactl >/dev/null 2>&1 && pactl info >/dev/null 2>&1 && command -v parecord >/dev/null 2>&1; then
  CLI="$ROOT/target/debug/safimic-cli" bash scripts/e2e_virtual_mic_linux.sh
  ok "linux virtual-mic e2e"
else
  fail "PipeWire/PulseAudio tools not available for required Linux e2e (pactl/parecord)"
fi

echo "== VERIFY PASSED =="
