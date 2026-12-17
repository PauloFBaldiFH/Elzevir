# Handoff: import recipe links by role (step 4n, increment 2)

## Goal

Write contributions, subjects and places of publication from an import
recipe (ADR 0019), on the subject member, through an N:1 authority member,
or through an N:N junction. Done when the spec section "Writing links",
the code, CLI, Staff, search test and MARC export test are merged.

## Done

- Branch `claude/import-recipe-links-adr`: ADR 0019, proposed.

## Next

1. Wait for Paulo's approval of ADR 0019 (a merge alone is not approval).
2. Mark the ADR accepted and add "Writing links" to
   `docs/specs/catalog/import-recipe.md`.
3. Recipe version 3 parsing and validation of `mapping.links`.
4. Rehearsal counts per link mapping.
5. Projection into `NewRecord.contributions`, `subjects` and
   `NewInstance.place`; `differs` on links.
6. Link index for N:1 and N:N, beside the item index.
7. CLI and Staff parts; search and MARC export tests. Delete this file in
   the last pull request.

## Decisions

- Heading resolution reuses the store path every import uses
  (`link_contributions_at_from`, `link_subjects_at_from`); nothing new
  matches headings.
- Agent kind codes of a source live in the recipe's value map, never in
  the core.

## Dead ends

- None yet.

## How to check

```sh
cargo xtask ci
```
