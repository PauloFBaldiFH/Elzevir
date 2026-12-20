# Private report categories
## Goal
Assign or clear one category per saved report and filter by it, independently of revisions.
## Done
Reviewed Guided.pm and Guided.t, the private library, grants and audit. #1387 touches other translations and #1389 edits ID history and the script version.
## Next
Run the failing HTTP test, implement the change and check CI and keyboard use.
## Decisions
Owner-only names from accessible rows, no global vocabulary. Empty means clear.
## Dead ends
None.
## How to check
Run cargo test -p elzevir --test patrons report_favorites and the Studio browser test.
