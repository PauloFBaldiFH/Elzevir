# Handoff: key discovery scratch in the batch staging area (step 4j, PR B)

## Goal

Run the one-pass key engine (`keys::pass`, PR #1034) behind the `keys-*`
readers in the CLI and Staff, with the binary keeping its buckets in a
private `key-scratch` subdirectory of the batch (ADR 0014, decision 3).
Done means: the readers use `keys::pass`, the scratch counts against the
staging quota, it is removed at the end, by cleanup, by the next analysis
and at open after a crash, and every check passes.

## Done

- Branch `claude/import-keys-scratch-staging`, built on
  `claude/import-keys-one-pass` (PR #1034), so it carries that PR's commits
  until #1034 merges.
- `inspection::read_set_with` and `Request::read_set_with` take a
  `Spill { scratch, limit }`; the old entry points keep memory scratch.
- `crates/elzevir/src/import_batches/scratch.rs`: `KeyScratch`, `remove`,
  `size`, with unit tests (round trip, quota, crash leftover, privacy,
  sweep at open).
- `import_batches/mod.rs`: sweep at open while the relation lock is free,
  `spill_limit`, `clean` and `size` know the scratch.
- `staff_import.rs` asserts that no scratch remains after every reader ran.
- Spec bullet in `docs/specs/catalog/structural-inventory.md`.

## Next

1. Wait for CI on the PR; fix failures.
2. Delete this file in the last commit before the PR is marked ready.
3. Next 4j PR: `complete: false`, `dropped`, `nulls`, version 3 and bucket
   re-split.

## Decisions

- Scratch lives inside the batch directory, so the existing quota counting
  (`size`) covers it without a second accounting path.
- Sweep at open is best effort and skipped while `import-relations.lock`
  is held, because a live analysis owns its scratch.
- Reaching a budget still refuses (version 1 behaviour) until the
  incomplete-result PR.

## Dead ends

- None so far.

## How to check

```sh
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test -p elzevir-app --test import_keys --test import_keys_pass
cargo test -p elzevir --test staff_import
cargo test -p elzevir --bin elzevir import_batches
cargo xtask ci
```
