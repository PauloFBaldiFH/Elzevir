# Report Studio SQL filter precedence
## Goal
Convert SQL Boolean chains to the existing typed block tree with SQLite precedence.
## Done
Checked the converter, compiler, Koha guided criteria and overlap (only unrelated AI translations).
## Next
Prove the refusal first, implement, run browser and workspace checks.
## Decisions
Keep the current authorized fields, persisted tree, depth and size limits.
## Dead ends
None.
## How to check
Run cargo test -p elzevir-store converted_boolean_chains and e2e/report-studio.mjs.
