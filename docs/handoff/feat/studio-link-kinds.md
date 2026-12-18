# Filter by outgoing Work relationship kind

## Goal
Select translations, adaptations and other outgoing link kinds without a destination ID, keeping one row per Work, Instance or Item in SQL, blocks and exports.

## Done
Checked existing Work link probes, picker, typed targets and overlaps against #1159, #1160 and #1161. Only unrelated translations overlap.

## Next
Specify behavior. Write failing membership and browser tests. Measure a missing kind with repeated positions and verify the index cost. Implement the filter, test and run workspace gates.

## Decisions
Reuse the existing Work membership list and named picker. Keep target-only and same-link predicates distinct. Only add an index if the repeated-link miss warrants it.

## Dead ends
None.

## How to check
Run cargo test -p elzevir-store --lib reports::subject_tests, cargo bench -p elzevir --bench work_links --profile dev, e2e/report-studio.mjs against a disposable catalog and the CLAUDE.md checks.
