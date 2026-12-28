#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."

export PATH="$HOME/.cargo/bin:$PATH"
rustup target add aarch64-apple-darwin x86_64-apple-darwin

if [ -z "${TAURI_SIGNING_PRIVATE_KEY:-}${TAURI_SIGNING_PRIVATE_KEY_PATH:-}" ]; then
  printf '%s\n' 'Set the Tauri release signing key to sign the macOS bundle identity.' >&2
  exit 1
fi
version="$(node -p "require('./package.json').version")"
staging="$(mktemp -d)"
trap 'rm -rf "$staging"' EXIT
mkdir -p release "$staging/payload"

helper=release/x-api-storage-helper-v1
pin=scripts/mac-storage-helper.sha256
if [ -f "$pin" ]; then
  if [ ! -f "$helper" ]; then
    curl --fail --silent --show-error --location \
      https://github.com/airtab-cn/x-api/releases/download/v1.0.4/x-api-storage-helper-v1 \
      --output "$staging/helper"
    chmod 755 "$staging/helper"
    mv "$staging/helper" "$helper"
  fi
  (cd release && shasum -a 256 -c "../$pin")
  /usr/bin/codesign --verify --strict "$helper"
else
  for arch in aarch64 x86_64; do
    cargo build --release --locked --manifest-path src-tauri/Cargo.toml --target "$arch-apple-darwin" \
      --features storage-helper --bin x-api-storage-helper
  done
  /usr/bin/lipo -create \
    src-tauri/target/aarch64-apple-darwin/release/x-api-storage-helper \
    src-tauri/target/x86_64-apple-darwin/release/x-api-storage-helper -output "$staging/helper"
  /usr/bin/codesign --force --sign - --options runtime --identifier app.xapi.desktop.storage-v1 "$staging/helper"
  mv "$staging/helper" "$helper"
fi

npm run tauri -- build --ci --target universal-apple-darwin --bundles app \
  --config '{"bundle":{"createUpdaterArtifacts":false}}' -- --locked
app="src-tauri/target/universal-apple-darwin/release/bundle/macos/x-api.app"
bash scripts/mac-storage-bundle.sh "$app" "$helper" "$version"
ditto "$app" "$staging/payload/x-api.app"
ln -s /Applications "$staging/payload/Applications"
archive="$staging/x-api_macOS-universal.dmg"
hdiutil create -volname "x-api" -fs HFS+ -srcfolder "$staging/payload" -format UDZO "$archive"
hdiutil verify "$archive"
COPYFILE_DISABLE=1 tar -C "$staging/payload" -czf "$staging/x-api.app.tar.gz" x-api.app
npm run tauri -- signer sign --app-version "$version" "$staging/x-api.app.tar.gz" >/dev/null
mv -f "$archive" "$staging/x-api.app.tar.gz" "$staging/x-api.app.tar.gz.sig" release/
