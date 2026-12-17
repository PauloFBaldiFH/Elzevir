# Handoff: claude/import-recipe-write-staff

## Goal

Phase 4l, staff slice (ADR 0016, recipe spec point 9): the staff screen
offers "Write to catalog" for an offerable recipe, shows the next page's
review (counts, differing and refused rows, sample titles), writes only when
the operator confirms that review's stamp, and offers the next page until the
member is done. Done when a staff test writes a fictional CSV through the
screen and every check in CLAUDE.md passes.

Stacked on PR #1081 (`claude/import-recipe-cli`), which adds
`BatchCommand::RecipeWrite` and the service.

## Done

- (nothing committed yet)

## Next

1. `RecipeWriteView` and `ImportView::RecipeWrite` in
   `elzevir-web-templates/src/staff_import.rs`, plus the template block.
2. Handler `recipes::write` and the route
   `POST /equipe/acervo/importar/{id}/receita/gravar`.
3. The write form on the recipe page when the recipe is offerable.
4. Fluent keys in English and pt-BR next to `import-recipe-*`.
5. Staff test; run fmt, clippy, `cargo xtask ci`, tests.
6. Delete this file before the pull request is marked ready.

## Decisions

- The form carries the canonical recipe, the matching pick
  (`default|isbn|issn|none`), the create-anyway checkbox and, to confirm,
  the stamp; the stamp covers all of them, as in the CLI.

## Dead ends

- None yet.

## How to check

```sh
cargo test -p elzevir --test staff_import recipe
```
