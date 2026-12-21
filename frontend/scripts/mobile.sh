#!/usr/bin/env sh
# Builds the Android or iOS app from the same code as the desktop app.
#   scripts/mobile.sh android   needs the Android SDK (ANDROID_HOME) with an NDK (NDK_HOME) and Java 17
#   scripts/mobile.sh ios       needs a Mac with Xcode
# The first run makes the native projects under src-tauri/gen/ (tauri android|ios init); later runs reuse them.
set -eu
cd "$(dirname "$0")/.."
platform="${1:-android}"
npm install --no-audit --no-fund
case "$platform" in
  android)
    : "${ANDROID_HOME:?set ANDROID_HOME to the Android SDK}"
    : "${NDK_HOME:?set NDK_HOME to an Android NDK (r26 or newer)}"
    rustup target add aarch64-linux-android armv7-linux-androideabi x86_64-linux-android >/dev/null
    [ -d src-tauri/gen/android ] || npx tauri android init --ci
    npx tauri android build --apk --target aarch64 --target armv7 --target x86_64
    echo "APK: src-tauri/gen/android/app/build/outputs/apk/universal/release/"
    ;;
  ios)
    [ "$(uname)" = Darwin ] || { echo "iOS builds need a Mac with Xcode" >&2; exit 1; }
    rustup target add aarch64-apple-ios aarch64-apple-ios-sim >/dev/null
    [ -d src-tauri/gen/apple ] || npx tauri ios init --ci
    npx tauri ios build
    ;;
  *) echo "usage: scripts/mobile.sh android|ios" >&2; exit 2 ;;
esac
