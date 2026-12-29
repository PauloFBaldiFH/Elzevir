# Keep circulation and the writer available (audit plan, step 21)

- Goal: handle stored periods safely, reject excessive new periods, and keep writing after a command fails.
- Done: branched from da3762e1f2 after #2194 merged. Read EMP-6, the specs and the pinned Koha sources. a14dba1937 reproduced four date failures and both writer failures. The test for a disconnected queue now drops its receiver directly. 05adcf5bd5 merged main. 9ba09d62e6 added checked arithmetic, handling for unwinding commands, and a checkout with fictional imported rules. 9b3a20081d merged main at 4e26ddf818. Reproduced acceptance of a new period above the proposed limit.
- Next: limit the seven period fields for staff entries and run all relevant checks again. Wait for separate PR approval, remove this file, then open a ready PR. No draft.
- Decisions: use the proposed 0 to 3,650 in the unit of the rule. Keep existing rule text and the pickup fallback. The date calculation returns a range error when the date cannot fit. Database rollback covers the audit and effects. No schema change.
- Checks: before merging main, all 956 selected tests, workspace Clippy, formatting, xtask ci and offline dependency checks passed.
- Limits: no live Koha available. The full unfiltered test suite exceeds local disk capacity.
- How to check: cargo test -p elzevir-domain --lib oversized_ and cargo test -p elzevir-store --test writer. In the checkout suite run oversized_imported_periods_leave_the_desk_available.
