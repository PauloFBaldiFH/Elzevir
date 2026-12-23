# Handoff: Report Studio, phases R5 to R8 in doc 03

Branch `claude/project-thread-ped5bs`.

## Goal

Detail phases R5 to R8 of the Report Studio (ADR 0027) as cards in
`docs/architecture/03-reconstruction-strategy.md`, as phases R1 to R4 were
(pull request 1513). Documentation only. Done when Paulo approves the
section and the pull request is on `main`.

## Done

- The section "Report Studio: phases R5 to R8 (ADR 0027)" with 21 cards
  (`RS5-01` to `RS8-04`), their acceptance, pull request slices, lanes, and
  the four choices that await Paulo.
- One row in the "Order" table, and the pointer of ADR 0027 to both
  sections.

## Next

1. Run `cargo xtask ci` and fix what it reports.
2. Open the pull request as a draft: it needs Paulo's approval of the plan.
3. On his approval: write his decision and its date where the section says
   "awaiting Paulo", update item 7 of the acceptance corpus and the open
   question of ADR 0027 with his answer on `C-15`, delete this file, and
   mark the pull request ready.

## Decisions

- Wave 4 items `W4-01` (second half), `W4-02`, `W4-03`, and `W4-04` are
  delivered by these cards, as `W2-19` is by `RS4-01` to `RS4-05`.
- Lanes keep their subject: E results, P institution and delivery, S SQL,
  the switch, and qualification.
- What Koha offers was checked in `reference/koha` (26.05.06):
  `misc/cronjobs/runreport.pl`, `C4/Reports/Guided.pm`, `svc/report`,
  `opac/svc/report`, and
  `koha-tmpl/intranet-tmpl/prog/en/modules/reports/guided_reports_start.tt`.

## Dead ends

None.

## How to check

```sh
cargo xtask ci
```
