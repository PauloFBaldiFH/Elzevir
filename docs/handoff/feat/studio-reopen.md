# Studio revision links
## Goal
Open an exact saved revision from recent runs without executing it.
## Done
Read Guided.pm get_saved_reports and Guided.t last_run, ADR 0009 and Studio history access. No overlapping PR.
ac01fdcfa reproduced the missing link. Implemented the bounded read-time check, native link and browser check. Six HTTP tests passed.
## Next
Run Chromium in both locales and all workspace checks.
## Decisions
Use the same owner, SQL and scope checks as revision history. No audit schema change.
## Dead ends
None.
## How to check
Run cargo test --locked -p elzevir --test patrons studio_run and the Studio browser workflow.
