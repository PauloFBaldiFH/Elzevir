# Handoff: propose a recipe from a verified batch (step 4k)

## Goal

`recipe::propose::propose` builds a draft recipe from the batch's staged
members and the key discovery version 3 inventories: candidate pairs become
foreign keys, unique nonblank parent keys are offered as primary keys, and
every mapping decision is `pending`.

## Done

- `crates/elzevir-app/src/import/recipe/propose.rs` and
  `tests/import_recipe_propose.rs` (5 tests); spec updated.
- Stacked on `claude/import-recipe-convert` (PR 1050) for `Staged`.

## Next

1. Push, open the draft pull request (merge after PR 1050).
2. When PR 1050 drops its handoff file, merge its branch here again so
   `docs/handoff/claude/import-recipe-convert.md` is gone.
3. Remove this file before the pull request is marked ready.
4. Then: rehearsal (row counts, key violations), Staff review.

## Decisions

- Only `candidate` pairs write structure.
- One child key with candidates for several parents is listed
  (`several_parents`), never chosen.
- References past 64 per member are listed (`limit`).
- A primary key is written only by `Proposal::keep_primary`, for an offered
  key.

## Dead ends

- None.

## How to check

```sh
cargo test -p elzevir-app --test import_recipe_propose --test import_recipe --test import_recipe_convert
cargo xtask ci
```
