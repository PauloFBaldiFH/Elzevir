# The backup of Biblioteca Fácil (step 5d)

Evidence for delivery 5d of
[ADR 0036](../../../adr/0036-import-step-5-review-and-binary-sources.md)
([specification](../../../specs/catalog/universal-import-v4.md#biblioteca-fácil-backup-5d)).
Exit class N2.

The sample is `samples-import-tool/biblioteca fácil backup.bkp`, 15,517 bytes,
which `tools/import-test-fixtures.sh` fetches. It was opened whole on
2026-12-31 to look for personal data: the table of patrons and the two of
loans have no row, the deleted holds have only numbers and dates, and the one
user is the default account of the system. The names in it are of authors and
publishers of printed books.

**Answer key.** The system printed no totals for this backup. Three things
stand in for them:

1. The number of rows that the header of each table states. The database wrote
   it, not Elzevir.
2. The MD5 that each row carries of its own columns.
3. `oracle.py`, a reader in Python that shares no code with Elzevir. It walks
   the file by itself, checks the MD5 of each row and decodes each cell. The
   same agent wrote both readers from the same study of the file, so a wrong
   idea about a type could be in both. The names, dates and words that come
   out make sense, and the day of the backup is the day two works were
   added.

`sample.tsv` has one line per table: its columns, its rows, the SHA-256 of its
cells with the header, the rows it states, and its deleted rows. The test
`the_biblioteca_facil_backup_gives_the_rows_an_independent_reading_gives`
extracts every table with Elzevir and compares the lines.

```sh
python3 -I oracle.py "samples-import-tool/biblioteca fácil backup.bkp"
```
