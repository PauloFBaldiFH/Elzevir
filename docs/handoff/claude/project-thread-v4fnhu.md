# Handoff: sensitive data of a patron is covered

- **Goal:** plan pull request 26 of the cataloging audit (finding LEIT-5). Done when it is on `main`.
- **Done:** `docs/specs/circulation/patron-attributes.md`, items 27 to 32, the staff API included.
- **Next:** merge the embargo of the repository, which takes migration 526, and move this migration to 527; delete this file; mark the pull request ready.
- **Decisions:** the API neither gives nor changes a covered value, whatever the permissions of the account; staff from Koha do not get the permission.
- **Dead ends:** none.
- **How to check:** `cargo test -p elzevir-store --test patron_fields`, `cargo test -p elzevir --test staff_api_writes`, `node e2e/patron-sensitive-field.mjs target/debug/elzevir`.
