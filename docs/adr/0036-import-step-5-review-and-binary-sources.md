# ADR 0036: Import step 5, one delivery per review tool and per binary source

- **Status:** accepted (Paulo, 2026-12-24), with the order 5a, 5b, 5c and
  5d and 5e blocked until their samples exist.
- **Amended:** 2026-12-31. 5d is unblocked. Paulo asked for `X-04` and, for a
  source with no report of its own, accepted a count made by a way
  independent of the importer, stated as such. 5e stays blocked: no ISIS or
  PHL sample exists.
- **Track:** step 5 of the
  [universal import v4 track](../architecture/03-reconstruction-strategy.md#universal-import-v4-track):
  "Advanced review and binaries in separate deliveries. Require a layout
  and oracle before accepting Biblioteca Fácil, PGDMP, or ISIS records."
  Item `X-04` of the evolution roadmap (Brazilian source systems: PHL,
  Biblioteca Fácil and ISIS) enters here, under its own condition: sample
  databases without personal data.
- **Follows:** step 4p, the blind evaluation that closes phase 4
  ([holdout.md](../evidence/import-v4/holdout.md), "Blind run 1").

## Context

Step 4p measured the engine on a source no agent had seen: 9 of 15
relations proposed, all right, and the 6 others reported as `ambiguous`
with the right parent among one to four alternatives. Today the recipe
proposal turns only `candidate` pairs into structure and lists
`candidate_with_orphans` pairs apart; `ambiguous` pairs stay evidence that
the operator never sees as a choice
([import-recipe.md](../specs/catalog/import-recipe.md), "Proposing and
editing"). So a person facing those 6 has to write the foreign keys into
the recipe text by hand, though the report already holds the answer among
a few options.

The binary sources stand at different points
([evidence README](../evidence/import-v4/README.md), corpus table):

| Source | What we have | What is missing |
| --- | --- | --- |
| PostgreSQL custom dump (`PGDMP`), for example Biblivre | `biblivre_teste.dump`, archive format 1.16.0; `pg_restore` gives an independent reading of every table | A reader in Elzevir: today the file is not even recognized |
| Biblioteca Fácil `.bkp` | One 15 KiB backup: 30 DAT and IDX names and 33 zlib streams | The record layout, the version, and totals from the system itself |
| ISIS (MST and XRF), PHL | Nothing in the corpus | A sample export and its totals |

The master prompt's exit for this phase is "decoders with a verifiable
oracle per version, or documented blocks with a path to resolution", and
no claim of support from recognition alone.

## Decision

Step 5 is split into deliveries that each stand alone, in this order. Each
one has its own pull requests, its own specification section and its own
exit class.

1. **5a. Choosing among alternatives (review).** The recipe proposal lists,
   for each child column with `ambiguous` pairs and no `candidate`, the
   alternative parents with the evidence the report already has (matched
   rows, orphan rows and values, weight, cardinality, whether parents
   compete). The operator may declare one of them as a foreign key; the
   recipe records that it was chosen by a person, and the rehearsal checks
   it like any other reference. Nothing is preselected, key discovery does
   not change, and a declared reference with orphans follows ADR 0022's
   confirmation. Same contract in the CLI and Staff. Exit N2, with the
   blind-run source as the test: the 6 misses become 6 choices.
2. **5b. Field diagnostics and declared cleaning (review).** Per column,
   the review shows what blocks a value from its destination (a date in a
   second format, an identifier with and without hyphens, blanks), counted
   and with the first row, and the operator can declare a cleaning step from
   a closed list (trim, a date pattern, removing separators from an
   identifier) in the recipe's source part. The rehearsal applies it and
   shows before and after counts. It runs inside the recipe executor; no
   second executor. Exit N2.
3. **5c. PostgreSQL custom dump (binary).** A reader for the `PGDMP` archive
   in Rust: the header and table of contents, and the `TABLE DATA` entries
   whose data is COPY text, stored or compressed with zlib, feeding the
   existing COPY inventory and source sets. Archive versions are accepted
   one at a time, each only with a fixture and `pg_restore`'s reading of
   it as the oracle (row counts per table, and sampled rows byte for byte);
   other versions, other compression methods and directory or tar formats
   are refused by name. Limits as for the text reader. It uses `flate2`,
   already in the workspace. Exit N2 per version; Biblivre is the first
   family.
4. **5d. Biblioteca Fácil (binary), blocked.** No reader until there is a
   layout for the version and a demonstration copy without personal data
   with totals produced by Biblioteca Fácil itself (records, items,
   patrons, loans). Until then the format is recognized and refused with
   that reason. The path to unblock: Paulo, or a library using it, provides
   both; the alternative is the system's own export to a text format,
   which the tabular readers already take.
5. **5e. ISIS and PHL (binary), blocked.** The same rule: an MST and XRF
   sample of a stated version, without personal data, with its record
   count and an independent listing (for example from the system's own
   export). The MST and XRF structure is publicly documented, but no
   reader is written against documentation alone.

5a and 5b come first because they reduce work on every source, including
the blind-run one. 5c follows because it is the only binary with an oracle
in hand. 5d and 5e start only when their condition holds (`X-04`).

## Amendment of 2026-12-31: 5d

The layout of the Biblioteca Fácil sample is now read whole: container,
DBISAM tables, column types and row digests. The backup carries its own check,
which the decision above did not know: each table states its number of rows,
and each row has the MD5 of its columns. With the independent reader in the
[evidence](../evidence/import-v4/biblioteca-facil/README.md) they take the
place of the totals from the system.

What the condition asked for and is still missing is said where the format is
specified: no totals printed by Biblioteca Fácil, and no row of a patron or a
loan in the sample. The version is accepted by the signature of its tables, as
for `PGDMP`, and anything the sample does not show is refused by name.

## Amendment of 2026-12-31: 5e, ISIS

Two small public bases exist, in the Perl module Biblio::Isis 0.24: one of
WinISIS and one of IsisMarc. Paulo authorized on 2027-01-01 keeping their five
files in the tests and comparing with that module. It reads every field as the
[separate reader](../evidence/import-v4/isis/README.md) does, and Elzevir
gives the same tables. ISIS is read as
[the specification](../specs/catalog/universal-import-v4.md#isis-databases-5e)
says, by the same rule as 5d: another layout is refused by name.

What the condition asked for and is still missing: totals printed by ISIS
itself, and a base of a real library.

PHL stays blocked. A
[report of its migration](https://ridi.ibict.br/bitstream/123456789/1153/1/SCHIESSL_etal_Migra%c3%a7%c3%a3odedadosentresistemasgerenciadoresdebiblioteca_2018.pdf)
says it exports records in the "CISIS standard", which suggests that its files
are ISIS bases. No copy of PHL has been read to confirm it.

## Out of scope

- Any change to key discovery, its weights or ADR 0022's bands. The 4p
  proposals that would change them (a value-only tie-breaker for competing
  parents, the distinct-orphan share, one-to-one pairs) need their own ADR
  each, if Paulo wants them.
- A MarcEdit-like MARC editor. The catalog already has block editing and
  MARC export; a MARC review tool for import is a later item, not step 5.
- Optional AI proposing a recipe, which is step 6.

## Consequences

- The 4p misses get a path that keeps the person in charge: a choice from
  the report, not a guess by the engine.
- No binary format is announced as supported without an oracle for its
  version; the refusals name what is missing.
- 5d and 5e may stay blocked indefinitely. That is the intended outcome
  when no lawful sample exists, and it is recorded, not hidden.

## Questions for Paulo

1. Approve the order 5a, 5b, 5c, with 5d and 5e blocked until samples
   exist?
2. Can you get, for Biblioteca Fácil or ISIS/PHL, a demonstration copy
   without personal data and the totals from the system itself?
