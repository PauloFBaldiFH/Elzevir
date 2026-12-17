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

## Next

1. Spec: `docs/specs/catalog/structural-inventory.md`, version 3 section.
2. Failing tests: `crates/elzevir-app/tests/import_keys_paths.rs`.
3. `keys::pass::discover` in `crates/elzevir-app/src/import/evidence/keys/paths.rs`.
4. Wire `Reader::Composite` in `import/inspection/mod.rs`.
5. Rerun `examples/key_scale.rs` for the composite reader and update
   `docs/evidence/import-v4/key-scale.md`.

## Decisions

- One `pass::analyze` from the child, then one per candidate parent member,
  in member order, reusing the same scratch. Buckets are removed after each
  analysis, so disk peaks at the spill limit, not a multiple of it.
- Pairs: the child's pairs first, then each candidate parent's pairs.
- Coverage merges every analysis. If any is incomplete, the whole result is
  incomplete, no pair is a candidate (ADR 0014, decision 4) and no path is
  reported.
- Witness: the earliest child row whose middle row has a complete key for
  the next comparison; the end row is the first target row with that key.
  Where version 2 answered, this is the same witness (its first matched row).
  Found by streaming: the first matched row first, and only when its middle
  key is blank, a join in memory-bounded chunks of child keys.
- More than 256 paths still refuses, as in version 2.

## Dead ends

None yet.

## How to check

```sh
cargo test --locked -p elzevir-app --test import_keys_paths --test import_keys_pass --test import_keys
cargo test --locked -p elzevir --test staff_import key
cargo xtask ci
```
