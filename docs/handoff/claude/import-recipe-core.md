# Handoff: import recipe core (step 4k)

## Goal

Implement version 1 of the executable import recipe
(`docs/specs/catalog/import-recipe.md`, ADR 0015): types, parsing with
limits, structural validation, canonical bytes and `recipe_sha256`, draft or
complete status, and the check against a batch's decoded headers. No batch
I/O, no rehearsal, no Staff page in this pull request.

## Done

- `crates/elzevir-app/src/import/recipe.rs` and `tests/import_recipe.rs`
  (9 tests).
- `evidence::keys::pass::VERSION` names key discovery version 3.
- Stacked on #1046 (spec) and #1045 (thesaurus, for `thesaurus::VERSION`).

## Next

1. Run every check in CLAUDE.md, then push and open a draft pull request.
2. Conversion from field plans, sheet profiles and junction plans.
3. Proposal from a verified member, rehearsal and the Staff review.
4. Remove this file before the pull request is marked ready.

## Decisions

- Duplicate JSON fields are refused by serde's derived deserializer.
- `check` takes headers already decoded by the caller with the recipe's
  reader, so the module stays free of batch I/O.

## Dead ends

None.

## How to check

```sh
cargo test -p elzevir-app --test import_recipe
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo xtask ci
```
