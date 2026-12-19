# Report Studio SQL filter precedence
## Goal
Convert SQL Boolean chains to the existing typed block tree with SQLite precedence.
## Done
213befad4 specified the precedence rule. Checked the converter, compiler, Koha guided criteria and overlap (only unrelated AI translations).
d0d7601f9 implemented and exercised the converter. English and pt-BR Chromium paths passed, including SQL draft retention and saved holdings with an identifier filter.
## Next
Finish the workspace gates after replacing a direct diagnostic slice flagged by Clippy. Close this handoff and mark PR 1288 ready.
## Decisions
Keep the current authorized fields, persisted tree, depth and size limits.
## Dead ends
None.
## How to check
Run cargo test -p elzevir-store converted_boolean_chains and e2e/report-studio.mjs.
