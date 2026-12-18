# SPDX-License-Identifier: GPL-3.0-or-later
"""Load a gzipped SQLite dump, write one CSV per table and the declared
foreign keys as an oracle.

The oracle has one line per single-column foreign key, written as
`child_table.column<TAB>parent_table.column`. The CSVs carry no key
declarations, so key discovery sees only the values.

Usage: python3 -I sqlite_to_csv.py OUT_DIR ORACLE.tsv DUMP.sql.gz
"""
import csv
import gzip
import sqlite3
import sys
from contextlib import closing
from pathlib import Path


def main(out, oracle, dump):
    out = Path(out)
    out.mkdir(parents=True, exist_ok=True)
    with closing(sqlite3.connect(":memory:")) as db:
        db.executescript(gzip.open(dump, "rt", encoding="utf-8").read())
        tables = [
            name
            for (name,) in db.execute(
                "SELECT name FROM sqlite_master WHERE type = 'table'"
                " AND name NOT LIKE 'sqlite_%' ORDER BY name"
            )
        ]
        links = []
        for table in tables:
            cursor = db.execute(f'SELECT * FROM "{table}"')
            with open(out / f"{table}.csv", "w", newline="", encoding="utf-8") as file:
                writer = csv.writer(file)
                writer.writerow([c[0] for c in cursor.description])
                writer.writerows(["" if v is None else v for v in r] for r in cursor)
            for key in db.execute(f'PRAGMA foreign_key_list("{table}")'):
                links.append(f"{table}.{key[3]}\t{key[2]}.{key[4] or 'id'}")
    Path(oracle).write_text("".join(f"{l}\n" for l in sorted(links)), encoding="utf-8")
    print("tables", len(tables), "foreign keys", len(links))


if __name__ == "__main__":
    if len(sys.argv) != 4:
        sys.exit(__doc__)
    main(*sys.argv[1:])
