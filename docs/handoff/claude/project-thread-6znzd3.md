# RS1-05, questions asked at run time

- **Goal:** a saved report with questions runs with JavaScript off; a pasted list of 1,000 barcodes is bound; an answer of the wrong type is refused at its field.
- **Done:** all of it: `elzevir_app::reports::questions`, `crates/elzevir-web/src/report_studio/{questions,lines}.rs`, `report_run.html`, "Report questions" in the specification, `crates/elzevir/tests/report_questions/`. Opened in a browser with and without JavaScript, in pt-BR.
- **Next:** open after RS1-04 is on `main`, in two pull requests (the reading of answers; the page); full checks; remove this file. Then RS1-06.
- **Decisions:** until the block editor writes version 2, the way in is the definition file. The page shows the first 200 lines and the total; paging, sorting, and export are `RS1-06`.
- **How to check:** `cargo test -p elzevir-app --lib reports`, `cargo test -p elzevir-store --lib reports::run`, `cargo test -p elzevir --test patrons report_`.
