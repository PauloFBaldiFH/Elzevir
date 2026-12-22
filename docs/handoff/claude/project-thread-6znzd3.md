# RS1-07, second part: a field in the absence of another, days relative to the run

- **Goal:** `a|b` as one field, and `today`, `month`, `year` as operands.
- **Done:** definition (`Reach::fallback`, `Operand::{Today, Month, Year}`), compiler (`FieldSql::or`, `Filled` with the day of the library), store, web headings (`studio-field-or`), specification, tests.
- **Next:** open after the first part is on `main`; full checks; remove this file. Then RS1-08.
- **Decisions:** the first field with a value wins, even when a day it holds is not of the calendar.
- **How to check:** `cargo test -p elzevir-app --lib reports`, `cargo test -p elzevir-store --lib reports`, and `cargo test -p elzevir --test patrons report_questions`.
