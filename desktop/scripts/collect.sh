#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-or-later
# Copies what a release attaches from Tauri's bundle folders into one flat
# folder: the installers and, when the build was signed for updates, the
# update files with their signatures.
# Usage: desktop/scripts/collect.sh <folder>
set -euo pipefail

out=${1:?usage: collect.sh <folder>}
bundle="$(cd "$(dirname "$0")/.." && pwd)/target/release/bundle"
mkdir -p "$out"
shopt -s nullglob

for file in "$bundle"/deb/*.deb "$bundle"/deb/*.deb.sig "$bundle"/appimage/*.AppImage "$bundle"/appimage/*.AppImage.sig \
  "$bundle"/nsis/*-setup.exe "$bundle"/nsis/*-setup.exe.sig "$bundle"/dmg/*.dmg; do
  cp "$file" "$out/"
done

# The macOS update archive is named after the application only; give it the
# version and architecture of the DMG built next to it.
for dmg in "$bundle"/dmg/*.dmg; do
  stem=$(basename "${dmg%.dmg}")
  for file in "$bundle"/macos/*.app.tar.gz "$bundle"/macos/*.app.tar.gz.sig; do
    cp "$file" "$out/$stem.app${file##*.app}"
  done
done
