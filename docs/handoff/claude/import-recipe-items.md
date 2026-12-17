# Handoff: import recipe, step 4n (widen)

## Goal

Roadmap step 4n of the universal import v4 track (doc 03): increment 1,
Items and 1:N relations; then increment 2, N:N and authorities by role;
then increment 3, patrons behind the permission boundary. Each increment
starts with an ADR that Paulo approves before any code. Done means each
increment's exit tests pass in CLI and Staff.

## Done

- ADR 0018 (Items from an import recipe) proposed on branch
  `claude/import-recipe-widen`, waiting for Paulo.

## Next

1. Wait for Paulo's answer on ADR 0018. Do not write code before it.
2. Once accepted: mark the ADR accepted, add "Writing items" to
   `docs/specs/catalog/import-recipe.md`.
3. Recipe version 2 with `mapping.items` (parse, canonical form, check).
4. Rehearsal and projection of item rows through the sheet item rules.
5. Write: item identities in `item_origins`, outcomes, pages of 1,024
   titles and 8,192 Items, grouping index for the item member.
6. Preserved item cells under the Instance (`tabular.item-key`).
7. CLI and Staff screens; search test by barcode.

## Decisions

- Step 4m ended with PR #1106 (`ignore` target), which removed the 4m
  handoff file.

## Dead ends

- None yet.

## How to check

```sh
cargo fmt --all --check
cargo xtask ci
```
