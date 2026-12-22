# W3-15, part 1: what the library expects of a record

**Goal:** quality rules with their preview, and the mark of incomplete records kept by the transaction that writes them. Specification: `docs/specs/catalog/quality-rules.md`. Done when the checks of CLAUDE.md pass and the pull request is open and ready.

**Done:** the specification.

**Next**

1. Domain `quality.rs`; app `quality_rules.rs`; migration `quality_rules.sql`; store `quality_rules.rs`.
2. The background slices, in the indexer thread of `main.rs`.
3. The page, its History, the screen registry.
4. Checks, migration number from the shared queue, delete this file, open the pull request.

**Decisions**

- One row per record and rule (`quality_misses`), not one flag per record: the block of part 2 names what is missing, and a rule removed takes its rows with it.
- The records to read again are the ones with a reindex effect of the same command: every command that changes a record already emits one.
- Koha's required fields go with the default values in part 4: both are read from the same framework table.

**Dead ends:** none yet.

**How to check:** `cargo nextest run --workspace -E 'test(quality)'`, then the full list of CLAUDE.md.
