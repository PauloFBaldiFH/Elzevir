# Handoff: Report Studio phase R0 (`claude/project-thread-ped5bs`)

## Goal

Phase R0 of the Report Studio plan that Paulo approved on 2026-12-21 (decision card
"approve the engine change and start R0"). Done means one pull request with:

- ADR 0027, which records the engine change: block definitions are compiled by the
  server into parameterized SQL over a data-described report model, and the isolated
  connection of ADR 0009 remains for handwritten SQL only.
- The acceptance corpus of the Report Studio as a versioned specification.
- The cost measurement of compiled queries at 30,000, 300,000 and 2,000,000 Items,
  with cancellation and concurrent writes, recorded as text.
- The editor proof: Blockly 13 under the staff content security policy, its size, and
  a keyboard run in pt-BR, recorded as text.

No product code changes in this phase.

## Done

- `crates/elzevir-store/tests/report_engine_cost.rs`, run at the three sizes; results in
  `docs/performance/report-engine-cost.md`.
- Editor proof, recorded in `docs/evidence/reports-studio/r0-block-editor-proof.md`.
- `docs/adr/0027-compiled-report-queries.md`.
- `docs/specs/operations/report-acceptance-corpus.md`.

## Next

1. Run `cargo fmt --all --check`, clippy on the new test, and `cargo xtask ci`.
2. Complete the pull request description.
3. Delete this file in the last commit and mark the pull request ready.

## Decisions

- ADR number 0027: 0026 is taken by open pull request #1489.
- The corpus names each oracle report in English and by what it needs. The SQL text
  of the oracle reports stays out of the repository because it holds local codes.
- The measurement is an ignored test, as T-MED-05 does, so it can be repeated.

## Dead ends

- Updating a row to the value it already has writes nothing in SQLite, so the first
  writer measurement showed an empty WAL. Each round now writes its own date.
- Counting loans per Item before the join is eight times faster for the ranking of all
  time and ten times slower for one month without an index by day of issue. Both are in
  the cost record; do not make it a general rule of the compiler.

## How to check

```sh
cargo test --release -p elzevir-store --test report_engine_cost -- --ignored --nocapture
cargo xtask ci
```
