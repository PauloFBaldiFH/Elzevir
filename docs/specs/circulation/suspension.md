# Suspension at overdue check-in

> Status: task 3.5, parts c and d, and task 3.9, part b (suspension from an overdue notice and removal by staff). Based on Koha 26.05.05.

## 1. Behavior

1. An overdue [check-in](check-in.md), item 3, can suspend the patron. Circulation rules come from the desk branch (the item is already there when Koha calculates), the patron category, and the item policy. The calendar is that of the same branch.
2. With no `finedays`, or with `finedays` set to 0, there is no suspension.
2a. **A loan by the hour never suspends** (DEV-0058). Where the rules lend by the hour (`lengthunit` = `hours`), a late return is fined as [fines](fines.md) say and brings no suspension, whatever `finedays` holds. A rule that does nothing says so, so that nobody counts on it: beside "Suspension in days" on the [rules screen](rules.md), item 17, and in the [loan simulator](loan-simulator.md), item 7, and, for each suspension rule that comes from Koha, in the report of the [switch](../migration/koha-cutover.md), item 11a. The three read the same two functions as the return, `lends_by_the_hour` and `suspension_reach`. Paulo decided on 2026-12-28 to keep it so and to say it.
3. Overdue days are counted as for [fines](fines.md). With `finesCalendar` = `noFinesWhenClosed` (the default), closed days do not count, and neither do the days after the patron claimed that they had already returned the Item ([return claims](return-claims.md), item 18; DEV-0025). There is no suspension unless overdue days exceed the grace period (`firstremind`).
4. Suspension is `(overdue days − firstremind) × finedays`: the grace days are not counted (Koha takes the grace away from its duration of days late in place while testing it, and its own test expects `(5 - 1) * 2`; before evolution roadmap item `W1-8d` Elzevir counted them). With `suspension_chargeperiod` above 1, divide by that value and round down. If `maxsuspensiondays` is filled in, the suspension cannot exceed it.
5. It starts on the check-in date. With `CumulativeRestrictionPeriods` enabled (off by default) and an ongoing suspension, it starts at the end of that suspension.
6. With `SuspensionsCalendar` = `noSuspensionsWhenClosed` (the default), count only open days, as in due date calculation with `useDaysMode` = `Calendar`. With `ignoreCalendar`, count all days.
7. The patron has at most one suspension for overdue check-in, one for an overdue notice ([notices](notices.md), item 15), and one for a notice that failed (item 17a there). A new check-in suspension can only extend the current one. If the current one ends later, retain it. A suspension without an end date is replaced with the new date, as in Koha, which compares only two dates.
8. The suspension applies through the day before it ends. On the end date the patron can borrow (Koha: `is_debarred` compares the date with the current time).
9. When check-in suspends a patron, the response says how long the suspension applies.
9a. If an overdue return calls for a suspension and the calendar runs out of open days, the loan still ends. The desk and the header name the branch and ask staff to check its calendar and review the suspension. No new suspension is recorded and any existing one stays as it was. A return with no suspension due gives no such warning.
10. Checkout to a suspended patron is impossible (Koha: `DEBARRED` and `USERBLOCKEDWITHENDDATE`, or `USERBLOCKEDNOENDDATE` without an end date). With both suspensions, the one ending later applies, and a suspension with no end date takes precedence over any date (Koha: `UpdateBorrowerDebarmentFlags`). This rejection precedes the expired-account rejection.
11. Patron restrictions are excluded from the import summary.
12. **Lift a suspension.** With circulation permission, each effective suspension appears in the patron record with a "Lift" button (`circ.lift_restriction` command, Koha: `DelUniqueDebarment`). Lifting a suspension the patron does not have is rejected.
13. **Closed days and accumulation are institution choices** (evolution roadmap item `W1-8d`). `SuspensionsCalendar` (item 6) and `CumulativeRestrictionPeriods` (item 5) are choices of the group "Closed days" under Administration ([policy choices](../operations/policy-choices.md), item 25): `circulation.closed_days.suspensions_calendar` (`noSuspensionsWhenClosed` or `ignoreCalendar`) and `circulation.closed_days.cumulative_restriction_periods` (yes or no), each with Koha's default. They block patrons, so a change needs its reason. The days late follow `circulation.closed_days.fines_calendar` ([overdue fines](fines.md), item 12), as in Koha. The same resolved values decide the suspension at the desk and over SIP2.

### Restrictions placed by the staff

Evolution roadmap item `W2-11`. The suspensions above come from a rule; these come from a decision of a person.

