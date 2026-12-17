# IA9b · Verified corrections in the staff review

## Goal
Let the cataloguer transcribe one verified ISBN or ISSN, compare the exact
change, reject it or approve once through the current writer.

## Done
Verified #1074 and Main at bd5fdb8c. Started from ca1fe8be. Open changes
#1082, #1083, #1084 and #1086 touch unrelated translation keys. Reviewed
Edit, CatalogCommand, writer permissions, history, IA8 checks and IA9a.

27249a11 opened draft #1087. Specified the interaction and added HTTP and
SQLite scenarios for approval, rejection, grants, retries and qualifiers.
The new Chromium scenario timed out on the missing correction action.

d09f04df recorded the specification and tests. Merged bb99d171. Added the
session preview, staff action, typed command and writer checks. Browser
syntax, formatting, Python tests and dependency checks passed. Rebuilding
from a consistent checkout after the import templates changed mid-build.

d8b14b26 implemented the review and write. HTTP and real SQLite tests
passed, including races, duplicate keys, grants and preservation. The CI
lint flagged a test helper at 102 lines. Factored its shared Instance
result and updated the previous read-only hint in both languages.

## Next
Check the focused tests,
verify the whole workspace and browser, remove this handoff before ready.

## Decisions
Keep the approval in the staff session. Require the reviewed revision,
field and original value again at commit. Reuse catalog history, audit and
reindex. No provider calls, bulk replacement, schema or dependency change.

## Dead ends
Rebuilding all identifiers from InstanceView would lose qualifiers.

## How to check
Run cargo nextest run --workspace --all-targets --locked --no-fail-fast,
cargo fmt --all --check, cargo clippy --workspace --all-targets --locked -- -D warnings,
cargo deny check, cargo xtask ci and Chromium against a disposable library.
