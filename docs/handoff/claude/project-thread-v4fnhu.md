# Handoff: the Standard template of the patron form (cataloging plan, PR 23)

**Goal.** Findings LEIT-3 and LEIT-6 of the cataloging study, approved by Paulo on 2027-01-01 (first of the four of batch 6): `docs/specs/circulation/patron-form.md`, items 15 to 24, and `patron-attributes.md`, item 1 (several categories for a field).

**Done.** Specification, domain (`patron_template.rs`), app, store with the migration, the page `/equipe/leitores/modelo`, the desk form drawn by the template, names and helps on the portal, tests.

**Next.** Checks, browser script, conformance line, the pull request. Then PRs 24 (a template for each category), 25 (format rules) and 26 (sensitive data), one at a time.

**Decisions.**
- What is required, folded or left out stays in the three choices of the library, and the page changes those choices. No second copy.
- `patron_template_fields.demand` is there for the templates of each category (PR 24) and stays empty in the Standard one.
- A reset keeps the row and raises its version, so an old page never matches again.
- The migration takes the next free number when this enters `main`: 519 and 520 were promised to other branches.

**How to check.** `cargo nextest run -p elzevir-store -E 'binary(patron_template) + binary(patron_fields)'` and `cargo nextest run -p elzevir -E 'binary(patron_form_page)'`.
