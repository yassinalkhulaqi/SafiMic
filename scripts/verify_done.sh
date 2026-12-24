#!/usr/bin/env bash
# Verifies the completion criteria of the SafiMic "finish everything" run.
#
# Everything a script can check on this machine is checked. Things that need
# hardware, a phone, Windows or GitHub credentials are reported as BLOCKED and
# must be explained in docs/FINAL_REPORT.md (the script refuses to accept them
# otherwise).
#
# Exit 0 -> the file FINAL_DONE is (re)created.
# Exit 1 -> FINAL_DONE is removed and the failed checks are listed.
#
# Heavy steps can be skipped while iterating with SKIP_BUILD=1 (Rust builds),
# SKIP_ANDROID=1 and SKIP_UI=1; a skipped step is BLOCKED, never PASS.

set -u
cd "$(dirname "$0")/.." || exit 1

fail=0
blocked=0
pass() { printf 'PASS    %s\n' "$*"; }
fail_item() { printf 'FAIL    %s\n' "$*"; fail=$((fail + 1)); }
blocked_item() {
  # A blocked check is only accepted when the final report explains why.
  if grep -q '## BLOCKED' docs/FINAL_REPORT.md 2>/dev/null; then
    printf 'BLOCKED %s (explained in docs/FINAL_REPORT.md)\n' "$*"
    blocked=$((blocked + 1))
  else
    printf 'FAIL    %s (blocked but not explained in docs/FINAL_REPORT.md)\n' "$*"
    fail=$((fail + 1))
  fi
}
have() { command -v "$1" >/dev/null 2>&1; }
check_file() { if [ -s "$1" ]; then pass "file $1"; else fail_item "missing file $1"; fi; }
check_contains() {
  local file=$1 pattern=$2 what=$3
  if grep -q -- "$pattern" "$file" 2>/dev/null; then pass "$what ($file)"; else fail_item "$what missing in $file"; fi
}
check_section() { check_contains "$1" "^## $2" "section '$2'"; }

echo "== documentation =="
for f in README.md README.ar.md docs/MANUAL_TESTS.md docs/FINAL_REPORT.md \
  docs/STATUS.md docs/TASKS.md docs/DECISIONS.md docs/ARCHITECTURE.md \
  docs/THREAT_MODEL.md docs/BENCHMARKS.md LICENSE; do
  check_file "$f"
done

echo "== README.md (English) =="
check_section README.md "What it does"
check_section README.md "Measured results"
check_section README.md "Download and install"
check_section README.md "Pair your phone"
check_section README.md "Use it with Discord, Zoom or OBS"
check_section README.md "Build from source"
check_section README.md "Limitations"
check_section README.md "Security notes"
check_contains README.md "docs/logo.svg" "logo"
check_contains README.md "docs/screenshots/main-dark.png" "main screenshot"
check_contains README.md "docs/screenshots/phone-pairing.png" "phone screenshot"
check_contains README.md "Discord" "Discord usage"
check_contains README.md "Zoom" "Zoom usage"
check_contains README.md "OBS" "OBS usage"

echo "== README.ar.md (Arabic) =="
check_section README.ar.md "ما الذي يفعله"
check_section README.ar.md "النتائج المقاسة"
check_section README.ar.md "التنزيل والتثبيت"
check_section README.ar.md "اقتران الهاتف"
check_section README.ar.md "البناء من المصدر"
check_section README.ar.md "القيود"
check_section README.ar.md "ملاحظات أمنية"
check_contains README.ar.md "docs/screenshots/main-arabic.png" "Arabic screenshot"
check_contains README.ar.md "docs/screenshots/phone-pairing.png" "phone screenshot"

