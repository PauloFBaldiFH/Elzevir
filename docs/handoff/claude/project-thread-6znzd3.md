# RS1-08, first part: what the acceptance reports still lacked, and the proofs before the switch

- **Goal:** ISBN, ISSN, content, carrier, and the notes of an Item in the report model; the eight corpus reports of phase R1 as tests; the population questions on the new engine; the cost of what the compiler emits.
- **Done:** model, compiler (`compiler/described.rs`), store (`described_tests`, `corpus` with `corpus_tests`, `population_compiled_tests`).
- **Next:** cost rerun (`tests/report_engine_cost.rs`, `docs/performance/report-engine-cost.md`), specification ("Report model" items 3, 7, 9; "Report query" item 13; corpus item 9), full checks; open after RS1-07; remove this file. Then the second part: the Studio's editor runs blocks on the new engine and the sampled path goes.
- **Decisions:** the content and the carrier come from the rule of the catalog (`material_of`), lent to the database. The staff note needs the cataloguing permission. C-07's loan status and last change wait for `RS4-01` and `RS4-06`.
- **How to check:** `cargo nextest run -p elzevir-store --lib reports` and `cargo nextest run -p elzevir-app --lib reports`.
