# IA8b ISSN review

## Goal
Show a conditional ISSN check digit correction for the current Instance
identifier without changing the value, importing, looking up or saving.

## Done
Verified #1024 and its Main run. Rechecked c644a912 and open work.
The import and edit paths share is_issn. No open PR overlaps.
Handoff 5e90d3a6. Documented the behavior, moved the unchanged ISBN test
into the identifier suite and added HTTP and Chromium cases. Chromium timed
out waiting for the ISSN response against the previous binary.
Contract and tests 10a3c6dc. Both HTTP cases returned 404 before implementation.
Added one shared checksum calculation, field review, bounded endpoint,
per-row cancellation, translated messages and compatibility coverage.
Implementation 50ffcf0a. Browser tests passed in both languages. Clippy found
106 lines in the main router. Group the two routes in editing and rerun checks.

## Next
Verify workspace, Chromium and both consumers.
Check the latest main before removing this handoff.

## Decisions
Use the existing catalog authorization, localization and per-row cancellation.
Preserve ISBN behavior. Avoid suggesting a zero placeholder.

## Dead ends
None.

## How to check
Run cargo nextest run --workspace --all-targets --locked, cargo xtask ci,
cargo fmt --all --check, cargo clippy --workspace --all-targets --locked -- -D warnings,
cargo deny check and e2e/staff-login.mjs against an isolated test library.
