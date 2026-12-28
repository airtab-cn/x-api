#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."

bundle="$1"
helper="$2"
version="$3"
binaries="$bundle/Contents/MacOS"
resources="$bundle/Contents/Resources"
app="$binaries/x-api"
launcher="$binaries/x-api-launcher"
identity="$resources/storage-identity-v1.json"

/usr/libexec/PlistBuddy -c 'Set CFBundleExecutable x-api-launcher' "$bundle/Contents/Info.plist"
architectures="$(/usr/bin/lipo -archs "$app")"
launcher_arch=()
for arch in $architectures; do
  launcher_arch+=(-arch "$arch")
done
/usr/bin/clang "${launcher_arch[@]}" -mmacosx-version-min=13.0 -Os scripts/mac-launcher.c -o "$launcher"
/usr/bin/ditto "$helper" "$binaries/x-api-storage-helper"
/usr/bin/codesign --verify --strict "$binaries/x-api-storage-helper"
/usr/bin/codesign --force --sign - --options runtime --identifier app.xapi.desktop "$app"
python3 - "$app" "$identity" "$version" "$architectures" <<'PY'
import json
import subprocess
import sys
from pathlib import Path

app, identity, version, architectures = sys.argv[1:]
hashes = []
for arch in architectures.split():
    codesign = subprocess.run(
        ["/usr/bin/codesign", "-d", "--arch", arch, "--verbose=4", app],
        check=True,
        capture_output=True,
        text=True,
    )
    hashes.append(next(line.split("=", 1)[1] for line in codesign.stderr.splitlines() if line.startswith("CDHash=")))
Path(identity).write_text(json.dumps({"purpose": "app.xapi.desktop.storage-client-v1", "version": version, "hashes": hashes}) + "\n")
PY
npm run tauri -- signer sign --app-version "$version" "$identity" >/dev/null
/usr/bin/codesign --force --sign - --options runtime "$bundle"
/usr/bin/codesign --verify --deep --strict "$bundle"
