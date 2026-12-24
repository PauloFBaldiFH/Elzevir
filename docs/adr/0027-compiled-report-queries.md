# ADR 0027: Block reports compile to queries on the operational database

- **Status:** accepted (Paulo, 2026-12-21). He approved the direction on
  the decision "change the engine of the Report Studio and start with
  phase R0", and, after the two proofs of R0, the four questions the study
  had left open, as recommended: the editor is Blockly, SQL mode stays as
  the advanced tier, reports may show patron fields behind their
  permission and History, and the earlier line of work on the Studio
  stops. They are recorded under "Decisions on the open questions".
- **Revises:** [ADR 0009](0009-report-studio.md), in the parts named under
  "What changes in ADR 0009". Its trust boundary for SQL written by an
  operator stays in force.
- **Roadmap:** [doc 03](../architecture/03-reconstruction-strategy.md),
  "Evolution roadmap (v7.5 audit)", cards `W2-19`, `W4-01`, `W4-02`,
  `W4-03`, and `W4-04`. The phases below order work those cards already
  approve and add the engine work they assume. Their detail enters doc 03
  in its own pull request, after Paulo approves it.
- **Basis:** the study of the Studio delivered to Paulo on 2026-12-21
  (outside the repository), the reference Koha 26.05.06, and the two
  proofs of phase R0: [engine cost](../performance/report-engine-cost.md)
  and [block editor](../evidence/reports-studio/r0-block-editor-proof.md).
- **Specifications it governs:** [reports](../specs/operations/reports.md),
  each phase updating it before code, and the
  [acceptance corpus](../specs/operations/report-acceptance-corpus.md).

## Context

The Report Studio on `main` (at `be7fbe82`) has a sound outer layer and a
core that cannot reach what a library asks of reports.

What is sound, and stays: the library of saved definitions with revisions,
favorites, categories, and sharing; the permissions (`ReportStudio`,
`ReportSql`, `ReportExport`) checked again on every open, run, and
download; scope by granted branch; the declaration of what each projection
exposes, including personal fields, checked against
`data/elzevir/personal-data.json` ([LGPD](../specs/circulation/lgpd.md),
items 31 to 33); the exporters; and the isolation of SQL written by an
operator (ADR 0009).

What does not hold, each point read in the code:

1. **The sources are integers.** The fifteen catalog sources expose
   identifiers, flags, and counts. There is no title, name, call number,
   date, or amount to show, filter, or sort by.
2. **The preview is a sample.** A run copies at most 1,000 source rows to
   an in-memory database and computes there. Counts, filters, and groups
   describe that sample, and the page says so.
3. **One integer parameter**, no ordering by a measure, no limit chosen by
   the author, no join between sources. The whole-collection summary
   refuses more than 100 groups.
4. **The model grows by code.** Each field is an enum variant, each
   relation a predicate variant, and each source a `version` number of the
   definition (1 to 15, 101 to 103). A new field touches the catalog, the
   definition, both editors, the reader, and the Fluent files.
5. **The editor is a form.** Operators and fields are buttons and selects
   in a tree, not blocks that snap together.

Measured against the [acceptance corpus](../specs/operations/report-acceptance-corpus.md),
the Studio builds none of the 28 reports the pilot library runs in Koha.
Paulo's standing directive is breadth close to Koha's, improved where
Elzevir can do better. Continuing source by source does not get there: the
limits above are in the design of the engine, not in the number of sources.

## Decision

### 1. The server compiles a block definition to one parameterized query

A report definition made of blocks is compiled by the server to SQL with
bound values and run on a read connection of the operational database,
inside one read transaction. The result is exact for the whole collection.

- **No operator text reaches the statement.** Every identifier in the
  generated SQL comes from the report model (decision 2); every value the
  author or the person running the report supplies is bound. The compiler
  is a pure function in `elzevir-app` and has a property test and a fuzz
  target for exactly this: for any definition, the statement's text is a
  function of the model's names and the definition's structure only.
- **One snapshot per run.** The page, its total, and the totals row read
  the same snapshot, so they agree. An export reads one snapshot from the
  first row to the last.
- **Limits.** A deadline on every run, enforced by cancellation in the
  store; a ceiling on rows drawn on a page; exports streamed, never built
  in memory; the existing limit of concurrent report jobs. The numbers are
  set in the specification of phase R1 from the measurements of R0.
- **Scope and privacy are compiled in.** The compiler adds the granted
  branches to every entity that has a branch and refuses a personal field
  to an account without its permission. No caller can forget them, because
  no caller writes the query.

### 2. One report model, declared once

A single declaration in `elzevir-app` describes what reports can read:
entities, fields, and relations.

- **Entity:** what one row is. Item, Instance, Work, Hub, Agent, Subject,
  Loan, Hold, Account line, Patron, and, later, the entities of
  acquisitions and serials.
