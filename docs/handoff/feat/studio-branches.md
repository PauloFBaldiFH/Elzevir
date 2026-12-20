# Branch holdings summaries
## Goal
Offer editable inventory summaries by owning or holding branch.
## Done
Reviewed Guided reports and tests, the version 2 Item projection, the existing summary template and #1348 locale overlap.
Missing summary route reproduced as HTTP 400 before implementation.
6740c44a7 specified branch totals and keyboard verification. Both templates share the Work summary builder and the existing access checks.
602fe1119 implemented both templates. Integrated #1348 at f62fea6b8. Clippy, xtask ci, localization and both Chromium checks passed.
## Next
Test both summaries against Item rows and multi-page data, implement and run CI.
## Decisions
Include withdrawn Items. Count Instances and Works once per group. Never sum distinct counts across branches.
## Dead ends
None.
## How to check
Run cargo xtask ci, cargo nextest run --workspace and e2e/report-studio.mjs.
