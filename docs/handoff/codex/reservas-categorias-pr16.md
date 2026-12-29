# Keep separate categories and hold identities at cutover (audit plan step 16)

- Goal: retain distinct categories with the same description, migrate each active hold by reserve_id, join only the members of each source group, and report partial and missing groups. A second switch must be safe.
- Done: started from a568752449 after #2207 merged. The existing key table accepts kinds 1 through 30 only. Paulo authorized the small migration for active holds.
- Reproduced on a568752449: the fictional switch gave both categories 30 days (7 and 30 expected), counted hold 6 as a repeat on the first run, grouped the independent Item B111 in the alternate order, and reported 1 of 2 groups without saying which was partial. The verifier explained away the missing hold.
- Next: implement the mapping and verification, then exercise the switch twice with synthetic data. Wait for separate approval to open a ready PR. No draft.
- Decisions: keep kind 6 for ended holds. Keep pre-existing local category reuse where the category is unclaimed. Preserve older stored reports.
- Limits: no live Koha access. No changes to the other audit areas.
- How to check: cargo nextest run --workspace --locked --test koha_migration --test koha_switch_page --lib -E 'binary(=koha_migration) | binary(=koha_switch_page) | test(koha_verify::) | test(koha_migration::) | test(koha_switch_report::) | test(schema::tests::)'.
