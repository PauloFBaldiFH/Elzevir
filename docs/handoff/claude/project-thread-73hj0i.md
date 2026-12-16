# Phase 4h close-out · identifier counts in Staff

## Goal

Finish what #1009 left open after it merged: show the ISSN and DOI column
evidence in Staff with Fluent text in English and pt-BR, extend the
authenticated Staff test so it replays the CLI plan, check the other compiler
targets, and remove the #1009 handoff file that reached `main`.

## Done

Branch started from `main` at d7cd6d7b, which already contains #1009 (632030d3).

## Next

1. Read how Staff renders the column evidence and the field plan.
2. Add ISSN and DOI counts to the Staff view and the Fluent messages beside the ISBN ones.
3. Extend `crates/elzevir/tests/staff_import.rs` so Staff and the CLI give the same identifier evidence.
4. Run the focused suites and the checks in `CLAUDE.md`; try the cross targets.
5. Delete `docs/handoff/feat/import-identifier-evidence.md` and this file in the last commit.

## Decisions

Keep the change inside the Staff view and its test. The recognizer and the
evidence model stay as #1009 left them; their redesign belongs to the import
audit that follows this PR.

## Dead ends

None yet.

## How to check

```sh
cargo test --locked -p elzevir-app --test import_evidence --test import_fields --test import_roles --test import_keys
cargo test --locked -p elzevir --test staff_import field_review
cargo fmt --all --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo xtask ci
```
