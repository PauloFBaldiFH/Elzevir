#!/bin/sh
# SPDX-License-Identifier: GPL-3.0-or-later
# Scans the barcodes of Koha's patron card PDFs and Elzevir's for the same runs
# (docs/specs/circulation/patron-cards.md, item 49, part e8). Koha's PDFs come from the
# recording of `card_positions.pl`; Elzevir's from the replay, which writes them when
# ELZEVIR_CARD_PDF_DIR is set. Needs `pdftoppm` (poppler-utils) and `zbarimg`
# (zbar-tools). Prints each run's scans page by page, Koha's first, and fails when they
# differ.
set -eu
root=$(cd "$(dirname "$0")/../.." && pwd)
recording="$root/crates/elzevir/tests/data/koha-card-positions-oracle.sql"
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
grep '^-- pdf' "$recording" | while IFS="$(printf '\t')" read -r _ run data; do
    printf '%s' "$data" | base64 -d > "$work/koha-$run.pdf"
done
ELZEVIR_CARD_PDF_DIR="$work" cargo test -q -p elzevir --test card_positions_oracle >/dev/null
status=0
for koha in "$work"/koha-*.pdf; do
    run=$(basename "$koha" .pdf | sed 's/^koha-//')
    for side in koha elzevir; do
        pdftoppm -r 300 -png "$work/$side-$run.pdf" "$work/$side-$run"
        : > "$work/$side-$run.txt"
        for page in "$work/$side-$run"-*.png; do
            printf '%s: %s\n' "$(basename "$page" .png | sed "s/^$side-//")" \
                "$(zbarimg -q "$page" 2>/dev/null | sort | tr '\n' ' ')" >> "$work/$side-$run.txt"
        done
    done
    echo "run $run:"
    paste "$work/koha-$run.txt" "$work/elzevir-$run.txt"
    cmp -s "$work/koha-$run.txt" "$work/elzevir-$run.txt" || status=1
done
exit $status
