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
# The tests read exact sizes and offsets. Git for Windows sets core.autocrlf=true, and this
# repository has no .gitattributes to stop `git archive` from ending lines with CRLF.
repo=(git -c core.autocrlf=false -c core.fileMode=false -C "$tmp/repo")
"${repo[@]}" remote add origin https://github.com/PauloFBaldiFH/Elzevir-Misc.git
"${repo[@]}" config remote.origin.promisor true
"${repo[@]}" config remote.origin.partialclonefilter blob:none
"${repo[@]}" fetch --quiet --no-tags --depth=1 --filter=blob:none origin "$revision"
if [[ $("${repo[@]}" rev-parse "$revision:$folder") != "$expected" ]]; then
    echo 'Unexpected import fixture tree.' >&2
    exit 1
fi
"${repo[@]}" archive --format=tar --prefix=samples-import-tool/ "$expected" | tar -xf - -C "$tmp"
# Compare the extracted bytes with the pinned tree, so a conversion fails here and not
# as a wrong offset in a test.
extracted=("${repo[@]}" --work-tree="$tmp/samples-import-tool")
"${extracted[@]}" read-tree "$expected"
if ! "${extracted[@]}" update-index --refresh; then
    echo 'The extracted import fixtures differ from the pinned tree.' >&2
    exit 1
fi
mv "$tmp/samples-import-tool" .
