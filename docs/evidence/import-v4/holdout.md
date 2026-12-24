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
| Engine | `main` at the merge of the ADR 0022 implementation (it replaces `4f3ac3ac7`, the merge of PR #1225, as ADR 0022 requires) |
| Key discovery | `keys::pass` version 3, weights `keys-1`, floor 600 centibits, orphan bands `orphans-1` (5% review, 20% refused, 50 matched rows) |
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
  file with an oracle. `candidate` pairs count as proposed relations,
  because only those become foreign keys in a proposed recipe
  ([import-recipe.md](../../specs/catalog/import-recipe.md), "Proposing and
  editing"). `candidate_with_orphans` pairs (ADR 0022) are proposed for
  review and never preselected; the score counts them apart and together
  with `candidate`, lists every wrong proposal, and, when the oracle has a
  third column with each relation's true orphan share in percent, reports
  the true relations per orphan band.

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

## Blind run 1: predictions

Predictions committed before the answer key was requested, as step 3 of
the protocol requires. The score comes in a later change, once the key is
committed beside them.

| Item | Value |
| --- | --- |
| Input | one `dump.sql`, 398,359 bytes, SHA-256 `8ce9c632a7b9b903515ab7a508f8544f234d7dfb4ffa99a91b8d174387c32f3e`; not committed |
| Made by | a chat outside this repository, from Paulo's prompt; whether that chat could read Elzevir is to be confirmed with Paulo |
| Shape | 14 tables, 7,186 rows, no declared primary key, foreign key, unique constraint or index; no table name shared with Tramavelho Q7 |
| Engine | a build of `31d0b7ab0`; the key discovery path (`import/evidence`, `import/inspection`, the thesaurus, the CLI command and these scripts) is byte for byte the frozen merge `335f0408a`, and the baseline below reproduces the "After ADR 0022" counts exactly |
| Profiles | none |
| Conversion | [blind-1/conversion.txt](holdout/blind-1/conversion.txt): 14 tables, no expression blanked |
| Predictions | [blind-1/predictions.tsv](holdout/blind-1/predictions.tsv): 6,410 reported pairs |

Nothing was tuned or read by hand between the conversion and the
prediction. The engine reports 1 `candidate`, 8 `candidate_with_orphans`,
45 `ambiguous`, 602 `incompatible` and 5,754 `unmapped` pairs. The nine
proposals are:

| Child | Parent | Assessment | Orphan rows | Orphan values |
| --- | --- | --- | ---: | ---: |
| `usr_ldr.cat_ref` | `cat_usr.cat_sg` | `candidate` | 0 | 0 |
| `cpy_fis.obr_ref` | `obr_reg.obr_cd` | `candidate_with_orphans` | 19 | 13 |
| `lnk_obr_aut.aut_ref` | `pes_aut.aut_cd` | `candidate_with_orphans` | 22 | 16 |
| `lnk_obr_aut.obr_ref` | `obr_reg.obr_cd` | `candidate_with_orphans` | 22 | 19 |
| `lnk_obr_tema.obr_ref` | `obr_reg.obr_cd` | `candidate_with_orphans` | 25 | 18 |
| `mov_emp.fil_ref` | `cpy_fis.fil_ref` | `candidate_with_orphans` | 39 | 26 |
| `mov_emp.ldr_ref` | `usr_ldr.ldr_nr` | `candidate_with_orphans` | 36 | 21 |
| `rsv_fila.ldr_ref` | `usr_ldr.ldr_nr` | `candidate_with_orphans` | 5 | 4 |
| `rsv_fila.obr_ref` | `obr_reg.obr_cd` | `candidate_with_orphans` | 5 | 5 |

To repeat, with the dump in a folder of its own and a build of the engine:

```sh
H=docs/evidence/import-v4/holdout W=$(mktemp -d) E=$PWD/target/debug/elzevir
sha256sum /path/to/dump.sql
python3 -I $H/mysql_to_csv.py $W/csv /path/to/dump.sql
python3 -I $H/keys.py predict $E $W/csv $W/predictions.tsv
cmp $W/predictions.tsv $H/blind-1/predictions.tsv
```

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

### After ADR 0022 (definition `orphans-1`, not blind)

Measured again on the same samples with the graded orphan bands, as ADR
0022 requires. Not blind, like the run above. Proposals are unchanged: the
same one right proposal, no wrong one, and no `candidate_with_orphans`.
Of the distinct pairs outside the oracles, 159 moved from `incompatible`
to `ambiguous` (now 1,483 `ambiguous`, 3,597 `incompatible`, 21,800
`unmapped`), because a share of orphans below 20% of the rows no longer
vetoes alone.

### Tramavelho Q7 after ADR 0022 (not blind)

The Q7 family (`tools/schema-discovery/tramavelho-q7`) has 8 true
relations, each with exactly 2% orphan rows. Its answer key has been
public since `b2d47f5`, so this is a development measure, not evidence for
step 4p. The oracle below is built from `gabarito.json` with each
relation's orphan share.

| Run | Pairs | `candidate` | `candidate_with_orphans` | True ones `ambiguous` | True ones `incompatible` | Wrong proposals |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Before (Pass 1 delta) | 1,068 | 0 | — | 0 | 8 | 0 |
| `orphans-1` | 1,068 | 0 | 4 | 4 | 0 | 0 |

- The four proposed for review are `giro_log.unitx`, `pec_run.raiz`,
  `trc_mesh.vlm` and `two_risco.obrax`: 2% of rows and 2% to 4% of
  distinct values without a parent, each shown with its counts and first
  orphan row.
- The four left `ambiguous` meet the row share but not the distinct
  share, because every orphan is a different value: `giro_log.who_x`
  (48 of 543 values, 8.8%), `two_risco.hand` (18 of 262, 6.9%),
  `prm_leaf.selo` (12 of 52, 23%) and `trc_mesh.seed` (24 of 84, 29%).
  The ADR requires both shares on purpose, and the thresholds stay as
  fixed; they remain in the report with their orphan evidence.
- None of the 8 is `incompatible` any more, and no other pair was
  proposed (18 `incompatible`, 1,042 `unmapped`).

```sh
W=$(mktemp -d) E=$PWD/target/debug/elzevir H=docs/evidence/import-v4/holdout
python3 -I $H/mysql_to_csv.py $W/csv tools/schema-discovery/tramavelho-q7/input/dump.sql
python3 -I - > $W/oracle.tsv <<'PY'
import json
g = json.load(open("tools/schema-discovery/tramavelho-q7/evaluation/gabarito.json"))
for r in g["relacoes"]:
    o, d = r["origem"], r["destino"]
    share = 100 * r["orfas"] / g["tabelas"][o["tabela"]]["linhas"]
    print(f"{o['tabela']}.{o['coluna']}\t{d['tabela']}.{d['coluna']}\t{share:.2f}")
PY
python3 -I $H/keys.py predict $E $W/csv $W/q7.tsv
python3 -I $H/keys.py score $W/q7.tsv $W/oracle.tsv
```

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
