# Studio revision links
## Goal
Open an exact saved revision from recent runs without executing it.
## Done
Read Guided.pm get_saved_reports and Guided.t last_run, ADR 0009 and Studio history access. No overlapping PR.
## Next
Check stale links, new revisions and access changes over HTTP.
## Decisions
Use the same owner, SQL and scope checks as revision history. No audit schema change.
## Dead ends
None.
## How to check
Run cargo test --locked -p elzevir --test patrons studio_run and the Studio browser workflow.
