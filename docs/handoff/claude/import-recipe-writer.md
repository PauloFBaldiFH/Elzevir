# Handoff: claude/import-recipe-writer

## Goal
Roadmap step 4l, fourth slice: review and write one page of a recipe to the
catalog (ADR 0016). Stacked on `claude/import-recipe-preview` (PR #1075).

## Done
- `elzevir-store/src/recipe_catalog.rs`: `review_recipe_page` reads what the
  catalog shows for each row (identity in `import_identities` with system
  `tabular.key`, stored record through `export::records_after`, candidates
  through `match_keys`) and returns a `Review` and a stamped `Page`.
  `write` repeats the reading in the write transaction, refuses a stale
  stamp or a page with a refused row, creates records, binds identities and
  advances the cursor in `import_catalog_cursors`.
- `WriteCommand::ImportRecipe` and `WriteOutput::RecipeImported`.
- `import_registrations` moved out of `dispatch` to keep it under the
  function length limit.
- Tests: `crates/elzevir-store/tests/import_recipe_write.rs`.

## Next
1. Service, CLI (`elzevir import recipe --write`, `--approve STAMP`) and
   the Staff "Write to catalog" step, with Fluent EN and pt-BR.
2. Search test by title and identifier after writing.

## Decisions
- Reading and writing share `observe`, so the stamp covers exactly what the
  writer decides from.
- A page with any refused row cannot be confirmed; the operator chooses no
  matching to write those rows as new.

## Dead ends
- See the preview handoff: the joint catalog page path needs MARC evidence.

## How to check
`cargo test -p elzevir-store --test import_recipe_write` and the checks in
CLAUDE.md.
