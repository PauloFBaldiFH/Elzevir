# Handoff: rehearse a recipe through a batch and the CLI (step 4k)

## Goal

`BatchCommand::Recipe` checks and rehearses an import recipe against a
reviewable source set; `elzevir import recipe` exposes it.

## Done

- `RecipeReview` and the command and reply variants in
  `elzevir-app/src/import/batches.rs`.
- `Batches::rehearse_recipe` in `elzevir/src/import_batches/relations.rs`,
  with two tests; service arm and CLI subcommand; spec line.
- Stacked on `claude/import-recipe-rehearsal` (PR 1053).

## Next

1. Push, open the draft pull request (merge after PR 1050, 1051, 1053).
2. After those drop their handoff files, merge their branches here again.
3. Remove this file before the pull request is marked ready.
4. Then: Staff screen to see and edit the recipe, and storing the canonical
   recipe in the batch directory.

## Decisions

- Recipe members are found by digest, in any order; a missing or repeated
  digest refuses.
- A set captured for patrons or authorities is refused, as mixed review does.
- Nothing is stored yet; storing comes with the Staff screen.

## Dead ends

- None.

## How to check

```sh
cargo test -p elzevir --bin elzevir import_batches::relations
cargo test -p elzevir-app --test import_recipe_rehearse
cargo xtask ci
```
