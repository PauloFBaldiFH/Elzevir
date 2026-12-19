# Handoff: T-E8, align the Koha reference with the oracle

Branch `claude/project-thread-5csjem`, restarted from `main` for each slice. Roadmap card `T-E8`
(doc 03, "Evolution roadmap (v7.5 audit)"). Exit class N3.

## Goal

`reference/koha` and `koha-lock.json` pin the Koha version the oracle runs (26.05.06). The recordings in
`scenarios/circulacao/` are made again and compared; each difference is a Koha behavior change (port
the rule, failing test first), recording noise, or a deviation Paulo approves.

## Done

- PR 1 (#1278, merged 2026-12-19): submodule, lock, generated inventory, triage,
  `vencimento-emprestimo-padrao` recorded again.
- PR 2 (this branch): `regras-efetivas`, `emprestimo`, `devolucao-renovacao`, `multa-conta`,
  `reservas`, `reservas-devolucao`, `holds-to-pull-default` and `holds-to-pull-wide` recorded again on
  2026-12-19 in `America/Sao_Paulo`. Elzevir reproduces all of them. Recorder fixes: the version comes
  from `koha-lock.json`, the HTTP basic box is optional, and loan lists ask for every page.

## Next

1. `sip2.koha.json`: the recorder runs on the oracle VM and needs `ELZEVIR_SIP_LOGIN`,
   `ELZEVIR_SIP_PASSWORD`, `ELZEVIR_SIP_PATRON`, `ELZEVIR_SIP_PATRON_PASSWORD` and `ELZEVIR_SIP_ITEM`,
   which the cloud environment does not hold. Asked Paulo. Set `KOHA_VERSION` in
   `tools/sip2-recorder/record.py` to the pinned version in that slice. Watch the `AE` field of patron
   status, patron information and patron enable (`C4/SIP/Sip/MsgType.pm`: the patron's name when
   `ae_field_template` is empty).
2. PR 3: port `C4::Reserves::ModReserveAffect`'s new refusal: a hold is not set aside for an Item that
   is on loan, unless the hold already waits. `set_hold_aside` in `crates/elzevir-store/src/holds.rs`
   has no such check. Spec `docs/specs/circulation/holds.md` item 15 first, then a failing test, and a
   recording through `tools/holds-recorder/set_aside.py` (place a hold, check in, lend the Item, then
   confirm the hold).
3. Read the other parity changes and decide each: `AddReserve`'s separate `patron_expiration_date`,
   `ProcessOfflineIssue` reverting another patron's found hold (Elzevir answers `96` to a no-block
   checkout), `MarkIssueReturned` without a session.
4. Final PR: version mentions (`CLAUDE.md`, `reference/README.md`, `docs/known-deviations.md`, the
   recorders' documentation).

## Decisions

- Recordings are made in `America/Sao_Paulo` (Paulo, 2026-12-19). Check `C4::Context->tz` on the
  oracle before every recording session.
- The holds-to-pull state is set up with `pull-setup.sql` through `koha-mysql` and undone row by row
  (the agent account cannot dump and restore). The Elzevir side of that proof (`switch-from-koha`
  and `pull-koha` on the prepared dump) was not run again: the dump does not leave the oracle. Koha's
  answer is the same row for row, so the earlier result stands.

## Dead ends

- `/api/v1/checkouts?checked_in=true` answers 20 rows a page; the sample patron has more closed
  loans than that, so the recorders lost the loan they had just returned until `_per_page=-1`.

## How to check

```sh
cargo nextest run -p elzevir -p elzevir-scenarios -p elzevir-app -E 'binary(/oracle/) or binary(rules) or binary(recorded) or test(/recording_of_the_oracle/)'
cargo xtask ci
```
