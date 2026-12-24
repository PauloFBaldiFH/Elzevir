# Q-01 part 2: "on the date", its paper and the migration

- **Goal:** items 7 to 11 and 26 of docs/specs/circulation/discharge.md; one migration for the whole item.
- **Done:** domain (kind, code), app port, store command, migration (provisional number 332), choice, permission, print template.
- **Next:** web page and template, Fluent, tests, docs (staff-profiles 43l, policy-choices 50, receipts, lgpd, privacy), codegen, checks, take the migration number on opening, delete this file.
- **Decisions:** the permission is given to nobody by the migration (staff-profiles.md item 43); a statement is not a movement of the patron, so it never stops a deletion; anonymizing deletes it.
- **Later parts:** the merge of two records that both have a waiting request must close one (unique index `patron_discharges_one_waiting`), part 4.
- **How to check:** `cargo test -p elzevir-store --test discharges`, `cargo test -p elzevir --test patrons discharges`.
