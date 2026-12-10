#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-or-later
# Builds the elzevir program for one target and puts it where the desktop
# package expects its sidecar, with the license text the release ships.
# Usage: desktop/scripts/sidecar.sh <build-target> [<window-target>]
# The window target names the file (Tauri looks for elzevir-<its own target>);
# on Linux the window is a GNU build while the sidecar is the static musl one.
set -euo pipefail

build_target=${1:?usage: sidecar.sh <build-target> [<window-target>]}
window_target=${2:-$(rustc -vV | sed -n 's/^host: //p')}
root=$(cd "$(dirname "$0")/../.." && pwd)
cd "$root"

cargo build --release --locked --package elzevir --bin elzevir --target "$build_target"

suffix=""
if [[ $build_target == *windows* ]]; then
  suffix=.exe
fi
mkdir -p desktop/binaries
cp "target/$build_target/release/elzevir$suffix" "desktop/binaries/elzevir-$window_target$suffix"
{
  cat LICENSE
  printf '\nThird-party notice for x25519-dalek\n\n'
  cat vendor/x25519-dalek/LICENSE
} > desktop/binaries/LICENSE
