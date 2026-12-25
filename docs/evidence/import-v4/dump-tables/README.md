# The tables of a dump as members (step 6a.1)

Evidence for [ADR 0047](../../../adr/0047-tables-of-a-dump-as-recipe-members.md),
delivery 6a.1
([specification](../../../specs/catalog/universal-import-v4.md#tables-of-a-dump-as-members-6a)).
Exit class N2. Every dump here is fictional.

| File | Dump it reads | Independent reader |
| --- | --- | --- |
| `tramavelho-q7.tsv` | `tools/schema-discovery/tramavelho-q7/input/dump.sql`, 9 tables, 7,150 rows | [`mysql_to_csv.py`](../holdout/mysql_to_csv.py) |
| `synthetic.tsv` | `stored.dump`, `zlib.dump`, `piped.dump` and, since 6a.3, `restored.sql` of [step 5c](../pgdmp/README.md), 4 tables, 703 rows | `pg_restore -f` 17.10 |
| `biblivre_teste.tsv` | `samples-import-tool/biblivre-lab/biblivre_teste.dump`, 61 tables, 11,868 rows | `pg_restore -f` 17.10 |

`oracle.py` writes one line per table: its columns, its rows and the SHA-256
of its cells, header included. `import_dump_tables` in `elzevir-app` extracts
every table of the same dumps, reads the CSV back with the recipe's own table
reader, and compares the lines.

```sh
python3 -I ../holdout/mysql_to_csv.py csv/ dump.sql
python3 -I oracle.py csv csv/
pg_restore -f dump.sql biblivre_teste.dump
python3 -I oracle.py copy dump.sql
```

**Declared keys (6a.4).** `biblivre-keys.tsv` holds the 60 primary and 21
foreign keys of the Biblivre archive, read from the text of `pg_restore`
17.10 by `declared_keys.py`, which shares no code with Elzevir. The test
`declared_keys_are_the_ones_pg_restore_writes` compares them with what
Elzevir reads from the archive and from the text.

```sh
python3 -I declared_keys.py dump.sql
```

**Key discovery.** On 2026-12-25 `keys.py predict` ran on the CSVs of the
script and on the 9 members `elzevir import table-set` had written from the
same Q7 dump. Both gave the same 1,068 pairs, byte for byte (4
`candidate_with_orphans`, 4 `ambiguous`, 18 `incompatible`, 1,042
`unmapped`), so the script is no longer needed to read that dump.

`import_dump_tables_cli` in `elzevir` goes from a dump to two records in the
catalog with the command line alone, and checks that a password column of a
table nobody chose is only in the dump.
