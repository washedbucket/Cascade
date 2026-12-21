#!/usr/bin/env sh
# Builds the Nrl drawn Cascade app with the harness as an Android APK and signs it with the debug key. Needs
# `ANDROID_HOME`, `JAVA_HOME` and an NDK. The Tauri based `mobile.sh` no longer builds: the desktop app runs on
# LwLaF, which has no Android or iOS web view.
#
# The activity is `dev.nrl.NrlActivity` (`singleTask`, `adjustResize`, share intent filter). The script compiles it
# with `javac` and `d8` and adds `classes.dex` to the APK.
#
# The release workflow runs this script for `arm64-v8a`. `ANDROID_KEYSTORE_FILE` with `ANDROID_KEYSTORE_PASSWORD`
# signs with your own key; without it the debug key is used, and an update signed with another key cannot replace it.
# `ANDROID_VERSION_CODE` sets the version code; the version name comes from `package.json`.

set -eu
cd "$(dirname "$0")/.."
: "${ANDROID_HOME:?set ANDROID_HOME to the Android SDK}"
abi="${1:-x86_64}"
case "$abi" in
  x86_64) target=x86_64-linux-android ;;
  arm64-v8a) target=aarch64-linux-android ;;
  *) echo "usage: scripts/android-native.sh [x86_64|arm64-v8a]" >&2; exit 2 ;;
esac
ndk="${NDK_HOME:-$(ls -d "$ANDROID_HOME"/ndk/* | tail -1)}"
tools="$(ls -d "$ANDROID_HOME"/build-tools/* | tail -1)"
platform="$(ls -d "$ANDROID_HOME"/platforms/* | tail -1)"
linker="$(ls -d "$ndk"/toolchains/llvm/prebuilt/*/bin)/${target}26-clang"
[ -f "$linker.cmd" ] && linker="$linker.cmd"
upper="$(echo "$target" | tr 'a-z-' 'A-Z_')"
export "CARGO_TARGET_${upper}_LINKER=$linker"
bin="$(dirname "$linker")"
clang="$bin/clang"
ar="$bin/llvm-ar"
[ -f "$clang.exe" ] && clang="$clang.exe" && ar="$ar.exe"
lower="$(echo "$target" | tr '-' '_')"
export "CC_$lower=$clang" "CXX_$lower=$(echo "$clang" | sed 's/clang\(\.exe\)\{0,1\}$/clang++\1/')" "AR_$lower=$ar" "CFLAGS_$lower=--target=${target}26" "CXXFLAGS_$lower=--target=${target}26"
cargo build --release -p cascade-native --lib --target "$target"
built="$(cargo metadata --format-version 1 --no-deps | sed -n 's/.*"target_directory":"\([^"]*\)".*/\1/p' | tr '\\' '/' | tr -s '/')"
out="$built/android-native"
rm -rf "$out"
mkdir -p "$out/lib/$abi"
cp "$built/$target/release/libcascade_native.so" "$out/lib/$abi/"
cat > "$out/AndroidManifest.xml" <<'XML'
<manifest xmlns:android="http://schemas.android.com/apk/res/android" package="dev.cascade.preview">
  <uses-sdk android:minSdkVersion="26" android:targetSdkVersion="36"/>
  <uses-permission android:name="android.permission.INTERNET"/>
  <application android:theme="@android:style/Theme.DeviceDefault.NoActionBar.Fullscreen" android:label="Cascade" android:hasCode="true" android:extractNativeLibs="true">
    <activity android:name="dev.nrl.NrlActivity" android:exported="true" android:launchMode="singleTask" android:windowSoftInputMode="adjustResize" android:configChanges="orientation|screenSize|screenLayout|smallestScreenSize|keyboard|keyboardHidden|uiMode">
      <meta-data android:name="android.app.lib_name" android:value="cascade_native"/>
      <intent-filter><action android:name="android.intent.action.MAIN"/><category android:name="android.intent.category.LAUNCHER"/></intent-filter>
      <intent-filter><action android:name="android.intent.action.SEND"/><action android:name="android.intent.action.SEND_MULTIPLE"/><category android:name="android.intent.category.DEFAULT"/><data android:mimeType="*/*"/></intent-filter>
    </activity>
  </application>
</manifest>
XML
"$tools/aapt2" link --version-code "${ANDROID_VERSION_CODE:-1}" --version-name "$(sed -n 's/.*"version": "\([^"]*\)".*/\1/p' package.json | head -1)" -o "$out/unaligned.apk" -I "$platform/android.jar" --manifest "$out/AndroidManifest.xml"
mkdir -p "$out/classes"
"${JAVA_HOME:?set JAVA_HOME to a JDK}/bin/javac" -nowarn --release 11 -classpath "$platform/android.jar" -d "$out/classes" ../../Nrl/android/dev/nrl/NrlActivity.java
d8="$tools/d8"
[ -f "$d8.bat" ] && d8="$d8.bat"
(cd "$out" && "$d8" --release --min-api 26 --lib "$platform/android.jar" --output . classes/dev/nrl/*.class)
(cd "$out" && "$JAVA_HOME/bin/jar" uf unaligned.apk lib classes.dex)
"$tools/zipalign" -f 4 "$out/unaligned.apk" "$out/cascade-preview.apk"
apksigner="$tools/apksigner"
[ -f "$apksigner.bat" ] && apksigner="$apksigner.bat"
if [ -n "${ANDROID_KEYSTORE_FILE:-}" ]; then
  "$apksigner" sign --ks "$ANDROID_KEYSTORE_FILE" --ks-pass env:ANDROID_KEYSTORE_PASSWORD "$out/cascade-preview.apk"
else
  key="$HOME/.android/debug.keystore"
  mkdir -p "$HOME/.android"
  [ -f "$key" ] || "$JAVA_HOME/bin/keytool" -genkeypair -keystore "$key" -storepass android -keypass android -alias androiddebugkey -keyalg RSA -validity 10000 -dname "CN=Android Debug"
  "$apksigner" sign --ks "$key" --ks-pass pass:android "$out/cascade-preview.apk"
fi
echo "APK: $out/cascade-preview.apk"
