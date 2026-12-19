# Report Studio SQL filter precedence
## Goal
Convert SQL Boolean chains to the existing typed block tree with SQLite precedence.
## Done
213befad4 specified the precedence rule. Checked the converter, compiler, Koha guided criteria and overlap (only unrelated AI translations).
## Next
Reproduced Filter on the old converter for mixed Work predicates. Implemented precedence and localized diagnostics with SQLite and keyboard checks. Finish browser and workspace verification.
## Decisions
Keep the current authorized fields, persisted tree, depth and size limits.
## Dead ends
None.
## How to check
Run cargo test -p elzevir-store converted_boolean_chains and e2e/report-studio.mjs.
