#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."

export PATH="$HOME/.cargo/bin:$PATH"
rustup target add aarch64-apple-darwin x86_64-apple-darwin
updater_artifacts=false
if [ -n "${TAURI_SIGNING_PRIVATE_KEY:-}" ]; then updater_artifacts=true; fi
npm run tauri -- build --ci --target universal-apple-darwin --bundles app \
  --config "{\"bundle\":{\"createUpdaterArtifacts\":$updater_artifacts}}" -- --locked

staging="$(mktemp -d)"
trap 'rm -rf "$staging"' EXIT
app="src-tauri/target/universal-apple-darwin/release/bundle/macos/x-api.app"
mkdir -p release "$staging/payload"
ditto "$app" "$staging/payload/x-api.app"
ln -s /Applications "$staging/payload/Applications"
codesign --verify --deep --strict "$staging/payload/x-api.app"
archive="$staging/x-api_macOS-universal.dmg"
hdiutil create -volname "x-api" -fs HFS+ -srcfolder "$staging/payload" -format UDZO "$archive"
hdiutil verify "$archive"
mv -f "$archive" release/x-api_macOS-universal.dmg
if [ "$updater_artifacts" = true ]; then
  cp "$app.tar.gz" "$app.tar.gz.sig" release/
fi
