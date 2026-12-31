#!/bin/bash
# Builds the iOS trial for the Simulator and packs it into target/ios/Picu Uji.app.
# Needs `brew install rustup` with the target aarch64-apple-ios-sim. Homebrew's own Rust has no iOS targets.
set -euo pipefail
cd "$(dirname "$0")/.."
export PATH="$(brew --prefix rustup)/bin:$PATH" RUSTUP_TOOLCHAIN=1.101.0
export CARGO_TARGET_DIR=target/ios IPHONEOS_DEPLOYMENT_TARGET=17.0
corepack pnpm build
cargo build -p picu-ios --target aarch64-apple-ios-sim --features tauri/custom-protocol
APP="target/ios/Picu Uji.app"
rm -rf "$APP"
mkdir -p "$APP"
cp src-ios/Info.plist target/ios/aarch64-apple-ios-sim/debug/picu-ios "$APP/"
codesign --force --sign - "$APP"
echo "Built $APP"
