# SPDX-License-Identifier: GPL-3.0-or-later
"""Predict keys on a folder of CSVs with the frozen engine, then score.

`predict` stages every CSV of a folder as one set in a fresh data directory,
runs `elzevir import inspect --reader keys-csv` on each member and writes one
line per reported pair. It never reads an oracle, so its output can be
committed before the answer key is revealed.

`score` compares a predictions file with an oracle of
`child_table.column<TAB>parent_table.column` lines. Only `candidate` pairs
count as proposed relations, as in a proposed recipe.

Usage:
  python3 -I keys.py predict ELZEVIR CSV_DIR PREDICTIONS.tsv
  python3 -I keys.py score PREDICTIONS.tsv ORACLE.tsv
"""
import collections
import csv
import json
import subprocess
import sys
import tempfile
from pathlib import Path

FIELDS = ["child", "parent", "assessment", "weight", "matched", "orphans", "competing"]


def run(elzevir, *args):
    result = subprocess.run([elzevir, *args], capture_output=True, text=True, check=True)
    return result.stdout


def predict(elzevir, csv_dir, predictions):
    files = sorted(Path(csv_dir).glob("*.csv"))
    headers = {f.stem: next(csv.reader(open(f, encoding="utf-8"))) for f in files}
    with tempfile.TemporaryDirectory() as data:
        common = ["--data-dir", data, "--operator", "7"]
        lines = run(elzevir, "import", "stage-set", *common, "--origin", "holdout",
                    *map(str, files)).splitlines()
        batch = lines[0].split()[1]
        members = json.loads(lines[1])["members"]
        names = {m["position"]: m["name"].rsplit(".", 1)[0] for m in members}
        rows = []
        for member in members:
            report = json.loads(run(elzevir, "import", "inspect", *common, "--sha256",
                                    member["sha256"], "--reader", "keys-csv", batch,
                                    "1"))["report"]
            if not report["complete"]:
                print("incomplete", member["name"], report["dropped"])
            for pair in report["pairs"]:
                ends = []
                for side in (pair["child"], pair["parent"]):
                    table = names[side["member"]]
                    ends.append(f"{table}.{headers[table][side['column'] - 1]}")
                rows.append([*ends, *(pair[k] for k in FIELDS[2:])])
    with open(predictions, "w", newline="", encoding="utf-8") as file:
        writer = csv.writer(file, delimiter="\t", lineterminator="\n")
        writer.writerow(FIELDS)
        writer.writerows(sorted(rows))
    print("pairs", len(rows), collections.Counter(r[2] for r in rows))


def score(predictions, oracle):
    truth = {tuple(l.split("\t")) for l in Path(oracle).read_text().splitlines() if l}
    with open(predictions, encoding="utf-8") as file:
        rows = list(csv.DictReader(file, delimiter="\t"))
    seen = {(r["child"], r["parent"]): r["assessment"] for r in rows}
    proposed = {k for k, v in seen.items() if v == "candidate"}
    right = len(proposed & truth)
    print("oracle relations", len(truth))
    print("proposed", len(proposed), "right", right, "wrong", len(proposed) - right)
    print("precision", f"{right}/{len(proposed)}", "recall", f"{right}/{len(truth)}")
    print("true relations by assessment",
          dict(collections.Counter(seen.get(t, "not reported") for t in truth)))
    print("other pairs by assessment",
          dict(collections.Counter(v for k, v in seen.items() if k not in truth)))


if __name__ == "__main__":
    if len(sys.argv) == 5 and sys.argv[1] == "predict":
        predict(*sys.argv[2:])
    elif len(sys.argv) == 4 and sys.argv[1] == "score":
        score(*sys.argv[2:])
    else:
        sys.exit(__doc__)
