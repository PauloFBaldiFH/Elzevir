# Handoff: W1-3, the switch says what will have no effect

## Goal

Evolution roadmap card `W1-3` (doc 03): the switch report separates, preference by
preference and rule by rule, what was **applied**, what was **stored without effect** and
what was **not brought**, with the reason, in the CLI and on a screen. Exit class N2.
Done when a fictional set covering the three lists is separated and every non-default
preference is in one list; covered: a value the field refuses, a preference unknown to
26.05, a hidden-kind rule with a value, a second switch.

## Decisions

- The card assumes the switch keeps its report "with the import batch" and has a
  "switch screen". Neither exists on main: `switch-from-koha` only prints. Agreed with the
  lane coordination (2026-12-20): no migration; the switch records one audit-only command
  (`koha.switch_reported`) holding the three lists, and a read-only page under
  Administration (`/equipe/admin/troca-koha`, administration permission) shows the latest.
- Preference values never enter the report (koha-preferences.md, item 8); rule values do.
- The triage destination (`tools/sysprefs-triage.json`, read only) reaches the code through
  `cargo xtask codegen` as `KohaSyspref::destination`.
- Rule fates come from `rule_effect` (W1-4): decides or note = applied; stored or hidden =
  stored without effect; left out by the migration = not brought.

## Done

(nothing committed yet)

## Next

1. Spec: koha-preferences.md (three lists) and koha-cutover.md (recording and page).
2. elzevir-data `Destination` + codegen.
3. App report types and classification; CLI lists.
4. Audit-only command, store dispatch and reader, audit entities.
5. Page, Fluent (en, pt-BR), staff bar entry, tests.
6. Checks; delete this file; open the draft PR.

## How to check

`cargo nextest run -p elzevir-app koha_switch_report`, `cargo nextest run -p elzevir --test cli`,
the web test of the page, then the full list in CLAUDE.md.
