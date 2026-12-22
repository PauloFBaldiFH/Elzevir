# RS1-03, the compiler, part 1

- **Goal:** `elzevir_app::reports::compiler`: a checked definition and its answers become one parameterized statement (columns, filters, to-one relations). Part 2 brings scope, order, limit, and the fuzz target.
- **Done:** the module, its unit tests, `crates/elzevir-store/src/reports/compiler_tests.rs` (comparison with version 1 over 15 sources), the "Report query" section of the specification.
- **Next:** open after RS1-02 is whole on `main`; full checks; remove this file. Then part 2.
- **Decisions:** `NOT p` is `p IS NOT TRUE`; a list of values is one JSON parameter; summaries are refused until their compiler exists.
- **How to check:** `cargo test -p elzevir-app --lib reports` and `cargo test -p elzevir-store --lib reports`.
