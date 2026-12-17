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

- Branch `claude/import-recipe-items-spec` (PR #1111): ADR 0018 marked
  accepted, specification for version 2 and "Writing items".
- Branch `claude/import-recipe-v2` (stacked on #1111): recipe version 2
  parse, serialize and validate (`ItemMapping`, `ItemProblem`,
  `item_targets`, `Recipe::has_items`); tests in
  `crates/elzevir-app/tests/import_recipe_items.rs`.
- Branch `claude/import-recipe-item-rehearsal` (stacked on the one above):
  the rehearsal counts item rows (`Rehearsal::items`, `ItemCount`) with the
  checks that need no catalog (one value per field, price as money), reads
  the item member's `preserve` columns for personal data
  (`PersonalColumn::member` is new), and a sheet profile's Item targets now
  convert to a version 2 recipe. Tests in
  `crates/elzevir-app/tests/import_recipe_item_rehearsal.rs` and
  `import_recipe_convert.rs`.
- Branch `claude/import-recipe-item-projection` (stacked on the one
  above): `Projector::compile` reads recipes with Items (`new` still
  refuses them); a subject row carries `ProjectedRow::item` under the
  title's identity; `ItemProjector` (from `Projector::item_member`) turns
  item member rows into `ItemRow` with the title's `external_id`, the
  item's own key, its digest and preserved cells. Item fields keep the
  library's words (`ProjectedItem::fields`). Item targets are left out of
  `Projector::targets`. Tests in
  `crates/elzevir-app/tests/import_recipe_item_projection.rs`.

- Branch `claude/import-recipe-item-write` (stacked on the one above):
  pure Item outcomes in `import/recipe/item_write.rs` (`ItemBatch::classify`
  resolves names with the sheet form's `resolve_item`, then decides `new`,
  `imported`, `differs`, `matched` or `refused` from `SeenItem` and the
  title's `Title`), `ItemCounts`, and `Projector::item_fields`. Tests in
  `crates/elzevir-app/tests/import_recipe_item_write.rs`.

## Next

4. Write, in the store and service: read `SeenItem` for each item row
   (`item_origins` with system `tabular.key`, then `items.barcode`) and
   `CodeLists` in the preview and again in the writer; feed
   `ItemBatch::classify` with each title's `Title`; item outcomes and
   pages of 1,024 titles and 8,192 Items, barcode choice in the stamp,
   grouping index for the item member, preserved item cells
   (`tabular.item-key`).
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
- Until step 4 lands, `Projector::new` refuses a recipe with Items
  (`ProjectionError::Items`), so titles are never written without their
  copies. Remove that refusal when the write handles Items.
- Projection keeps registry names as typed; the item row's refusals that
  need no catalog are `ProjectionError::Item` with an `ItemRowProblem`,
  the same checks the rehearsal counts as invalid.
- An item identity repeated in the batch refuses the later row
  (`ItemRefusal::RepeatedIdentity`), so the page cannot be confirmed, as a
  refused item row blocks it (spec point 4).
- A refused Item row keeps the sheet form's reason as text
  (`ItemRefusal::Field::detail`), since `CellReason` has no serialization.
- `description_names` reads Item targets as `preserve`, so the subject
  rehearsal of a version 2 recipe still checks the description; Item cells
  are checked by the item rehearsal (step 2).

## Dead ends

- None yet.

## How to check

```sh
cargo fmt --all --check
cargo xtask ci
CARGO_INCREMENTAL=0 cargo test -p elzevir-app --test import_recipe_items \
  --test import_recipe --test import_recipe_rehearse --test import_recipe_project \
  --test import_recipe_item_rehearsal --test import_recipe_convert \
  --test import_recipe_item_projection --test import_recipe_item_write
```
