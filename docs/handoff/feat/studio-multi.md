# Report Studio multi-field grouping
## Goal
Partition count previews by ordered fields from one catalog source.
## Done
Reviewed current single-field semantics, Koha Guided grouping and overlapping PR #1292 (filter operands).
## Next
Implement the compiler and SQL conversion, then the bilingual editor and browser tests.
## Decisions
Keep the single-field wire format. Match the key order in all three SQL clauses.
## Dead ends
None.
## How to check
Run cargo test -p elzevir-store --lib grouped and e2e/report-studio.mjs.
