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

- View, template, handler, route, Fluent keys (en, pt-BR), spec point 9 and
  the staff test `staff_reviews_then_writes_a_recipe_page_with_the_session_actor`
  (see `git log`).

## Next

1. Next slice: a search test by title and by identifier after writing
   (spec point 10).
2. Delete this file before the pull request is marked ready.

## Decisions

- The form carries the canonical recipe, the matching pick
  (`default|isbn|issn|none`), the create-anyway checkbox and, to confirm,
  the stamp; the stamp covers all of them, as in the CLI.

## Dead ends

- None yet.

## How to check

```sh
cargo test -p elzevir --test staff_import recipe
cargo test -p elzevir --test import_recipe_cli
```
