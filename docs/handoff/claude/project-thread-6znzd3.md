# RS2-03, second part: percentages and totals

- **Goal:** a measure can be a percentage; a total row equals the sum of the lines, and percentages add up to 100. The first part (`Summary::keep`) is `rs2-03`.
- **Done:** `Measure::share`, `Summary::totals`, `Rows::totals`; `Builder::totals` reads the count and the totals in one statement; `ReportPage::totals`, the return of `visit_report`, `ReportFile::totals`; the last row on the page and in the files.
- **Next:** open after the first part is on `main`; full checks; remove this file. Then `RS2-04`.
- **Decisions:** a percentage is of every row the filter lets in, also when `keep` or the limit leaves lines out, and the total row then says what part the lines shown are. A count of different values has no total.
- **How to check:** `cargo test -p elzevir-app --lib reports`, `cargo test -p elzevir-store --lib reports`, `cargo test -p elzevir --test patrons report_`.
