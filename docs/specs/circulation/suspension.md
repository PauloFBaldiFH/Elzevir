# Suspension at overdue check-in

> Status: task 3.5, parts c and d, and task 3.9, part b (suspension from an overdue notice and removal by staff). Based on Koha 26.05.05.

## 1. Behavior

1. An overdue [check-in](check-in.md), item 3, can suspend the patron. Circulation rules come from the desk branch (the item is already there when Koha calculates), the patron category, and the item policy. The calendar is that of the same branch.
2. With no `finedays`, or with `finedays` set to 0, there is no suspension.
3. Overdue days are counted as for [fines](fines.md). With `finesCalendar` = `noFinesWhenClosed` (the default), closed days do not count. There is no suspension unless overdue days exceed the grace period (`firstremind`).
4. Suspension is `dias de atraso × finedays`. With `suspension_chargeperiod` above 1, divide by that value and round down. If `maxsuspensiondays` is filled in, the suspension cannot exceed it.
5. It starts on the check-in date. With `CumulativeRestrictionPeriods` enabled (off by default) and an ongoing suspension, it starts at the end of that suspension.
6. With `SuspensionsCalendar` = `noSuspensionsWhenClosed` (the default), count only open days, as in due date calculation with `useDaysMode` = `Calendar`. With `ignoreCalendar`, count all days.
7. The patron has at most one suspension for overdue check-in and one for an overdue notice ([notices](notices.md), item 15). A new check-in suspension can only extend the current one. If the current one ends later, retain it. A suspension without an end date is replaced with the new date, as in Koha, which compares only two dates.
8. The suspension applies through the day before it ends. On the end date the patron can borrow (Koha: `is_debarred` compares the date with the current time).
9. When check-in suspends a patron, the response says how long the suspension applies.
10. Checkout to a suspended patron is impossible (Koha: `DEBARRED` and `USERBLOCKEDWITHENDDATE`, or `USERBLOCKEDNOENDDATE` without an end date). With both suspensions, the one ending later applies, and a suspension with no end date takes precedence over any date (Koha: `UpdateBorrowerDebarmentFlags`). This rejection precedes the expired-account rejection.
11. Patron restrictions are excluded from the import summary.
12. **Lift a suspension.** With circulation permission, each effective suspension appears in the patron record with a "Lift" button (`circ.lift_restriction` command, Koha: `DelUniqueDebarment`). Lifting a suspension the patron does not have is rejected.

## 2. Origin in Koha

- `C4::Circulation::AddReturn`, `_debar_user_on_return`, `_calculate_new_debar_dt`, `_GetCircControlBranch` (`CircControl` = `ItemHomeLibrary`, `HomeOrHoldingBranch` = `holdingbranch`).
- `Koha::Patron::Debarments::AddUniqueDebarment`, `Koha::Patron::is_debarred`.
- `C4::Circulation::CanBookBeIssued` (`DEBARRED`, `USERBLOCKEDWITHENDDATE`, `USERBLOCKEDNOENDDATE`).

## 3. Parity

`exigida`. Evidence so far: `crates/elzevir-domain/src/suspension.rs` (grace period, interval, maximum, cumulative calculation, calendar), `crates/elzevir-store/tests/checkout.rs` (overdue check-in suspends, checkout rejected until the end, new suspension does not shorten the current one), and `crates/elzevir/tests/checkin_oracle.rs`, which replays `scenarios/circulacao/devolucao-renovacao.koha.json`. A check-in four days past the due date, with a weekend and holidays during the overdue period and the suspension, gives the same end date as Koha, and the next checkout is rejected with `DEBARRED` and `USERBLOCKEDWITHENDDATE`.

## 4. Edge cases

1. Overdue check-in with only closed days in between: no overdue days and no suspension.
2. Suspension ending today: the patron can borrow.
3. Two overdue check-ins on the same day: the longer suspension remains.

## 5. Outside this part

- Hourly loans do not yet cause suspension. Koha mixes hours and days in that calculation (`DateTime::Duration` with `finedays × 24`), and the oracle has yet to verify this.
- `RestrictionBlockRenewing` (off by default): suspension does not prevent renewal.
- Manual restrictions and `AutoRemoveOverduesRestrictions` (default `no`) come later.

## 6. Deviations

None.
