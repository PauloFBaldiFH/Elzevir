# Bibliographic group labels
## Goal
Show catalog labels beside grouped Agent, Subject, identifier and Work relationship codes.
## Done
Reviewed the typed catalog, Fluent keys, Guided reports and tests. #1370 edits other sections of the browser test and specification.
Portuguese Chromium reproduced a bare 1 instead of the localized person category.
## Next
Reproduce the missing labels. Share the typed choices and check preview, summary, SQL and downloads.
## Decisions
Retain codes, order and aggregation grain. Do not read headings or identifier values.
## Dead ends
None.
## How to check
Run cargo xtask ci, cargo nextest run --workspace and e2e/report-studio.mjs.
