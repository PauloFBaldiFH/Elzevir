# Handoff: import recipe links by role (step 4n, increment 2)

## Goal

Write contributions, subjects and places of publication from an import
recipe (ADR 0019), on the subject member, through an N:1 authority member,
or through an N:N junction. Done when the spec section "Writing links",
the code, CLI, Staff, search test and MARC export test are merged.

## Done

- PR 1133 (merged): ADR 0019, proposed.
- Paulo approved ADR 0019 on 2026-12-17 21:32Z, in the main chat.
- PR 1141 (`claude/import-recipe-links-spec`): ADR accepted, spec section
  "Writing links".
- Branch `claude/import-recipe-links-parse` (on top of 1141): `mapping.links`
  parsed and validated in `crates/elzevir-app/src/import/recipe/links.rs`,
  decision `link`, `Status::Draft` for a subject mapping without a
  thesaurus; `Projector::new` refuses a recipe with links
  (`ProjectionError::LinksNotWritten`) until step 3 below lands. Tests:
  `crates/elzevir-app/tests/import_recipe_links.rs`.

## Next

1. Rehearsal counts per link mapping.
2. Projection into `NewRecord.contributions`, `subjects` and
   `NewInstance.place`; `differs` on links. Remove
   `ProjectionError::LinksNotWritten` here.
3. Link index for N:1 and N:N, beside the item index.
4. CLI and Staff parts; search and MARC export tests. Delete this file in
   the last pull request.

## Decisions

- Heading resolution reuses the store path every import uses
  (`link_contributions_at_from`, `link_subjects_at_from`); nothing new
  matches headings.
- Agent kind codes of a source live in the recipe's value map, never in
  the core.
- A subject column used by a link mapping takes the new decision `link`,
  so `ignore` keeps its meaning (left out of everything).
- Column references in a mapping are `{"member", "column"}` pairs, on
  `member` or `via`, so relators on junction rows need no extra field.
- Orphan junction rows refuse the title or page, like orphan item rows;
  revisit only if Paulo asks.

## Dead ends

- None yet.

## How to check

```sh
cargo xtask ci
CARGO_INCREMENTAL=0 cargo test -p elzevir-app --test 'import_recipe*'
```