- **Field:** its type (text, integer, date, date and time, money, yes or
  no, coded value, reference), whether it can be missing, whether it is
  personal, the permission it needs, and its name in both languages.
- **To-one relation** (an Item's Instance and Work; a Loan's Item, patron,
  and branch): may be followed freely in columns, filters, and groups,
  because it never multiplies rows.
- **To-many relation** (a Work's subjects and contributions; an Item's
  loans): enters only as existence ("has some", "has none"), as a measure
  (count, sum, first, last, a joined list), or by making the other side
  the entity of the report.

The to-many rule is the general form of the care with cardinality that the
current Studio applies case by case, and it is what keeps a count at the
right level. Names follow BIBFRAME classes and properties; no MARC tag and
no Koha code appears in the model.

Adding a field is adding one declaration. The declarations of personal
data that the projections carry today move into the model unchanged in
meaning, and the test that compares them with `personal-data.json` stays
and is not loosened. A second test compares the model with the database
schema.

### 3. A new definition format

Version 2 of a definition holds: the entity, columns (with computed
columns: a part of a date, the days between two dates, the label of a
coded value), filters by type, named and typed run-time parameters,
groups, measures, a filter on a measure, ordering, a limit, a row by
column cross, totals, and a chart.

`version` means format and nothing else; the entity has its own field.
Saved revisions are never rewritten: a version 1 definition is converted
by a pure function when it is opened, and the names `inventory_v1` and the
others stay accepted. The 41 templates convert the same way.

### 4. The shape of the generated query is part of the contract

The R0 measurement shows that two correct queries for the same report can
differ by eight times at 2 million Items, and that the faster shape is not
the same for every report ([engine cost](../performance/report-engine-cost.md)).
So the compiler's shapes are not left to chance:

- a measure over a to-many relation is computed before any other to-many
  relation is joined, so several authors never inflate a count of loans;
- among the correct shapes for a measure, the one the compiler emits is
  chosen by measurement, and the choice is written in the specification
  of the phase that adds it;
- each shape the compiler can emit has a test that reads its query plan on
  a seeded database and fails on a full scan where an index is expected;
- an index a report shape needs is a migration like any other, numbered by
  whoever holds the migration queue at the time.

## What changes in ADR 0009

| ADR 0009 | From this ADR on |
|---|---|
| Block definitions run on a copy of at most 1,000 rows in an isolated in-memory database | Block definitions compile to a query on a read connection (decision 1). The isolated database remains only for SQL written by an operator |
| The whole-collection summary is reduced in the application from pages of the snapshot reader, up to 100 groups | Grouping and measures are in the compiled query; the 100-group limit goes |
| The definition stores a source as its `version` | The definition stores an entity; `version` is the format (decision 3) |
| Native controls for the editor; "Blockly remains an alternative for a larger catalog, pending comparison of accessibility, size, and cost" | The comparison was made in R0, and the block editor of phase R3 is Blockly 13 (Paulo, 2026-12-21) |
| Trust boundary, authorizer, statement limits, and concurrency for operator SQL | Unchanged |
| The library, revisions, audit, and backup of definitions | Unchanged |

New integer-only sources (`*_v1`) and new per-relation predicate variants
stop here: each one added is code that phase R1 replaces.

## Options considered

- **A. Keep the engine and add sources.** No rework now. Rejected: the
  sample, the single integer parameter, and the missing join are properties
  of the engine; fifteen sources in, no real report is reachable.
- **B. Keep the isolated database and copy every row a report needs into
  it.** Keeps one trust boundary for blocks and SQL. Rejected for blocks:
  today's full scan of three integer columns takes 17 s at 2 million Items
  (R0 measurement), before any text column, and every run would pay it.
- **C. Compile to SQL on a read connection (chosen).** Exact results and
  typed fields at the cost of running report queries beside the desk. The
  R0 measurement puts numbers on that cost.
- **D. A separate reporting database refreshed on a schedule.** Isolates
  the desk fully. Rejected: results would be stale by design, a second
  store has to be migrated, backed up, and restored, and SQLite as the one
  engine is a standing decision.

## Consequences

- **Rework, said plainly.** `catalog.rs`, `studio.rs`, the summary reducer,
  and the snapshot reader of the current Studio are replaced during R1 and
  R2. The library, permissions, exporters, and screens around them stay.
- **A report can now be slow.** A person can compose a report that reads
  all loan history. The deadline turns that into a refusal that says what
  to narrow, and the measurement names the index that loan history needs.
- **Reports and the desk share the database.** SQLite's WAL lets the single
  writer proceed while a report reads; R0 measured the writer's latency
  beside a running report and beside a snapshot held open. Phase R8
  repeats it through the real store with desks working.
- **Portability.** The generated SQL uses joins, subqueries, common table
  expressions, aggregates, and SQLite's date functions, with no extension
  and no engine-specific table. A few text rules of Elzevir (search without
  accents, the order of titles and of the shelf, the year of a publication)
  are lent to the connection as plain functions of one text (`RS1-07`);
  another engine has to be lent them too. Cancellation is behind the store's port,
  so another engine can implement the deadline its own way. Nothing here
  starts a move away from SQLite.
