# Handoff: import track step 0 residual gaps (B-01, B-03, B-04)

## Goal

Close step 0 of the universal import v4 track against the acceptance
criteria of the Wave 1 lane: B-01, B-03 and B-04 were fixed on 2026-12-16
(PRs #1023, #1025, #1026), but doc 03 still lists step 0 as pending and some
refusals and edge cases have no proof. Done when:

- B-01: a CLI catalog confirmation by an operator the writer would refuse
  (disabled account, missing cataloguing, permission withdrawn after the
  preview) is refused up front with a typed refusal that names the cause and
  the next step, stores nothing and leaves the batch ready; an ID with no
  staff account stays a local operator (Paulo, 2026-12-16).
- B-03: the keys inspection path has a CLI test beside stage and columns.
- B-04: a dump that only declares an empty patron table is refused for a
  catalog batch, through the service.
- Doc 03 marks step 0 as merged. Every check in CLAUDE.md passes.

## Done

- Branch created from `origin/main` `f6b52f4`.

## Next

1. Store: share the account read of `check_actor` and expose the CLI
   operator standing.
2. App: `BatchRefusal::OperatorNotPermitted`, Fluent text (en, pt-BR).
3. Service: refuse up front in `import_service::confirm` (CLI path only).
4. Tests: import_batch.rs (B-01 cases), import_cli_access.rs (keys),
   catalog_sql_tests.rs (empty patron table).
5. Specs (`universal-import.md`), doc 03 row 0.
6. Checks; delete this file in the last commit; PR stays draft.

## Decisions

- No new permission, migration or CLI contract change.
- The writer's `check_actor` stays the authority; the up-front check reads
  the same account state through one shared function.

## Dead ends

None yet.

## How to check

```sh
cargo nextest run -p elzevir --test import_batch --test import_cli_access
cargo nextest run -p elzevir import_service::catalog_sql_tests
cargo xtask ci
```
