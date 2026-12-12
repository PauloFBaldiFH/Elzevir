#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-3.0-or-later
"""Copy check of covers (docs/specs/catalog/covers.md, section 4).

Compares, record by record, the ISBN Koha's OPAC sends to the cover sources
(`cover_isbns.pl`) with the one the Elzevir's cover run sends (the `cover_isbns`
example, run on the data directory the switch made from the same copy), and prints
counts only:

    cover_compare.py koha-isbns.tsv elzevir-isbns.tsv DATA_DIR/elzevir.db
"""
import sqlite3
import sys


def read(path):
    with open(path, encoding="utf-8") as lines:
        return dict(line.rstrip("\n").split("\t") for line in lines)


def main(koha_file, elzevir_file, database):
    koha = read(koha_file)
    elzevir = read(elzevir_file)
    connection = sqlite3.connect(f"file:{database}?mode=ro", uri=True)
    instance_of = dict(connection.execute(
        "SELECT external_id, instance_id FROM import_identities "
        "WHERE entity = 'instance' AND system = 'koha.biblionumber'"))
    counts = {}
    for biblionumber, koha_isbn in koha.items():
        instance = instance_of.get(biblionumber)
        ours = "" if instance is None else elzevir.get(str(instance), "")
        if instance is None:
            outcome = "record without an Instance"
        elif koha_isbn and ours == koha_isbn:
            outcome = "same ISBN"
        elif koha_isbn and not ours:
            outcome = "Koha only"
        elif koha_isbn:
            outcome = "different ISBN"
        elif ours:
            outcome = "Elzevir only"
        else:
            outcome = "neither"
        counts[outcome] = counts.get(outcome, 0) + 1
    print("records", len(koha), sep="\t")
    for outcome in sorted(counts):
        print(outcome, counts[outcome], sep="\t")


if __name__ == "__main__":
    main(*sys.argv[1:4])
