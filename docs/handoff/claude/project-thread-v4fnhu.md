# Handoff: the role of each person on the OPAC (PR 5 of the cataloging study)

- **Goal:** BF-4 of the cataloging study. The record page of the OPAC called everyone "Authors". Approved by Paulo on 2026-12-31 (pull requests 1 to 6). No migration.
- **Done:** the role in the view of an Instance, on the page and in the JSON API; specification `docs/specs/opac/search-and-record.md`, item 7a; tests of the store, of the page and of the API contract.
- **Next:** the store and page tests, `cargo xtask ci`; then delete this file and mark the pull request ready.
- **Decisions:** the search, the filters and the main author do not change. The JSON-LD for search engines still has no role.
- **Dead ends:** none.
- **How to check:** `cargo test -p elzevir-web --test opac`, `cargo test -p elzevir-store --test catalog --test editing --test order_lines`.
