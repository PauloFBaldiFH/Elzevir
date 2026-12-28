# Keep circulation and the writer available (audit plan, step 21)

- Goal: handle stored periods safely, reject excessive new periods, and keep writing after a command fails.
- Done: branched from da3762e1f2 after #2194 merged. Read EMP-6, the specs and the pinned Koha sources. a14dba1937 reproduced four date failures and both writer failures. The test for a disconnected queue now drops its receiver directly. 05adcf5bd5 merged main. Added checked arithmetic, handling for unwinding commands, and a checkout with fictional imported rules.
- Next: finish local checks. Wait for Paulo to choose a range before limiting new staff entries. Record the choice and any difference from Koha. Wait for separate PR approval, remove this file, then open a ready PR. No draft.
- Decisions: keep existing rule text and the pickup fallback. The date calculation returns a range error when the date cannot fit. Database rollback covers the audit and effects. No schema change.
- Checks: all 884 domain tests passed. Dependency checks passed offline. Full workspace lint and selected integration tests in progress.
- Limits: no live Koha available. The full unfiltered test suite exceeds local disk capacity.
- How to check: cargo test -p elzevir-domain --lib oversized_ and cargo test -p elzevir-store --test writer. In the checkout suite run oversized_imported_periods_leave_the_desk_available.
