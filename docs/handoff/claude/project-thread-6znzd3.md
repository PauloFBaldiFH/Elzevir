# RS2-05, rows by columns

- **Goal:** a summary with a column for each value of a field; a cross of class by content type has the same cells as the fixed report of the collection.
- **Done:** `Summary.across` in the definition; `Query::across`, `compile_across`, and `MAX_ACROSS` in the compiler; the run reads the values first and compiles again with them, in the same transaction; `ReportPage.heads`, `run::Piece`, and `RunError::TooWide`; headings on the page and in the files; the field `main_class` of an Item with its rule `MAIN_CLASS`.
- **Next:** open after `RS2-04` is on `main`; full checks; remove this file. Then `RS2-06`.
- **Decisions:** the measures of the whole line stay and come before the values, so the order, the totals, and sorting by a heading keep their places. The rows that pass are set down once (`across`), and so is what each percentage is of (`whole`), so more columns read no table again. The limit is 100 columns for the values, all measures together, and going over it is refused, never cut. Rows with no value have a column of their own, first, as they sort first everywhere.
- **How to check:** `cargo nextest run -p elzevir-app -p elzevir-store -p elzevir-web --lib -E 'test(report)'`, `cargo nextest run -p elzevir --test patrons -E 'test(/report|studio/)'`.
