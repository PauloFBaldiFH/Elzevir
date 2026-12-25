#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-3.0-or-later
"""Record what pg_restore reads in a custom archive: one line per table with
its name, its rows and the SHA-256 of its COPY lines, each with its line
break and without the terminator. Rows never appear in the output.

    python3 -I oracle.py /path/to/pg_restore archive.dump > oracle.tsv
"""
import hashlib
import re
import subprocess
import sys


def main(pg_restore, archive):
    command = [pg_restore, "--data-only", "--file=-", archive]
    text = subprocess.run(command, check=True, stdout=subprocess.PIPE).stdout
    tables = {}
    name = None
    for line in text.split(b"\n"):
        if name is None:
            found = re.match(rb"COPY (\S+) \(.*\) FROM stdin;$", line)
            if found:
                name = found.group(1).decode("ascii").replace('"', "")
                tables.setdefault(name, [0, hashlib.sha256()])
        elif line == rb"\.":
            name = None
        else:
            tables[name][0] += 1
            tables[name][1].update(line + b"\n")
    for name, (rows, digest) in sorted(tables.items()):
        print(name, rows, digest.hexdigest(), sep="\t")


if __name__ == "__main__":
    main(*sys.argv[1:])