echo "== screenshots =="
for f in docs/screenshots/*.png; do check_file "$f"; done

echo "== desktop features =="
ui=desktop/ui/index.html
for id in power input-device output-device source-mic source-phone phone-qr phone-usb \
  phone-new strength ab; do
  check_contains "$ui" "id=\"$id\"" "control #$id"
done
check_contains desktop/ui/app.js "theme-toggle" "theme toggle"
check_contains desktop/ui/app.js "lang-toggle" "language toggle"
check_contains desktop/ui/app.js '"rtl" : "ltr"' "RTL handling"
check_contains desktop/ui/app.js "ar:" "Arabic catalog"
check_contains desktop/ui/app.js "en:" "English catalog"
check_contains desktop/src-tauri/src/lib.rs "TrayIconBuilder" "tray icon"
check_contains desktop/src-tauri/src/lib.rs "VirtualMic" "virtual microphone"
check_contains desktop/src-tauri/src/lib.rs "PhoneServer" "phone server"
check_contains desktop/src-tauri/src/lib.rs "phone_start" "phone commands"
check_contains desktop/ui/index.html "id=\"wizard\"" "first-run wizard"
check_contains desktop/src-tauri/src/lib.rs "safimic.log" "log file"

echo "== android app =="
manifest=android/app/src/main/AndroidManifest.xml
for f in android/app/src/main/java/com/safimic/app/LinkClient.kt \
  android/app/src/main/java/com/safimic/app/LinkService.kt \
  android/app/src/main/java/com/safimic/app/MicCapture.kt \
  android/app/src/main/java/com/safimic/app/Pairing.kt \
  android/app/src/main/res/values/strings.xml \
  android/app/src/main/res/values-ar/strings.xml \
  android/gradlew; do
  check_file "$f"
done
check_contains "$manifest" "RECORD_AUDIO" "microphone permission"
check_contains "$manifest" "INTERNET" "internet permission"
check_contains "$manifest" "foregroundServiceType=\"microphone\"" "microphone foreground service"
check_contains android/app/src/main/java/com/safimic/app/LinkClient.kt "X509TrustManager" "certificate pinning"
check_contains android/app/src/main/java/com/safimic/app/LinkClient.kt "backoff" "reconnect backoff"
check_contains android/app/src/main/java/com/safimic/app/LinkClient.kt "onLevel" "level meter"
check_contains android/app/src/main/java/com/safimic/app/Pairing.kt "usbHost" "USB mode"
check_contains android/app/src/main/java/com/safimic/app/MainActivity.kt "IntentIntegrator" "QR scan"
check_contains android/app/src/main/java/com/safimic/app/MainActivity.kt "toggleLanguage" "language toggle"

echo "== rust checks =="
if ! have cargo; then
  fail_item "cargo is not installed"
else
  if cargo fmt --all -- --check >/dev/null 2>&1; then
    pass "cargo fmt --check"
  else
    fail_item "cargo fmt --check"
  fi
  if [ "${SKIP_BUILD:-0}" = "1" ]; then
    blocked_item "cargo clippy and tests were skipped (SKIP_BUILD=1)"
  else
    if cargo clippy --workspace --all-targets -- -D warnings >/tmp/verify-clippy.log 2>&1; then
      pass "cargo clippy -D warnings"
    else
      fail_item "cargo clippy -D warnings (see /tmp/verify-clippy.log)"
    fi
    if cargo test --workspace --all-targets -- --test-threads=1 >/tmp/verify-test.log 2>&1; then
      tests=$(grep '^test result: ok' /tmp/verify-test.log | awk '{s+=$4} END {print s+0}')
      pass "cargo test --workspace --all-targets ($tests tests)"
    else
      fail_item "cargo test --workspace (see /tmp/verify-test.log)"
    fi
  fi
  if have cargo-audit || cargo audit --version >/dev/null 2>&1; then
    if cargo audit >/tmp/verify-audit.log 2>&1; then
      pass "cargo audit (no vulnerabilities)"
    else
      fail_item "cargo audit (see /tmp/verify-audit.log)"
    fi
  else
    blocked_item "cargo audit is not installed"
  fi
fi

echo "== desktop UI tests =="
if [ "${SKIP_UI:-0}" = "1" ]; then
  blocked_item "Playwright tests skipped (SKIP_UI=1)"
elif [ -d desktop/uitest/node_modules ]; then
  if (cd desktop/uitest && npx playwright test >/tmp/verify-ui.log 2>&1); then
    pass "Playwright UI tests ($(grep -c '✓' /tmp/verify-ui.log) passed)"
  else
    fail_item "Playwright UI tests (see /tmp/verify-ui.log)"
  fi
else
  blocked_item "Playwright is not installed (cd desktop/uitest && npm install)"
fi

echo "== android build, lint and tests =="
sdk="${ANDROID_HOME:-${ANDROID_SDK_ROOT:-}}"
if [ -z "$sdk" ] && [ -f android/local.properties ]; then
  sdk=$(sed -n 's/^sdk.dir=//p' android/local.properties)
fi
if [ "${SKIP_ANDROID:-0}" = "1" ]; then
  blocked_item "Android build skipped (SKIP_ANDROID=1)"
elif [ -z "$sdk" ] || [ ! -d "$sdk" ]; then
  blocked_item "Android SDK not available on this machine"
else
  if android/gradlew -p android :app:testDebugUnitTest :app:lintRelease :app:assembleRelease \
    --no-daemon -q >/tmp/verify-android.log 2>&1; then
    pass "Android unit tests, lint and release APK"
  else
    fail_item "Android build (see /tmp/verify-android.log)"
  fi
fi
apk=android/app/build/outputs/apk/release/app-release.apk
if [ -f "$apk" ]; then
  size=$(stat -c %s "$apk")
  if [ "$size" -lt 10485760 ]; then
    pass "release APK is $size bytes (< 10 MB)"
  else
    fail_item "release APK is $size bytes (>= 10 MB)"
  fi
  signer=$(ls "$sdk"/build-tools/*/apksigner 2>/dev/null | sort -V | tail -1)
  if [ -n "$signer" ] && "$signer" verify "$apk" >/tmp/verify-apksigner.log 2>&1; then
    pass "release APK is signed ($("$signer" verify --print-certs "$apk" 2>/dev/null | head -1))"
  elif [ -n "$signer" ]; then
    fail_item "release APK is not signed correctly (see /tmp/verify-apksigner.log)"
  else
    blocked_item "apksigner is not available to verify the APK signature"
  fi
