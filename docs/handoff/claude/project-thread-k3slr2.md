# Handoff: W2-22 PR 3, the patron's request to cancel a waiting hold

- **Goal:** evolution item W2-22, slice 3 (holds.md, items 41 to 46). Done when the patron can ask on the OPAC and the API, the desk sees the request, and the check-in (desk and SIP2) ends the hold as Koha does.
- **Done:** specification, table and migration, commands, screens, API, switch from Koha, oracle replay (`crates/elzevir-store/tests/hold_rules/koha-hold-cancellation-requests.tsv`).
- **Next:** wait for the coordination thread to name the base branch (provisional number 238); merge it here, put this migration after the others in `schema.rs` and before them in the rewind files, merge `main`, run every check, delete this file, open the pull request ready. A local trial over #1496 passed clippy and the whole suite (5,300 tests).
- **Decisions:** one request per hold (DEV-0010, awaiting Paulo's confirmation); the cancellation at check-in comes after the refusals of a back-dated return; the notice of cancellation and the slips are PR 4.
- **Dead ends:** none.
- **How to check:** `cargo nextest run --workspace`, `cargo xtask ci`. `entries::split::no_combination_of_the_broad_permissions_loses_a_screen` fails until #1496 is on `main`: it rewinds one migration and expects it to be the split.
