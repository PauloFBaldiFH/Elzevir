# IA6a guided reports

## Goal

Turn explicit staff circulation comparisons into editable Studio drafts. Keep
preview, save and download separate. Finish after checks and normal integration.

## Done

- `99362af1` includes specification, local interpreter, staff form, permission
  checks, HTTP tests and fuzz target. The first full suite passed 3,962 tests.
- `7af0fa88` integrated #1003. Separate Fluent keys and re-exports. All
  Studio checks and the browser flows passed before this merge. The combined
  workspace run is in progress.
- `bd9d5dc5` integrated #1004, which added the handoff procedure during
  validation. Only CLAUDE.md changed.

## Next

1. Recheck the merged tree and run the commands below. Check current main.
2. Remove this temporary file in the final commit and push before marking ready.
3. Monitor all required checks and confirm the merge in main.

## Decisions

Reuse version 101 blocks to preserve scope, grain and editor behavior. No
model or new data source. Explicit local dates and measures are required.

## Dead ends

The invalid field test initially assumed 400. Axum rejects unknown POST
fields with 422. Keep the body empty and no-store on extraction failures.

## How to check

Run from the workspace root.

```sh
cargo fmt --all --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo xtask ci
cargo deny check
cargo test --locked -p xtask --features i18n-gate-tests i18n::
cargo test --doc --workspace --locked
cargo nextest run --workspace --all-targets --locked --no-fail-fast
git diff --check origin/main...HEAD
```

In Report templates use the circulation example. Edit columns, undo,
preview and confirm that an unassigned branch is absent. Test English
and Brazilian Portuguese and the two truncation notices with 1,001 branches.
