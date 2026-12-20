# Report Studio grouping
## Goal
Group inventory count previews by a published field, preserving scope and SQL semantics.
## Done
Checked the compiler, Koha Guided grouping and concurrent changes. #1292 concerns filters, #1294 sign-in translations. Neither changes grouping.
## Next
Prove group results on independent data. Compile and convert grouped counts. Add localized controls. Check browser, Rust and CI.
## Decisions
Keep the group key separate from counted fields. Require key order for deterministic bounded results.
## Dead ends
None.
## How to check
Run cargo test -p elzevir-store --lib grouped and e2e/report-studio.mjs.
