#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-3.0-or-later
"""Shows what a recipe does with rows that repeat an ISBN, by where the pages end (ADR 0048).

Usage: python3 repeated_isbn.py ELZEVIR

Each case imports 1,100 fictional titles, two pages, into a new library in a
temporary folder. The result is TSV: the rows that share the ISBN, the records
in the catalog at the end, and what stopped the import, if anything did.

Before the first delivery of ADR 0048 the three cases gave 1,100 and 1,099
records and a refused page. Now they give 1,099, 1,099 and 1,098.
"""

import csv
import json
import pathlib
import subprocess
import sys
import tempfile

sys.path.insert(0, str(pathlib.Path(__file__).parent))
import measure  # noqa: E402

ROWS = 1_100
HEADERS = ["id", "titulo", "isbn"]


def isbn(number):
    digits = f"97800{number:07d}"
    total = sum(int(digit) * (3 if at % 2 else 1) for at, digit in enumerate(digits))
    return digits + str(-total % 10)


def imported(binary, work, shared):
    """Imports the titles page by page and returns the error that stopped it."""
    data = work / "data"
    measure.library(binary, data)
    source = work / "obras.csv"
    with source.open("w", newline="", encoding="utf-8") as file:
        out = csv.writer(file, lineterminator="\n")
        out.writerow(HEADERS)
        for row in range(1, ROWS + 1):
            out.writerow([row, f"Obra fictícia {row}", isbn(min(shared) if row in shared else row)])
    run = measure.Run(binary, data)
    staged = run.quiet(run.owned("stage-set", "--origin", "medida", str(source)))
    member = json.loads(staged.splitlines()[1])["members"][0]["sha256"]
    recipe = work / "receita.json"
    recipe.write_text(json.dumps({
        "recipe": "elzevir-import", "version": 1, "engine": measure.engine(run, work),
        "source": {"members": [{
            "sha256": member, "reader": "columns-csv", "primary_key": [1],
            "columns": [{"position": n, "header": h} for n, h in enumerate(HEADERS, 1)],
        }]},
        "mapping": {"subject": 1, "columns": [
            {"position": n, "target": target}
            for n, target in enumerate(["ignore", "Work.title", "Instance.catalog.isbn"], 1)
        ]},
    }))
    end = [staged.split()[1], "1", str(recipe)]
    for _ in range(-(-ROWS // measure.PAGE)):
        stamp = json.loads(run.quiet(run.owned("recipe", "--write", *end)))["stamp"]
        try:
            run.quiet(run.owned("recipe", "--write", "--approve", stamp, *end))
        except subprocess.CalledProcessError as error:
            return error.stderr.strip()
    return ""


def main():
    binary = sys.argv[1]
    print("rows\trecords\tstopped")
    for shared in ([10, 20], [10, 1_050], [10, 20, 1_050]):
        with tempfile.TemporaryDirectory() as folder:
            work = pathlib.Path(folder)
            stopped = imported(binary, work, shared)
            with measure.sqlite3.connect(work / "data" / "elzevir.db") as db:
                records = db.execute("SELECT count(*) FROM instances").fetchone()[0]
            db.close()
        print(f"{shared}\t{records}\t{stopped}", flush=True)


if __name__ == "__main__":
    main()
