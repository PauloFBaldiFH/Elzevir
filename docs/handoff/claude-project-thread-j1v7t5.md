# Handoff: code quality audit, batch 1

Branch `claude/project-thread-j1v7t5`. Paulo approved the whole plan of the audit
(`AUDIT_CODIGO.md`, kept outside the repository) on 2026-12-31, in batches. Each batch is one
pull request with one commit for each fix. **Paulo sees what a batch changes and says
"aprovo" before its pull request opens.**

## Goal

Batch 1, the fixes that lose or hide something at the desk:

1. A failure of the store or of a page leaves a line in the server log with its cause and a
   code that the page shows (B3, K5).
2. Deleting a row of a registry that something names answers "in use", never "busy" (B9).
3. The number of a deleted row is never given again, so its History is not another's (B10).
   Holds were added to what the audit named.
4. Spreadsheets: a date cell of Excel is a date (B5), brackets are text (B6), and a sheet
   LibreOffice formatted to its end is accepted (B25).

Done means: every check of `CLAUDE.md`, "Before opening a PR", passes; Paulo approved; the
pull request is merged.

## Done

See the commits of the branch, one for each fix above.

## Next

1. Wait for Paulo's "aprovo" for this batch.
2. Merge `origin/main`, delete this file, open the pull request, and follow its checks.
3. Batch 2 of the audit's plan, on this branch, the same way.

## Decisions

- `StoreError::Database(FailureCause, String)` keeps the cause; refusals carry none.
- `ReadPool::open(path, size)` keeps its shape for the import tools; `.telling(failures)`
  connects it to the log.
- Numbers come from one SQL piece, `next_id!(table)`, written inside each insert, so that no
  parameter changes place. No migration: `AUTOINCREMENT` would rebuild 16 tables.
- One case of `refuses_coordinate_and_repeat_amplification_and_dtd_before_decoding` was an
  empty sheet, which is exactly what LibreOffice writes. It now has a value, or a value after
  it, and is still refused; the empty one has its own test, accepted.

## Dead ends

- A third argument of `ReadPool::open` broke 13 import tools.

## How to check

```sh
cargo nextest run -p elzevir-app failures:: --test import_containers --test import_recipe_publication
cargo nextest run -p elzevir-store --test writer --test registries --test vendors \
  --test audit_entities --test import_native_sheet
cargo nextest run -p elzevir --test health
```
