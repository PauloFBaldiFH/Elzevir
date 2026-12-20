# Handoff: W1-8a PR 3 (circulation_settings, command, ReturnBeforeExpiry)

**Goal:** migration 220 `circulation_settings`, `circulation_settings.{save,reset,migrate_koha}`
commands, the row in the single resolution (`Source::Institution`), ReturnBeforeExpiry
deciding checkout and renewal. Done when the full suite passes.

**Done:** domain `CirculationRow`, `resolve(file, row)`; store `policy::circulation_row`,
`WriteTx::circulation_policy()` fallible; app `circulation_settings.rs`; store
`circulation_settings.rs`; audit entity Settings id 3; tests
`crates/elzevir-store/tests/checkout_policy_choices/mod.rs`; spec items 12-16.

**Next:** full suite, xtask ci, delete this file, open PR ready. Then PR 4 (screen).

**How to check:** `cargo nextest run -p elzevir-store --test checkout checkout_policy_choices`.
