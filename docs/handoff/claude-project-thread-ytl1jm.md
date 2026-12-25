# Q-01, part 5 of 5: a class at once, and the discharges of Koha

- **Goal:** items 24 to 25a of `docs/specs/circulation/discharge.md`. Done when the class page, its batch, its reversal and the switch from Koha pass their tests, and the PR is open and ready.
- **Next:** app (`discharge_classes.rs`), store (`discharges/class.rs`), web (`discharge_class.rs`), Koha (`koha_migration/discharges.rs`), tests, checks, delete this file, open the PR.
- **Decisions:** no migration. A class is a row of `operation_batches` (domain `patrons`, change `{"discharge": kind}`), its statements carry `batch_id`, and who was left out is a row of `patron_batch_rows` in state 2 with the reason. The pages of the other batches of patrons skip it. A closing of Koha whose restriction was lifted comes reversed.
- **How to check:** `cargo test -p elzevir-store --test discharges`, `cargo test -p elzevir --test patrons discharges_page`, `cargo test -p elzevir-app koha_`.
