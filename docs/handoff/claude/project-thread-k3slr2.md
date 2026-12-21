# Handoff: W2-20 PR 3b (high holds choices)

**Goal:** the five `decreaseLoanHighHolds*` preferences as policy choices in the group
"Holds and loan period": migration 231, choice types `whole_number` and `option_set`,
resolution into `HighHoldsSettings` through `CirculationPolicy::high_holds`, Koha switch,
choices screen. Effect `stored_without_effect` W2-20 until PR 3c applies them at checkout.

**Done:** registry entries, xtask codegen for the two types, `ChoiceType` variants,
domain `IgnoredStatuses` (Copy set) and policy row/resolution, app `ChoiceValue::{WholeNumber,
OptionSet}` and `OptionSet`, Koha switch reading, store columns + migration 231 + rewind
headers, web form (number field, checkboxes), store tests
`crates/elzevir-store/tests/checkout_policy_choices/high_holds.rs` (pass).

**Next:** web save handler reads repeated `value` fields (checkboxes); web page test;
specs (policy-choices.md item 26, high-holds.md part b); checks; delete this file; open PR.

**Decisions:** set kept as bits over every name the set choices declare (`OptionSet`),
logged as names; stored as Koha's comma text in the choice's order. Whole numbers from
Koha: empty is 0, digits only, else not brought.

**How to check:** `cargo test -p elzevir-store --test checkout checkout_policy_choices`,
`cargo test -p elzevir-app circulation_settings`, `cargo xtask ci`.