14. **Types.** The library keeps a register of restriction types ("Damage to the collection", "Conduct"), each a name of 1 to 100 characters, unique whatever the case (`circ.change_restriction_type`). Elzevir ships none. A type taken out of the register, or renamed, leaves the restrictions already placed with the name they had.
15. **Placing.** With the permission to manage restrictions, `circ.restrict` restricts a patron with a **reason** for the staff (1 to 500 characters), and, if the staff want, a type, the day it ends, and a text for the patron (up to 500 characters). Without an end it holds until lifted. The account and the moment are kept. An end that is today or before is refused, since it would stop nothing (item 8); an unknown or anonymized patron and an unknown type are refused.
15a. **Sent twice.** A double click on "Restrict", or the page sent again, restricts once: the form names its sending ([orders](../acquisitions/orders.md), item 29), and while the restriction of the first sending is there the second writes nothing and answers with the page. Koha writes both, and the second is easy to miss when the first is lifted.
16. **What it stops.** The same as a suspension: checkouts and holds, and renewals as `RestrictionBlockRenewing` says (Koha: `is_debarred` looks at every restriction together, whatever its type). It holds through the day before it ends (item 8). With several, the latest end applies, and one without an end takes precedence (item 10). The desk, the OPAC, the API and SIP2 read the same restrictions.
17. **Who reads what.** On the record the staff read the type, the reason, who placed it and when. The patron reads until when and the text written for them, on their account and in the API (`kind` `staff`, `message`), and never the reason.
18. **Lifting.** `circ.lift_manual_restriction` lifts one restriction, named by its number, with a reason of its own. A patron may have several, and each is lifted alone; the "Lift" of item 12 concerns only the ones the rules made. Lifting one that is not there, or that is another patron's, is refused. So is the one that came with the closing of the record: it leads to the reversal of the closing ([discharge](discharge.md), item 14).
19. **Merging.** The restrictions the staff placed on both records all stay on the one kept, with their entries in the History.
20. **History.** Placing and lifting show in the patron's History with the account, the moment and the reason.
21. **Anonymizing.** The reason, the text for the patron and the reason for lifting leave the restriction and `audit_log` ([LGPD](lgpd.md), item 5). The restriction itself stays with the anonymized record, as every suspension does.
22. **The page.** `GET /equipe/leitores/{id}/restricoes`, for who operates the desk and manages restrictions, is where the staff restrict a patron and lift what they placed. It lists the restrictions of the staff that hold today, each with its end, type, reason, author and day, and a form that lifts it with a reason; one a rule made is named there and lifted on the record (item 12). Below is the form that places one: the reason, the type (only when the register has any), the end and the text for the patron. A refusal keeps what was typed and says what to correct. After a change that went through, the page opens again at its address, so that reloading it places nothing twice. The form warns before what was typed is lost.
23. **The ways in.** The Registration section of the record has "Restrict", beside the other rare actions. In the Situation, "Lift" at a restriction of the staff opens the page at that restriction. "Why?" of a stop by a restriction says its type, reason, author and day to everyone who operates the desk, with or without the permission to lift it.
24. **The register of types** is `GET /equipe/circulacao/restricoes`, in Administration, for the back office of circulation: a new type, another name, and taking a type out.

### The suspension explained

Evolution roadmap item `W2-32`. A suspended patron, at the desk and in their own account, reads why, since when, until when and by which rule.

25. **What is kept.** A restriction a rule makes keeps its origin with it, written in the same transaction by the command that makes it: for a late check-in, when the loan was due and when it came back, the day of a claim that stopped the days late ([return-claims](return-claims.md), item 18), the days late, the grace, the values of the rules at that moment (`finedays`, `suspension_chargeperiod`, `maxsuspensiondays` when it limited the suspension), whether closed days were left out, the end of the suspension it was added to (item 5), and the scope of the `finedays` rule; for an overdue notice, its level and the scope of the overdue rule; for a notice that failed ([notices](notices.md), item 17a), that the library's choice made it. These are values, not a written text, so each language words them, and a rule changed later does not change what is said of a suspension already made. The title is not kept: the suspension must not become a reading history.
26. **Which origin stays.** With item 7, the origin is the one of the suspension whose end stays: a new one that ends later brings its own, and one that ends before or on the same day leaves the origin there. The suspension counts from the day it was made while it holds; one made after the last ended counts from its own day. In a merge of two records the later end comes with its own origin and day.
27. **An origin not known is said.** A suspension from the Koha switch says it came from Koha, which does not tell the rule; one from a patron spreadsheet says so; one made before this item says that its origin was not recorded. None is guessed.
28. **At the desk.** The restriction says until when and the calculation: "Suspended until 5 January 2027: 3 days late, 2 days of suspension for each." "Why?" in the Situation, and the page of the restrictions, add since when, the due date and the return, the day of the claim, the grace, the rule with its value and scope, what limited it, and where it was counted from. With a suspension and a restriction by overdue notice, each says its own.
29. **In the patron's account.** The same facts in plain words, without the name of a rule or its scope: since when, the late return, the day of the claim, the days late and how many days each one suspends. The patron of an overdue notice reads which notice it was. The API keeps its fields.
30. **Privacy.** The origin is personal data: it goes into the export of the patron's data and leaves the restriction when the patron is anonymized (item 21).

