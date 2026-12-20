# Report Studio multi-field grouping
## Goal
Partition count previews by ordered fields from one catalog source.
## Done
Reviewed current single-field semantics, Koha Guided grouping and overlapping PR #1292 (filter operands).
975306317 specified ordered groups. The previous converter refused the two-field query with Aggregation. The SQLite regression now passes for two and three keys.
## Next
Verify both browser journeys, the workspace checks and integration with #1292.
## Decisions
Keep the single-field wire format. Match the key order in all three SQL clauses.
## Dead ends
None.
## How to check
Run cargo test -p elzevir-store --lib grouped and e2e/report-studio.mjs.
