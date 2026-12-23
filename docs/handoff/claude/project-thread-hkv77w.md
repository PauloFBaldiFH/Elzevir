# RS4-01, first part: the loan as one entity of the report model

- **Goal:** cards `RS4-01` to `RS4-09` of doc 03 (lane P). This branch: `RS4-01`, first of two pull requests: a loan is one row whether open or returned, with its renewals. The index by day of issue is the second.
- **Done:** see the commits.
- **Next:** checks, remove this file, open the pull request; then the index (ask the migration number first).
- **Decisions:**
  - The rows are the two tables one after the other (`Stored::Arms`), not a view: the one schema change of the lane is the index.
  - A loan is of the branch that lent it and, once returned, also of the branch that received it: those are the two rules the fixed lists already follow.
  - Whether an Item is on loan and how many times it was lent are facts of the Item, so every branch counts and no circulation permission is needed; the loans themselves need it.
  - A list condition goes inside each arm: outside, SQLite reads the whole history once per Item.
- **How to check:** `cargo test -p elzevir-app --lib reports`, `cargo test -p elzevir-store --lib reports`, `cargo test -p elzevir --test patrons report_`.
