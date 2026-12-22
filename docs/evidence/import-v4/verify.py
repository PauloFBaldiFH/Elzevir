# SPDX-License-Identifier: GPL-3.0-or-later
"""Offline development oracles. Run with Python 3.11+ from any directory."""
import argparse
import csv
import gzip
import hashlib
import json
import os
import re
import sqlite3
import subprocess
import tempfile
import zipfile
from collections import Counter
from contextlib import closing
from pathlib import Path
from xml.etree import ElementTree

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[2]
CORPUS = ROOT / "samples-import-tool"
KOHA_DUMP = Path(os.environ.get("ELZEVIR_TEST_KOHA_DUMP", CORPUS / "koha sql sample.gz"))
FIXTURES = ROOT / "crates/elzevir-store/tests/data/import-v4"


def verify_manifest():
    with (HERE / "profiles.tsv").open() as sources:
        profiles = {r["perfil"] for r in csv.DictReader(sources, delimiter="\t")}
    with (HERE / "corpus.tsv").open() as manifest:
        for row in csv.DictReader(manifest, delimiter="\t"):
            assert row["perfil"] in profiles
            path = KOHA_DUMP if row["arquivo"] == "koha sql sample.gz" else CORPUS / row["arquivo"]
            assert path.stat().st_size == int(row["bytes"])
            with path.open("rb") as src:
                assert hashlib.file_digest(src, "sha256").hexdigest() == row["sha256"], path
    with zipfile.ZipFile(CORPUS / "evergreen-sample.zip") as archive:
        with (HERE / "evergreen.tsv").open() as manifest:
            members = list(csv.DictReader(manifest, delimiter="\t"))
        assert {r["membro"] for r in members} == {m.filename for m in archive.infolist() if not m.is_dir()}
        for row in members:
            with archive.open(row["membro"]) as src:
                assert hashlib.file_digest(src, "sha256").hexdigest() == row["sha256"]


def copy_rows(lines):
    """Recognize only the COPY text headers and terminators in the two fixed fixtures."""
    table = None
    for line in lines:
        line = line.rstrip("\r\n")
        if table is None:
            header = re.fullmatch(r"COPY ([\w.]+)\s*\(([^)]+)\) FROM stdin;", line)
            if header:
                table, columns = header.groups()
                columns = [c.strip() for c in columns.split(",")]
        elif line == r"\.":
            table = None
        else:
            yield table, dict(zip(columns, line.split("\t"), strict=True))
    assert table is None


# The pinned fixture writes exactly one tuple per physical line. Match its
# full metadata row, validating the trailing columns and all escape sequences.
KOHA_METADATA = re.compile(
    rb"^\(\d+,(\d+),'marcxml','MARC21','((?:[^'\\]++|\\.)*+)','[^']+',(?:NULL|\d+)\)[,;]$")
KOHA_STRING = rb"'(?:[^'\\]++|\\.)*+'"
KOHA_AUTHORITY = re.compile(rb"^\(\d+,((?:" + KOHA_STRING + rb"|NULL),){7}'((?:[^'\\]++|\\.)*+)'\)[,;]$")
KOHA_ESCAPES = {b'"': b'"', b"'": b"'", b"\\": b"\\", b"n": b"\n", b"r": b"\r"}


def metadata_digest(row):
    match = KOHA_METADATA.fullmatch(row)
    assert match is not None, "unexpected metadata tuple"
    xml = re.sub(rb"\\(.)", lambda escape: KOHA_ESCAPES[escape[1]], match[2])
    return match[1], hashlib.sha256(xml).digest()


