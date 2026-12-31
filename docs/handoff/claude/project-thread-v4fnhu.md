# Handoff: what a MARC export leaves out (PR 6 of the cataloging study)

- **Goal:** BF-2, BF-10 and BF-12 of the cataloging study. Approved by Paulo on 2026-12-31 (pull requests 1 to 6). No migration.
- **Done:** the report, the note in the export menu, the page, the line of `elzevir export`, Leader/07 of an article, the `581`; specification `docs/specs/catalog/marc-left-out.md`; tests; `e2e/marc-left-out.mjs`; the recorder `tools/marc-left-out-recorder/record.pl`.
- **Next:** (1) run the recorder on the oracle and keep its answer in `crates/elzevir-app/tests/data/koha-marc-left-out.tsv`, with a test that reads it and section 5 of the specification; (2) show Paulo the three deviations (what does not go, the series in `440`, the ISBD punctuation) and record them in `docs/known-deviations.md` only after the answer; (3) the browser script, the line of the new screen in `screen-conformance.tsv`, `cargo xtask ci`; then delete this file and mark the pull request ready.
- **Decisions:** the report is measured by reading the file back, so there is no list to keep. A volume of a set is told from an article by its Items or its ISBN.
- **Dead ends:** none.
- **How to check:** `cargo test -p elzevir-app --test marc_left_out`, `cargo test -p elzevir-web --test staff_catalog marc_left_out`, `node e2e/marc-left-out.mjs <elzevir binary> chromium`.
