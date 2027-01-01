# Handoff: the cataloging form is drawn by the record templates

- **Goal:** pull request 16 of the cataloging plan (batch 4, approved by Paulo on 2026-12-31). The form of a Work and of an Instance follows the template that is on, with "Show all fields", and names what is hidden and has a value. Specification: `docs/specs/catalog/record-templates.md`, items 1a to 1e and 3c to 7, 12.
- **Done:** specification, pure rules (`elzevir-domain/src/form_template.rs`, `elzevir-app/src/form_templates.rs`), table `instance_form_templates`, drawing (`elzevir-web/src/form_templates/lens.rs`), script (`elzevir-lens.js`), tests.
- **Next:** checks, oracle scenarios O7 and O8, number of the migration, pull request. Then the second one: required and recommended on the server, name, help and starting value (plan 17 and 18).
- **Decisions:** every field stays in the page and only hides, so a save never loses it. The choice is a reminder of the screen: no version, no History, no export.
- **Dead ends:** none.
- **How to check:** `cargo test -p elzevir-app --lib form_templates`, `cargo test -p elzevir-store --test form_templates`, `cargo test -p elzevir-web --lib lens`, `cargo test -p elzevir --test form_templates_page`, `node e2e/record-defaults.mjs <elzevir binary> chromium`.
