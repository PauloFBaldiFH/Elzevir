# SPDX-License-Identifier: GPL-3.0-or-later
"""Estimate the coverage tie-breaker of ADR 0037 without changing the engine.

For each single-column child key whose pairs in a predictions file are all
`ambiguous`, with two parents or more and nonblank values that repeat
(many-to-one), it computes for
every parent the share of the parent's distinct values that the child uses.
A parent wins when its share is at least 90% and every other parent's share
is at most half of it. It prints how many keys would be resolved, and
whether the winner is in the oracle.

This is an estimate in Python over the CSVs, not the engine: a resolved pair
would still pass the engine's other rules (orphans, blanks, weight).

Usage: python3 -I coverage_estimate.py CSV_DIR PREDICTIONS.tsv ORACLE.tsv
"""
import collections
import csv
import sys

MIN_SHARE = 0.9


def main(csv_dir, predictions, oracle):
    truth = {tuple(l.split("\t")[:2]) for l in open(oracle).read().splitlines() if l}
    cache = {}

    def values(ref):
        if ref not in cache:
            table, column = ref.split(".", 1)
            with open(f"{csv_dir}/{table}.csv", encoding="utf-8") as file:
                cache[ref] = [row[column] for row in csv.DictReader(file) if row[column] != ""]
        return cache[ref]

    with open(predictions, encoding="utf-8") as file:
        rows = [r for r in csv.DictReader(file, delimiter="\t") if "+" not in r["child"]]
    settled = {r["child"] for r in rows if r["assessment"] in ("candidate", "candidate_with_orphans")}
    parents = collections.defaultdict(list)
    for row in rows:
        if row["assessment"] == "ambiguous" and row["child"] not in settled:
            parents[row["child"]].append(row["parent"])
    outcome = collections.Counter()
    for child, options in sorted(parents.items()):
        if len(options) < 2:
            outcome["one parent, left"] += 1
            continue
        child_values = values(child)
        distinct = set(child_values)
        if len(distinct) == len(child_values):
            outcome["one-to-one, left"] += 1
            continue
        shares = sorted(
            ((len(distinct & set(values(p))) / max(1, len(set(values(p)))), p) for p in options),
            reverse=True,
        )
        best, parent = shares[0]
        runner = shares[1][0]
        if best >= MIN_SHARE and runner <= best / 2:
            right = (child, parent) in truth
            outcome["resolved, in oracle" if right else "resolved, not in oracle"] += 1
            print("resolved", child, "->", parent, f"{best:.2f}", f"{runner:.2f}",
                  "in oracle" if right else "NOT in oracle")
        else:
            outcome["left ambiguous"] += 1
    print(dict(outcome))


if __name__ == "__main__":
    if len(sys.argv) != 4:
        sys.exit(__doc__)
    main(*sys.argv[1:])
