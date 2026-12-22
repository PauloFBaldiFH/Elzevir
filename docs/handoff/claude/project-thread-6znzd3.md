# RS1-05, questions asked at run time

- **Goal:** a saved report with questions runs with JavaScript off; a pasted list of 1,000 barcodes is bound; an answer of the wrong type is refused at its field.
- **Done:** `elzevir_app::reports::questions` reads answers; `definition::Choice` says what a question picks from; `ReportReader::list_choices`; "Report questions" in the specification.
- **Next:** the run screen `/equipe/relatorios/estudio/{id}/rodar`; the library and the definition file take format version 2.
- **Decisions:** until the block editor writes version 2, the way in is the definition file. The screen shows the first page and the total; paging, sorting, and export are `RS1-06`.
- **How to check:** `cargo test -p elzevir-app --lib reports`, `cargo test -p elzevir-store --lib reports::run`.
