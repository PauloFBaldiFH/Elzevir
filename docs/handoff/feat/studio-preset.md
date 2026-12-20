# Work holdings summary template
## Goal
Open a ready-to-edit collection overview using the existing mixed measures.
## Done
Reviewed Guided reports and tests, Work holdings grain and concurrent locale changes in #1347 and #1348.
Before implementation the new template query failed with HTTP 400.
554f30299 added browser coverage and specification. Implemented typed measures and bilingual template link. Checks running.
9ddb047ac added the template and a04b318f5 integrated main. Both browser journeys passed after returning to My reports. Clippy passed after shortening the source path.
## Next
Exercise the missing template, implement it and run workspace and browser checks.
## Decisions
Count all Works, including empty Works. Withdrawn Items are a subset.
## Dead ends
None.
## How to check
Run cargo xtask ci, cargo nextest run --workspace and e2e/report-studio.mjs.
