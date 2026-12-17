# Work relationships in Report Studio

## Goal
Report one row per ordered, directed Work relationship, including its BIBFRAME property, stored code, related Work and whether the related Work has Items. Preserve the row key across blocks, SQL, counts and full exports.

## Done
3abffa82 added the keyboard editor template. The English Chromium run passed. The pt-BR check found an existing cursor shadowing the report ID on the next page, causing HTTP 409 on save. Separated the fields, added regression checks and consolidated duplicate test POST setup after Clippy flagged the line limit. Rebuild and validation in progress.
7ac2c747 implemented the typed projection. Added the keyboard template in English and pt-BR, chart, SQL conversion and full JSON scope. Browser regression added. Browser and workspace checks pending.
3ba3de6a specified the source. Implemented the catalog, snapshot and shared BIBFRAME property mapping, with a --work-relations benchmark. Twelve population tests passed, including both new tests.
47b75606 opened draft PR #1083. Added the specification, ADR extension and regression cases. The new population tests failed with Columns before implementation. Ten existing population tests passed.
Reviewed the expansion plan, Work storage, RDF and the shared Studio catalog. PR #1082 touches the translation files for unrelated import messages. No Studio overlap.

## Next
3. Run all gates, compare against distinct keys and remove this file before marking ready.

## Decisions
Use the existing source table and the native Work relation kinds. Share the RDF mapping. Preserve repeated positions and directions. Keep raw titles and staff SQL out of the catalog lookup.

## Dead ends
A join to all destination Items would duplicate relationships. Koha guided report catalog joins do not model BIBFRAME Work links.

## How to check
Run `cargo test --locked -p elzevir-store --lib reports::population_tests`, `cargo test --locked -p elzevir-store --test expression`, the Studio Chromium flow, `cargo fmt --all --check`, `cargo deny check`, `cargo clippy --workspace --all-targets --locked -- -D warnings`, `cargo xtask ci`, `cargo nextest run --workspace --all-targets --locked --no-fail-fast`, `cargo test --doc --workspace --locked`. Exercise pagination within a Work and check inventory latency.
