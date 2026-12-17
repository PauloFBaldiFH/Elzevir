# Handoff: claude/import-recipe-preview

## Goal
Roadmap step 4l, third slice: decide what writing a recipe does to each row
(new, imported, differs, matched, refused) from what the catalog showed,
with no I/O. Stacked on `claude/import-recipe-project` (PR #1073).

## Done
- `crates/elzevir-app/src/import/recipe/write.rs`: `Choice` (rule, on
  match, default ISBN then ISSN then none), `Seen`, `Outcome`, `Refusal`,
  `classify`, `differences`, `Counts`.
- `Projector::targets` lists the written targets.
- Tests: `crates/elzevir-app/tests/import_recipe_write.rs`.

## Next
1. Store: read `Seen` for each row of a page (identity in
   `import_identities` with system `tabular.key`, stored record through
   `export::records_after`, candidates through `match_keys`), build the
   stamp, and add the writer command (records, identities, cursor in
   `import_catalog_cursors`). Check that a freshly written record reads
   back as `Imported`, not `Differs`.
2. CLI `--write` / `--approve` and the Staff step.
3. Search test by title and identifier.

## Decisions
- Values compare as sets per mapped target; targets outside the mapping
  never count. Non-literal statement values compare by their JSON.
- Without a rule, identifier candidates are ignored and the row is new.

## Dead ends
- Reusing the joint catalog page path (`elzevir-store/src/joint_catalog.rs`)
  does not fit: it needs MARC original evidence and the
  `relational.description` system.

## How to check
`cargo test -p elzevir-app --test import_recipe_write --test import_recipe_project`
and the checks in CLAUDE.md.
