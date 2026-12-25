# PostgreSQL custom archive, version 1.16 (step 5c)

Oracle for the reader of `pg_dump --format=custom`
([specification](../../../specs/catalog/universal-import-v4.md#postgresql-custom-archive-5c),
[ADR 0036](../../../adr/0036-import-step-5-review-and-binary-sources.md)).
Exit class N2 for archive version 1.16.0; no other version is claimed.

| File | What it is |
| --- | --- |
| `oracle.py` | Records what `pg_restore` reads: per table, its rows and the SHA-256 of its COPY lines |
| `biblivre_teste.tsv` | That reading of `samples-import-tool/biblivre-lab/biblivre_teste.dump` (`pg_dump` 17.7, zlib): 61 tables, 11,868 rows |
| `synthetic.sql` | Fictional database behind the archives in `crates/elzevir-app/tests/data/pgdmp/` |
| `synthetic.tsv` | The reading of `stored.dump`, `zlib.dump` and `piped.dump`, which is one and the same |

The reading was made on 2026-12-24 with `pg_restore` 17.10 from Ubuntu's
archive (`postgresql-client-17`). Version 16 refuses these archives.

```sh
python3 -I oracle.py /usr/lib/postgresql/17/bin/pg_restore biblivre_teste.dump
```

The archives were written by `pg_dump` 17.10 from a PostgreSQL 16 server:

- `stored.dump`: `-Fc -Z none`; `zlib.dump`: `-Fc -Z gzip`; `piped.dump`:
  the same through a pipe, so that it does not say where its blocks start.
- `excluded.dump`: `--exclude-table-data=lab.titles`, with the first five
  titles and copies only, as are the refused ones: `inserts.dump`
  (`--inserts`), `lz4.dump`, `zstd.dump`, `latin1.dump` (`-E LATIN1`),
  `tar-head.dump` (the first KiB of `-Ft`) and `directory-toc.dat` (of
  `-Fd`).
- `version-1.15.dump`: written by `pg_dump` 16.16.
- `consumers.dump`: the rows of `native-relational-copy.sql` and
  `movements-copy.sql`, in text columns.

The tests are `import::postgres::archive::tests` and
`import_postgres_archive` in `elzevir-app`, and
`staff_import::postgres_archive` in `elzevir`.
