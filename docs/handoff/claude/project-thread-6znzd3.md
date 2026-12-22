# RS2-02, relations to many rows: has some, has none, a measure, a joined list

- **Goal:** "Works with some subject", rows with none, and a list of authors joined in one column, each compared with a count made by hand in the test.
- **Done:** a column over a list (`Shown::List`, `Read::{Measure, Joined}`), sorted by its place (`By::Column`); compiled as a subquery (`compiler/show.rs::of_list`); drawn by the property tests; headings in `report_studio/lines.rs`. "Has some" and "has none" were there since `RS1-03` and got their proof.
- **Next:** open after `RS2-01` is on `main`; full checks; remove this file. Then `RS2-03`.
- **Decisions:** the corpus asks for "Items with no loan", but loans enter the model with `RS4-01`, so the proof of "has none" uses Instances without Items. A joined list takes no day, amount, yes or no, or class of the product, because the page writes those in its language.
- **How to check:** `cargo test -p elzevir-app --lib reports`, `cargo test -p elzevir-store --lib reports`, `cargo test -p elzevir --test patrons report_`.
