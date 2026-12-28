"""Generate the public Tauri update manifest and installer checksums."""

import hashlib
import json
from datetime import datetime, timezone
from pathlib import Path


ROOT = Path(__file__).resolve().parents[1]
RELEASE = ROOT / "release"
INSTALLERS = ("x-api_macOS-universal.dmg", "x-api_Windows-x64-setup.exe")
UPDATES = {
    "darwin-aarch64": "x-api.app.tar.gz",
    "darwin-x86_64": "x-api.app.tar.gz",
    "windows-x86_64": INSTALLERS[1],
}


def main():
    version = json.loads((ROOT / "package.json").read_text())["version"]
    notes = (ROOT / "docs" / "release-notes" / f"v{version}.md").read_text().strip()
    base = f"https://github.com/airtab-cn/x-api/releases/download/v{version}"
    platforms = {}
    for target, filename in UPDATES.items():
        signature = (RELEASE / f"{filename}.sig").read_text().strip()
        if not signature:
            raise SystemExit(f"Signature is empty for {filename}")
        platforms[target] = {"url": f"{base}/{filename}", "signature": signature}

    checksums = []
    for filename in dict.fromkeys((*INSTALLERS, *UPDATES.values(), "x-api-storage-helper-v1")):
        digest = hashlib.sha256()
        with (RELEASE / filename).open("rb") as artifact:
            for block in iter(lambda: artifact.read(1024 * 1024), b""):
                digest.update(block)
        checksums.append(f"{digest.hexdigest()}  {filename}")

    manifest = {
        "version": version,
        "notes": notes,
        "pub_date": datetime.now(timezone.utc).isoformat(timespec="seconds"),
        "platforms": platforms,
    }
    (RELEASE / "latest.json").write_text(json.dumps(manifest, ensure_ascii=False, indent=2) + "\n")
    (RELEASE / "SHA256SUMS").write_text("\n".join(checksums) + "\n")


if __name__ == "__main__":
    main()
