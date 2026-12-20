# Branch names in Studio summaries
## Goal
Show current branch names beside numeric block grouping keys, preserving exports and SQL.
## Done
Reviewed Guided reports and tests, inventory grouping semantics, branch lookup and concurrent work. No overlapping paths.
Reproduced missing branch names on both IDs in a Portuguese browser fixture.
2af518115 added specification and browser assertions. Added one optional directory lookup per grouped HTML table and coverage for two simultaneous branch keys.
## Next
Verify the missing names, add display-only resolution and run workspace and browser checks.
## Decisions
Use the same branch directory as the gallery. Only label grouped IDs in block HTML. Keep IDs when names are unavailable.
## Dead ends
None.
## How to check
Run cargo xtask ci, cargo nextest run --workspace and e2e/report-studio.mjs.
