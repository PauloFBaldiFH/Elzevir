# ADR 0014: Key discovery in one pass with bounded spill

- **Status:** accepted by Paulo on 2026-12-16 for roadmap step 4j (proposed
  the same day in PR #1032).
- **Specification:** [structural inventory](../specs/catalog/structural-inventory.md),
  section "Key discovery in one pass (version 3)".
- **Basis:** [audit part B](../evidence/import-v4/audit/part-b-findings.md)
  (B-05 and B-07), part C, sections 1 and 3 (PR #1020), the roadmap in
  part D (PR #1021), and the baseline in
  `docs/evidence/import-v4/key-scale.md` (PR #1031).

## Context

Phases 4c to 4e find relationships between the tables of one source set
(`crates/elzevir-app/src/import/evidence/keys/`). The baseline of PR #1031
reproduces B-07 in a release build: three columns at 100,000 rows pass, but
five columns at 100,000 rows, any table at 1,000,000 rows and 64 tables of
10,000 rows are refused with "key comparison budget exceeded". The cause is
the design, not the constants:

1. **Pairwise indexes in memory.** Each child column is compared with each
   parent column through in-memory indexes. Version 2 also keeps every
   decoded row of every member in memory. The work grows with columns times
   columns, and memory with the whole set.
2. **Fixed caps that refuse.** 400,000 distinct entries per member, four
   million lookups, two million cells: one large member refuses the whole
   report, and the error does not say which budget stopped it.
3. **Implicit null semantics.** Blank cells never match, but no version
   says so, although the choice changes which relationships hold.

The application layer does no file I/O today (`elzevir-app` has no
`std::fs`); the binary owns the staging directory of each batch.

## Decision

1. **One grouping pass.** Read each member once. Every nonblank cell
   emits its value with its member, column and row. Route each emission by
   a stable hash of the value bytes (SHA-256, already a dependency) into a
   fixed number of buckets. Group one bucket at a time: for each value,
   the columns that hold it, how many rows hold it and the first row. From
   the groups, accumulate every child and parent column pair that shares a
   value: rows with one parent, with several, and the first rows; orphans
   follow from the child's totals. Column profiles (rows, blanks, distinct
   values) come from the same pass. This is the SINDY and BINDER idea from
   part C: every unary inclusion candidate at once, memory bounded by a
   bucket instead of a member.
2. **Same answers where version 1 and 2 answered.** For every input that
   the current engines accept, the new pass reports the same pairs,
   counts, first rows and assessments. A property test compares both on
   small generated sets before the old indexes are removed.
3. **A scratch port, not file access in the application layer.**
   `elzevir-app` defines a small port to create, append to, read back and
   remove bucket files. Tests and small inputs use a memory implementation.
   The binary implements it in a subdirectory of the batch's staging
   directory, removed when the inspection ends, also on error or
   cancellation, and removed at start-up if a crash left it behind. Scratch
   files hold copies of source values, so they get the same permissions as
   the staged originals and never leave the staging directory.
4. **Named budgets that end in an incomplete result.** The budgets are
   named constants: memory for one bucket (a bucket over it is split again
   by the next hash bits, a bounded number of times), spill bytes for one
   inspection, and comparison pairs. The spill counts against the staging
   quota while it exists (B-05): an inspection may use the smaller of its
   own budget and what the quota has left. When a budget is reached the
   pass stops adding work and returns the result with `complete: false`
   and what was dropped (which budget, and how many members, columns or
   values were left out). Every reported count stays exact for what it
   covers. Because a dropped column could have competed, no pair in an
   incomplete result is a `candidate`; the best is `ambiguous`. Invalid
   input, a changed member and cancellation still refuse.
5. **Null semantics in the version.** A missing or whitespace-only cell
   never equals anything, another blank included. The inventory says so
   (`nulls: "never_equal"`), and key discovery moves to version 3, so a
   plan reviewed under versions 1 or 2 needs a fresh review.
6. **Later PRs of step 4j, under this ADR.** Composite keys beyond two
   columns, up to four, tested with position list indexes built from the
   bucket groups (part C, section 1). Overlap weighted by value frequency
   in place of the blanket integer rule (`numeric_only`): a shared rare
   value counts more than a shared "1" or "2" (part C, section 3). Like
   ADR 0013, those weights are a versioned definition, and their PR sets
   the values and lists every changed expectation.
7. **Members.** A source set keeps its staging limit of 64 members
   (`MAX_SOURCE_MEMBERS`). The roadmap's "100 tables" is measured at 64.

## Consequences

- Sources of 100,000 and 1,000,000 rows and sets of 64 tables get an
  answer, complete or marked incomplete, in place of a refusal. The
  limits become disk and time, which the batch quota already bounds.
- An inspection can write up to its spill budget into the staging
  directory. With a shared quota (B-05), one large inspection can delay
  another operator's staging until it ends; the scratch directory is
  removed at the end.
- Reports carry `complete`, `dropped` and `nulls`, and the version moves
  to 3. Staff shows when a result is incomplete and why.
- The scale table of PR #1031 is rerun after each PR of the step, and the
  last one links it from the import evidence README.

## Alternatives considered

1. **Raise the caps.** Smallest change, but memory stays proportional to
   the set, and one large member still refuses everything.
2. **An external database for grouping.** SQLite or a column engine can
   group values, but the store is written only by the writer thread, and a
   second database for staging adds a dependency and a lifecycle for
   private data.
3. **Sampling.** Faster, but a relationship needs every child value to
   find its parent, and a sample cannot show that. Sampling stays out.
