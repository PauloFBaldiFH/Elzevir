Goal: Confirm successful Studio library changes even when filters hide the row.
Done: Inspected the empty live region after a refresh on ae98f9f8a.
Next: Reproduce in Chromium, cover both preferences, implement and check.
Decisions: Keep messages outside the replaced list and retain skipped notices.
Dead ends: None.
How to check: Run e2e/report-studio.mjs on a disposable institution, cargo xtask ci, cargo nextest run --workspace, cargo deny check and clippy.
6ee367521 started the handoff. PT Chromium reproduced missing favorite confirmation. Next implement localized feedback.
ee64b6951 added regression coverage. Use the submitted form for the result even after row removal. Next run browser journeys and workspace checks.
