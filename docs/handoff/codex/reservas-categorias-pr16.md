# Keep separate categories and hold identities at cutover (audit plan step 16)

- Goal: retain distinct categories with the same description, migrate each active hold by reserve_id, join only the members of each source group, and report partial and missing groups. A second switch must be safe.
- Done: started from a568752449 after #2207 merged. The existing key table accepts kinds 1 through 30 only. Paulo authorized the small migration for active holds.
- Reproduced on a568752449: the fictional switch gave both categories 30 days (7 and 30 expected), counted hold 6 as a repeat on the first run, grouped the independent Item B111 in the alternate order, and reported 1 of 2 groups without saying which was partial. The verifier explained away the missing hold.
- Tests first: 4296d5b5a1. All three focused cases failed as expected (merged category, one lost hold and an unreported singleton).
- Implemented in 5a9b5125c4: distinct names, hold numbers, exact group membership, group notices and number-based verification. On an in-memory copy of the synthetic v485 library the migration preserved all seven keys and three holds. Foreign keys and integrity checked out. Ending a hold retired its link.
- Checked: formatting, the xtask checks and cargo deny passed. Fixed the SQLite count conversion and field order flagged by the first build. The existing request must be a group without a Work and contain no unrelated members.
- Next: check the test results, run the binary rehearsal and verification, and check repeat migration on the same library. Wait for separate approval to open a ready PR. No draft.
- Decisions: keep kind 6 for ended holds. Keep pre-existing local category reuse where the category is unclaimed. Preserve older stored reports.
- Limits: no live Koha access. No changes to the other audit areas.
- How to check: cargo nextest run --workspace --locked --test koha_migration --test koha_switch_page --lib -E 'binary(=koha_migration) | binary(=koha_switch_page) | test(koha_verify::) | test(koha_migration::) | test(koha_switch_report::) | test(schema::tests::)'.
