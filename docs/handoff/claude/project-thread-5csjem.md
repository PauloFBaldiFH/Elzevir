# Handoff: T-E8, align the Koha reference with the oracle

Branch `claude/project-thread-5csjem`, restarted from `main` for each slice. Roadmap card `T-E8`
(doc 03, "Evolution roadmap (v7.5 audit)"). Exit class N3.

## Goal

`reference/koha` pins the Koha the oracle runs (26.05.06); recordings are made again and compared;
each behavior change of 26.05.06 in a parity area is ported (failing test first) or becomes a
deviation Paulo approves.

## Done

- PR 1 (#1278) and PR 2 (#1285), merged 2026-12-19: pin, inventory, nine recordings made again.
- PR 3 (this branch): `C4::Reserves::ModReserveAffect`'s new refusal (bug 43803). Spec
  `docs/specs/circulation/holds.md` item 15; recorder `tools/holds-recorder/on_loan.py` and its
  recording `scenarios/circulacao/reservas-exemplar-emprestado.koha.json`; replay in
  `crates/elzevir/tests/holds_aside_oracle.rs` (failed before the rule: Elzevir set the hold
  waiting for an Item on loan); `HoldRefused::ItemOnLoan` and the check in `set_hold_aside`
  (`crates/elzevir-store/src/holds.rs`); Fluent message in both languages.

## Next

1. `sip2.koha.json`: Paulo ran the recorder on the VM (2026-12-19) with a patron of another
   category, without address, e-mail, phone or birth date, so the recording would lose those
   fields. Asked him to run it again with the sample patron. Adopting it then needs the replay
   (`crates/elzevir/tests/sip2_oracle.rs`) to take the day and the patron password from the
   recording, and the title masked as `ITEMTITLE` as in the committed file.
2. Decide the remaining parity changes of 26.05.06: `AddReserve`'s separate
   `patron_expiration_date`, `ProcessOfflineIssue` reverting another patron's found hold (Elzevir
   answers `96` to a no-block checkout), `MarkIssueReturned` without a session.
3. Final PR: version mentions (`CLAUDE.md`, `reference/README.md`, `docs/known-deviations.md`).

## Decisions

- The hold of the new recording belongs to a fictional patron the recorder adds and removes through
  the REST API; the sample patron is the one who borrows. The oracle has one sample patron only.
- A hold already waiting is confirmed again even when its Item is on loan, as Koha does
  (`!$already_on_shelf`). That branch has no recording: it needs a state the screens do not reach.
- SIP2 keeps answering as before when the set-aside is refused after a check-in: the Item is
  returned all the same (`crates/elzevir-sip2/src/server/circulation.rs`).

## Dead ends

- `tools/holds-recorder/record.py` shadows `tools/circ-rules-recorder/record.py` when the holds
  recorder's folder comes first in `sys.path`.

## How to check

```sh
cargo nextest run -p elzevir -p elzevir-store -E 'binary(holds_aside_oracle) or binary(checkout)'
cargo xtask ci
```
