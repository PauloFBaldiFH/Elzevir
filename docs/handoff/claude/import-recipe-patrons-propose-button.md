# Handoff: "Propose recipe" button on the patron import page

## Goal

Paulo chose (2026-12-18, task thread) to put a "Propose recipe" button on
the Staff page of a set captured for patrons. Pressing it proposes a version 4
patron draft with `propose_patrons` (PR 1184), rehearses it, keeps it as the
set's recipe, and shows the usual patron recipe review with a list of the
targets the proposal wrote and what each was read from. Done when the button
works end to end with a Staff test, the spec says so, and every check passes.

## Done

- Branch stacked on `claude/import-recipe-patrons-propose` (PR 1184).

## Next

1. Spec: point 13 of "Writing patrons" names the button and its route.
2. App: `BatchCommand::PatronPropose(id, revision)`; the review carries
   the proposed targets and the key candidates.
3. Service: build `Staged` from the delimited members, call
   `propose_patrons`, rehearse and store the draft.
4. Web: route `POST /equipe/importar/{classe}/{id}/receita/propor`, button
   on the class member page, notes on the review page, Fluent en and pt-BR.
5. Staff test in `crates/elzevir/tests/staff_import.rs`.

## Decisions

- Only delimited members that are not a duplicate take part, numbered in
  manifest order, because a recipe member must be in the set exactly once.
- The delimiter comes from `table_delimiter` on the member's first bytes.

## Dead ends

None yet.

## How to check

```sh
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test -p elzevir --test staff_import
cargo xtask ci
```
