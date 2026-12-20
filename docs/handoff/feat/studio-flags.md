# Localized binary groups
## Goal
Read binary groups in block previews and full summaries using chart labels.
## Done
Reviewed the inventory catalog, chart labels, Guided reports and tests, and concurrent #1361. Its search changes touch other sections of the spec and browser test.
Portuguese Chromium reproduced the missing labels for both 0 and 1 on Work holdings.
67f817c0d specified binary groups and added browser coverage. Shared chart categories with HTML groups and kept directory lookup optional.
## Next
Reproduce the numeric-only cells. Share labels and verify the preview, full summary, downloads and SQL.
## Decisions
Preserve raw keys and label only the source's count dimension. No change to detail or exports.
## Dead ends
None.
## How to check
Run cargo xtask ci, cargo nextest run --workspace and e2e/report-studio.mjs.
