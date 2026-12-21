#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."

export PATH="${LLVM_BIN:-/opt/homebrew/opt/llvm@21/bin}:/opt/homebrew/opt/lld/bin:$HOME/.cargo/bin:$PATH"
export XWIN_ARCH=x86_64
for command in cargo-xwin llvm-rc lld-link clang-cl makensis; do
  command -v "$command" >/dev/null || { echo "Missing $command" >&2; exit 1; }
done

openssl="${XAPI_WINDOWS_OPENSSL:-$HOME/Library/Caches/x-api/openssl-native-3.5.9}"
if [ ! -f "$openssl/lib/crypto.lib" ]; then
  temporary="$(mktemp -d)"
  trap 'rm -rf "$temporary"' EXIT
  curl --fail --location --silent --show-error \
    https://api.nuget.org/v3-flatcontainer/openssl-native/3.5.9/openssl-native.3.5.9.nupkg -o "$temporary/openssl.zip"
  printf '%s  %s\n' '5884c788d624b8a9d9d0510d13f02a9ce487fc0bb570418b8d53444205423d42' "$temporary/openssl.zip" | shasum -a 256 -c -
  mkdir -p "$openssl/lib"
  unzip -oq "$temporary/openssl.zip" 'include/*' 'docs/license.txt' -d "$openssl"
  unzip -p "$temporary/openssl.zip" 'lib/win-x64/native/libcrypto_static_v143.lib' > "$openssl/lib/crypto.lib"
  cp "$openssl/lib/crypto.lib" "$openssl/lib/libcrypto.lib"
fi

export OPENSSL_INCLUDE_DIR="$openssl/include"
export OPENSSL_LIB_DIR="$openssl/lib"
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$PWD/src-tauri/target/windows-build}"
rustup target add x86_64-pc-windows-msvc
updater_artifacts=false
if [ -n "${TAURI_SIGNING_PRIVATE_KEY:-}" ]; then updater_artifacts=true; fi
config="$(node -e 'const [license, signed] = process.argv.slice(1); console.log(JSON.stringify({bundle:{createUpdaterArtifacts:signed === "true", resources:{[license]:"licenses/OpenSSL.txt"}}}));' "$openssl/docs/license.txt" "$updater_artifacts")"
npm run tauri -- build --ci --runner cargo-xwin --target x86_64-pc-windows-msvc --bundles nsis --config "$config" -- --locked
version="$(node -p 'require("./package.json").version')"
mkdir -p release
installer="$CARGO_TARGET_DIR/x86_64-pc-windows-msvc/release/bundle/nsis/x-api_${version}_x64-setup.exe"
cp "$installer" release/x-api_Windows-x64-setup.exe
if [ "$updater_artifacts" = true ]; then
  cp "$installer.sig" release/x-api_Windows-x64-setup.exe.sig
fi
