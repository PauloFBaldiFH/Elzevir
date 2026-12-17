# IA9a selected identifier review

## Goal
Let cataloguers review ISBN and ISSN evidence across a bounded selection
of families with a link back to each affected family. Keep this read-only.

## Done
Checked #1048, its seven successful Main jobs, and current main 6efde187.
No open PR overlaps the planned paths. Inspected batch selection, family
and catalog readers, field checks, staff authorization and consumers.

6584e42e opened draft #1074. Specified the read-only review. Both new
HTTP tests failed with the expected missing route (404). Chromium timed
out waiting for the action on the unmodified catalog.

a31635e4 recorded the specification and failing tests. Added the read-only
review, directory checks, staff dialog, language keys and limit tests.
The 62 Python tests passed. Rust and workspace checks are running.

6365d59f added the review. The three focused Rust tests, Chromium smoke
and synthetic en and pt-BR checks passed, including permission revocation,
HTML as text and following the family link. Merged documentation through
8cbf2911. Clippy requires mod.rs for modules with children and code spans
for mixed-case identifiers. Fixed both and started a second lint run.

## Next
Check
the workspace, browser and integration before removing this file.

## Decisions
Reuse the existing readers and IA8 evidence. No automatic correction,
new write path, remote model or change to the existing batch commands.

## Dead ends
None.

## How to check
Run cargo nextest run --workspace --all-targets --locked, cargo xtask ci,
cargo fmt --all --check, cargo clippy --workspace --all-targets --locked -- -D warnings,
cargo deny check and Chromium with synthetic records in a disposable library.
