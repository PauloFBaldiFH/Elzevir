# Count projections in Report Studio
## Goal
Configure COUNT(field) and COUNT(DISTINCT field) for the selected inventory columns with lossless conversion, saved blocks and accessible controls.
## Done
Read current SQL and snapshot paths, checked Koha Guided and its tests, checked overlap (unrelated AI translations only).
d6afb7a55 documented count semantics. Reproduced Aggregation refusal and added count model, converter, detail guard and SQLite tests.
83b8a0ac1 introduced the projection. 55 store tests and 20 application tests passed. Added controls, draft and export checks.
8e5312834 delivered the controls. Fixed Clippy excessive booleans with the selected label and advanced the browser asset version.
## Next
Run English and Brazilian Portuguese journeys and workspace gates. Close handoff and mark PR 1291 ready.
## Decisions
One operator across selected columns. Keep the original catalog and filter tree. Never add page totals for distinct values.
## Dead ends
None.
## How to check
Run cargo test -p elzevir-store --lib reports:: and e2e/report-studio.mjs.
