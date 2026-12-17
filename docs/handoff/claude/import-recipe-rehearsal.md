# Handoff: rehearse a recipe (step 4k)

## Goal

`recipe::rehearse::rehearse` reads each needed member once, checks the
subject rows of a complete recipe with the native description checks, and
counts blank and duplicate primary keys and blank and unresolved references.
`Rehearsal::offerable` says whether step 4l may take it.

## Done

- `crates/elzevir-app/src/import/recipe/rehearse.rs`,
  `tests/import_recipe_rehearse.rs` (6 tests); spec updated.
- `DescriptionMapping::accepts_values` in `sheet.rs` for split cells;
  `accepts` delegates to it unchanged.
- Stacked on `claude/import-recipe-propose` (PR 1051), which is on PR 1050.

## Next

1. Push, open the draft pull request (merge after PR 1050 and PR 1051).
2. After those drop their handoff files, merge their branches here again.
3. Remove this file before the pull request is marked ready.
4. Then: Staff review of the recipe.

## Decisions

- Blank references are counted and allowed (optional links); blank primary
  keys are violations.
- Key tuples are 128-bit SHA-256 prefixes in memory, bounded at 16 million;
  past it the rehearsal refuses instead of reporting in part.
- A draft's subject rows are counted as blank or not, but never checked.

## Dead ends

- None.

## How to check

```sh
cargo test -p elzevir-app --test import_recipe_rehearse --test import_recipe_propose --test import_recipe --test import_recipe_convert
cargo test -p elzevir-app
cargo xtask ci
```
