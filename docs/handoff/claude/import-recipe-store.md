# Handoff: keep the rehearsed recipe in the batch (step 4k)

## Goal

Each recipe that passes its check and rehearsal is kept, in canonical form,
in the batch's private directory; Staff with import permission download it;
cleanup removes it with the batch.

## Done

- Stacked on `claude/import-recipe-staff` (PR 1056).
- `recipe.json` and `recipe.next` in `import_batches`: written under the
  analysis lock after the rehearsal, counted in the batch size, removed by
  cleanup; `Batches::stored_recipe` refuses a file that is not canonical.
- `BatchCommand::StoredRecipe` and its reply, the service arm, the CLI
  print arm, `GET /equipe/acervo/importar/{id}/receita` and a download link
  on the review page; spec "Where recipes live".
- Tests: `the_last_rehearsed_recipe_is_kept_and_removed_with_the_batch` and
  the download part of `staff_recipe_rehearsal_checks_permission_and_shows_no_cell_values`.

## Next

1. Push, open the draft pull request (merge after PR 1056).
2. Remove this file before the pull request is marked ready.
3. Then: per-column selects for the mapping on the review page.

## Decisions

- The stored recipe is the last one rehearsed; there is no separate save
  button, so CLI and Staff behave the same.
- Quota: the new bytes must fit the batch's available space plus the bytes
  of the recipe they replace.

## Dead ends

- The batch size check whitelists file names; the recipe files had to be
  added there, or every later batch command refused the batch.

## How to check

```sh
cargo test -p elzevir --bin elzevir import_batches
cargo test -p elzevir --test staff_import recipe
cargo xtask ci
```
