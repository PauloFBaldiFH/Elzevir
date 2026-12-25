# ADR 0047: The tables of a database dump as members of a source set

- **Status:** proposed. No code before Paulo's approval.
- **Track:** step 6a of the
  [universal import v4 track](../architecture/03-reconstruction-strategy.md#universal-import-v4-track).
  Paulo approved the split of step 6 into 6a to 6e on 2026-12-25; that
  approval covers the split and its order, not this record.
- **Builds on:** [ADR 0015](0015-executable-import-recipe.md) (the recipe),
  [ADR 0017](0017-import-preserved-data-and-lineage.md) (lineage and
  retention) and
  [ADR 0036](0036-import-step-5-review-and-binary-sources.md) (the
  PostgreSQL archive of 5c).

## Context

A recipe reads members of a source set, and a member is one CSV, semicolon
or TSV file. Library systems keep their data in a database, and what a
library can hand over is often its dump: one file with many tables.

Elzevir already reads the rows of such files, but only for plans that name
the tables of a known layout. Everything that works on a layout nobody has
seen (column evidence, key discovery, the proposed recipe, the choices of
5a, the cleaning of 5b, the rehearsal and the writer) stops at a dump:

- Every measurement of step 4p on a dump first ran a script outside the
  product, [`mysql_to_csv.py`](../evidence/import-v4/holdout/mysql_to_csv.py)
  or `sqlite_to_csv.py`. A librarian has no such script.
- That conversion drops the keys the dump declares, so key discovery then
  infers from values what the source had stated. The Biblivre sample
  declares 60 primary keys and 21 foreign keys.

What the readers do today, run on 2026-12-25 on `main` at `db1b1db3e`:

| File | Reader | Result |
| --- | --- | --- |
| `biblivre_teste.dump`, custom archive of `pg_dump` 17 | COPY inventory | 61 tables, 11,868 rows |
| The same archive as text (`pg_restore -f`, 17.10) | COPY inventory | Refused at line 5, the `\restrict` line |
| The synthetic archive as text, without `\restrict` and the two settings the reader does not know | COPY inventory | Refused at line 24, `CREATE SCHEMA` |
| Tramavelho Q7, `mysqldump` | SQL VALUES inventory | 9 tables, 7,150 rows |
| OpenBiblio, 4 files | SQL VALUES inventory | 1 table each, 2,018 rows in all |
| SLiMS, `senayan.sql` and `sampledata.sql` | SQL VALUES inventory | 61 and 8 tables; 266 and 2 expressions such as `NOW()` left pending |
| PMB, `minimum.sql` | SQL VALUES inventory | Refused at byte 662, a session line outside the closed list |

So the archive and the usual `mysqldump` file are read, and the text form
of a current `pg_dump` is not.

## Decision

A dump is a container of tables, as a ZIP is a container of files. The
operator picks tables, and each becomes one member of a new source set.

1. **Extraction.** From a staged set, the operator names a member that is a
   dump, 1 to 64 of its tables, and their order. Elzevir writes each table
   as one UTF-8 CSV member with its column names as header, and stages them
   as a new set, all or nothing, as `archive-set` does for a ZIP. The dump
   is never executed and stays as it was. From there on a table is an
   ordinary member: inspection, key discovery, recipes, cleaning, rehearsal
   and writing do not change, and neither does the recipe format.
2. **What the new set records.** The dump's SHA-256 as the container, the
   table's name as the member's path, the reader and its version, and the
   columns left out. The same dump and choices give the same bytes, so the
   recipe's digests hold when the extraction is repeated.
3. **Values.** COPY escapes and SQL string literals are decoded; every
   other value keeps the text the dump has. NULL and an empty text both
   become a blank cell, which a recipe already reads as missing; the
   extraction counts the two apart, so the difference is reported even
   though the cell does not carry it. An expression that would have to be
   evaluated (`NOW()`) and a binary value that is not UTF-8 are refused,
   with the table, column and row, unless that column is left out.
4. **Columns left out.** The operator can leave columns out of the
   extraction, by name. This keeps password hashes and image data out of
   the new set, and lets a table through whose other columns fit the table
   limits (1,000,000 rows, 1,024 columns, 64 KiB per cell).
5. **Personal data.** Listing and extracting need the permissions of a
   source set (cataloging, patrons and circulation). The list shows table
   and column names and row counts, never a value. Only the chosen tables
   are copied; the dump keeps its own removal date, and the page offers to
   remove it once the set exists. The rules on patron members and on
   `preserve` columns apply to the new members as to any other.
6. **Declared keys.** Primary and foreign keys the dump declares are read
   with the tables, and kept in the set when all the tables and columns
   they name were extracted. The recipe proposal writes them into the
   draft as it writes a `candidate` pair, and lists them as declared by the
   source. The rehearsal checks them like any reference, since MyISAM
   tables and data loaded with checks off can break them. When a declared
   key and an inferred `candidate` disagree on the same columns, both are
   listed and neither is written. Key discovery itself does not change:
   its weights, bands and definition stay.
7. **Text dumps of a current `pg_dump`.** The COPY reader takes the text
   form by reading `COPY ... FROM stdin` blocks and table declarations and
   stepping over the other statements whole, dollar-quoted bodies and
   `\restrict` lines included, never running them. It still refuses what
   would change how a row is read (an encoding other than UTF-8,
   `standard_conforming_strings` off) and, by name, data it would otherwise
   skip in silence: `INSERT` statements and any other `\` command.

## Deliveries

Each is one pull request with its specification section and tests, and
exits at N2:

1. **6a.1** Extraction from the PostgreSQL archive and from `mysqldump`, in
   the CLI. Exit: Tramavelho Q7 goes from the dump to the same members,
   byte for byte in every cell, as the script gives, and the same key
   discovery result, with no script.
2. **6a.2** The same in Staff: the list of tables, the choice of tables and
   columns, and the new set.
3. **6a.3** Text dumps of a current `pg_dump`. Exit: the Biblivre and
   synthetic archives written as text give the tables and the row digests
   recorded from `pg_restore` in 5c.
4. **6a.4** Declared keys in the proposal. Exit: the declared keys of the
   Biblivre sample, against the list `pg_restore` gives.

## Alternatives

- **A recipe member that points inside the dump** (digest of the file plus
  a table name and a new reader). It avoids the copy, but changes the
  recipe format and every place that opens a member, reads the whole dump
  again for each table, and ties a recipe about three tables to a file
  that also holds the patrons.
- **Restoring the dump into a database** and exporting it. It needs a
  database server on the library's machine and runs the dump's code.
- **Leaving the conversion outside**, with the scripts. It works for us and
  for nobody else.

## Out of scope

- A column that holds whole MARC records, as Biblivre's does. It keeps the
  readers it has; a recipe maps columns, not records inside a cell.
- `pg_dump --inserts`, SQLite and SQL Server files, and large objects.
- Reading types, views, triggers or functions of the source system.
- Any rule for one system by name.

## Consequences

- A library can go from its own dump to a reviewed recipe without another
  program.
- The chosen tables exist twice for a while, in the dump and in the set.
  Both count toward the operator's quota and follow the removal date of
  ADR 0017.
- The text reader stops refusing a file for statements it does not need.
  What it accepts is still checked row by row, and data it does not read is
  refused rather than skipped.
- A dump's declared keys reduce the review most on systems whose tables
  declare them; Q7 and OpenBiblio declare none and gain nothing there.

## Question for Paulo

Approve decisions 1 to 7 and the four deliveries in this order?