- **Every later phase follows the Definition of Done.** New screens enter
  the staff screen registry with a hub; text goes through the glossary;
  each slice declares its exit class. Reports are not a parity area, so
  the class is N2; reconciling catalog counts with Koha on the oracle copy
  (R2 and R7) is added evidence and needs the oracle on.

## Phases

| Phase | Delivers | Accepted when |
|---|---|---|
| R0 Contract | This ADR, the acceptance corpus, the two proofs | Done with this pull request |
| R1 Core | Model, definition v2, compiler, executor; catalog entities with text and dates; columns, typed filters, parameters, ordering, limit, page with total, full export | The current population tests give the same numbers on the new engine; the 41 templates convert; corpus entries C-01, C-02, C-07, C-13, C-14, C-17, C-21, C-23 |
| R2 Group and measure | Groups, measures, filter on a measure, top N, percentages, date parts, to-many relations, row by column, totals | C-16 and C-24; the fixed report by class and content rebuilt from blocks with the same totals |
| R3 Block editor | The editor, generated from the model, in both languages, by keyboard | A browser test builds three corpus reports with the keyboard alone, in Chromium and Firefox. N2, awaiting N4 |
| R4 Domains with the patron | Loans, patrons, holds, account lines, with personal fields, branches, and History; then acquisitions and serials (`W2-19`, `W4-01`) | The sixteen corpus entries of circulation; without the permission the overdue report shows no patron |
| R5 Results that work | Charts, from a total to its list, sending a result to the batch tools, the manager's page (`W4-01`, `W4-04`) | Chart, table, and file of one run show the same numbers |
| R6 Institution and delivery | Reports of the institution in groups, running apart from creating, scheduling and sending, stored results (`W4-02`) | A schedule for an account without permission does not deliver and says why |
| R7 SQL and the Koha switch | SQL mode over the relations the model publishes; the switch lists the library's Koha reports with a destination each (`W4-03`) | The 28 corpus entries appear in the switch list with a destination |
| R8 Qualification | Adversarial tests, concurrency with the desk through the real store, large exports, upgrade and restore, a session with people | Each acceptance test has a test that can be named |

R1 depends on R0. R2 and R3 depend on R1 and can run side by side. The
first slice of R4 is card `W2-19`, which is therefore built on the new
engine; it depends on R1 only, and the rest of R4 on R2. R5 and R6 depend
on R4; R6 also on `W4-06`. R7 depends on R4 and on `W3-01`. The cards of
R1 to R4 and of R5 to R8 are in
[doc 03](../architecture/03-reconstruction-strategy.md), in the two
"Report Studio" sections.

## Decisions on the open questions

The study put four more questions to Paulo. He answered them on
2026-12-21, after the proofs of R0, each as recommended.

1. **The editor is Blockly 13.** The R0 proof passed under the staff
   policy unchanged and by keyboard. It also found that the keyboard and
   screen reader messages need Elzevir's own Portuguese, and it ran no
   screen reader; both are work of phase R3, which closes at N2 awaiting
   N4. The configuration that satisfies the policy is in the
   [proof](../evidence/reports-studio/r0-block-editor-proof.md).
2. **SQL mode stays, as the advanced tier.** It reads the relations the
   model publishes, inside the isolated database of ADR 0009, and comes
   after the blocks (phase R7). The `ReportSql` permission keeps guarding
   it. [ADR 0035](0035-sql-mode-over-the-report-model.md) says how.
3. **Reports may show patron fields** (name, card number, phone, e-mail),
   only to an account with the patron permission and a granted branch,
   and opening such a report is written to History
   ([LGPD](../specs/circulation/lgpd.md), items 31 to 33). Phase R4 does
   not close without the tests of that permission and of History.
4. **The earlier line of work on the Studio stops**: no new `*_v1` source
   or template is added on the sampled engine. Who carries out each phase
   is arranged as the phases open.

One smaller question was left open, in the corpus: whether OPAC sign-ins
become a report source (entry C-15). Paulo answered it on 2026-12-23, with
the cards of phases R5 to R8: as a count only, never as a list of who
signed in. The same approval set three more rules for personal data in
those phases (a kept result, a result that leaves the system, and SQL
mode), written in [doc 03](../architecture/03-reconstruction-strategy.md),
"Report Studio: phases R5 to R8". The third changes what ADR 0009 copies
to the isolated database, and gets its own ADR before the card that
builds it.

## Reversal

Definitions are data and the compiler is pure, so the place a compiled
query runs can change without touching a saved report. If reading the
operational database proves harmful to the desk, the same queries can run
on a snapshot copy made with the backup interface, at the price of
staleness. Returning to the sampled engine is not a reversal worth
keeping: it cannot express the corpus.
