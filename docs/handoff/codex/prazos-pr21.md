# Keep circulation and the writer available (audit plan, step 21)

- Goal: handle stored periods safely, reject excessive new periods, and keep writing after a command fails.
- Done: branched from da3762e1f2 after #2194 merged. Read EMP-6, the specs and the pinned Koha sources. Reproduced all four date failures and both writer failures before changing the implementation. The test for a disconnected queue now drops its receiver directly.
- Next: implement checked arithmetic and rollback, and test the staff limit once Paulo has chosen it. Run the checks, then wait for his approval before opening a ready PR. Remove this file in the last commit. No draft.
- Decisions: keep existing rule text and pickup fallback. No schema change. No live Koha is available.
- Dead ends: no live Koha run. The writer regressions ran against the existing store build.
- How to check: cargo test -p elzevir-domain --lib oversized_ and cargo test -p elzevir-store --test writer.
