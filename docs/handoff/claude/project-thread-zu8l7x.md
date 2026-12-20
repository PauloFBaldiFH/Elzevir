# Handoff: W1-9, report branches per account on the screen

- **Goal:** card W1-9 of evolution wave 1 (decision D9): grant, revoke, explain and
  audit report branches on the staff account's page. Done when grants and revocations
  show in the staff account's History (lane B's W1-15 PR 4c) and the checks pass.
- **Done:** spec (staff-profiles.md items 31 to 39, reports.md "Report branches"),
  writer refusal `ProfileRefusal::OwnReportBranch`, `StaffProfiles::report_branches`
  and `set_report_branch`, page `/equipe/admin/perfis/contas/{id}` (registry entry),
  explanation on open loans, daily returns and Studio, first administrator's grant in
  `elzevir init`, Koha home library in the switch; tests pass.
- **Next:** after 4c is on main, merge main, add the History assertion to
  `crates/elzevir/tests/report_branches/mod.rs`, point the account History's way back
  to the account page (`Kept` in `crates/elzevir-web/src/entity_trail.rs`), run every
  check, delete this file, open the PR ready.
- **Decisions:** the command keeps its JSON (`login`, `branch`, `grant`) so lane B's
  History reads it unchanged; one command per changed branch; revocation asks first.
- **Dead ends:** none.
- **How to check:** `cargo nextest run -p elzevir --test staff_profiles --test init`
  and `cargo nextest run -p elzevir-store --test koha_staff`.
