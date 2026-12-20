# Count projections in Report Studio
## Goal
Configure COUNT(field) and COUNT(DISTINCT field) for the selected inventory columns with lossless conversion, saved blocks and accessible controls.
## Done
Read current SQL and snapshot paths, checked Koha Guided and its tests, checked overlap (unrelated AI translations only).
d6afb7a55 documented count semantics. Reproduced Aggregation refusal and added count model, converter, detail guard and SQLite tests.
## Next
Add localized controls and exercise browser and workspace gates.
## Decisions
One operator across selected columns. Keep the original catalog and filter tree. Never add page totals for distinct values.
## Dead ends
None.
## How to check
Run cargo test -p elzevir-store --lib reports:: and e2e/report-studio.mjs.
