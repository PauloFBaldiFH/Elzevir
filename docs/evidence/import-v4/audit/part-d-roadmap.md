# Universal import audit, part D: revised roadmap (proposal)

Date 2026-12-16. Status: **proposal**. Nothing here is approved until Paulo
records it in the "Universal import v4 track" of
[doc 03](../../../architecture/03-reconstruction-strategy.md). Until then, no
architectural change starts: no new crate, no new detector contract, no new
write path.

Inputs: part A (map and traceability, PR #1018), part B (findings, PR
#1019) and part C (focused research, PR #1020). Base: `main` after PR #1015.

## Where the track stands

- Doc 03 records only increment 1a as approved. Increments 1b to 3 and phases
  4a to 4h are merged (part A, rows 78 to 81 and note 1), but the table does
  not say so.
- Phases 4a to 4h infer column roles, entity roles, keys, composite keys,
  junctions, junction reuse, a staff field review and identifier evidence
  (ISBN, ISSN, DOI). All of it is read-only.
- The master prompt's Phase 4 exit (section 13) is not met: a source with no
  profile cannot be imported after approval, because the chain inferred plan
  → executable recipe → native preview → confirmation does not exist. Sources
  without a profile can be written only through hand-written plans.
- Part B found 12 issues: P1 1, P2 6, P3 5. One P1 (B-01) and two P2 (B-03,
  B-04) are permission or privacy gaps in code that already writes or stages
  data.

## Proposed order

Each step is a vertical increment under the seven implementation rules in
`CLAUDE.md`. "Exit" lists what a reviewer can check; no step claims a
completion percentage.

### Step 0. Fix permission and privacy gaps (no roadmap change)

- **What:** B-01 (CLI catalog confirmation writes `audit_log` with no actor
  and skips `check_actor`), B-03 (CLI treats every operator as allowed to
  review mixed sources), B-04 (a catalog batch can stage a dump with patron
  tables).
- **Entry:** Paulo's yes to each PR. These correct existing behavior against
  existing rules; they add no contract.
- **Exit:** a disabled operator, or one without cataloguing permission, is
  refused in the CLI exactly as in Staff, with tests that mirror the Staff
  permission tests; every confirmed CLI write has an actor in `audit_log`; a
  catalog batch with declared patron tables is refused unless the operator
  can inventory sources.
- **Likely PRs:** three small PRs, one per finding.
- **Risk:** scripts that run the CLI as an unnamed operator start failing.
  The refusal message must name the permission.

### Step 4i. Detector contract, without new detectors

- **What:** replace one hypothesis per value, chosen by length, with several
  hypotheses per value and per column. Each hypothesis carries named features
  (checksum, prefix, length, header, hyphen pattern), counter-evidence and a
  score; acceptance is a separate policy decision. Evidence sums log2 weights
  with a prior, so a header and one chance checksum cannot make a column
  "likely" (B-12). The detector definition is versioned. Migrate ISBN, ISSN
  and DOI only. (Part C, sections 3, 4 and 7.)
- **Entry:** Paulo approves this roadmap; an ADR for the contract.
- **Exit:** every existing inspection test passes or its changed expectation
  is listed in the PR; a 979-0 value yields a refuting feature against ISBN
  (inference side of B-02); one row with a header and a valid checksum is not
  "likely"; the false-positive rate on synthetic numeric columns (phone
  numbers, enrolment numbers, 8 and 10 digit accession numbers) is measured
  and recorded in the evidence README; the evidence `VERSION` and detector
  version are bumped.
- **Depends on:** nothing.
- **Likely PRs:** spec and ADR; contract with ISBN; ISSN and DOI; measurement.
- **Risk:** the weights are hand-set. Their values and the threshold are
  data in the versioned definition, reviewed like code, and frozen before the
  holdout.

### Step 4j. Key and relation discovery at scale

- **What:** one value-grouping pass with buckets spilled to the batch's
  staging directory, in place of pairwise lookups and the per-member caps that
  refuse 100k rows × 5 columns (B-07). When a budget is reached, return a
  result marked incomplete with what was dropped. Composite keys beyond two
  columns. Overlap weighted by value frequency instead of the blanket
  `numeric_only` rule. Null semantics recorded in the inventory version.
  (Part C, sections 1 and 3.)
- **Entry:** Paulo approves this roadmap.
- **Exit:** measured time, memory and disk on synthetic sources of 100k and
  1M rows and on 100 tables, recorded in the evidence README; no refusal
  below the declared limits; existing 4c to 4f tests pass.
- **Depends on:** nothing; can run beside 4i.
- **Likely PRs:** measurement harness; single pass for unary keys; composite
  keys; frequency weighting.
- **Risk:** disk use in staging. The spill budget is a named constant and is
  counted in the batch quota (see B-05).

### Step 4k. Executable recipe, read-only

- **What:** one versioned, declarative recipe in two parts: a source
  description (members by digest, columns, null tokens, separators, keys,
  foreign keys, constraints), modelled on CSV on the Web and Frictionless
  Table Schema; and a separate mapping from columns to BIBFRAME targets. The
  4a to 4h evidence serializes into a proposed recipe; the staff review edits
  it; CLI and Staff produce identical recipes for the same decisions.
  One header thesaurus replaces the two alias sources (B-09). (Part C,
  sections 2 and 5.)
- **Entry:** 4i merged (the recipe names detector versions).
- **Exit:** round trip recipe → file → recipe is identical; a recipe bound to
  changed source bytes is refused; the existing hand-written plans (4f and 4g)
  convert into recipes without loss, or the PR lists what is not covered.
- **Likely PRs:** spec and ADR (new public contract); thesaurus; serializer
  and validator; Staff review on the recipe.
- **Risk:** this contract will be hard to change once sources are imported
  with it. Keep version 1 to what step 4l needs.

### Step 4l. Narrow vertical slice to the catalog write

- **What:** one profile-less tabular source, Work and Instance with title and
  identifiers: reviewed recipe → native preview → confirmation through the
  writer → reconciliation and re-import without duplicates. Reuse the
  existing executor and matching; add no second write path.
- **Entry:** step 0 (actor in `audit_log`), 4i and 4k merged.
- **Exit:** CLI and Staff write the same records for the same recipe; a
  second import of the same source creates no duplicates; a changed source
  shows its differences in the preview; records are found by title and
  identifier in a search test; confirmation is one transaction and rolls back
  on failure; the field review never writes a column the staff did not map.
- **Likely PRs:** preview from recipe; confirmation; re-import and
  reconciliation; Staff screen.
- **Risk:** this is the first time inference reaches a writer. Unmapped or
  "preserve" columns must not be lost silently: until step 4m exists, Staff
  must say that they are discarded (B-06 interim fix).

### Step 4m. Permanent home for unprojected data

- **What:** keep "preserve" cells and import lineage after the batch expires:
  source member by digest, the import as an activity with start and end, the
  confirming staff member and the software (reader, detector and recipe
  versions), and the derivation of each record from its source row, with
  PROV-O semantics in RDF export (part C, section 6; B-06).
- **Entry:** 4l merged; a check against BIBFRAME administrative metadata
  before choosing the model (not researched in part C).
- **Exit:** a preserved cell survives batch cancellation and expiry; it is
  visible to staff on the record and in export; retention per batch kind is
  specified (B-05).
- **Likely PRs:** spec and ADR; migration; Staff display; export.
- **Risk:** a database migration and possible personal data in preserved
  cells. Patron columns stay out until step 4n's permission boundary.

### Step 4n. Widen

In this order, each a vertical increment with its own exit tests:

1. Items and 1:N relations from the 4c to 4f evidence.
2. N:N relations and authorities by role (contribution, subject, place).
3. Patrons behind the permission boundary, reusing the class flows of
   increment 2 and the B-04 fix.

### Step 4o. More detectors

- **What:** new identifier schemes under the 4i contract. ISMN comes first,
  because B-02 shows that ISMN values pass as ISBNs today. Others only
  when a sample source holds them.
- **Entry:** 4i merged. The domain side of B-02 (`isbn13` accepting 979-0)
  is a separate decision, because it changes cataloguing and matching for
  stored records: a read-only report of stored values that start with 9790
  comes first.

### Step 4p. Holdout evaluation (Phase 4 exit)

- **What:** freeze the engine commit, detector versions and thresholds; then
  run the tool, with every profile disabled, on a data family no agent has
  seen. Measure key and relation precision and recall against a sealed oracle,
  and labor saved in the field review (part C, section 2). Record results in
  the evidence README.
- **Entry:** 4l merged at least; preferably 4n.1.
- **Exit:** the master prompt's Phase 4 exit: a never-seen source imported
  after approval, with explainable candidates and measured results.

### After Phase 4

Phases 5 (advanced review and binaries) and 6 (scale, pilot, retention,
optional AI) keep their current rows in doc 03.

## Dependencies

```mermaid
flowchart LR
    S0["0 Permission fixes"] --> L["4l Write slice"]
    I["4i Detector contract"] --> K["4k Recipe"] --> L
    I --> O["4o More detectors"]
    J["4j Scale"] --> N["4n Widen"]
    L --> M["4m Permanent home"] --> N
    L --> H["4p Holdout"]
    N -.-> H
```

## Proposed changes to the doc 03 table

For Paulo to record if approved:

1. Mark 1b, 1c, 1d, 2 and 3 as merged, with their PRs.
2. Split row 4 into: "4a to 4h, merged (read-only inference)", then the rows
   4i to 4p above, each with its exit in one line.
3. Add a line under the table: step 0 fixes come before any new step.

## Holdout request

Paulo, to run step 4p we need a data family that no agent has seen. Please
say which you prefer:

- **Format:** a real export from a system not in `samples-import-tool/`, or a
  synthetic schema generated by someone else (another person, or an agent
  that has no access to this repository), with its key and relation oracle
  kept out of the repository.
- **Size:** how many tables and rows, and whether it holds patron data. A
  family with patron data must stay on your machine or the oracle VM, like the
  production dump.

The engine commit and thresholds are frozen before you hand it over.

## Open questions for Paulo

1. Approve this order, or change it.
2. Holdout format and size (above).
3. Whether the ISMN fix in the domain (B-02) should happen in step 4o or
   earlier, as a cataloguing fix.
