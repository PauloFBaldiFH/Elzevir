#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-3.0-or-later
"""Writes the update manifest of the desktop window for one release.

Usage: desktop-update-manifest.py <tag> <folder>

The folder holds the release assets. Each signed update file (`.sig` next to
it) becomes one platform of the manifest that tauri-plugin-updater reads; the
window asks for it at releases/download/<tag>/desktop-update.json. Without any
signature the release has no desktop updates and nothing is written. A partial
set is an error: the updater rejects the whole manifest when one platform is
incomplete, and a release that updates some systems and not others would be a
surprise.
"""

import datetime
import json
import pathlib
import re
import sys

REPOSITORY = "https://github.com/PauloFBaldiFH/Elzevir"
MANIFEST = "desktop-update.json"
# Platform key of the updater, then the end of the signed file's name.
# The updater looks for `{os}-{arch}-{installer}`, then `{os}-{arch}`: a deb
# installation finds its own entry, an AppImage the plain Linux one.
PLATFORMS = {
    "windows-x86_64": "_x64-setup.exe",
    "linux-x86_64": "_amd64.AppImage",
    "linux-x86_64-deb": "_amd64.deb",
    "darwin-aarch64": "_aarch64.app.tar.gz",
}
TAG = re.compile(r"^v[0-9]+\.[0-9]+\.[0-9]+(-[0-9A-Za-z-]+(\.[0-9A-Za-z-]+)*)?$")


def main(tag: str, folder: pathlib.Path) -> int:
    if not TAG.fullmatch(tag):
        print(f"invalid release tag: {tag}", file=sys.stderr)
        return 2
    version = tag[1:]
    platforms = {}
    for key, ending in PLATFORMS.items():
        name = f"Elzevir_{version}{ending}"
        signature = folder / f"{name}.sig"
        if signature.is_file():
            if not (folder / name).is_file():
                print(f"{signature.name} has no {name}", file=sys.stderr)
                return 1
            platforms[key] = {
                "signature": signature.read_text(encoding="utf-8").strip(),
                "url": f"{REPOSITORY}/releases/download/{tag}/{name}",
            }
    if not platforms:
        print("no signed update files: the release has no desktop updates")
        return 0
    missing = sorted(set(PLATFORMS) - set(platforms))
    if missing:
        print(f"signed update files missing for: {', '.join(missing)}", file=sys.stderr)
        return 1
    published = datetime.datetime.now(datetime.timezone.utc).replace(microsecond=0)
    manifest = {
        "version": version,
        "pub_date": published.isoformat().replace("+00:00", "Z"),
        "platforms": platforms,
    }
    (folder / MANIFEST).write_text(json.dumps(manifest, indent=2) + "\n", encoding="utf-8")
    print(f"wrote {MANIFEST} for {', '.join(sorted(platforms))}")
    return 0


if __name__ == "__main__":
    if len(sys.argv) != 3:
        print(__doc__, file=sys.stderr)
        sys.exit(2)
    sys.exit(main(sys.argv[1], pathlib.Path(sys.argv[2])))
