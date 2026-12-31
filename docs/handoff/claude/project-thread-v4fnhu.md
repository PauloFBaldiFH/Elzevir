# Handoff: rows of publication and of numbers save (PR 4 of the cataloging study)

- **Goal:** BF-3 and EXEM-3 of the cataloging study. A row of "Publication, production and distribution" or of "Identifier" had no way to choose its kind, and the server refused it always, without saying which row or why. Approved by Paulo on 2026-12-31 (pull requests 1 to 6). No migration.
- **Done:** the kind as a list of the official classes, the reason of a refusal by row and by block, the activity written to its own `264`, the kind shown in the summary; specification `docs/specs/catalog/editing.md`, items 59a and 59b; tests of the domain, of the rows and of the page; `e2e/statement-kinds.mjs`.
- **Next:** the browser script on Chromium and Firefox, clippy, `cargo xtask ci`; then delete this file and mark the pull request ready.
- **Decisions:** the list of kinds comes from the ontology, not from a list of ours. A refusal names the block because a new family has two lists of identifiers.
- **Dead ends:** none.
- **How to check:** `cargo test -p elzevir-app --lib statement_rows`, `cargo test -p elzevir-web --test staff_catalog details`, `node e2e/statement-kinds.mjs <elzevir binary> chromium`.