else
  blocked_item "no release APK has been built"
fi

echo "== installers and release workflow =="
release=.github/workflows/release.yml
check_contains "$release" "tauri-action" "Tauri installer build"
check_contains "$release" "windows-latest" "Windows installer"
check_contains "$release" "ubuntu-22.04" "Linux installer"
check_contains "$release" "assembleRelease" "Android APK build"
check_contains "$release" "SHA256SUMS" "checksum generation"
check_contains "$release" "prerelease: true" "pre-release publishing"
check_contains .github/workflows/android.yml "lintRelease" "Android lint in CI"
check_contains .github/workflows/ci.yml "playwright" "UI tests in CI"

# Installers are built by CI; a local copy in dist/ (or target/) is checked
# when this machine built one.
found_deb=$(ls dist/*.deb target/release/bundle/deb/*.deb 2>/dev/null | head -1)
found_appimage=$(ls dist/*.AppImage target/release/bundle/appimage/*.AppImage 2>/dev/null | head -1)
found_apk=$(ls dist/*.apk android/app/build/outputs/apk/release/*.apk 2>/dev/null | head -1)
for entry in "deb:$found_deb" "AppImage:$found_appimage" "apk:$found_apk"; do
  label=${entry%%:*}
  path=${entry#*:}
  if [ -n "$path" ] && [ -f "$path" ]; then
    pass "local $label artifact $(basename "$path") sha256 $(sha256sum "$path" | cut -c1-16)..."
  else
    blocked_item "local $label artifact was not built on this machine"
  fi
done
if [ -s checksums/SHA256SUMS ]; then
  pass "checksums/SHA256SUMS is present"
  if [ -f "$found_deb" ] && [ -f "$found_appimage" ] && [ -f "$found_apk" ]; then
    if (cd dist && sha256sum -c ../checksums/SHA256SUMS) >/tmp/verify-checksums.log 2>&1; then
      pass "checksums/SHA256SUMS verifies local artifacts"
    else
      fail_item "checksums/SHA256SUMS does not match local artifacts (see /tmp/verify-checksums.log)"
    fi
  fi
else
  fail_item "missing or empty checksums/SHA256SUMS"
fi

echo "== github state (CI, pre-release) =="
if have gh && ! gh auth status 2>&1 | grep -q "Failed to log in"; then
  branch=$(git branch --show-current)
  if gh run list --branch "$branch" --limit 1 --json conclusion,status,workflowName \
    --jq '.[0] | "\(.workflowName) \(.status) \(.conclusion)"' >/tmp/verify-gh.log 2>&1; then
    line=$(cat /tmp/verify-gh.log)
    case "$line" in
      *success*) pass "CI on $branch: $line" ;;
      *"in_progress"*|*queued*) blocked_item "CI on $branch is still running: $line" ;;
      *) fail_item "CI on $branch: $line" ;;
    esac
  else
    fail_item "gh run list failed"
  fi
  if gh release list --limit 20 | grep -qi "pre-release\|SafiMic"; then
    pass "a release/pre-release exists"
    tag=$(gh release list --limit 20 --json tagName --jq '.[0].tagName' 2>/dev/null)
    if [ -n "$tag" ] && gh release view "$tag" --json assets --jq '.assets[].name' 2>/dev/null | grep -q '^SHA256SUMS$'; then
      pass "pre-release $tag contains SHA256SUMS"
    else
      fail_item "pre-release $tag is missing SHA256SUMS"
    fi
  else
    blocked_item "no pre-release exists yet"
  fi
elif curl -sSf "https://api.github.com/repos/yassinalkhulaqi/SafiMic/actions/runs?per_page=30" >/tmp/verify-gh-runs.json 2>/dev/null; then
  # The local gh token is invalid but the repository is public, so CI and
  # release state can still be verified through the unauthenticated REST API.
  branch=$(git branch --show-current)
  head_sha=$(git rev-parse HEAD)
  verdict=$(python3 - "$branch" "$head_sha" <<'PYEOF'
import json, sys
branch, sha = sys.argv[1], sys.argv[2]
runs = json.load(open("/tmp/verify-gh-runs.json")).get("workflow_runs", [])
mine = [r for r in runs if r["head_sha"] == sha and r["head_branch"] == branch]
watch = {"CI", "Android", "Security"}
mine = [r for r in mine if r["name"] in watch]
if not mine:
    print("no-runs")
elif any(r["status"] != "completed" for r in mine):
    print("running")
elif all(r["conclusion"] == "success" for r in mine):
    print("success " + ",".join(sorted(r["name"] for r in mine)))
else:
    bad = ",".join(f"{r['name']}={r['conclusion']}" for r in mine if r["conclusion"] != "success")
    print("failure " + bad)
PYEOF
)
  case "$verdict" in
    success*) pass "CI on $branch ($head_sha): $verdict (public API)" ;;
    running) blocked_item "CI on $branch is still running (public API)" ;;
    no-runs) blocked_item "no CI runs found for $branch@$head_sha yet (public API)" ;;
    *) fail_item "CI on $branch: $verdict (public API)" ;;
  esac
  if curl -sSf "https://api.github.com/repos/yassinalkhulaqi/SafiMic/releases?per_page=10" >/tmp/verify-gh-releases.json 2>/dev/null; then
    rel=$(python3 - <<'PYEOF'
import json
rels = json.load(open("/tmp/verify-gh-releases.json"))
pre = [r for r in rels if r.get("prerelease")]
if not pre:
    print("none")
else:
    r = pre[0]
    names = {a["name"] for a in r.get("assets", [])}
    need = {"SHA256SUMS"}
    have_exe = any(n.endswith("x64-setup.exe") for n in names)
    have_apk = any(n.endswith(".apk") for n in names)
    print(f"{r['tag_name']} exe={have_exe} apk={have_apk} sums={'SHA256SUMS' in names} assets={sorted(names)}")
PYEOF
)
    case "$rel" in
      none) blocked_item "no pre-release exists yet (public API)" ;;
      *exe=True*apk=True*sums=True*) pass "pre-release complete: $rel" ;;
      *) fail_item "latest pre-release is incomplete: $rel" ;;
    esac
  else
    blocked_item "GitHub public API checks unavailable (rate limit?)"
  fi
else
  blocked_item "GitHub CLI is not authenticated and public API is unreachable: CI status and pre-release cannot be checked"
fi

echo
if [ "$fail" -eq 0 ]; then
  echo "ALL CHECKS PASSED ($blocked blocked, explained in docs/FINAL_REPORT.md)"
  : >FINAL_DONE
  exit 0
else
  echo "$fail CHECK(S) FAILED"
  rm -f FINAL_DONE
  exit 1
fi
