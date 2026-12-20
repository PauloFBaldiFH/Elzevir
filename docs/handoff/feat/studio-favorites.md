# Private report favorites
## Goal
Mark and filter owner-only favorites without changing the definition or its revisions.
## Done
Reviewed Guided saved reports and tests, grants, the writer, audit events and the private library. #1370 edits other Studio sections. #1371 and #1380 touch shared files. No competing migration found.
## Next
Prove ownership and CSRF in a running server, implement metadata and keyboard controls and run CI.
## Decisions
The report already has exactly one owner. A separate marker follows that report, never a copy or exported definition.
## Dead ends
None.
## How to check
Run cargo test -p elzevir --test patrons report_favorites, cargo xtask ci and e2e/report-studio.mjs.
