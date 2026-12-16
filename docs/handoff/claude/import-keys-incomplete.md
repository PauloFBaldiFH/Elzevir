# Handoff: incomplete key inventories, version 3 (step 4j, PR C)

## Goal

ADR 0014, decisions 4 and 5, for the `keys-*` readers: version 3 with
`complete`, `dropped` and `nulls: "never_equal"`. A member that would pass
the spill or pair budget is left out whole instead of refusing, and no pair
in an incomplete result is a `candidate`. Staff shows how many files were
left out.

## Done

- Branch `claude/import-keys-incomplete`, built on
  `claude/import-keys-scratch-staging` (PR #1035), which is built on
  `claude/import-keys-one-pass` (PR #1034).
- `keys::Coverage`, `Dropped`, `Budget`, `Nulls`; `Inventory.coverage` is
  `None` for versions 1 and 2, so their JSON is unchanged.
- `keys::pass::analyze` reports version 3 and leaves members out.
- Tests in `tests/import_keys_pass.rs` and `tests/import_keys.rs`; a web
  unit test for the Staff count; Fluent `import-keys-dropped` in both
  languages; spec bullets.

## Next

1. Wait for CI; fix failures.
2. Delete this file in the last commit before the PR is marked ready.
3. Next PR: split a bucket over `BUCKET_BYTES` again by later hash bits, a
   bounded number of times, needing a chunked read in the scratch port.

## Decisions

- Granularity is the whole member, so every reported count stays exact.
  Records already spilled by a left-out member are ignored when grouping,
  because the member keeps no profile.
- Later members that fit are still compared; if the child is left out,
  every peer is listed as left out with the spill budget.
- A bucket over its memory budget still refuses until re-split lands.
- Changed expectation: `import_keys.rs` used to expect a refusal for 46 ×
  46 columns; it now expects an incomplete result. `composite-*` still
  refuses there.

## Dead ends

- None so far.

## How to check

```sh
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test -p elzevir-app --test import_keys --test import_keys_pass
cargo test -p elzevir-web --lib importing::inspection
cargo test -p elzevir --test staff_import
cargo xtask ci
```
