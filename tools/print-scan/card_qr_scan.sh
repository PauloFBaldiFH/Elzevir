#!/bin/sh
# SPDX-License-Identifier: GPL-3.0-or-later
# Reads back the QR codes Elzevir prints on cards (docs/specs/circulation/patron-cards.md,
# item 55): the `card_qr_codes` test writes each PDF and the texts its codes hold when
# ELZEVIR_CARD_QR_DIR is set; each PDF is rendered with `pdftoppm` at 300 dots an inch and
# read with `zbarimg`, which must give the same texts. Needs `pdftoppm` (poppler-utils) and
# `zbarimg` (zbar-tools). Prints each design's texts and fails when one differs.
set -eu
root=$(cd "$(dirname "$0")/../.." && pwd)
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
(cd "$root" && ELZEVIR_CARD_QR_DIR="$work" cargo test -q -p elzevir --test card_qr_codes >/dev/null)
status=0
for pdf in "$work"/*.pdf; do
    name=$(basename "$pdf" .pdf)
    pdftoppm -r 300 -png "$pdf" "$work/$name"
    zbarimg -q --raw -Sqrcode.enable "$work/$name"-*.png 2>/dev/null | sort > "$work/$name.read"
    echo "$name:"
    cat "$work/$name.read"
    cmp -s "$work/$name.txt" "$work/$name.read" || { echo "  differs from:"; cat "$work/$name.txt"; status=1; }
done
exit $status
