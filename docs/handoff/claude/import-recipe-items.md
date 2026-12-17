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
- Branch `claude/import-recipe-item-store` (stacked on the one above):
  Items on the subject member are written with their titles.
  `crates/elzevir-store/src/recipe_items.rs` reads `SeenItem` and
  `CodeLists`, decides with `ItemBatch`, and after the titles saves new
  Items per Instance with `CatalogCommand::SaveItems` and binds each new or
  matched Item in `item_origins` (system `tabular.key`). The page stamp
  becomes `recipe-catalog-v2` with the `ItemChoice`, what was read and the
  outcomes (pages without Items keep the v1 stamp). `Page::items`,
  `Review::items` (`ItemReview`), `Written::items_created/items_bound`,
  `WriteRequest::allow_missing_barcode` (still always `false` from the CLI
  and the web form). `Projector::new` now refuses only an item member.
  Tests in `crates/elzevir-store/tests/import_recipe_item_store.rs`.

- Branch `claude/import-recipe-item-member` (from `main` after #1123):
  a title carries all its copies (`ProjectedRow::items`, a `Vec`), and
  `Projector::window_with` asks a `copies` closure for each title of the
  window, ending the page before the title whose copies would pass
  `PAGE_ITEMS` (8,192); a title with more is kept without them,
  `too_many_items`, and refused (`Refusal::TooManyCopies`). A refused title
  is now listed with its reason (`Listed::reason`). A copy read from the
  item member keeps `ProjectedItem::lineage`, and the writer keeps it in
  `import_source_rows` under `ITEM_SYSTEM` (`tabular.item-key`).
  `ItemChoice::member_sha256` puts the item member digest in the stamp.
  `Projector::identity` is public for the index. Tests in
  `crates/elzevir-app/tests/import_recipe_item_pages.rs` and
  `crates/elzevir-store/tests/import_recipe_item_member_store.rs`.

## Next

4. Item member index: in `crates/elzevir/src/import_batches/`, read the
   item member once, group its rows by title into an index beside the
   batch (disk spill within the 1 GB of ADR 0014, member digest recorded,
   rebuilt when it differs), feed it to `Projector::window_with` from
   `recipe_window`, then lift the `ProjectionError::Items` refusal.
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
- `Projector::new` refuses a recipe whose Items are in a member of their
  own (`ProjectionError::Items`), so titles are never written without
  their copies. Remove that refusal when the item member is written.
- New Items are saved without automatic barcodes: an Item without a
  barcode passes only when staff accepted it, and then stays without one.
- Until step 5, the Staff form and the CLI cannot accept Items without a
  barcode, and Staff shows no Item counts; a refused Item row still blocks
  the page there.
- Projection keeps registry names as typed; the item row's refusals that
  need no catalog are `ProjectionError::Item` with an `ItemRowProblem`,
  the same checks the rehearsal counts as invalid.
- The index lookup is by the subject's 0-based data row, and the window
  checks that each copy's title is the row's identity
  (`ProjectionError::ItemIndex`), so a stale index refuses the page
  instead of moving copies.
- A copy's source row is an upsert on its primary key: an earlier import
  of the same identity on the same Instance, whose Item was deleted since,
  left a row that `item_origins` no longer has.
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
  --test import_recipe_item_projection --test import_recipe_item_write \
  --test import_recipe_item_pages
CARGO_INCREMENTAL=0 cargo test -p elzevir-store --test import_recipe_item_store \
  --test import_recipe_item_member_store --test import_recipe_write
CARGO_INCREMENTAL=0 cargo test -p elzevir --test import_recipe_cli
```
