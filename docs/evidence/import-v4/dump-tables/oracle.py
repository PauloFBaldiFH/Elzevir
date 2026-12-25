# SPDX-License-Identifier: GPL-3.0-or-later
"""Record what independent readers see in the tables of a dump (step 6a.1).

One line per table: name, columns, rows, and the SHA-256 of its cells, header
included. Each cell is hashed as its UTF-8 bytes and a 0x1F byte, and each row
ends with a 0x1E byte, so no two different tables hash alike by accident of
quoting. NULL is a blank cell, as in the extraction.

  python3 -I oracle.py csv DIR        the CSVs holdout/mysql_to_csv.py wrote
  python3 -I oracle.py copy DUMP.sql  the text `pg_restore -f` wrote
"""
import csv
import hashlib
import re
import sys
from pathlib import Path

ESCAPES = {"b": "\b", "f": "\f", "n": "\n", "r": "\r", "t": "\t", "v": "\v"}


def digest(rows):
    seen = hashlib.sha256()
    for row in rows:
        for cell in row:
            seen.update(cell.encode() + b"\x1f")
        seen.update(b"\x1e")
    return seen.hexdigest()


def from_csv(folder):
    csv.field_size_limit(1 << 24)
    for path in sorted(Path(folder).glob("*.csv")):
        with open(path, encoding="utf-8", newline="") as file:
            yield path.stem, list(csv.reader(file))


def field(text):
    if text == r"\N":
        return ""
    return re.sub(r"\\(.)", lambda m: ESCAPES.get(m[1], m[1]), text)


def from_copy(path):
    tables, rows = {}, None
    for line in open(path, encoding="utf-8", newline="\n"):
        line = line.removesuffix("\n")
        if rows is None:
            head = re.fullmatch(r"COPY (\S+) \((.*)\) FROM stdin;", line)
            if head:
                names = [name.strip('"') for name in head[2].split(", ")]
                rows = tables.setdefault(head[1].replace('"', ""), [names])
        elif line == r"\.":
            rows = None
        else:
            rows.append([field(cell) for cell in line.split("\t")])
    return sorted(tables.items())


kind, source = sys.argv[1:]
for name, rows in {"csv": from_csv, "copy": from_copy}[kind](source):
    print(name, len(rows[0]), len(rows) - 1, digest(rows), sep="\t")
