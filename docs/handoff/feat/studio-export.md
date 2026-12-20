# Full summary downloads
## Goal
Export exact block counts as CSV, TSV and JSON.
## Done
Checked the snapshot path, Guided reports and PR #1320 (field selection). No shared behavior.
97e5af84d specified the download contract. Added the actions, localized buttons and keyboard checks against full detail JSON.
## Next
Wire the three actions, test downloads and check permissions and limits.
## Decisions
Use one bounded summary per request and preserve the separate detail and sample contracts.
## Dead ends
None.
## How to check
Run cargo xtask ci and e2e/report-studio.mjs.
