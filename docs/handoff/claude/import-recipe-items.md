# Handoff: import recipe, step 4n increment 1 (Items)

## Goal

Roadmap step 4n, increment 1, of the universal import v4 track (doc 03):
a version 2 recipe writes Items with their titles. ADR 0018 was accepted
by Paulo on 2026-12-17. The specification is
`docs/specs/catalog/import-recipe.md`, section "Writing items" and the
version 2 paragraphs under "Document" and "Checking a recipe". Done means
CLI and Staff write the same Items for the same recipe, re-import creates
no duplicates, and Items are found by barcode.

## Done

- Branch `claude/import-recipe-items-spec`: ADR 0018 marked accepted,
  specification for version 2 and "Writing items".

## Next

1. Recipe version 2: parse and serialize `Item.catalog.*` targets in
   `mapping.columns` and `mapping.items`; checks of the specification.
2. Rehearsal of the item member (valid, invalid, blank rows; foreign key
   references); sheet profile conversion keeps Item targets.
3. Projection of item rows through the sheet item code (`Draft` Item
   fields, `resolve_item`), with registries read in the write preview.
4. Write: identities in `item_origins`, outcomes, pages of 1,024 titles and
   8,192 Items, barcode choice in the stamp, grouping index for the item
   member, preserved item cells (`tabular.item-key`).
5. CLI `--without-barcode`, Staff "Items" part and write step counts.
6. Search test by barcode; delete this file in the last pull request.

## Decisions

- Item targets of the subject member live in `mapping.columns`;
  `mapping.items` always names another member (spec refinement of
  ADR 0018, so no column has two decisions).
- A version 2 recipe without Item targets is refused, so version 1 recipes
  keep their bytes and digest.
- Names of branches, policies, locations and collections are resolved only
  by the write preview, not by the rehearsal (the rehearsal reads no
  catalog).

## Dead ends

- None yet.

## How to check

```sh
cargo fmt --all --check
cargo xtask ci
```
