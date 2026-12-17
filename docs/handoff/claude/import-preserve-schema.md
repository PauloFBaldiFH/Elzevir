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

## Next

1. Writer (after `claude/import-preserve-project`): in `crates/elzevir-store/src/recipe_catalog.rs`,
   open or reuse the activity for the cursor, insert a source row for each
   `new` and `matched` row, end the activity on the member's last page,
   AdminMetadata on created Instances, `differs` reason from `row_sha256`.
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

## Dead ends

- None yet.

## How to check

```sh
cargo test -p elzevir-store
cargo xtask ci
```
