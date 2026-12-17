# Handoff: choose each column's destination on the recipe review (step 4k)

## Goal

The Staff recipe review lists each subject column with its header and a
destination field (pending, preserve or a native target), so staff change
the mapping without editing JSON.

## Done

- Stacked on `claude/import-recipe-store` (PR 1058).
- `RecipeView.columns` and `targets`, a destinations form beside the text
  form, the handler reads the form once (`target-N` replaces position N; a
  repeated or unknown field refuses), Fluent messages, spec line, test.

## Next

1. Push, open the draft pull request (merge after PR 1058).
2. Remove this file before the pull request is marked ready.
3. Then: phase 4l, after the 4k pull requests merge.

## Decisions

- Two forms: destinations post the canonical recipe hidden; the text form
  posts only the edited text, so the two never override each other.

## Dead ends

- None.

## How to check

```sh
cargo test -p elzevir --test staff_import recipe
cargo xtask ci
```
