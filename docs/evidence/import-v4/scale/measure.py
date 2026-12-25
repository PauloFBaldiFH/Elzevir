#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-3.0-or-later
"""Times a recipe at scale: staging, the proposal, the rehearsal, the review of every title
and the pages of its write.

Usage: python3 -I measure.py ELZEVIR WORK ROWS [--copies N | --patrons]
                             [--pages N | --all | --at-once]

ELZEVIR is a release build of the binary and WORK an empty folder. The sources
are fictional: ROWS titles and, with --copies, N copies of each in a member of
its own; with --patrons, ROWS patrons and nothing else. Everything goes through
`elzevir import`, so each step is a process, measured from its start to its
end, with the most memory it held. --at-once writes everything with the stamp
of the review of every title. Without it and without --all, only the first
--pages pages are written (default 3); the cost of a page then says what the
whole member would take.

The result is TSV on standard output: step, page, seconds, peak MiB, rows.
"""

import argparse
import csv
import json
import os
import pathlib
import sqlite3
import subprocess
import sys
import time

PAGE = 1024
OPERATOR = "7"
PERMISSIONS = ["staff_interface", "cataloguing", "edit_patrons", "operate_desk", "delete_records"]


class Run:
    """The binary, the data folder and what each step cost."""

    def __init__(self, binary, data):
        self.binary = binary
        self.data = data

    def step(self, name, page, rows, arguments):
        """Runs one command, prints its cost and returns its output."""
        output = self.data.parent / "output"
        errors = self.data.parent / "errors"
        begun = time.monotonic()
        with output.open("wb") as out, errors.open("wb") as err:
            child = subprocess.Popen(
                [self.binary, "import", *arguments], stdout=out, stderr=err
            )
            _, status, usage = os.wait4(child.pid, 0)
            child.returncode = os.waitstatus_to_exitcode(status)
        seconds = time.monotonic() - begun
        if child.returncode != 0:
            sys.exit(f"{name}: {errors.read_text()[:2000]}")
        print(f"{name}\t{page}\t{seconds:.3f}\t{usage.ru_maxrss // 1024}\t{rows}", flush=True)
        return output.read_text()

    def quiet(self, arguments):
        """Runs one command that is not part of the measurement."""
        return subprocess.run(
            [self.binary, "import", *arguments], check=True, capture_output=True, text=True
        ).stdout

    def owned(self, step, *arguments):
        return [step, "--data-dir", str(self.data), "--operator", OPERATOR, *arguments]


def library(binary, data):
    """An initialized institution, with a branch, a policy and an operator."""
    subprocess.run(
        [binary, "init", "--name", "Biblioteca Exemplo", "--data-dir", str(data),
         "--config", str(data.parent / "elzevir.toml"), "--password-stdin"],
        input=b"somente-para-medir-1234\n", check=True, capture_output=True,
    )
    with sqlite3.connect(data / "elzevir.db") as db:
        db.execute("INSERT INTO branches (name) VALUES ('Central')")
        db.execute("INSERT INTO circulation_policies (name) VALUES ('Medida')")
        db.execute(
            "INSERT INTO staff_accounts (id, login, password_hash) VALUES (?, 'medida', 'x')",
            (OPERATOR,),
        )
        db.executemany(
            "INSERT INTO staff_permissions VALUES (?, ?)", [(OPERATOR, p) for p in PERMISSIONS]
        )
    db.close()


def sources(folder, rows, copies):
    """Fictional titles and copies, the copies out of title order."""
    titles = folder / "obras.csv"
    with titles.open("w", newline="", encoding="utf-8") as file:
        out = csv.writer(file, lineterminator="\n")
        out.writerow(["id", "titulo", "nota", "sistema"])
        for n in range(1, rows + 1):
            out.writerow([n, f"Obra fictícia número {n}", f"Nota da obra {n % 977}", "medida"])
    if not copies:
        return [titles]
    items = folder / "exemplares.csv"
    with items.open("w", newline="", encoding="utf-8") as file:
        out = csv.writer(file, lineterminator="\n")
        out.writerow(["tombo", "obra", "barcode", "casa", "acervo", "politica", "estante"])
        tombo = 0
        for _ in range(copies):
            for n in range(rows, 0, -1):
                tombo += 1
                out.writerow([tombo, n, f"M{tombo:08}", "Central", "Central", "Medida", n % 50])
    return [titles, items]


def engine(run, folder):
    """The engine a recipe of this build names, from a proposal over two rows."""
    small = [folder / "a.csv", folder / "b.csv"]
    small[0].write_text("id,titulo\n1,A\n2,B\n")
    small[1].write_text("tombo,obra\n1,1\n2,2\n")
    batch = run.quiet(run.owned("stage-set", "--origin", "medida", *map(str, small))).split()[1]
    return find_engine(json.loads(run.quiet(run.owned("propose", "--subject", "1", batch, "1"))))


def find_engine(value):
    if isinstance(value, dict):
        if isinstance(value.get("engine"), dict):
            return value["engine"]
        value = list(value.values())
    if isinstance(value, list):
        return next((found for part in value if (found := find_engine(part))), None)
    return None


