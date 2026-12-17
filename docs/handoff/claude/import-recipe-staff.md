# Handoff: Staff review of an import recipe (step 4k)

## Goal

Staff with source inventory permission paste or edit an import recipe on a
source set page and see its rehearsal: status, digest, row counts, key and
reference violations, whether step 4l may be offered, and the canonical
recipe, which they can edit and rehearse again.

## Done

- Stacked on `claude/import-recipe-batch` (PR 1054).
- `RecipeView` and the template section, route `/receita` with
  `importing/recipes.rs`, Fluent messages in both languages, spec line,
  and the test `staff_recipe_rehearsal_checks_permission_and_shows_no_cell_values`.

## Next

1. Push, open the draft pull request (merge after PR 1054).
2. Remove this file before the pull request is marked ready.
3. Then, in a later pull request: per-column selects for the mapping and
   storing the canonical recipe in the batch directory with a download.

## Decisions

- Editing is the canonical JSON in a text area for now; it is the same file
  the CLI accepts, so both write the same bytes.
- Nothing is stored yet.

## Dead ends

- None.

## How to check

```sh
cargo test -p elzevir --test staff_import recipe
cargo xtask ci
```
