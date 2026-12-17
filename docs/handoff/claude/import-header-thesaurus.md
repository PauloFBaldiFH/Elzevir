# Handoff: one header thesaurus (step 4k, ADR 0015 decision 8)

## Goal

Replace `crates/elzevir-app/data/import-header-aliases.tsv` and the inline
words in `import/evidence/mod.rs::header_target` with one versioned
thesaurus file and one normalization used by the sheet form, the CLI help
and inspection (closes B-09). Done when both paths agree on every alias and
the checks pass.

## Done

- Branch cut from `origin/main` after #1042.
- Thesaurus file, `import/thesaurus.rs`, both callers, `tests/import_thesaurus.rs`,
  spec notes; app, web, staff_import and import_batch tests pass.

## Next

1. Remove this file before the pull request is marked ready.

## Decisions

- Sheet suggestions keep only targets a sheet profile accepts (ISSN and DOI
  stay inspection hints until the recipe makes them executable).

## Dead ends

None yet.

## How to check

```sh
cargo test --locked -p elzevir-app --test import_evidence --test import_detector_rates
cargo xtask ci
```
