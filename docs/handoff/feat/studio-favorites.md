# Private report favorites
## Goal
Mark and filter owner-only favorites without changing the definition or its revisions.
## Done
Reviewed Guided saved reports and tests, grants, the writer, audit events and the private library. #1370 edits other Studio sections. #1371 and #1380 touch shared files. No competing migration found.
7bdb7824b reproduced the missing filter. Implemented the marker, audit, route, bilingual controls and browser checks on top of #1370 and #1376.
f73a6092d passed native Chromium in Portuguese and the revoked-grant and pagination checks. Corrected the audit assertion to read audit_log.command.
540fbbfbd reconciled staff navigation. Both server tests passed including audit content. English keyboard and native Portuguese browser runs passed before the Clippy refactor.
34d7679b9 passed both browser scripts. Renamed a test binding for Clippy. Formatting, Clippy, deny, xtask ci and eight i18n checks passed.
## Next
Verify server, browser and workspace checks, reconcile #1371 and monitor #1381.
## Decisions
The report already has exactly one owner. A separate marker follows that report, never a copy or exported definition.
## Dead ends
None.
## How to check
Run cargo test -p elzevir --test patrons report_favorites, cargo xtask ci and e2e/report-studio.mjs.
