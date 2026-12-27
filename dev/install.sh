#!/bin/bash
# Builds Picu and installs it in /Applications, replacing the running copy.
# Data lives elsewhere and is not touched.
set -euo pipefail
cd "$(dirname "$0")/.."
APP=/Applications/Picu.app
NEW=target/release/bundle/macos/Picu.app
corepack pnpm install --frozen-lockfile --silent
# The build number of the About panel: it grows with every commit.
corepack pnpm tauri build --config "{\"bundle\":{\"macOS\":{\"bundleVersion\":\"$(git rev-list --count HEAD)\"}}}"
codesign --verify --strict "$NEW"
if pkill -f "Picu.app/Contents/MacOS/picu"; then
  while pgrep -f "Picu.app/Contents/MacOS/picu" >/dev/null; do sleep 0.1; done
fi
rm -rf "$APP.new"
ditto "$NEW" "$APP.new"
rm -rf "$APP"
mv "$APP.new" "$APP"
open "$APP"
echo "Installed $APP"
