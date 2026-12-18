# Filter by outgoing Work relationship kind

## Goal
Select translations, adaptations and other outgoing link kinds without a destination ID, keeping one row per Work, Instance or Item in SQL, blocks and exports.

## Done
f9a72b60 resolved index replay, including all 10 earlier failures. PR #1164 took migration 207 on main. Preserve its order line search and move the Studio index to 208. Rerun upgrade and workspace checks.
2e6409da added the filter and migration. 7a4560ad integrated the documentation fix. Browser checks and Criterion passed. Full nextest exposed partial rewinds that retained the new index. Run those migration tests and all gates again after making index creation idempotent.
f0374e8a records the regression tests. All 16 targeted checks passed with the new filter and migration. Consolidated the index assertion afterwards. Browser, Criterion and workspace verification remain.
c92fd48d opened PR #1162. Added the specification, store, upgrade and keyboard checks. Two membership tests fail with Filter on the old code. A synthetic SQLite missing-kind probe fell from 63.84 ms to 1.43 ms with the additional (work_id, kind) index for one million repeated links. Check the full preview too.
Checked existing Work link probes, picker, typed targets and overlaps against #1159, #1160 and #1161. Only unrelated translations overlap.

## Next
Specify behavior. Write failing membership and browser tests. Measure a missing kind with repeated positions and verify the index cost. Implement the filter, test and run workspace gates.

## Decisions
Reuse the existing Work membership list and named picker. Keep target-only and same-link predicates distinct. Only add an index if the repeated-link miss warrants it.

## Dead ends
None.

## How to check
Run cargo test -p elzevir-store --lib reports::subject_tests, cargo bench -p elzevir --bench work_links --profile dev, e2e/report-studio.mjs against a disposable catalog and the CLAUDE.md checks.
