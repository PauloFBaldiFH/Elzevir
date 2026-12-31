# Handoff: the record templates under Administration

- **Goal:** pull request 15 of the cataloging study (`docs/specs/catalog/record-templates.md`): prepare the templates; the cataloging form does not read them yet.
- **Done:** specification, domain, command, migration 498, pages, history, tests, browser script, screen report.
- **Next:** clippy, `cargo xtask ci`, the store tests of the schema and the digest; then delete this file and mark the pull request ready.
- **Decisions:** the starting value, the source of a value and the template each Instance remembers wait for the pull requests that use them.
- **Dead ends:** none.
- **How to check:** `cargo test -p elzevir --test form_templates_page`, `cargo test -p elzevir-store --test form_templates`, `node e2e/record-defaults.mjs <elzevir binary> chromium`.
