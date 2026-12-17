# Handoff: claude/import-recipe-cli

## Goal
Roadmap step 4l, fifth slice: review and confirm recipe pages from the
CLI (spec `import-recipe.md`, Writing a recipe, point 8). Stacked on
`claude/import-recipe-writer` (PR #1079). Removes the handoff files of the
earlier 4l slices, which reached `main` when their pull requests merged.

## Done
- `Projector::window` reads one page of the subject member (up to
  `PAGE_ROWS`) and counts the whole member.
- `Batches::recipe_window` rehearses the recipe again, refuses one that is
  not offerable and reads the window; `rehearse_members` is shared with the
  rehearsal.
- `import_service/recipe_write.rs`: cursor selection over batch,
  `recipe_sha256` and choice; page stamp over actor, batch, revision,
  recipe, member digest and the store's evidence stamp; the batch keeps the
  stamp like the other reviews.
- `BatchCommand::RecipeWrite`, `BatchReply::RecipeWrite`, and the CLI flags
  `--write`, `--approve`, `--match`, `--create-anyway`.
- Tests: `crates/elzevir/tests/import_recipe_cli.rs`, window tests in
  `crates/elzevir-app/tests/import_recipe_project.rs`.

## Next
1. Staff "Write to catalog" step on the recipe page, with Fluent EN and
   pt-BR.
2. Search test by title and identifier after writing.

## Decisions
- A review after the last page is refused (the window lies outside the
  member) rather than shown as empty.
- `--create-anyway` without `--match` keeps the default rule.

## How to check
`cargo test -p elzevir --test import_recipe_cli` and
`cargo test -p elzevir-app --test import_recipe_project`, then the checks in
CLAUDE.md.
