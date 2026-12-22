# RS3-02, part 1: the blocks of a report

- **Goal:** the server gives the editor the report model as data; the browser makes the blocks from it, and turns a definition into blocks and back with nothing lost. The page that uses it is part 2. No pull request before `RS1-08` is on `main`.
- **Done:** the tests and measures offered beside the check; the route of the vocabulary with its words; the blocks, the choice of a field, and both converters in `elzevir-report-editor.js`; the samples in `e2e/report-definitions.json` (written by a Rust test); `e2e/report-editor.mjs`, which passes in Chromium and in a stock Firefox; the step in `ci.yml`.
- **Next:** once `RS1-08` is on `main`, merge it, write the samples again (`ELZEVIR_WRITE_SAMPLES=1`), run every check, delete this file, and open the pull request. Then part 2, the page.
- **Decisions:** conditions are blocks that stack, not blocks that plug, so a list of them reads as lines; two or more in one place mean "all". A question keeps its name out of sight, in the state of its block. Tests that a definition may use but no editor should offer still open.
- **How to check:** `cargo nextest run -p elzevir-app reports::definition`, `cargo nextest run -p elzevir-web report_studio`, `node e2e/report-editor.mjs target/debug/elzevir chromium`.
