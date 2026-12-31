#!/bin/bash
# Builds target/android/Picu-Uji.apk for the test databases, or with --production target/android/Picu.apk for the real ones.
# The IDs in dev/*-ids.json become part of the APK, so it is not for publishing. The user types the token on the device.
# Options go to `tauri android build`: `-f tauri/devtools` makes the page visible to an inspector.
# Needs Android Studio, in its SDK `sdkmanager "ndk;28.2.13676358" "platforms;android-36"`, and rustup with the target
# aarch64-linux-android.
set -euo pipefail
cd "$(dirname "$0")/.."
export PATH="$(brew --prefix rustup)/bin:$PATH" RUSTUP_TOOLCHAIN=1.101.0
export JAVA_HOME="${JAVA_HOME:-/Applications/Android Studio.app/Contents/jbr/Contents/Home}"
export ANDROID_HOME="${ANDROID_HOME:-$HOME/Library/Android/sdk}"
export NDK_HOME="$ANDROID_HOME/ndk/28.2.13676358"
export CARGO_TARGET_DIR="$PWD/target/android"
IDS=dev/test-ids.json APK=target/android/Picu-Uji.apk
if [ "${1:-}" = --production ]; then
  [ $# = 1 ] || { echo "--production takes no other options" >&2; exit 1; }
  shift
  IDS=dev/production-ids.json APK=target/android/Picu.apk
  export PICU_PRODUCTION=1
fi
PICU_VERSION="$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml)"
PICU_BUILD="$(git rev-list --count HEAD)"
PICU_CONFIG="$(python3 -c 'import json, sys; ids = json.load(open(sys.argv[1])); print(json.dumps({k: ids[k] for k in ("tasks", "projects")}))' "$IDS")"
export PICU_CONFIG PICU_VERSION PICU_BUILD
corepack pnpm build
(cd src-mobile && ../node_modules/.bin/tauri android build --apk --target aarch64 "$@")
cp src-mobile/gen/android/app/build/outputs/apk/universal/release/app-universal-release.apk "$APK"
echo "Built $APK"