## 2. Origin in Koha

- `C4::Circulation::AddReturn`, `_debar_user_on_return`, `_calculate_new_debar_dt`, `_GetCircControlBranch` (`CircControl` and `HomeOrHoldingBranch`: [which branch supplies the rule](branch-rules.md), item 3; the item is at the desk by then).
- `Koha::Patron::Debarments::AddUniqueDebarment`, `Koha::Patron::is_debarred`.
- `Koha::Patron::Debarments::AddDebarment`, `DelDebarment` and `UpdateBorrowerDebarmentFlags`, `members/mod_debarment.pl`, and the `restriction_types` table (items 14 to 18). Koha asks for `edit_borrowers` to place and lift; here it is the permission to manage restrictions, Koha's `manage_restrictions`.
- `C4::Circulation::CanBookBeIssued` (`DEBARRED`, `USERBLOCKEDWITHENDDATE`, `USERBLOCKEDNOENDDATE`).

## 3. Parity

`exigida`. Evidence so far: `crates/elzevir-domain/src/suspension.rs` (grace period, interval, maximum, cumulative calculation, calendar), `crates/elzevir-store/tests/checkout.rs` (overdue check-in suspends, checkout rejected until the end, new suspension does not shorten the current one), and `crates/elzevir/tests/checkin_oracle.rs`, which replays `scenarios/circulacao/devolucao-renovacao.koha.json`. A check-in four days past the due date, with a weekend and holidays during the overdue period and the suspension, gives the same end date as Koha, and the next checkout is rejected with `DEBARRED` and `USERBLOCKEDWITHENDDATE`.

`crates/elzevir-domain/tests/data/koha-suspensions-closed-days-oracle.tsv`: the oracle's `_calculate_new_debar_dt` for the 8 combinations of `finesCalendar`, `SuspensionsCalendar` and `CumulativeRestrictionPeriods` (item 13), for a patron with no suspension and one suspended until a closed day, over 8 pairs of due date and return on a fictional branch closed on Sundays and four dated days around the turn of the year (due on a closed day, two closed days in a row, returned on a closed day, grace). Recorded by `tools/koha-parity/suspensions_closed_days.pl` in a transaction rolled back, with `OVERRIDE_SYSPREF_*`; the replay (`policy_suspensions_oracle.rs`) agrees on all 128 lines.

`crates/elzevir-store/tests/data/koha-manual-restrictions-oracle.tsv`: what `CanBookBeIssued` answers on the oracle for 14 patrons with one or two restrictions, of the staff, of a type the library made, and of the rules, ended or not (`tools/koha-parity/manual_restrictions.pl`; item 16). `the_staffs_restrictions_stop_what_koha_stops` gives the same answer in each.

Items 14 to 21: `crates/elzevir-app/src/restrictions.rs` (texts and dates) and `crates/elzevir-store/tests/checkout_restrictions/mod.rs` (what a restriction stops and until when, two at once, lifting, the types, the merge, the anonymization).

Items 25 to 30 are Elzevir's own: Koha keeps no origin of a suspension beyond its type. Tests: `crates/elzevir-domain/src/suspension.rs` (the calculation gives the same end as before, over the oracle's 128 lines too), `crates/elzevir-store/tests/checkout_restrictions/origins.rs` and `crates/elzevir-web/src/suspension_reason/tests.rs`.

## 4. Edge cases

1. Overdue check-in with only closed days in between: no overdue days and no suspension.
2. Suspension ending today: the patron can borrow.
3. Two overdue check-ins on the same day: the longer suspension remains, with its origin.
4. A rule whose branch, category or policy was deleted since: its scope says so, and not "any".
5. A suspension for every loan, in a library that also lends by the hour: the loans by the day suspend, and those by the hour do not. The rules screen says it at the scope that lends by the hour, and the report of the switch at the general rule too.

## 5. Outside this part

- Whether a suspension prevents a renewal is a choice of the library, off by default ([desk exceptions](desk-exceptions.md), item 29).
- Koha's limits by type (`lift_after_payment`, `fee_limit`) come later. When a return ends the suspension an overdue notice made is item 17a of [notices](notices.md).

## 6. Deviations

- [DEV-0058](../../known-deviations.md): a loan by the hour never suspends (item 2a). Koha suspends by the hour too, for 24 times the days of the rule.
- Koha accepts a restriction without a comment, one that ended in the past, and lifts without asking why. Here placing and lifting need a reason, and an end that has come is refused (items 15 and 18).
- Koha shows the patron the comment written by the staff. Here the staff's reason and the text for the patron are two fields (item 17).
