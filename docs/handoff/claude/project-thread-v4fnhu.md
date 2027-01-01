# Handoff: a form for each category of patrons (cataloging plan, PR 24)

**Goal.** Findings LEIT-2 and LEIT-3 of the cataloging study, approved by Paulo on 2027-01-01 (second of the four of batch 6): `docs/specs/circulation/patron-form.md`, items 25 to 30.

**Done.** Specification, app, store (no migration), the page of a category, the desk form with the category first, the question on a change of category, portal and spreadsheet, tests, browser script.

**Next.** Checks, conformance line, the pull request. Then PR 25 (format rules) and PR 26 (sensitive data), one at a time.

**Decisions.**
- The template of a category says only what differs from the Standard, so the choices of the library go on holding.
- What was typed and the chosen category leaves out goes along unseen, and saving does not write it.

**How to check.** `cargo nextest run -p elzevir-store -E 'binary(patron_template)'`, `cargo nextest run -p elzevir -E 'binary(patron_form_page)'` and `node e2e/patron-form-template.mjs <elzevir binary> chromium`.
