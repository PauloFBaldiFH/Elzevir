#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-3.0-or-later
"""The primary and foreign keys in the text pg_restore writes, one per line.

Independent of Elzevir: a regular expression over the statements that add a
constraint, with no rows read. Usage: declared_keys.py dump.sql
"""
import re
import sys

ADD = re.compile(
    r'^ALTER TABLE ONLY (\S+)\n    ADD CONSTRAINT (?:"[^"]*"|\S+) '
    r"(PRIMARY|FOREIGN) KEY \(([^)]*)\)(?: REFERENCES ([^(\s]+)\(([^)]*)\))?",
    re.M,
)


def names(text):
    return "+".join(name.strip().strip('"') for name in text.split(","))


def main():
    with open(sys.argv[1], encoding="utf-8") as dump:
        found = ADD.findall(dump.read())
    lines = {
        "\t".join([table.replace('"', ""), kind.lower(), names(columns)]
                  + ([parent.replace('"', ""), names(key)] if parent else []))
        for table, kind, columns, parent, key in found
    }
    print("\n".join(sorted(lines)))


main()
