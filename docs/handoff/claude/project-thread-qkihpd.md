# Handoff: lane D of evolution wave 2 (the patron record)

## Goal

Lane 17 prompt (project files `elzevir-raias/raia-17-card-do-leitor.md`). Current: **W2-03
PR 2**, the record in three zones with the situation list ("Why?" and actions). PR 1 (#1471)
is on main.

## Done

- Template `staff_patron.html`: zones `patron-zone-who` (header + situation),
  `patron-zone-operate` (checkout box and results), `patron-zone-all` (counts, columns, then
  enrolment/card/merge). Situation actions post through `#patron-situation-actions`.
- `crates/elzevir-web/src/patron_situation/` (rows, actions, tests); `loan_refusals` returns
  `Explained` parts; Fluent `patron-situation-*`, `situation-*`; CSS `.situation-*`.
- Spec: patrons.md items 45-46, interface §24.2 item 7. Test
  `crates/elzevir/tests/patron_enrolment_page.rs` (three zones).
- Main merged with #1474 (active branch in the checkout box).

## Next

1. T-MED-03 measure (`p3_measure_staff_pages`, release) into the PR text.
2. Full checks, delete this file, open PR ready.
3. PR 3: the Pass 3 document 32 script steps for the zones in `e2e/`.

## Decisions

- Restriction lines and the expired notice fold into the situation; `patron-expired-alert`
  key removed (no other user).
- The situation is read at the desk's branch (`at`, the active branch), else the patron's.

## How to check

`cargo nextest run -p elzevir --test patron_enrolment_page -p elzevir-web patron_situation`
