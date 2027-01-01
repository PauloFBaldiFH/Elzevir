# Handoff: the format of an additional patron field (cataloging plan, PR 25)

**Goal.** Finding LEIT-4 of the cataloging study, approved by Paulo on 2027-01-01 (third of the four of batch 6): `docs/specs/circulation/patron-attributes.md`, items 21 to 26.

**Done.** Specification, domain (`patron_field_format.rs`), app, store with the migration, registry page, form, spreadsheet and change of many patrons, tests.

**Next.** Checks, the pull request. Then PR 26 (sensitive data).

**Decisions.**
- A closed list of formats and no expression to write.
- A value from before the format stays and stops nothing; only a new value has to fit.
- The migration takes the next free number when this enters `main`.

**How to check.** `cargo nextest run -p elzevir-domain patron_field_format`, `cargo nextest run -p elzevir-store -E 'binary(patron_fields) + binary(patron_sheet)'` and `cargo nextest run -p elzevir -E 'binary(patron_form_page)'`.
