# Handoff: ISMN detector (roadmap step 4o, inference only)

## Goal

Add an ISMN hypothesis to the identifier evidence under the ADR 0013
contract, as detector definition `identifiers-4`. Inference only: the
hypothesis is reported, but ISMN is not yet a destination that a field
review or a recipe can choose, because how Elzevir stores an ISMN is a
domain rule that Paulo has not given yet (roadmap step 4o, part D).

Done when the spec describes `identifiers-4`, the evidence reports an
ISMN hypothesis for 979-0 and legacy M- values, the tests cover the
features, and every check in CLAUDE.md passes.

## Done

- Branch created from `origin/main`.

## Next

1. Spec: `docs/specs/catalog/structural-inventory.md`, definition
   `identifiers-4`.
2. Code: `crates/elzevir-app/src/import/evidence/` (new `ismn.rs`, hypothesis
   in `identifiers.rs`, accumulator fields in `mod.rs`, definition and
   features in `detectors.rs`).
3. Tests: `crates/elzevir-app/tests/import_evidence.rs` and unit tests.
4. Checks, push, PR as draft.

## Decisions

- ISMN is reported as a hypothesis only. No `Scheme::Ismn`, no header
  target, no candidate, so no recipe can write an ISMN before the storage
  rule exists.
- The ISMN heading is read from the label directly (`ismn` after folding),
  not through the thesaurus, so it never becomes a candidate.
- The legacy ten-character form `M` plus nine digits is converted to
  `9790` plus the same nine digits; ISO 10957 keeps the check digit.

## Dead ends

None yet.

## How to check

```sh
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
CARGO_INCREMENTAL=0 cargo test -p elzevir-app --test import_evidence
cargo xtask ci
```
