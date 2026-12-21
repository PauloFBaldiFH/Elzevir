# Studio title search
## Goal
Find private report titles across accents and show the filtered count and page.
## Done
Reviewed Guided.pm get_saved_reports and Guided.t, ADR 0009, guided text normalization and authorized library filtering. #1441 edits preference status separately. Other locale edits concern unrelated screens.
## Next
Reproduce an unaccented query missing a saved title. Check pagination and ownership.
## Decisions
Reuse guided text normalization. Keep literal substring semantics and the original display spelling. No SQL or schema change.
## Dead ends
None.
## How to check
Run the Studio HTTP tests, Chromium workflows and workspace checks.
