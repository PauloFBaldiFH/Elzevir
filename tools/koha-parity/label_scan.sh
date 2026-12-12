#!/bin/sh
# SPDX-License-Identifier: GPL-3.0-or-later
# Scans the barcodes of Koha's label PDFs and Elzevir's for the same layouts
# (docs/specs/catalog/labels.md, item 70, part c9b). Koha's PDFs come from the recording
# of `label_positions.pl`; Elzevir's from the replay, which writes them when
# ELZEVIR_LABEL_PDF_DIR is set. Needs `pdftoppm` (poppler-utils) and `zbarimg`
# (zbar-tools). Prints each layout's scans, Koha's first, and fails when they differ.
set -eu
root=$(cd "$(dirname "$0")/../.." && pwd)
recording="$root/crates/elzevir/tests/data/koha-label-positions-oracle.sql"
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
grep '^-- pdf' "$recording" | while IFS="$(printf '\t')" read -r _ layout data; do
    printf '%s' "$data" | base64 -d > "$work/koha-$layout.pdf"
done
ELZEVIR_LABEL_PDF_DIR="$work" cargo test -q -p elzevir --test label_positions_oracle >/dev/null
status=0
for koha in "$work"/koha-*.pdf; do
    layout=$(basename "$koha" .pdf | sed 's/^koha-//')
    for side in koha elzevir; do
        pdftoppm -r 300 -png "$work/$side-$layout.pdf" "$work/$side-$layout"
        zbarimg -q "$work/$side-$layout"-*.png 2>/dev/null | sort > "$work/$side-$layout.txt" || true
    done
    echo "layout $layout: $(tr '\n' ' ' < "$work/koha-$layout.txt")| $(tr '\n' ' ' < "$work/elzevir-$layout.txt")"
    cmp -s "$work/koha-$layout.txt" "$work/elzevir-$layout.txt" || status=1
done
exit $status
