# Handoff: claude/import-recipe-project

## Goal
Roadmap step 4l, second slice: project each subject row of a complete recipe
into the native record the rehearsal checked, with its `tabular.key`
identity. Stacked on `claude/import-recipe-write-spec` (PR #1071). Done when
`Projector` and its tests are in a draft PR with all checks passing.

## Done
- `DescriptionMapping::record` in `sheet.rs`; `accepts_values` now calls it,
  so rehearsal and writing share one check.
- `crates/elzevir-app/src/import/recipe/project.rs`: `Projector`,
  `ProjectedRow`, `ProjectionError`, `SYSTEM = "tabular.key"`.
- Tests: `crates/elzevir-app/tests/import_recipe_project.rs`.

## Next
1. Preview outcomes (new, imported, differs, matched, refused) and counts,
   reading `import_identities` and identifier candidates.
2. Writer confirmation in pages of 1,024 with the cursor and stamp.
3. CLI `--write` / `--approve` and the Staff step.
4. Search test by title and identifier.

## Decisions
- Rows whose cells are all missing project to `None` (blank, never written).
- The external id is `serde_json` of `[[header, value], ...]` in key order.

## Dead ends
None.

## How to check
`cargo test -p elzevir-app --test import_recipe_project --test import_recipe_rehearse`
and the checks in CLAUDE.md.
