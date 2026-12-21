#!/usr/bin/env sh
# Builds the Nrl interface for iPhone and iPad and packs it as an unsigned `cascade-ios.ipa`. Needs macOS with Xcode
# (for the iOS SDK, `sips` and the linker).
#
# 1. Builds the `cascade-native` binary with the harness: chat runs on the device with a local model.
# 2. Writes `Cascade.app` with its icons and `Info.plist` (both device families, launch screen, dark status bar).
# 3. Zips `Payload/` into the `.ipa`.
#
# The package is unsigned: install it with a sideloading tool (AltStore, Sideloadly) that signs it with your Apple ID,
# or sign it with a distribution certificate before TestFlight or the App Store. `IOS_BUILD_NUMBER` sets the build number.
#
# `Info.plist` also turns on file sharing and declares `public.data` documents, so files can be put into the app from
# the Files app or "Open in" from another app.

set -eu
cd "$(dirname "$0")/.."
target=aarch64-apple-ios
export IPHONEOS_DEPLOYMENT_TARGET=15.0
cargo build --release -p cascade-native --bin cascade-native --target "$target"
built="$(cargo metadata --format-version 1 --no-deps | sed -n 's/.*"target_directory":"\([^"]*\)".*/\1/p')"
version="$(sed -n 's/.*"version": "\([^"]*\)".*/\1/p' package.json | head -1)"
out="$built/ios-native"
app="$out/Payload/Cascade.app"
rm -rf "$out"
mkdir -p "$app"
cp "$built/$target/release/cascade-native" "$app/Cascade"
sips -z 120 120 icons/cascade.png --out "$app/AppIcon60x60@2x.png" >/dev/null
sips -z 180 180 icons/cascade.png --out "$app/AppIcon60x60@3x.png" >/dev/null
sips -z 152 152 icons/cascade.png --out "$app/AppIcon76x76@2x~ipad.png" >/dev/null
cat > "$app/Info.plist" <<XML
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
  <key>CFBundleIdentifier</key><string>dev.cascade.preview</string>
  <key>CFBundleName</key><string>Cascade</string>
  <key>CFBundleExecutable</key><string>Cascade</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>CFBundleShortVersionString</key><string>$version</string>
  <key>CFBundleVersion</key><string>${IOS_BUILD_NUMBER:-1}</string>
  <key>CFBundleSupportedPlatforms</key><array><string>iPhoneOS</string></array>
  <key>CFBundleIcons</key><dict><key>CFBundlePrimaryIcon</key><dict><key>CFBundleIconFiles</key><array><string>AppIcon60x60</string></array></dict></dict>
  <key>CFBundleIcons~ipad</key><dict><key>CFBundlePrimaryIcon</key><dict><key>CFBundleIconFiles</key><array><string>AppIcon60x60</string><string>AppIcon76x76</string></array></dict></dict>
  <key>MinimumOSVersion</key><string>15.0</string>
  <key>LSRequiresIPhoneOS</key><true/>
  <key>UIFileSharingEnabled</key><true/>
  <key>LSSupportsOpeningDocumentsInPlace</key><false/>
  <key>CFBundleDocumentTypes</key><array><dict><key>CFBundleTypeName</key><string>File</string><key>LSHandlerRank</key><string>Alternate</string><key>LSItemContentTypes</key><array><string>public.data</string></array></dict></array>
  <key>UIDeviceFamily</key><array><integer>1</integer><integer>2</integer></array>
  <key>UILaunchScreen</key><dict/>
  <key>UIUserInterfaceStyle</key><string>Dark</string>
  <key>UIViewControllerBasedStatusBarAppearance</key><false/>
  <key>UIStatusBarStyle</key><string>UIStatusBarStyleLightContent</string>
  <key>UISupportedInterfaceOrientations</key><array><string>UIInterfaceOrientationPortrait</string><string>UIInterfaceOrientationLandscapeLeft</string><string>UIInterfaceOrientationLandscapeRight</string></array>
  <key>UISupportedInterfaceOrientations~ipad</key><array><string>UIInterfaceOrientationPortrait</string><string>UIInterfaceOrientationPortraitUpsideDown</string><string>UIInterfaceOrientationLandscapeLeft</string><string>UIInterfaceOrientationLandscapeRight</string></array>
</dict></plist>
XML
(cd "$out" && zip -qr cascade-ios.ipa Payload)
echo "IPA: $out/cascade-ios.ipa"
