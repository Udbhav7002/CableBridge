#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
RES_BIN="$ROOT_DIR/mac-client/src-tauri/resources/bin"
RES_APK="$ROOT_DIR/mac-client/src-tauri/resources/android"

mkdir -p "$RES_BIN" "$RES_APK"

# 1. Stage universal adb binary
ADB_SRC="$(command -v adb || true)"
if [[ -z "$ADB_SRC" ]]; then
  for cand in "/opt/homebrew/bin/adb" "/usr/local/bin/adb" "$HOME/Library/Android/sdk/platform-tools/adb"; do
    if [[ -x "$cand" ]]; then
      ADB_SRC="$cand"
      break
    fi
  done
fi

if [[ -z "$ADB_SRC" ]]; then
  echo "ERROR: adb not found. Install android-platform-tools first." >&2
  exit 1
fi

cp -L "$ADB_SRC" "$RES_BIN/adb"
chmod +x "$RES_BIN/adb"

# 2. Stage Android companion APK (prefer signed release APK if present)
RELEASE_APK="$ROOT_DIR/android-agent/app/build/outputs/apk/release/app-release.apk"
DEBUG_APK="$ROOT_DIR/android-agent/app/build/outputs/apk/debug/app-debug.apk"

if [[ -f "$RELEASE_APK" ]]; then
  APK_SRC="$RELEASE_APK"
elif [[ -f "$DEBUG_APK" ]]; then
  APK_SRC="$DEBUG_APK"
else
  echo "ERROR: No Android APK found. Run 'cd android-agent && gradle assembleDebug' first." >&2
  exit 1
fi

cp "$APK_SRC" "$RES_APK/cablebridge-agent.apk"

echo "Staged resources:"
ls -lh "$RES_BIN/adb" "$RES_APK/cablebridge-agent.apk"
