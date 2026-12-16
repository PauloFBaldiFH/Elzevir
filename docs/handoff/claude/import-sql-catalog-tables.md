# Handoff: claude/import-sql-catalog-tables

## Goal

Fix audit finding B-04 (`docs/evidence/import-v4/audit/part-b-findings.md`):
a partial Koha SQL dump that declares patron tables (for example
`borrower_attributes`, or `borrowers` and `issues` without
`systempreferences`) can be staged as a catalog batch by staff with the
cataloguing permission alone. Done when such a dump is refused at staging
(and when an edit switches a staged file to the SQL reader) unless the
operator has mixed-source access, with tests, spec text and passing checks.

## Decisions

- Paulo, 2026-12-16 ("Lista fechada de catálogo"): a closed list of catalog
  tables. Only bibliographic, item and authority records and their
  configuration pass; any other declared table needs mixed-source access.
  The list was taken from `reference/koha/installer/data/mysql/kohastructure.sql`
  (Koha 26.05.05).
- The full-dump scan runs only when the operator lacks mixed-source access,
  so CLI imports by local operators and Staff accounts with inventory
  permission behave as before. A dump the scan cannot read is refused for
  those operators too (fail closed); others still see the error at preview.
- The check lives in `Batches::choose_format`, which both staging and
  format edits go through.
- Not covered: an archive (zip, gzip) that contains a dump. Archives can
  hold any file, so they are a wider question than B-04; noted in the PR.

## Done

- (nothing committed yet)

## Next

1. App: `CATALOG_TABLES` and `declares_only_catalog_tables` in
   `crates/elzevir-app/src/import/koha_sql/mod.rs`, with unit tests.
2. Binary: `mixed_access` into `Batches::stage` and `choose_format`.
3. Tests: CLI test with a cataloguing-only account; Staff upload test.
4. Spec text in `docs/specs/catalog/universal-import-v4.md`.
5. Checks, open the draft PR, delete this file.

## Dead ends

- None yet.

## How to check

```sh
cargo test -p elzevir-app koha_sql
cargo test -p elzevir --test import_sql_access
cargo fmt --all --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo xtask ci
```
