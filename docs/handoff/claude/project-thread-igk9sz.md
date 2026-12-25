# Handoff: R-02, first part (lane 37)

- **Goal:** one rule for whose patrons a staff account sees (`staff-profiles.md`, item 42b), the permission `see_other_branch_patrons`, and the test over the staff routes.
- **Done:** specification, permission, migration (provisional number 353), rule in `patron_sight.rs` (app and store), gate in `elzevir-web/src/patron_sight.rs`, search, store tests.
- **Next:** route test in `crates/elzevir/tests/patron_boundary.rs`; snapshots; checks; take the migration number from the queue; open the pull request. Then part 2 (lists, pending work, SIP2) and part 3 (network choices and the switch).
- **Decisions:** searches never say that somebody is elsewhere; the address of a record names the branch; reports keep report branches as their only rule; commands read by barcode stay with the desk.
- **How to check:** `cargo test -p elzevir-store --test patron_sight`, `cargo test -p elzevir --test patron_boundary`.
