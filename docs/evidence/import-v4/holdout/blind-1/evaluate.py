# SPDX-License-Identifier: GPL-3.0-or-later
"""Evaluate blind run 1 without touching the frozen engine or scripts.

The frozen `keys.py predict` names each side of a pair by its first column
only, so a composite pair (with `second`, `third` or `fourth` positions)
reads like a single-column pair. `restore` runs the same engine on the same
conversion, names every column of each side joined by `+`, and checks that
dropping everything after the first `+` gives the committed predictions file
byte for byte. The restored file can then be scored with `keys.py score`.

`oracle` turns the answer key into `keys.py` oracle lines, with composite
sides joined by `+` and the key's own orphan share (orphans over filled
references, in percent) as the third column.

`keys` scores the parent keys implied by proposals against the key's table
keys, and counts what the proposals save a person.

Usage:
  python3 -I evaluate.py restore ELZEVIR CSV_DIR COMMITTED.tsv RESTORED.tsv
  python3 -I evaluate.py oracle GABARITO.json ORACLE.tsv
  python3 -I evaluate.py keys RESTORED.tsv GABARITO.json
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
POSITIONS = ("column", "second", "third", "fourth")
PROPOSED = ("candidate", "candidate_with_orphans")


def run(elzevir, *args):
    result = subprocess.run([elzevir, *args], capture_output=True, text=True, check=True)
    return result.stdout


def write(path, rows):
    with open(path, "w", newline="", encoding="utf-8") as file:
        writer = csv.writer(file, delimiter="\t", lineterminator="\n")
        writer.writerow(FIELDS)
        writer.writerows(sorted(rows))


def restore(elzevir, csv_dir, committed, restored):
    files = sorted(Path(csv_dir).glob("*.csv"))
    headers = {f.stem: next(csv.reader(open(f, encoding="utf-8"))) for f in files}
    full, first = [], []
    with tempfile.TemporaryDirectory() as data:
        common = ["--data-dir", data, "--operator", "7"]
        lines = run(elzevir, "import", "stage-set", *common, "--origin", "holdout",
                    *map(str, files)).splitlines()
        batch = lines[0].split()[1]
        members = json.loads(lines[1])["members"]
        names = {m["position"]: m["name"].rsplit(".", 1)[0] for m in members}
        for member in members:
            report = json.loads(run(elzevir, "import", "inspect", *common, "--sha256",
                                    member["sha256"], "--reader", "keys-csv", batch,
                                    "1"))["report"]
            for pair in report["pairs"]:
                ends, heads = [], []
                for side in (pair["child"], pair["parent"]):
                    table = names[side["member"]]
                    columns = [headers[table][side[p] - 1] for p in POSITIONS if p in side]
                    ends.append(f"{table}.{'+'.join(columns)}")
                    heads.append(f"{table}.{columns[0]}")
                rest = [pair.get(k, "") for k in FIELDS[2:]]
                full.append([*ends, *rest])
                first.append([*heads, *rest])
    write(restored, full)
    with tempfile.NamedTemporaryFile("r", suffix=".tsv") as projected:
        write(projected.name, first)
        same = Path(projected.name).read_bytes() == Path(committed).read_bytes()
    composite = sum("+" in r[0] for r in full)
    print("pairs", len(full), "composite", composite,
          "projection equals committed file" if same else "PROJECTION DIFFERS")
    if not same:
        sys.exit(1)


def side(end):
    return f"{end['tabela']}.{'+'.join(end['colunas'])}"


def oracle(gabarito, path):
    key = json.loads(Path(gabarito).read_text(encoding="utf-8"))
    lines = [f"{side(r['origem'])}\t{side(r['destino'])}\t{r['pct_orfas']}"
             for r in key["relacoes"]]
    Path(path).write_text("".join(f"{l}\n" for l in lines), encoding="utf-8")
    print("relations", len(lines), "composite", sum("+" in l for l in lines))


def keys(restored, gabarito):
    key = json.loads(Path(gabarito).read_text(encoding="utf-8"))
    table_keys = {f"{t}.{'+'.join(v['chave'])}" for t, v in key["tabelas"].items()}
    referenced = {side(r["destino"]) for r in key["relacoes"]}
    relations = {(side(r["origem"]), side(r["destino"])) for r in key["relacoes"]}
    chance = {f"{t}.{c}" for t, cs in key["colunas_unicas_por_acaso_que_nao_sao_a_chave"].items()
              for c in cs}
    decoy = f"{key['falsa_chave']['tabela']}.{key['falsa_chave']['coluna']}"
    with open(restored, encoding="utf-8") as file:
        rows = list(csv.DictReader(file, delimiter="\t"))
    proposals = [r for r in rows if r["assessment"] in PROPOSED]
    found = {r["parent"] for r in proposals}
    right = found & table_keys
    print("table keys", len(table_keys), "referenced by a relation", len(referenced))
    print("keys implied by proposals", len(found), "right", len(right),
          "precision", f"{len(right)}/{len(found)}",
          "recall over referenced keys", f"{len(right & referenced)}/{len(referenced)}")
    for end in sorted(referenced - found):
        print("referenced key not implied", end)
    for end in sorted(found - table_keys):
        print("implied key that is not a table key", end)
    print("unique-by-chance columns used as a parent by a proposal",
          sorted(found & chance) or "none")
    print("decoy column", decoy, "as a proposed child or parent",
          [(r["child"], r["parent"]) for r in proposals if decoy in (r["child"], r["parent"])]
          or "none")
    by_kind = collections.Counter(
        (r["assessment"], (r["child"], r["parent"]) in relations) for r in proposals)
    print("proposals by assessment and truth",
          {f"{a} {'right' if t else 'wrong'}": n for (a, t), n in sorted(by_kind.items())})


if __name__ == "__main__":
    commands = {"restore": (restore, 4), "oracle": (oracle, 2), "keys": (keys, 2)}
    command = commands.get(sys.argv[1] if len(sys.argv) > 1 else "")
    if not command or len(sys.argv) != command[1] + 2:
        sys.exit(__doc__)
    command[0](*sys.argv[2:])
