# Report Studio multi-field grouping
## Goal
Partition count previews by ordered fields from one catalog source.
## Done
Reviewed current single-field semantics, Koha Guided grouping and overlapping PR #1292 (filter operands).
975306317 specified ordered groups. The previous converter refused the two-field query with Aggregation. The SQLite regression now passes for two and three keys.
25a22cf4c implemented ordered keys, native controls, saved definitions and English keyboard tests. All 24 targeted tests passed. Moved the SQLite scenarios after the existing cases to avoid a concurrent insertion in #1292.
1b0921cf8 passed all 4,787 local Nextest cases (8 skipped), cargo xtask ci, Clippy, translation checks, doc tests and both Chromium journeys. Testing against the fixed filter work from #1292 before final integration.
81aeb884d combined the editor changes. Verified v21 in Chromium, including pt-BR fixed filters and the Work parameter with and without matches.
## Next
Verify both browser journeys, the workspace checks and integration with #1292.
## Decisions
Keep the single-field wire format. Match the key order in all three SQL clauses.
## Dead ends
None.
## How to check
Run cargo test -p elzevir-store --lib grouped and e2e/report-studio.mjs.
