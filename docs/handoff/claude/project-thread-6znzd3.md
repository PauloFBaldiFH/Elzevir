# RS1-06, the result: pages, sorting, and files

- **Goal:** exact, paged, sortable, and exported whole in five formats; 300,000 rows with flat memory.
- **Done:** pages and sorting on `/equipe/relatorios/estudio/{id}/rodar` ("Report result" in the specification); `Checked::sorted`; `report_studio/lines.rs::View`. The files ("Report files"): `reports/file.rs`, `ReportReader::visit_report`, `report_studio/questions/files.rs`.
- **Next:** open the two pull requests, after `RS1-05`.
- **Decisions:** the page and order travel in the form, not in the address, because the answers cannot be there. A report with a limit or a summary has no sorting headings.
- **How to check:** `cargo test -p elzevir --test patrons report_questions`.
