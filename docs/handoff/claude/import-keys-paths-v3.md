# Handoff: key paths in one pass (step 4j)

## Goal

Move the `composite-*` readers (key discovery with one-hop paths) from the
in-memory version 2 engine to the one-pass engine of ADR 0014, so they
answer at scale with version 3 (`complete`, `dropped`, `nulls`, `weights`)
instead of refusing. Done when the readers run `keys::pass::discover`, the
spec says so, tests prove the paths against an independent reference and
against version 2 where both answer, and the scale table is rerun.

The `roles-*` readers (junctions) are a separate, later PR.

## Done

- Branch created from `origin/main` at b855f607.
- Spec in `docs/specs/catalog/structural-inventory.md` (version 3 section).
- `keys::pass::discover` in `keys/paths.rs`, tests in
  `tests/import_keys_paths.rs` (11 pass), `Reader::Composite` wired.
- Version 2 expectations in `tests/import_keys.rs` and
  `crates/elzevir/tests/staff_import.rs` moved to version 3.

## Next

1. Run every check and push.
2. Rerun `examples/key_scale.rs` for the composite reader and update
   `docs/evidence/import-v4/key-scale.md`.

## Decisions

- One `pass::analyze` from the child, then one per candidate parent member,
  in member order, reusing the same scratch. Buckets are removed after each
  analysis, so disk peaks at the spill limit, not a multiple of it.
- Pairs: the child's pairs first, then each candidate parent's pairs.
- Coverage merges every analysis. If any is incomplete, the whole result is
  incomplete, no pair is a candidate (ADR 0014, decision 4) and no path is
  reported.
- Witness: the first match of the first comparison and the first target
  row with the middle row's onward key, as in version 2. A candidate has no
  blank child key and no orphan (`Pair::assess`), so that key always exists.
  Middle and target members are streamed once each for all their paths.
- More than 256 paths still refuses, as in version 2.

## Dead ends

- A chunked join to find a later child row when the middle row's onward
  key is blank: unreachable, because a blank child key makes a pair
  ambiguous. Removed.

## How to check

```sh
cargo test --locked -p elzevir-app --test import_keys_paths --test import_keys_pass --test import_keys
cargo test --locked -p elzevir --test staff_import key
cargo xtask ci
```
