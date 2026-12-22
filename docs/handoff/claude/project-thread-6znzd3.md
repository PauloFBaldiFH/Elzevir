# RS1-06, the result: pages, sorting, and files

- **Goal:** exact, paged, sortable, and exported whole in five formats; 300,000 rows with flat memory.
- **Done:** pages and sorting on `/equipe/relatorios/estudio/{id}/rodar` ("Report result" in the specification); `Checked::sorted`; `report_studio/lines.rs::View`.
- **Next:** the streamed export (second pull request).
- **Decisions:** the page and order travel in the form, not in the address, because the answers cannot be there. A report with a limit or a summary has no sorting headings.
- **How to check:** `cargo test -p elzevir --test patrons report_questions`.
