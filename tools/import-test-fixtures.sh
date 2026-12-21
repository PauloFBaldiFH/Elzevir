#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-or-later
# Fetch only test data. Do not check out or execute code from the fixture repository.
set -euo pipefail
cd "$(git rev-parse --show-toplevel)"
if [[ -e samples-import-tool || -L samples-import-tool ]]; then
    echo 'samples-import-tool already exists. Leaving it untouched.' >&2
    exit 1
fi

revision=9ffe6e6f75fe1541de7bd8d6541868e9fa10e70a
folder=marc-fixtures/samples-import-tool-extra/samples-import-tool
# Same tree as Elzevir before the move in PR 1393.
expected=32d8ea932a3f3f8269627188eb2f12ffd60812c3
tmp=$(mktemp -d)
trap 'rm -rf -- "$tmp"' EXIT
git init --quiet --bare "$tmp/repo"
repo=(git -C "$tmp/repo")
"${repo[@]}" remote add origin https://github.com/PauloFBaldiFH/Elzevir-Misc.git
"${repo[@]}" config remote.origin.promisor true
"${repo[@]}" config remote.origin.partialclonefilter blob:none
"${repo[@]}" fetch --quiet --no-tags --depth=1 --filter=blob:none origin "$revision"
if [[ $("${repo[@]}" rev-parse "$revision:$folder") != "$expected" ]]; then
    echo 'Unexpected import fixture tree.' >&2
    exit 1
fi
# The bare repository does not inherit the workspace -text rule. Keep byte offsets stable.
"${repo[@]}" -c core.autocrlf=false archive --format=tar --prefix=samples-import-tool/ "$expected" | tar -xf - -C "$tmp"
mv "$tmp/samples-import-tool" .
