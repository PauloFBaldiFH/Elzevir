# Koha reference alignment: 26.05.05 to 26.05.06

> Card `T-E8` of the [evolution roadmap](../architecture/03-reconstruction-strategy.md#evolution-roadmap-v75-audit), closed on 2026-12-20. Exit class: N3.

The oracle was upgraded to Koha 26.05.06 while `reference/koha` and `koha-lock.json` still named 26.05.05. This card moved the reference to the version the oracle runs, recorded the circulation scenarios again, and gave each change of 26.05.06 in a parity area a destination. The next version change follows the same steps.

## What was done

1. **Reference and lock.** `reference/koha` is at tag `v26.05.06-1`, and `koha-lock.json`, the extracted data in `data/koha-26.05/` and the generated code follow it. Two preferences changed: `AmazonLocaleTld` left Koha and `SCOLoadHoldsByDefault` arrived (`tools/sysprefs-triage.json`).
2. **Recordings.** The 13 files of `scenarios/circulacao/` were recorded again on 26.05.06, in the library time zone. No recording showed a change of behavior: the differences were dates, record numbers, amounts that follow the calendar, and setup. The SIP2 conversation holds placeholders only.
3. **One ported rule.** `C4::Reserves::ModReserveAffect` now refuses to set a hold aside for an Item lent meanwhile (Koha bug 43803). Elzevir does the same ([holds](../specs/circulation/holds.md), item 15), with the scenario `reservas-exemplar-emprestado.koha.json`.

## The other changes of 26.05.06 in parity areas

Each was read in the source, between the two tags. None needs a new rule or a deviation.

| Koha change | Destination | Reason |
|---|---|---|
| `C4::Reserves::AddReserve` and `ModReserve` keep the day the patron asked the hold to end (`patron_expiration_date`) apart from `expirationdate`; `Koha::REST::V1::Holds` and `Koha::Club::Hold` pass it on | Not applicable | A hold in Elzevir has no end day asked by the patron ([holds](../specs/circulation/holds.md), "Outside this part"). The migration still counts queued holds that carry `expirationdate` in its report ([Koha migration, part 2](../specs/migration/koha-circulation.md), item 6). |
| `C4::Circulation::ProcessOfflineIssue` puts a hold found for another patron back in the queue when an offline checkout takes its Item (Koha bug 43727) | Not applicable, under a deviation already listed | Elzevir accepts no offline transactions ([SIP2](../specs/circulation/sip2.md), item 29, and [known deviations](../known-deviations.md)). The SIP2 code of Koha did not change for these messages. |
| `C4::Circulation::MarkIssueReturned` uses the loan's branch as the check-in branch when there is no session | Already holds | Every check-in in Elzevir names its branch: `returned_loans.return_branch_id` is required and written in one place. |
| SIP2: `AE` carries the patron's name when `ae_field_template` is empty, also in the answer to Patron Enable | Already holds | Elzevir has no field templates and always sends the name in `AE`. The oracle has no template, and the recording carries the name. Patron Enable (`25`) is not handled (a deviation already listed). |
| `C4::Reserves::_koha_notify_reserve` skips the `itiva` transport without queuing a notice | Not applicable | Elzevir has no telephone transports ([message preferences](../specs/circulation/message-preferences.md), item 2). |
| `C4::Members::GetBorrowersToExpunge` takes `exclude_nonzero_balance`, moved into SQL from `tools/cleanborrowers.pl` | Not applicable | Same behavior in Koha, written elsewhere, and outside the parity areas. Elzevir's retention run already spares a patron who owes ([LGPD](../specs/circulation/lgpd.md), item 14). |
| `Koha::Patrons::check_for_existing_matches` reports a duplicate only when the record on file shares at least one value | Already holds | Outside the parity areas. Self-registration compares the surname, which a patron on file always has, so a match always shares a value ([patron account](../specs/opac/patron-account.md), item 37). |

## What was not run again

The Elzevir side of the holds-to-pull proof (`switch-from-koha` and `pull-koha` over the dump) was not run again: the dump stays on the oracle and on Paulo's machine. The Koha side was recorded again and the replay tests pass against it.
