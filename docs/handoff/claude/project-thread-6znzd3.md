# RS1-07, first part: texts as the library reads them

- **Goal:** "starts with" and "contains" without accents, texts and call numbers in their order, ranges by that order, the year of a publication. Part 2: a field in the absence of another, dates relative to today.
- **Done:** compiler (`compiler/text.rs`), model (`Kind::CallNumber`, `Source::Year`), definition (`starts_with`, `contains`), store (`lend`), specification, ADR 0027 "Portability".
- **Next:** open after RS1-06 is on `main`; full checks; remove this file.
- **Decisions:** equality stays exact; the functions live in the app and the store lends them to the connection.
- **How to check:** `cargo test -p elzevir-app --lib reports` and `cargo test -p elzevir-store --lib reports`.
