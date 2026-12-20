# Mixed Studio measures
## Goal
Combine distinct field and operation pairs in one grouped or ungrouped report.
## Done
Reviewed Guided reports, catalog, converter, snapshot reduction and #1343 (draft preservation).
## Next
Test SQL, snapshot parity and keyboard editing.
## Decisions
Keep scalar count for uniform reports and accept ordered operations for per-column editing. Reuse the 16-column SQLite limit.
## Dead ends
None.
## How to check
Run cargo test -p elzevir-app --lib reports:: and e2e/report-studio.mjs.