def verify_source_oracles(native_koha=None):
    counts = Counter()
    keys = set()
    with (CORPUS / "BKP_BIBLIOTECA (2).backup").open(encoding="utf-8") as src:
        for table, row in copy_rows(src):
            counts[table] += 1
            if table == "public.acervo":
                keys.add(row["mfn"])
                for field in ("titulo", "registro"):
                    counts[field] += row[field].strip() in ("", r"\N")
            else:
                counts["missing_link"] += row["cod_livro"].strip() in ("", r"\N")
    assert (counts["public.acervo"], len(keys), counts["titulo"], counts["registro"]) == (11561, 11561, 72, 18)
    assert (counts["public.ocorrencias"], counts["missing_link"]) == (5, 3)
    # In this fixed export VALUES starts a block and each physical data line
    # holds one tuple. Verify both delimiters before counting the line.
    expected = {"biblio": 18919, "biblio_metadata": 18919, "items": 30034,
                "borrowers": 1, "auth_header": 1, "issues": 0, "old_issues": 10}
    # Read only the fixed numeric tuple prefixes. Validate their DDL positions
    # below before treating them as keys. No patron or catalog values are printed.
    positions = {
        "auth_header": {0: "authid"}, "biblio": {0: "biblionumber"},
        "biblio_metadata": {1: "biblionumber"}, "borrowers": {0: "borrowernumber"},
        "items": {0: "itemnumber", 1: "biblionumber"},
        "issues": {0: "issue_id", 1: "borrowernumber", 3: "itemnumber"},
        "old_issues": {0: "issue_id", 1: "borrowernumber", 3: "itemnumber"},
    }
    prefix = {name: re.compile(rb"^\(" + rb",".join([rb"(\d+|NULL)"] * (max(fields) + 1)) + rb",")
              for name, fields in positions.items()}
    keys = {name: [] for name in positions}
    originals = {}
    declaration = None
    declared_columns = {}
    declarations = set()
    rows = Counter()
    size = 0
    source_sha = hashlib.sha256()
    table = None
    with gzip.open(KOHA_DUMP, "rb") as src:
        for line in src:
            size += len(line)
            source_sha.update(line)
            if table is not None:
                value = line.rstrip()
                assert value.startswith(b"(") and value.endswith((b"),", b");"))
                if table in positions:
                    match = prefix[table].match(value)
                    assert match is not None, "unexpected numeric key layout"
                    keys[table].append(tuple(match.group(index + 1) for index in positions[table]))
                if table == "auth_header":
                    authority = KOHA_AUTHORITY.fullmatch(value)
                    assert authority is not None, "unexpected authority tuple"
                    xml = re.sub(rb"\\(.)", lambda escape: KOHA_ESCAPES[escape[1]], authority[2])
                    assert len(xml) == 1244
                    assert hashlib.sha256(xml).hexdigest() == "c85fe4a37b40a249ca3844cb08c5a538e3a9b6091a9dc9e2280075574921dae7"
                if native_koha and table == "biblio_metadata":
                    number, digest = metadata_digest(value)
                    originals[number] = digest
                rows[table] += 1
                if value.endswith(b";"):
                    table = None
                continue
            ddl = re.fullmatch(rb"CREATE TABLE `(\w+)` \(", line.rstrip())
            if ddl:
                declaration = ddl[1].decode("ascii")
                declarations.add(declaration)
                declared_columns[declaration] = []
            elif declaration in positions:
                column = re.match(rb"\s*`(\w+)` ", line)
                if column:
                    declared_columns[declaration].append(column[1].decode("ascii"))
                elif line.startswith(b")"):
                    declaration = None
            statement = re.fullmatch(rb"INSERT INTO `(\w+)` VALUES", line.rstrip())
            if statement:
                table = statement[1].decode("ascii")
    assert table is None
    assert declared_columns["auth_header"][8:] == ["marcxml"]
    assert source_sha.hexdigest() == "6eda6caf001b81b022030f39296a9c5b1f590392a99a109068af81e48bbf67f1"
    assert len(declarations) == 297 and expected.keys() <= declarations
    outside = sum(n for name, n in rows.items() if name not in ("biblio_metadata", "items"))
    assert outside == 171132
    print("MariaDB catalog selection: source rows outside metadata and items", outside)
    assert size == 149343360 and all(rows[t] == n for t, n in expected.items())
    for name, fields in positions.items():
        assert all(declared_columns[name][index] == column for index, column in fields.items())
        ids = [row[0] for row in keys[name]]
        assert b"NULL" not in ids and len(ids) == len(set(ids)), "missing or duplicate key"
    descriptions = {row[0] for row in keys["biblio"]}
    assert descriptions == {row[0] for row in keys["biblio_metadata"]}
    items = {item for item, parent in keys["items"] if parent in descriptions}
    patrons = {row[0] for row in keys["borrowers"]}
    print("Koha joined metadata", len(descriptions), "items with parent", len(items))
    assert len(items) == expected["items"]
    for name in ("issues", "old_issues"):
        resolved = sum(item in items and patron in patrons for _, patron, item in keys[name])
        assert resolved == expected[name], "unresolved circulation dependency"
        print("Koha", name, "with item and patron", resolved, "of", len(keys[name]))

    if native_koha:
        assert declared_columns["biblio_metadata"] == [
            "id", "biblionumber", "format", "schema", "metadata", "timestamp", "record_source_id"]
        verify_native_koha(native_koha, keys, originals)


