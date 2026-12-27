# Lane 42: the Koha preferences still planned in delivered cards (T-E10)

- **Goal:** `cargo xtask sysprefs-rate` shows no `planejada` in cards of waves 2, 3, 4 and R.
  R-04 and R-05 are lane 37's until it closes.
- **Done:** PR 1, triage of what was already delivered.
- **Next:** renewal by exception; check-in (waiting holds, balance, parts); registration on
  the OPAC; what the public does not see; quality; copied subscription; form; authorities
  (heading use too); previous and next result for staff; import field by field.
- **Decisions:** see the notes in `tools/sysprefs-triage.json`.
- **How to check:** `cargo xtask ci`, and the tests each specification item names.
