# SPDX-License-Identifier: GPL-3.0-or-later
"""Predict keys on a folder of CSVs with the frozen engine, then score.

`predict` stages every CSV of a folder as one set in a fresh data directory,
runs `elzevir import inspect --reader keys-csv` on each member and writes one
line per reported pair, naming a composite side by every column joined with
`+` (`mov_emp.fil_ref+cpy_ref`). It never reads an oracle, so its output can
be committed before the answer key is revealed.

`score` compares a predictions file with an oracle of
`child_table.column<TAB>parent_table.column` lines. `candidate` pairs count
as proposed relations, as in a proposed recipe; `candidate_with_orphans`
pairs (ADR 0022) are proposed for review and counted apart. An optional
third oracle column gives a relation's true orphan share in percent; the
score is then also reported per orphan band (0, 1 to 5, above 5 and below
20, 20 or more), computed from that share.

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

FIELDS = ["child", "parent", "assessment", "weight", "matched", "orphans", "competing",
          "orphan_values"]
PROPOSED = ("candidate", "candidate_with_orphans")
# Positions of a side, first to last; a composite side is named by every
# column joined with `+` (blind run 1 found single names ambiguous).
POSITIONS = ("column", "second", "third", "fourth")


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
                    columns = [headers[table][side[p] - 1] for p in POSITIONS if p in side]
                    ends.append(f"{table}.{'+'.join(columns)}")
                rows.append([*ends, *(pair.get(k, "") for k in FIELDS[2:])])
    with open(predictions, "w", newline="", encoding="utf-8") as file:
        writer = csv.writer(file, delimiter="\t", lineterminator="\n")
        writer.writerow(FIELDS)
        writer.writerows(sorted(rows))
    print("pairs", len(rows), collections.Counter(r[2] for r in rows))


def band(share):
    """The ADR 0022 band of a true orphan share in percent."""
    if share == 0:
        return "0"
    if share <= 5:
        return "5"
    return "20" if share < 20 else "refused"


def score(predictions, oracle):
    lines = [l.split("\t") for l in Path(oracle).read_text().splitlines() if l]
    truth = {(l[0], l[1]) for l in lines}
    shares = {(l[0], l[1]): float(l[2]) for l in lines if len(l) > 2}
    with open(predictions, encoding="utf-8") as file:
        rows = list(csv.DictReader(file, delimiter="\t"))
    seen = {(r["child"], r["parent"]): r["assessment"] for r in rows}
    print("oracle relations", len(truth))
    for kind in (("candidate",), ("candidate_with_orphans",), PROPOSED):
        proposed = {k for k, v in seen.items() if v in kind}
        right = len(proposed & truth)
        print(" + ".join(kind), "proposed", len(proposed), "right", right,
              "wrong", len(proposed) - right,
              "precision", f"{right}/{len(proposed)}", "recall", f"{right}/{len(truth)}")
    for pair in sorted(k for k, v in seen.items() if v in PROPOSED and k not in truth):
        print("wrong proposal", seen[pair], *pair)
    print("true relations by assessment",
          dict(collections.Counter(seen.get(t, "not reported") for t in truth)))
    print("other pairs by assessment",
          dict(collections.Counter(v for k, v in seen.items() if k not in truth)))
    if shares:
        for name in ("0", "5", "20", "refused"):
            members = {t for t, s in shares.items() if band(s) == name}
            if members:
                found = collections.Counter(seen.get(t, "not reported") for t in members)
                print("band", name, "relations", len(members), dict(found))


if __name__ == "__main__":
    if len(sys.argv) == 5 and sys.argv[1] == "predict":
        predict(*sys.argv[2:])
    elif len(sys.argv) == 4 and sys.argv[1] == "score":
        score(*sys.argv[2:])
    else:
        sys.exit(__doc__)