def patrons(folder, rows):
    """Fictional patrons, with a card, a surname and a category."""
    path = folder / "leitores.csv"
    with path.open("w", newline="", encoding="utf-8") as file:
        out = csv.writer(file, lineterminator="\n")
        out.writerow(["matricula", "cartao", "nome", "tipo"])
        for n in range(1, rows + 1):
            out.writerow([n, f"L{n:08}", f"Sobrenome Fictício {n}", "A"])
    return [path]


def patron_recipe(engine, member, data):
    with sqlite3.connect(data / "elzevir.db") as db:
        branch = db.execute("SELECT id FROM branches WHERE name = 'Central'").fetchone()[0]
        category = db.execute(
            "INSERT INTO patron_categories (name, enrolment_months) VALUES ('Medida', 12)"
        ).lastrowid
    db.close()
    headers = ["matricula", "cartao", "nome", "tipo"]
    targets = ["ignore", "cardnumber", "surname", "category"]
    return {
        "recipe": "elzevir-import", "version": 4, "engine": engine,
        "source": {"members": [{
            "sha256": member, "reader": "columns-csv", "primary_key": [1],
            "columns": [{"position": n, "header": h} for n, h in enumerate(headers, 1)],
        }]},
        "mapping": {"patrons": {
            "member": 1, "agency": "medida", "branch": branch, "enrolled": "2026-01-01",
            "category": {"column": 4, "map": {"A": category}},
            "columns": [{"position": n, "target": t} for n, t in enumerate(targets, 1)],
        }},
    }


def recipe(engine, members, copies):
    def columns(headers):
        return [{"position": n, "header": header} for n, header in enumerate(headers, 1)]

    def targets(names):
        return [{"position": n, "target": target} for n, target in enumerate(names, 1)]

    described = [{
        "sha256": members[0], "reader": "columns-csv", "primary_key": [1],
        "columns": columns(["id", "titulo", "nota", "sistema"]),
    }]
    mapping = {
        "subject": 1,
        "columns": targets(["ignore", "Work.title", "preserve", "ignore"]),
    }
    if copies:
        described.append({
            "sha256": members[1], "reader": "columns-csv", "primary_key": [1],
            "columns": columns(
                ["tombo", "obra", "barcode", "casa", "acervo", "politica", "estante"]),
            "foreign_keys": [{"columns": [2], "member": 1, "key": [1]}],
        })
        mapping["items"] = {"member": 2, "columns": targets([
            "ignore", "ignore", "Item.catalog.barcode", "Item.catalog.home_branch",
            "Item.catalog.holding_branch", "Item.catalog.policy", "preserve"])}
    return {
        "recipe": "elzevir-import", "version": 2 if copies else 1, "engine": engine,
        "source": {"members": described}, "mapping": mapping,
    }


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("binary")
    parser.add_argument("work", type=pathlib.Path)
    parser.add_argument("rows", type=int)
    parser.add_argument("--copies", type=int, default=0)
    parser.add_argument("--patrons", action="store_true")
    parser.add_argument("--pages", type=int, default=3)
    parser.add_argument("--all", action="store_true")
    parser.add_argument("--at-once", action="store_true")
    options = parser.parse_args()
    data = options.work / "data"
    library(options.binary, data)
    if options.patrons:
        files = patrons(options.work, options.rows)
    else:
        files = sources(options.work, options.rows, options.copies)
    run = Run(options.binary, data)
    print("step\tpage\tseconds\tpeak_mib\trows")
    staged = run.step("stage", 0, options.rows, run.owned(
        "stage-set", "--origin", "medida",
        *(["--class", "patrons"] if options.patrons else []), *map(str, files)))
    batch = staged.split()[1]
    manifest = json.loads(staged.splitlines()[1])
    digests = [member["sha256"] for member in manifest["members"]]
    if options.copies:
        run.step("propose", 0, options.rows, run.owned(
            "propose", "--subject", "1", batch, "1"))
    path = options.work / "receita.json"
    named = engine(run, options.work)
    if options.patrons:
        made = patron_recipe(named, digests[0], data)
    else:
        made = recipe(named, digests, options.copies)
    path.write_text(json.dumps(made))
    write = ["recipe", "--write", *([] if options.patrons else ["--without-barcode"])]
    run.step("rehearse", 0, options.rows, run.owned("recipe", batch, "1", str(path)))
    if not options.patrons:
        review = run.step("whole", 0, options.rows, run.owned(
            *write, "--all", batch, "1", str(path)))
        if options.at_once:
            stamp = json.loads(review)["stamp"]
            run.step("confirm-whole", 0, options.rows, run.owned(
                *write, "--all", "--approve", stamp, batch, "1", str(path)))
    pages = 0 if options.at_once else -(-options.rows // PAGE)
    for page in range(1, (pages if options.all else min(pages, options.pages)) + 1):
        rows = min(PAGE, options.rows - (page - 1) * PAGE)
        review = run.step("review", page, rows, run.owned(
            *write, batch, "1", str(path)))
        stamp = json.loads(review)["stamp"]
        run.step("confirm", page, rows, run.owned(
            *write, "--approve", stamp, batch, "1", str(path)))
    size = sum(file.stat().st_size for file in data.rglob("*") if file.is_file())
    what = "patrons" if options.patrons else f"titles, {options.copies} copies each"
    print(f"# {options.rows} {what}: data folder {size >> 20} MiB, "
          f"sources {sum(f.stat().st_size for f in files) >> 20} MiB")


if __name__ == "__main__":
    main()
