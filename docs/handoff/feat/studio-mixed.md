# Mixed Studio measures
## Goal
Combine distinct field and operation pairs in one grouped or ungrouped report.
## Done
Reviewed Guided reports, catalog, converter, snapshot reduction and #1343 (draft preservation).
After 039149988 implemented ordered measures, shared inputs, conversion, bilingual editor and browser coverage. The initial 32 report tests passed.
At a3a011a4c both Chromium journeys and the mixed 1,007 Instance scenario passed. Fixed a test literal flagged by Clippy.
After f6ee0c4d5 extracted the aggregation label. Formatting, Clippy, deny, xtask ci and eight localization checks passed. Nextest is running.
## Next
Run local CI, Chromium and the multi-page fixture. Check concurrent changes before marking ready.
## Decisions
Keep scalar count for uniform reports and accept ordered operations for per-column editing. Reuse the 16-column SQLite limit.
## Dead ends
None.
## How to check
Run cargo test -p elzevir-app --lib reports:: and e2e/report-studio.mjs.
