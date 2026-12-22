# RS3-02, part 1: the blocks of a report

- **Goal:** the server gives the editor the report model as data; the browser makes the blocks from it, and turns a definition into blocks and back with nothing lost. The page that uses it is part 2. No pull request before `RS1-08` is on `main`.
- **Done:** `Kind::tests` and `Kind::measures` beside the check; `Choice::of`.
- **Next:** the route of the vocabulary (`report_studio/blocks.rs`), the words in Fluent, `elzevir-report-editor.js` with its style sheet, the definitions both sides test with, `e2e/report-editor.mjs`, a step in `ci.yml`.
- **Decisions:** conditions are blocks that stack, not blocks that plug, so a list of them reads as lines; two or more in one place mean "all". A question keeps its name out of sight, in the state of its block. Tests that a definition may use but no editor should offer still open.
- **How to check:** `cargo nextest run -p elzevir-app reports::definition`, `cargo nextest run -p elzevir-web report_studio`, `node e2e/report-editor.mjs target/debug/elzevir chromium`.
