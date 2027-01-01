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
# The page of the installer shows the license alone; the installed file has the notices of
# both programs after it.
cp LICENSE desktop/binaries/LICENSE
cp LICENSE desktop/binaries/LICENSE-AND-NOTICES
python=$(command -v python3 || command -v python)
"$python" tools/third-party-notices.py --target "$build_target" \
  --append-to desktop/binaries/LICENSE-AND-NOTICES
"$python" tools/third-party-notices.py --target "$window_target" --package elzevir-desktop \
  --manifest-path desktop/Cargo.toml --append-to desktop/binaries/LICENSE-AND-NOTICES