def verify_native_koha(binary, keys, originals):
    """Compare the native catalog with source keys and independently decoded XML."""
    dump = KOHA_DUMP
    binary = Path(binary).resolve(strict=True)
    with tempfile.TemporaryDirectory(prefix="elzevir-koha-") as directory:
        data = Path(directory)
        for command in ("switch-from-koha", "verify-koha"):
            # A throwaway directory: nobody reads and accepts the report before this switch.
            rehearsal = ["--rehearsal"] if command == "switch-from-koha" else []
            run = subprocess.run([binary, command, *rehearsal, "--data-dir", data, dump],
                                 capture_output=True, check=True)
            lines = run.stdout.decode("utf-8").splitlines()
            authorities = len(keys["auth_header"])
            if command == "switch-from-koha":
                assert any(line.startswith("authority records: ") for line in lines)
                assert f"search index: {len(keys['biblio'])} documents" in lines
            else:
                assert (f"standalone authorities: {authorities} auth_header rows, "
                        "brought as authority records") in lines
                total = len(keys["old_issues"])
                assert (f"returned loans: {total} in the dump, {total} in the Elzevir, "
                        "0 left out with a cause, 0 differences without a cause") in lines
        database = (data / "elzevir.db").as_uri() + "?mode=ro"
        with closing(sqlite3.connect(database, uri=True)) as catalog:
            descriptions = catalog.execute("""
                SELECT k.external_id, o.original FROM import_identities k
                JOIN original_records o ON o.instance_id = k.instance_id
                WHERE k.system = 'koha.biblionumber' AND k.entity = 'instance'
                  AND k.origin = 'koha-dump' AND o.serialization = 'MARCXML'
                  AND o.origin = k.origin
            """)
            retained = {}
            for number, xml in descriptions:
                key = number.encode("ascii")
                assert key not in retained, "more than one retained original for one source key"
                retained[key] = hashlib.sha256(xml).digest()
            assert retained == originals, "retained MARCXML differs from the pinned dump"
            pairs = catalog.execute("""
                SELECT o.external_id, k.external_id FROM item_origins o
                JOIN items i ON i.id = o.item_id
                JOIN import_identities k ON k.instance_id = i.instance_id AND k.origin = o.origin
                WHERE o.system = 'koha.itemnumber' AND o.origin = 'koha-dump'
                  AND k.system = 'koha.biblionumber' AND k.entity = 'instance'
            """)
            assert Counter((item.encode("ascii"), parent.encode("ascii")) for item, parent in pairs) == Counter(keys["items"])
            for table, source in (("instances", "biblio"), ("items", "items"), ("patrons", "borrowers")):
                assert catalog.execute(f"SELECT count(*) FROM {table}").fetchone()[0] == len(keys[source])
        print("Koha native cutover verified", len(keys["biblio"]), "originals,",
              len(keys["items"]), "item-parent pairs,", authorities, "standalone authority in the source")


def verify_openbiblio():
    # Read only the numeric tuple prefix. Column order differs across fragments.
    prefix = re.compile(rb"(?:VALUES\s*|^\s*)\(\s*(\d+),\s*(\d+|')", re.I)
    keys = {}
    for table in ("biblio", "biblio_copy", "biblio_field", "biblio_subfield"):
        with (CORPUS / "04-openbiblio" / (table + ".sql")).open("rb") as src:
            keys[table] = [m.groups() for line in src if (m := prefix.search(line))]
    assert [len(rows) for rows in keys.values()] == [22, 93, 604, 1299]
    bib_ids = {row[0] for row in keys["biblio"]}
    assert all(row[0] in bib_ids for table in keys.values() for row in table)
    assert set(keys["biblio_subfield"]) <= set(keys["biblio_field"])


def verify_biblivre_archive(pg_restore):
    # Ask the optional local client for COPY text on stdout, with no target DB.
    archive = CORPUS / "biblivre-lab/biblivre_teste.dump"
    expected = {"biblio_records": 10, "biblio_holdings": 20, "users": 10,
                "authorities_records": 0, "lendings": 0}
    records = set()
    for table, count in expected.items():
        args = [pg_restore, "--data-only", "--file=-", "--schema=single", "--table", table, archive]
        with subprocess.Popen(args, stdout=subprocess.PIPE, text=True, encoding="utf-8") as proc:
            seen = 0
            in_block = False
            found = False
            for line in proc.stdout:
                if line.startswith("COPY single." + table + " "):
                    found = in_block = True
                elif line.rstrip() == r"\.":
                    in_block = False
                elif in_block:
                    seen += 1
                    if table == "biblio_records":
                        records.add(line.split("\t", 1)[0])
                    elif table == "biblio_holdings":
                        assert line.split("\t", 2)[1] in records
            assert proc.wait() == 0 and found and not in_block and seen == count, table
    assert len(records) == 10


