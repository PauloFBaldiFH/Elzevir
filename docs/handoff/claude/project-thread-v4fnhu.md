# Handoff: source of the value in the record templates (plan pull requests 19, then 21)

- **Goal:** plan item 19 (source of the value, library lists, one only), approved by Paulo on 2027-01-01 ("Aprovo os dois"); then item 21 (the template on the form and grid of Items) in a second pull request.
- **Done:** see the commits of this branch. Specification, domain, app, store (migration 517), web page, form, script.
- **Next:** page tests (`crates/elzevir/tests/form_templates_page.rs`), browser script, `cargo xtask ci`, conformance lines, deviation if any, open the pull request.
- **Decisions:** a list holds texts, not codes; it is offered only where there is no official list; a new name of an allowed kind is still a new authority; the values of a draft are not refused.
- **How to check:** `cargo test -p elzevir-store --test form_templates`, `cargo test -p elzevir-app --lib -- form_sources`, `cargo test -p elzevir-web --lib -- form_templates`, `node e2e/record-defaults.mjs <binary> chromium firefox`.
