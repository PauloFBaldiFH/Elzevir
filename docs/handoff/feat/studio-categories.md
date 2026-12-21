# Private report categories
## Goal
Assign or clear one category per saved report and filter by it, independently of revisions.
## Done
Reviewed Guided.pm and Guided.t, the private library, grants and audit. #1387 touches other translations and #1389 edits ID history and the script version.
8f3e70e5b reproduced the ignored category filter. Both HTTP tests now pass. Shared the writer and permissions with favorites, added migration 221 and extended bilingual forms and keyboard tests.
a6f99293f passed both Chromium scripts. Extracted the two library routes for Clippy. #1398 supplies missing import fixtures after #1393 and #1395.
75403e614 and #1398 restored the checks. All 18 import preview tests passed. Added direct coverage for category changes after SQL revocation.
## Next
Run the failing HTTP test, implement the change and check CI and keyboard use.
## Decisions
Owner-only names from accessible rows, no global vocabulary. Empty means clear.
## Dead ends
None.
## How to check
Run cargo test -p elzevir --test patrons report_favorites and the Studio browser test.
