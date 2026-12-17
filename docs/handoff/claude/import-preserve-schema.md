# Handoff: claude/import-preserve-schema (and claude/import-preserve-project)

## Goal

Roadmap step 4m, part 1: migration 196 adds `import_activities` and
`import_source_rows` (spec `docs/specs/catalog/import-recipe.md`,
"Keeping preserved cells and lineage", points 9 and 12; ADR 0017,
accepted). Done when the tables, their indexes and trigger, the digest
exclusion list, the rewind files and a schema test are in, with every
check passing. Nothing writes to the tables yet.

## Done

- Branch from `claude/import-preserve-adr` (spec and accepted ADR).
- Migration `crates/elzevir-store/src/import_lineage.sql`, listed last in
  `MIGRATIONS`; digest exclusion list; rewind files and `tests/backup.rs`
  drop both tables; schema test
  `migration_196_keeps_import_lineage_as_long_as_the_record`.
- Removed `docs/handoff/claude/import-preserve-adr.md`.
- Branch `claude/import-preserve-project` (stacked on this one): each
  `ProjectedRow` carries `row_sha256` (JSON array of every cell, untrimmed)
  and `preserved` (non-blank `preserve` cells as `[header, value]`).
- Same branch: the recipe writer keeps lineage. `Page` carries a
  `Lineage` (kind, member and recipe digests, engine JSON, time) built in
  `crates/elzevir/src/import_service/recipe_write.rs`;
  `crates/elzevir-store/src/recipe_lineage.rs` opens or reuses the
  cursor's activity, keeps a source row for each `new` and `matched` row,
  and ends the activity on the member's last page (removed when it kept no
  row). Store test `each_page_keeps_its_source_rows_under_one_activity`.

## Next

1. Next branch: AdminMetadata on created Instances and the `differs`
   reason from `row_sha256` (spec points 3 to 5).
2. Personal-data detector, staff panel, MARC 887 export, retention and
   per-operator quota, each its own pull request.
3. Delete this file in the last pull request of the chain.

## Decisions

- `import_source_rows` keeps `origin` itself (key mirrors
  `import_identities`), so a re-import finds the stored digest without a
  join.
- The trigger removes an activity only once it has ended; an open activity
  stays for its next page. The writer deletes an ended activity that wrote
  no rows.
- `staff_id` is `ON DELETE SET NULL`, so removing an account keeps lineage.
- The page's time comes from the service (`jiff::Timestamp::now()` at the
  boundary), not from the store, so tests pass a fixed time.
- The lineage writer lives in the sibling file `recipe_lineage.rs` with
  `#[path]`, since a `recipe_catalog/` directory beside `recipe_catalog.rs`
  is denied by `self_named_module_files`.

## Dead ends

- None yet.

## How to check

```sh
cargo test -p elzevir-store
cargo xtask ci
```
