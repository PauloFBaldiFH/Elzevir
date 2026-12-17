# Handoff: Staff review of an import recipe (step 4k)

## Goal

Staff with source inventory permission paste or edit an import recipe on a
source set page and see its rehearsal: status, digest, row counts, key and
reference violations, whether step 4l may be offered, and the canonical
recipe, which they can edit and rehearse again.

## Done

- Stacked on `claude/import-recipe-batch` (PR 1054).

## Next

1. Template view `RecipeView`, route `/equipe/acervo/importar/{id}/receita`,
   handler in `elzevir-web/src/importing/recipes.rs`, Fluent messages in
   English and pt-BR next to the relation messages.
2. Staff test in `crates/elzevir/tests/staff_import.rs`.
3. Push, open the draft pull request (merge after PR 1054).
4. Remove this file before the pull request is marked ready.
5. Then, in a later pull request: per-column selects for the mapping and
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
