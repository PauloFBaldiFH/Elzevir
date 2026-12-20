# Studio holdings aggregates
## Goal
Add sum, average, minimum and maximum for published holdings quantities.
## Done
Checked the catalog, Guided reports, SQL converter, snapshot and concurrent work. #1320 edits the filter palette independently.
21439ab7c specified holdings measures. All 30 targeted reports tests passed, including SQL conversion, NULLs, incompatible fields and overflow.
## Next
Implement, test parity with SQLite and check both editor locales.
## Decisions
Only source-grain holdings quantities qualify. Preserve existing count JSON.
## Dead ends
None.
## How to check
Run cargo test -p elzevir-app --lib reports:: and e2e/report-studio.mjs.
