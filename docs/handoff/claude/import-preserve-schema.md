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
- Branch `claude/import-preserve-lineage` (stacked on the project
  branch): created Instances get a `bf:adminMetadata` from
  `Lineage::admin_metadata`, and a `differs` row carries `Change`
  (`edited_in_elzevir` or `changed_in_source`) from the stored
  `row_sha256`; the Staff review shows it in a "What changed" column.
- Branch `claude/import-preserve-review` (stacked on the lineage branch):
  `Review.preserved` lists each `preserve` header with the non-blank cells
  that `new` and `matched` rows keep (`Review::list_preserved` adds the
  empty ones in column order); the Staff review shows it as a table.
- Branch `claude/import-preserve-personal` (stacked on the review
  branch): detector definition `identifiers-3` adds
  `evidence/personal.rs` (e-mail, CPF, phone; ISBN and ISSN excluded);
  `Rehearsal.personal` names each `preserve` column whose personal cells
  are more than half of its non-blank cells, and blocks `offerable()`;
  the Staff rehearsal lists them by position and header.
- Branch `claude/import-preserve-panel` (stacked on the personal branch):
  `HistoryReader::import_origin` (default empty; the store reads
  `import_source_rows` with their activity and staff login) and
  `GET /equipe/acervo/instancia/{id}/origem`, shown as an "Import origin"
  box beside History in the record toolbar.
- Branch `claude/import-preserve-export` (stacked on the panel branch):
  `RecordSource::preserved_cells` (default none; the store reads every
  source row, newest import first) feeds the staff `Additions`, which
  append one `887` per cell (`export/preserved.rs`, `$2 elzevir-import`)
  to MARC21 and MARCXML, never to UNIMARC or `marc_record`. The web
  downloads drop them without the cataloguing permission
  (`Addressed::without_preserved`). Store test
  `staff_exports_write_preserved_cells_and_lineage_and_public_ones_leave_them_out`
  covers MARC, MARCXML, UNIMARC, public, RDF and the round trip.
- Branch `claude/import-preserve-quota` (stacked on the export branch):
  `Batches::usage` counts every staged batch for the 16 GiB library
  ceiling and only the batches whose manifest names the operator for the
  10-batch and 4 GiB limits (`Usage::room_for_a_batch` names the limit
  it refuses). The `import_batch` count test now proves another operator
  can still stage.

- Branch `claude/import-preserve-retention` (stacked on the quota branch):
  `[import]` in `elzevir.toml` (`import_config.rs`), `Batches::expired`
  (`import_batches/expiry.rs`, last activity from the manifest and stored
  recipe write times), `import_service::remove_expired` and the daily run
  `import_expiry_run.rs` started beside the other background runs.

- Branch `claude/import-preserve-removal-date` (stacked on the retention
  branch): `BatchSummary::removal`, filled by `Batches::summary` once
  `Batches::show_removal` is set from `WebImports::retention`; shown on
  the draft page, the source set page and the batch list
  (`import-removal` in both languages). The review snapshot masks the
  date (`mask_removal` in `tests/staff_import.rs`).

- Branch `claude/import-preserve-library-batches` (42ca1059, stacked on the removal
  date branch): `BatchCommand::Library` and `LibraryCancel`, run by
  `import_service/library.rs` before the operator's batches are opened
  (the lock on `imports/.lock` conflicts even within one process);
  `WriteCommand::CancelImportBatch` writes only its audit entry
  (`import.batch_cancelled`, `AuditPayload::ImportBatch`); the Staff page
  is `elzevir-web/src/importing/library.rs`.

## Next

1. Paulo chose to create the `ignore` target (2026-12-17): add it to
   `validate_mapping`, `DescriptionMapping::compile` and the projector,
   map a sheet plan's `ignore` to it in `convert.rs`, and change the
   Staff hint and the recipe spec.
2. Delete this file in the last pull request of the chain.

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

- The import AdminMetadata keeps its `bf:identifiedBy` inside
  `bf:derivedFrom`, so the MARC export never reads the external id as
  `001`. Checked in the export step: it leaves Leader/18 at `i`, which a
  new record has anyway, and writes no MARC21 field, so public MARC never
  carries it; only the staff RDF and the staff forms show it.
- A MARC import keeps an `887` in the stored source and creates no source
  row (the spec defines no activity or key for a MARC import); the export
  skips a cell the record already carries, so it is never doubled.
- `Within` (the MARCXML kept of a deleted Instance) gives no preserved
  cells, since they go with the Instance (point 9). Not tested apart: it is
  the trait's default.

- Phone digits count the bracketed area code, so `(0378) 5955` is read as
  the ISSN it is and never as a phone. Cells are read as the recipe keeps
  them (`present`: trimmed when the column trims, missing tokens blank).

- The panel's read is a default method on `HistoryReader` rather than a
  new `StaffPorts` field, so the dozen test and bench constructors of
  `StaffPorts` stay untouched.

## Dead ends

- None yet.

## How to check

```sh
cargo test -p elzevir-store
cargo xtask ci
```
