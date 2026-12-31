#!/bin/bash
# Builds the iOS trial for the Simulator and packs it into target/ios/Picu Uji.app.
# With the UDID of a device (`xcrun devicectl list devices`): builds for that one, installs it and points it at the
# test databases. The user types the token on the device. With a free Apple account the app stops after 7 days.
# Needs `brew install rustup` with the targets aarch64-apple-ios-sim and aarch64-apple-ios. Homebrew's own Rust has none.
set -euo pipefail
cd "$(dirname "$0")/.."
DEVICE="${1:-}"
export PATH="$(brew --prefix rustup)/bin:$PATH" RUSTUP_TOOLCHAIN=1.101.0
export CARGO_TARGET_DIR=target/ios IPHONEOS_DEPLOYMENT_TARGET=17.0
corepack pnpm build

if [ -n "$DEVICE" ]; then
  cargo build -p picu-mobile --release --target aarch64-apple-ios --features tauri/custom-protocol
  # The team is read from the certificate, because the repository is public.
  TEAM="$(security find-certificate -c 'Apple Development' -p | openssl x509 -noout -subject -nameopt multiline |
    awk '/organizationalUnitName/ {print $3}')"
  xcodebuild -quiet -project src-mobile/Device.xcodeproj -scheme "Picu Uji" -configuration Release \
    -destination "id=$DEVICE" -destination-timeout 30 -derivedDataPath target/ios/xcode \
    -allowProvisioningUpdates -allowProvisioningDeviceRegistration DEVELOPMENT_TEAM="$TEAM" build
  xcrun devicectl device install app --device "$DEVICE" "target/ios/xcode/Build/Products/Release-iphoneos/Picu Uji.app"
  xcrun devicectl device copy to --device "$DEVICE" --source dev/test-ids.json \
    --domain-type appDataContainer --domain-identifier id.picu.ios.trial \
    --destination "Library/Application Support/id.picu.ios.trial/config.json"
  exit
fi

cargo build -p picu-mobile --target aarch64-apple-ios-sim --features tauri/custom-protocol
APP="target/ios/Picu Uji.app"
rm -rf "$APP"
mkdir -p "$APP"
cp src-mobile/Info.plist target/ios/aarch64-apple-ios-sim/debug/picu-mobile "$APP/"
codesign --force --sign - "$APP"
echo "Built $APP"
