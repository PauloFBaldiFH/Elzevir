# RS2-03, a filter on a measure, percentages, and totals

- **Goal:** a summary keeps the lines whose measures pass; a measure can be a percentage; a total row equals the sum of the lines, and percentages add up to 100.
- **Done:** `Summary::keep`, a `Filter` whose tests are of measurements (`Keep`), compiled as `HAVING`; questions in it (`Asked::measure`); drawn by the property tests.
- **Next:** second pull request, on `rs2-03-b`: `share` on a measure and `totals`. Open each after `RS2-02` is on `main`; full checks; remove this file. Then `RS2-04`.
- **Decisions:** the filter reuses the tree of the other one, so an editor needs one kind of block; a measure that decides does not have to be shown, unlike one that sorts, as the filter of rows takes fields that are not columns.
- **How to check:** `cargo test -p elzevir-app --lib reports`, `cargo test -p elzevir-store --lib reports`, `cargo test -p elzevir --test patrons report_`.
