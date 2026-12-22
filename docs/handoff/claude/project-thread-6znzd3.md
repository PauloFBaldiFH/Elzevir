# RS1-04, the executor

- **Goal:** `ReportReader::run_report`: a page and its total from one snapshot, with a deadline and refusals.
- **Done:** `elzevir_app::reports::run`, `crates/elzevir-store/src/reports/run.rs`, their tests, "Report run" in the specification.
- **Next:** open after RS1-03 is on `main`; full checks; remove this file. Then RS1-05 and RS1-06.
- **Decisions:** the deadline is 5 s, as the scoped totals of today; the limit of jobs at once stays in the web (`report_slots`), so `RS1-06` must take a slot.
- **How to check:** `cargo test -p elzevir-store --lib reports`.
