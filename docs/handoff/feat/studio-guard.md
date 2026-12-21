# Studio draft navigation
## Goal
Warn before leaving a Studio editor with local report edits.
## Done
Reviewed Guided.pm save_report and Guided.t, ADR 0009, the page editor guard and submission paths. #1441 edits library preferences and bumps the same asset version.
Chromium reproduced the loss after typing a title and pressing Enter on New report.
## Next
Reproduce the lost draft in Chromium and verify intentional editor submissions.
## Decisions
Use browser confirmation without local storage. Compare the report drafts with this page's initial values.
## Dead ends
None.
## How to check
Run the Studio browser workflow and cargo xtask ci.
