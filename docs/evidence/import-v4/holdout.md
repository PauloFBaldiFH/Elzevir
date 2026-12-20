# Holdout evaluation (step 4p)

Roadmap step 4p closes phase 4 with a blind test: freeze the engine and its
thresholds, then import a data family that no agent has seen, with every
profile disabled, and measure key and relation precision and recall against
an answer key that stays sealed until the predictions are published
([part D](audit/part-d-roadmap.md), "Holdout request"). This page freezes the
engine and the tooling, states the protocol, and records a baseline on the
development samples so the holdout result has something to compare with.

## Frozen engine

| Item | Value |
| --- | --- |
| Engine | `main` at `4f3ac3ac7` (merge of PR #1225) |
| Key discovery | `keys::pass` version 3, weights `keys-1`, floor 600 centibits |
| Identifier detectors | definition `identifiers-8`, prior -425, threshold 1000 |
| Thesaurus | version 2 |
| Profiles | none; every system profile disabled |
| Command | `elzevir import stage-set`, then `elzevir import inspect --reader keys-csv` per member |

A change to any of these after the holdout data arrives voids the run. A
later engine may be measured on the same data, but it is reported as a
second, non-blind run.

## Tooling

The `sql-values` reader only counts rows, so key discovery runs on CSV
conversions of a dump. The scripts in [holdout/](holdout/) are part of the
frozen setup:

- [`mysql_to_csv.py`](holdout/mysql_to_csv.py) turns the INSERT statements
  of a mysqldump file into one CSV per table. From CREATE TABLE it reads
  column names only, for an INSERT without a column list; types, keys and
  indexes are ignored, so no declared key reaches the engine. NULL and
  expressions such as `NOW()` become blank cells. Before W1-10 the script
  skipped every INSERT without a column list, the form mysqldump writes by
  default, and wrote nothing for the Q7 dump with exit status 0 (finding
  F1-02). The fix came before any holdout data arrived and leaves the
  baseline conversions below byte for byte unchanged. It still skips an
  INSERT without columns whose table has no CREATE TABLE in the inputs,
  and says so, and it stops with an error when there is no INSERT at all.
- [`sqlite_to_csv.py`](holdout/sqlite_to_csv.py) does the same for a
  gzipped SQLite dump and writes its declared foreign keys as an oracle.
- [`keys.py`](holdout/keys.py) `predict` stages a folder of CSVs in a
  fresh data directory and writes every reported pair to a predictions
  file. It never reads an oracle. `keys.py score` compares a predictions
  file with an oracle. Only `candidate` pairs count as proposed relations,
  because only those become foreign keys in a proposed recipe
  ([import-recipe.md](../../specs/catalog/import-recipe.md), "Proposing and
  editing").

## Protocol

1. The data family is a synthetic library system made outside this
   repository by a model with no access to Elzevir: a mysqldump file with
   no declared primary keys, foreign keys, unique constraints or indexes,
   8 to 15 tables, 3,000 to 8,000 rows, fictitious patrons only, and dirty
   data (a two-column key, a text key, 1 to 3% orphan references, blanks,
   two date formats, identifiers with and without hyphens, a numeric decoy
   column). Its answer key stays with Paulo.
2. The dump is converted with `mysql_to_csv.py` and run with
   `keys.py predict` on the frozen engine.
3. The predictions file and the conversion counts are committed under
   `holdout/` before the answer key is requested.
4. The answer key is then committed beside them, `keys.py score` is run,
   and the result is added to this page: key and relation precision and
   recall, and the labor saved, counted as the relations a person would
   no longer declare by hand.

## Baseline on the development samples

This run is **not blind**: every agent has seen these samples. Each oracle
was written before the run. OpenBiblio and SLiMS were labelled by hand
([openbiblio-oracle.tsv](holdout/openbiblio-oracle.tsv),
[slims-oracle.tsv](holdout/slims-oracle.tsv)); the synthetic SQLite oracle is
the dump's own declared foreign keys, which `sqlite_to_csv.py` writes.

| Sample | Tables | True relations | Proposed | Right | Wrong | True ones left ambiguous |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| `09-sintetica/sqlite-1k.sql.gz` | 30 | 40 | 0 | 0 | 0 | 40 |
| `04-openbiblio/*.sql` | 4 | 4 | 1 | 1 | 0 | 3 |
| `03-slims/install/sampledata.sql` | 7 | 6 | 0 | 0 | 0 | 6 |
| Total | 41 | 50 | 1 | 1 | 0 | 49 |

Precision is 1 of 1 and recall is 1 of 50. The one proposal is
`biblio_subfield.fieldid` → `biblio_field.fieldid`. No false relation was
proposed: of the distinct pairs that are not in an oracle, 1,324 stayed
`ambiguous`, 3,756 were `incompatible` and 21,800 `unmapped`.

The engine abstains on the true relations for two reasons:

- 47 of the 49 have a competing parent. These schemas number every table
  from 1 with an integer surrogate key, so a child column such as
  `loans.copy_id` matches every `id` column of the same size with the same
  weight, and the engine cannot tell `copies.id` from `memberships.id`.
- The other two (`biblio_author.author_id` and `fines.loan_id`) use every
  parent value once, and a one-to-one reference stays `ambiguous` by
  design.

The holdout is expected to show the same pattern wherever it uses integer
surrogate keys, and its orphan references will make those pairs
`incompatible`, since any orphan does. Telling competing parents apart by
column names would contradict the key discovery rule that no label
establishes a match ([structural-inventory.md](../../specs/catalog/structural-inventory.md)),
so it needs an approved ADR and is out of scope for this freeze.

To repeat the baseline from the repository root, after
`cargo build -p elzevir --bin elzevir`:

```sh
H=docs/evidence/import-v4/holdout W=$(mktemp -d) E=$PWD/target/debug/elzevir
python3 -I $H/mysql_to_csv.py $W/ob samples-import-tool/04-openbiblio/*.sql
python3 -I $H/mysql_to_csv.py $W/sl samples-import-tool/03-slims/install/sampledata.sql
python3 -I $H/sqlite_to_csv.py $W/syn $W/syn-oracle.tsv samples-import-tool/09-sintetica/sqlite-1k.sql.gz
for s in ob sl syn; do python3 -I $H/keys.py predict $E $W/$s $W/$s.tsv; done
python3 -I $H/keys.py score $W/ob.tsv $H/openbiblio-oracle.tsv
python3 -I $H/keys.py score $W/sl.tsv $H/slims-oracle.tsv
python3 -I $H/keys.py score $W/syn.tsv $W/syn-oracle.tsv
```

The conversions give the row counts stated in the corpus table: OpenBiblio
22, 93, 604 and 1,299 rows; SLiMS 15 bibliographic rows, 10 items, 24
authorships, 29 topic links, 24 authors, 17 topics and 11 publishers, with
the two pending expressions in `biblio` blanked.
