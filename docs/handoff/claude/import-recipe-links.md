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
  `crates/elzevir-app/tests/import_recipe_links.rs`. PR 1142.
- Branch `claude/import-recipe-links-rehearse` (on top of 1142): the
  rehearsal counts each link mapping (`Rehearsal.links`, module
  `rehearse/links.rs`; `rehearse.rs` moved to `rehearse/mod.rs` for the
  workspace's `mod.rs` lint). Spec point 5 gains the reason `unpaired`,
  point 8 the report fields. Tests:
  `crates/elzevir-app/tests/import_recipe_link_rehearsal.rs`.

## Next

1. Projection into `NewRecord.contributions`, `subjects` and
   `NewInstance.place`; `differs` on links. Remove
   `ProjectionError::LinksNotWritten` here.
2. Link index for N:1 and N:N, beside the item index.
3. CLI and Staff parts; search and MARC export tests. Delete this file in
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

- "A relator column value it cannot read" (spec point 8) is read as
  `unpaired`: a `kind`, `relator` or `identifier` cell whose values cannot
  be paired with the headings, or two headings in a row that gives one link.
  Any relator value can be kept as a term, so nothing else is unreadable.
- The rehearsal leaves the reason `heading` to the write preview, which is
  the step that reads the catalog.

## Dead ends

- None yet.

## How to check

```sh
cargo xtask ci
CARGO_INCREMENTAL=0 cargo test -p elzevir-app --test 'import_recipe*'
```
