# ADR 0008: Universal import through the existing write path

- **Status:** proposed in I0, awaiting Paulo's review.
- **Spec:** [universal import](../specs/catalog/universal-import.md).
- **Basis:** [architecture decisions](../architecture/04-decisions.md),
  [implementation decisions](../architecture/05-implementation-decisions.md), and
  [ADR 0003](0003-complete-bibframe.md).

## Context

ISO 2709 import already supports reading, mapping, matching, preservation
of the source, and round-trip tests. New formats and review before writing
must use these guarantees. The Nexus review interface inspires the workflow.
Its Koha defaults do not belong in the BIBFRAME core.

## Decision

1. Detection, reading, preparation, editing, and preview are stages around
   the current importer, shared by the web and CLI in `elzevir-app`.
2. Every record uses `RecordSink::submit` with `Option<Matching>` and the
   `AddRecord`/`ImportRecord` commands. The writer decides the match and
   writes through the existing transactions. This is the sole write path.
3. MARC is used only for MARC sources. ISO 2709 preserves unedited bytes.
   MARCXML, `.mrk`, and Koha SQL metadata are converted at the boundary.
   MARC edits occur before mapping. Identifiers `999 $c/$d` and `952 $9`
   are not removed automatically.
4. Spreadsheets produce native BIBFRAME, validated as for creation, with
   `source: None`. Registry entries are resolved by name and identifier.
   This uses no intermediate MARC conversion or artificial codes.
5. The original and edits stay outside SQLite in a private, versioned batch
   until explicit confirmation. Preview queries only the read pool.
   Leaving the screen preserves the batch. Canceling or completing confirmation
   removes it.
6. The screen is in the staff web interface, with cataloging permission,
   session, and CSRF, within the server that owns the writer. The web layer
   depends on application ports and does not access `elzevir-marc` or
   `elzevir-store`.

## Consequences

- A fixed digest in I1 precedes any internal generalization of the pipeline.
  New readers get limits, fuzzing, and equivalence tests.
- Preview uses actual preparation without reserving the catalog. The writer
  reassesses concurrency. The report shows refusals and partial results.
- Before I8, address the absence of native items in the current `NewRecord`
  input without bypassing `RecordSink` or inventing codes. This ADR records
  the requirement and leaves changes to that contract unapproved.
- A necessary change to protected behavior or schema requires a question in
  the PR. I0 introduces no migration or dependency.

## Rejected alternatives

- Convert spreadsheets to MARC: introduces Koha semantics into native input.
- Independent importer or staging SQLite: duplicates writes and matching.
- Preview through a separate mapper: allows divergence from confirmation.
- Automatic commit when saving edits: eliminates explicit batch review.


## Proposed evolution on 2026-11-28

v4 preserves the bibliographic path in decision 2. Patrons and authorities
will have their own projections through application ports and commands from
the same writer. Institutional identity covers all classes. The private batch
may contain related members with a single approved plan. The first increment
proposes streaming inventory only, with controlled rereading of the source.
Any additional intermediate persistence requires a measured budget and a
retention policy before it is introduced. The study and roadmap record the
status and criteria of this proposal. [v4 contract](../specs/catalog/universal-import-v4.md)

## Resuming an explicitly paged catalog

The application orders complete description families by the opaque keys in
the approved mapping. The native writer commits each page and its cursor in
one transaction. Keeping the cursor in the private staging directory would
leave two independent writes to reconcile after a crash. The institution
retains one row per committed batch with the batch ID, selection fingerprint
and committed count. A restored institution therefore recovers the cursor
at the same point as its catalog. Resuming still requires the original staged
source. Each page rereads that source to bound memory and verify its identity.
