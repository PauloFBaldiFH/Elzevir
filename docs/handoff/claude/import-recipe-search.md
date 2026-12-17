# Handoff: claude/import-recipe-search

## Goal

Phase 4l, recipe spec point 10: records a recipe creates are indexed like
any catalog record and found by title and by identifier. Done when a test
writes a fictional CSV through the CLI, runs the indexer and finds each
record by its title and the first by its ISBN, and every check passes.

Stacked on PR #1082 (staff screen), which is stacked on #1081 (CLI).

## Done

- (nothing yet)

## Next

1. Test in `crates/elzevir/tests/import_recipe_cli.rs`.
2. Run the checks, push, open a draft pull request.
3. Delete this file before the pull request is marked ready.

## Decisions

- Creation goes through `CatalogCommand::AddRecord`, which queues the
  reindex effect, so the test checks that path end to end with
  `index_pending` and an in-memory Tantivy index.

## Dead ends

- None yet.

## How to check

```sh
cargo test -p elzevir --test import_recipe_cli
```