def verify_fixture():
    # Independently specified keys and relationships, including two pending edges.
    tables = {}
    with (FIXTURES / "mixed.sql").open() as src:
        for name, row in copy_rows(src):
            tables.setdefault(name, []).append(row)
    assert [(r["id"], r["description"], r["accession"]) for r in tables["units"]] == [
        ("01", "01", "000010"), ("02", "01", "000011"), ("03", "02", "000012")]
    assert [(r["id"], r["card"]) for r in tables["registrations"]] == [("01", "000007"), ("02", "000008")]
    assert [(r["description"], r["heading"], r["role"]) for r in tables["contributions"]] == [
        ("01", "A1", "aut"), ("02", "A9", "ill")]
    assert [(r["registration"], r["unit"], r["returned"]) for r in tables["movements"]] == [
        ("01", "02", r"\N"), ("02", "01", "2001-01-04"), ("99", "03", r"\N")]
    authorities = ElementTree.parse(FIXTURES / "authorities.xml").getroot()
    ids = [r.findtext("{*}controlfield[@tag='001']") for r in authorities]
    assert ids == [r["id"] for r in tables["headings"]] == ["A1", "A2"]
    links = [r.findtext("{*}datafield[@tag='500']/{*}subfield[@code='0']") for r in authorities]
    assert links == ["(example)A2", "(example)A1"]
    return tables


def folio_parts(name):
    path = CORPUS / "02-folio/datasets/cornell" / (name + ".tsv")
    with path.open() as src:
        return [json.loads(line.split("\t")[1]) for line in src]


def experiment(tables):
    # All cases concern candidates for review. Neither method writes entities.
    items = folio_parts("items")
    holdings = folio_parts("recordholdings")
    instances = folio_parts("instances")
    def values(rows, key):
        return [r[key] for r in rows]

    local_numbers = ["01", "02"]
    cases = [
        # name, child values, parent values, same source, independent role evidence, valid complete relationship
        ("FOLIO item → holding", values(items, "holdingsRecordId"), values(holdings, "id"), True, True, True),
        ("FOLIO holding → instance", values(holdings, "instanceId"), values(instances, "id"), True, True, True),
        ("COPY unit → description", values(tables["units"], "description"), values(tables["descriptions"], "id"), True, True, True),
        ("same numbers in staff", values(tables["units"], "description"), values(tables["operators"], "id"), True, False, False),
        ("independent source", local_numbers, local_numbers, False, True, False),
        ("duplicate parent", local_numbers, ["01", "02", "02"], True, True, False),
        ("missing registration", values(tables["movements"], "registration"), values(tables["registrations"], "id"), True, True, False),
        ("relationship with profile disabled", values(holdings, "instanceId"), values(instances, "id"), True, False, True),
    ]
    scores = [Counter(), Counter()]
    for name, children, parents, same_source, evidenced, valid in cases:
        included = bool(children) and set(children) <= set(parents)
        guarded = included and same_source and evidenced and len(parents) == len(set(parents))
        for score, suggestion in zip(scores, (included, guarded), strict=True):
            score[("TP" if valid else "FP") if suggestion else ("FN" if valid else "TN")] += 1
        print(name, int(included), int(guarded), int(valid), sep="\t")
    assert scores == [Counter(TP=4, FP=3, TN=1), Counter(TP=3, FN=1, TN=4)]
    print("inclusion", dict(scores[0]), "guarded", dict(scores[1]))


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--pg-restore", help="also verify the PGDMP using a local PostgreSQL 17 client")
    parser.add_argument("--native-koha", metavar="BINARY",
                        help="rehearse the sanitized MariaDB dump in a disposable data directory")
    args = parser.parse_args()
    if not __debug__:
        parser.error("run without -O to enable evidence checks")
    verify_manifest()
    verify_openbiblio()
    if args.pg_restore:
        verify_biblivre_archive(args.pg_restore)
    verify_source_oracles(args.native_koha)
    experiment(verify_fixture())
