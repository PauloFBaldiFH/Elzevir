# RS1-03, the compiler, part 2

- **Goal:** `elzevir_app::reports::compiler`: a checked definition and its answers become one parameterized statement (part 1 on `rs1-03-a`), with scope, permissions, order, limit, total, and summaries.
- **Done:** the module, its unit tests, `crates/elzevir-store/src/reports/compiler_tests.rs` (comparison with version 1 over 15 sources), the "Report query" section of the specification.
- **Next:** open after RS1-02 is whole on `main`; full checks, `cargo check` of `fuzz/`; remove this file. Then RS1-04.
- **Decisions:** `NOT p` is `p IS NOT TRUE`; a list of values is one JSON parameter; a related row out of scope leaves the pointing row, with its fields empty.
- **How to check:** `cargo test -p elzevir-app --lib reports` and `cargo test -p elzevir-store --lib reports`.
