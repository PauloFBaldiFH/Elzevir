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

- The closed list, staging check, tests and spec text are in the commit
  that follows `26dbbbe4` (see `git log`).
- Tests: `catalog_tables` unit tests (app), `catalog_sql_tests` (service,
  staging and format edit), and the Staff upload test
  `staff_catalog_upload_refuses_sql_with_patron_tables_without_mixed_access`.
  The service tests fail with the check disabled.

## Next

1. Wait for the full `cargo test -p elzevir` run and CI.
2. Open the draft PR, delete this file in the last commit.
3. Follow-up (not this PR): a dump picked inside an archive is not checked.
   CLI refusal for cataloguing-only accounts comes from PR #1025 (B-03).

## Dead ends

- None yet.

## How to check

```sh
cargo test -p elzevir-app koha_sql
cargo test -p elzevir catalog_sql
cargo test -p elzevir --test staff_import staff_catalog_upload_refuses
cargo fmt --all --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo xtask ci
```
