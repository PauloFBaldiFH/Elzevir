# Report Studio grouping
## Goal
Group inventory count previews by a published field, preserving scope and SQL semantics.
## Done
Checked the compiler, Koha Guided grouping and concurrent changes. #1292 concerns filters, #1294 sign-in translations. Neither changes grouping.
1e54138e9 recorded semantics. Both grouped SQLite tests reproduced the old refusal and now pass. Added compiler, conversion, editor and regression checks.
092229d46 implemented grouping. Both Chromium journeys passed. Updated from b544e1a63 and split the invalid field and join assertions after the 101-line Clippy refusal.
## Next
Check English and pt-BR browser flows, workspace gates and PR 1296.
## Decisions
Keep the group key separate from counted fields. Require key order for deterministic bounded results.
## Dead ends
None.
## How to check
Run cargo test -p elzevir-store --lib grouped and e2e/report-studio.mjs.
