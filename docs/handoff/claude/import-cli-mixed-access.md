# Handoff: claude/import-cli-mixed-access

## Goal

Fix audit finding B-03 (`docs/evidence/import-v4/audit/part-b-findings.md`):
the CLI passes `mixed_access = true` for every operator, so a staff account
that Staff would refuse (disabled, or without cataloguing, patrons and
circulation) can stage, preview and inspect mixed source sets from the
terminal. Done when the CLI applies the same rule as Staff to existing
accounts, tests prove it, and the checks pass.

## Decisions

- Paulo, 2026-12-16 ("Pode, como hoje"): an operator ID with no staff
  account keeps CLI access, as for CLI registrations and catalog
  confirmations (`staff_profiles::check_actor`). Only existing accounts that
  are disabled or lack the permissions are refused. A data directory with no
  database yet has no accounts, so it is the same case.
- `mixed_permissions` also refuses disabled accounts (it ignored
  `disabled_staff`); this tightens the writer checks that reuse it.
- New tests live in their own file to avoid conflicts with PR #1023, which
  adds helpers to `crates/elzevir/tests/import_batch.rs`.

## Done

- Store `cli_mixed_import_access`, disabled check in `mixed_permissions`,
  CLI `execute` helper in `import_batch_cli.rs`, tests in
  `crates/elzevir/tests/import_cli_access.rs` (both fail without the fix),
  spec paragraph in `universal-import-v4.md`. See `git log`.

## Next

1. Full `cargo test -p elzevir-store -p elzevir` and `cargo xtask ci`.
2. Open the draft PR, then delete this file.

## Dead ends

- None yet.

## How to check

```sh
cargo test -p elzevir --test import_cli_access
cargo test -p elzevir-store
cargo fmt --all --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo xtask ci
```
