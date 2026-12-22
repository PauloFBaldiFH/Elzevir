# RS2-01, groups, measures, order by a measure, and the first N

- **Goal:** a ranking with more than 100 groups returns all of them or the first N asked for; a count of Works is not inflated by a Work with three authors.
- **Done:** a summary has an `order` of its own groups and measures (`Rank`, `Ranked`), checked, compiled, drawn by the property tests, and set by the headings of the result page. "Report definition" items 3 and 7, "Report query" item 8, "Report result" item 2.
- **Next:** open after `RS1-08` is on `main`; full checks; remove this file. Then `RS2-02`.
- **Decisions:** a level must be shown by the summary, because nobody could see what the lines follow. Ties follow the groups, so the first N are always the same lines.
- **How to check:** `cargo test -p elzevir-app --lib reports`, `cargo test -p elzevir-store --lib reports`, `cargo test -p elzevir --test patrons report_`.
