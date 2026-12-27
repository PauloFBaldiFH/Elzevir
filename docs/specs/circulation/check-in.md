# Check-in

> Status: task 3.5, parts a, c, and d. Suspension is in [suspension](suspension.md) and fines in [the patron account](account.md) (3.7). Holds found at check-in are in [holds](holds.md), items 13 to 15 (3.8b). Based on Koha 26.05.05.

## 1. Behavior

1. The `circ.checkin` command requires circulation permission and receives the barcode, desk branch, and time in the library's time zone. Trim spaces from the barcode. At the staff desks the desk branch is the session's active branch ([staff profiles](../operations/staff-profiles.md), items 50 to 55), which the desk names and does not ask for (item `W2-02`); SIP2 sends its own.
2. Rejections with no writes: unknown barcode (Koha: `BadBarcode`), a branch where the network does not take the item back ([which branch supplies the rule](branch-rules.md), item 7), and withdrawn item (`withdrawn` differs from 0 with `BlockReturnOfWithdrawnItems` enabled, the default). The library chooses it, and the lost Item of item 5, under Administration > Policy choices ([desk exceptions](desk-exceptions.md), items 25 and 26).
3. If there is a loan, it ends and moves to closed loans with the check-in date and desk branch. The patron remains recorded only when their reading history is retained ([patrons](patrons.md), §5). The response identifies who had the item and whether it was overdue (due date before check-in, Koha: `is_overdue`). Overdue check-in can suspend the patron ([suspension](suspension.md)).
4. Check-in still happens without a loan (Koha: `NotIssued`). The item goes to the desk branch and follows the transfer rules.
5. A lost item is found (lost returns to 0, Koha: `WasLost`). With `BlockReturnOfLostItems` enabled (off by default), it remains lost, the loan continues, and there is no transfer.
6. The item is now at the desk branch.
7. Its return destination comes from the `returnbranch` rule for the item's policy at the branch the network chose: the one the item belongs to (the default), the one it is at, or the desk's (Koha: `CircControlReturnsBranch`; [which branch supplies the rule](branch-rules.md), item 8):
   - no rule, or `homebranch`: the home branch;
   - `holdingbranch`: the branch where it was before check-in;
   - `noreturn`: stays where it was checked in;
   - `returnbylibrarygroup`: the branch of the checkin when it shares returns with the home branch ([branch-groups.md](../operations/branch-groups.md), item 11), else the home branch.
8. Transfers:
   - an open transfer to the desk branch arrives (Koha: `TransferArrived`);
   - an open transfer to another branch continues, and the response says where the item should go (`WrongTransfer`);
   - with no open transfer and a different return branch, send the item there (`AutomaticItemReturn` enabled, the default). If the library chose otherwise, the response reports the need (`NeedsTransfer`), and the desk sends the item with a button ([which branch supplies the rule](branch-rules.md), item 8). The reason is `ReturnToHome` or `ReturnToHolding`.
   - an item filling a hold is neither sent nor flagged (Koha: `ResFound`). The hold determines what to do with it. A waiting hold whose patron asked to cancel it is cancelled before the item looks for a hold ([holds](holds.md), item 44).
9. Closed loans and transfers are excluded from the import summary.

### In-house use (task 7.8)

10. A check-in of an Item that is not on loan records an **in-house use** when the library chose it under Administration > Policy choices ([policy choices](../operations/policy-choices.md), item 29), or, with nothing saved there, `[circulation] record_local_use = true` in `elzevir.toml` (Koha: `RecordLocalUseOnReturn`, off by default). `switch-from-koha` saves the value Koha had. The choice applies at the staff desk, at the patron record, and to SIP2 terminals (Koha's SIP check-in calls `AddReturn` too).
11. The use is an event without a patron: the Item, the desk branch, and the time (migration 88, `local_uses`; Koha: a `statistics` row of type `localuse` and `items.localuse` plus one). Nothing else of the check-in changes: the Item still moves to the desk branch, follows the transfer rules, is found when lost, and answers a hold.
12. The desk says "Recorded as in-house use." with the check-in. A check-in that ends a loan, or that keeps a lost Item's loan, records no use. A refused check-in (unknown barcode, withdrawn Item that may not be returned) records none. Neither does a reading at the staff's desk that repeats a return made in the last 5 minutes ([operating by code](../catalog/barcode-scan.md), item 21; [DEV-0015](../../known-deviations.md)).
13. The [circulation report](../operations/reports.md), item 4a, counts the uses. Out of scope: a statistical patron category (Koha `category_type` `X`, whose checkouts are recorded as local use), the count on the Item's page, and the count on Koha's Items without a dated row. The Koha migration of past uses is in [Koha circulation](../migration/koha-circulation.md), items 22 and 23.

### Where a check-in is sent from (evolution roadmap `W2-01`)

14. The check-in desk (`/equipe/circulacao/devolucao`), the patron record, SIP2, and the staff header's Check-in scope all send the same `circ.checkin` command. The header's scope sends the barcode with `POST /equipe/busca` and checks the Item in at once, at the session's active branch ([staff profiles](../operations/staff-profiles.md), items 50 to 55), with no question about the branch (interface §22 item 2, decision F-07). Without scripts the answer is the check-in desk, saying what happened as if the barcode had been read there, with its field empty and focused. With scripts the answer is one line of the header's result strip, with the same sentences and the button that sets the Item aside for a hold, and the operator stays on the screen they were on ([barcode scan](../catalog/barcode-scan.md), item 20). An installation without branches has no branch to check in at: the header then opens the desk with the code filled in, as before `W2-01`.

### A return date the desk gives (evolution roadmap `W2-14`)

15. The `circ.checkin` command may carry a **return date**: the moment the Item came back, when that was before the check-in is made (the book left in the return box on Friday and checked in on Monday). Koha: `AddReturn` with `$return_date`, which `circ/returns.pl` sends under `SpecifyReturnDate`. Without one, the return date is the time of the check-in, as before.
16. The loan reads the return date as if the check-in had happened then: the loan ends with it as its check-in date in the closed loans, the response says the loan was overdue when it was due before it (Koha: `is_overdue($return_date)`), and the fine and the suspension count the days late up to it. Everything else happens at the time of the check-in: the Item moves to the desk branch, follows the transfer rules, answers a hold, and the check-in notice and the audit entry carry the time of the check-in. The audit entry also keeps the return date given, so the History says who gave which date.
17. **Fine.** The fine is the one of a late return on that date ([fines](fines.md)), with the closed days of the branch counted as for any return (`finesCalendar`). A fine the daily run had already grown is brought to that amount, down as well as up; when the return date is not late, the grown fine goes to zero and, with nothing paid on it, is gone (Koha: `_CalculateAndUpdateFine` brings a backdated fine to 0, and `_FixOverduesOnReturn` deletes a zero fine). Koha's `CalculateFinesOnBackdate` only charges a backdated return when `CalculateFinesOnReturn` is off; Elzevir always charges on return (decision F-01), so the oracle gives the same fine with both of its values and the preference has no setting.
18. **Suspension.** The suspension counts the days late up to the return date and starts on it, with the closed days counted as `SuspensionsCalendar` says ([suspension](suspension.md)). A suspension that would already have ended by the time of the check-in is still recorded, as Koha records it.
19. **A closed day** is a valid return date: the box was emptied on a day the branch was closed. The fine and the suspension count it as Koha does (recorded: a Sunday and a holiday).
20. **Refusals**, with nothing written: a return date after the time of the check-in (`ReturnedInFuture`, with the date given) and a return date before the loan began (`ReturnedBeforeCheckout`, with the day of the checkout). Koha accepts both: it charges the fine up to a future date, and closes a loan that ends before it began. Elzevir refuses them ([DEV-0009](../../known-deviations.md)). A check-in of an Item that is not on loan uses the return date for nothing (a date after the check-in is still refused): the in-house use and the transfer happen at the time of the check-in.
21. Who sends a return date: the check-in desk and the header's Check-in scope (items 22 to 27), and a self-check terminal, with every check-in ([SIP2](sip2.md), item 27). A terminal's date later than the check-in or before the loan began is not refused, since nobody is there to answer: the loan ends at the check-in.
22. **Modes.** The check-in desk and the header's Check-in scope have a mode that says when the Items read came back: **Now**, **Return box**, and **Date given**. Every reading takes the mode's date until the operator changes it. Koha: `circ/returns.pl` with `dropboxmode` ("Book drop mode") and `return_date_override` with "Remember return date".
23. **Return box.** The date is the last open day before today at the desk's branch, at the reading's time of day, following the branch's `daysmode` rule as Koha does (Koha: `Koha::Checkouts::calculate_dropbox_date`): `Calendar` and `Datedue` go back to the last open day, `Dayweek` goes back a week at a time from a closed day that is not weekly, and `Days` takes yesterday even when it was closed. The store computes it (`LoanDesk::return_box`) and the control shows it before anything is read. A branch whose calendar has no open day behind today does not offer the mode, and a reading that asks for it is refused. An Item lent after the box's date cannot have waited in the box since then: its loan ends at the check-in, and the result says so.
24. **Date given.** The operator gives a day and, if it matters, a time. Without a time the whole day counts, so the loan ends at 23:59 of that day: a loan due that day, or made that day, is not later than its own return. Today without a time is now. The refusals of item 20 say the date given or the day the loan began, and the next step; a mode without a date is refused too. A refusal keeps the mode and the date, to be corrected.
25. **The result says both dates** when the loan ended on another date than the reading's: "Returned: 0001, on 2026-12-18 (read on 2026-12-21)."
26. **The mode is always in sight and always ends.** Off "Now" the control is a band in a color of its own with the date in use, in the form it belongs to and, on the desk's screen, also in the header, which stays on the screen (on a phone, only in the desk's form, beside its field). The mode is only in the page's form, never in the session: another tab does not get it, and it goes back to "Now" when the operator leaves the screen or, in the header, changes the scope. It also ends at midnight: the form says the day the mode was chosen, and a reading on another day is refused with nothing written, because either date could be the wrong one; the control is then back at "Now". The audit entry keeps the date and whether the box, the operator or a terminal gave it, with the account that did, and the line of the check-in in the History of the patron and of the Item says both when the date is another minute than the reading's: "Returned 0001 with the return box's date, 2026-12-18 10:00."
27. **Keyboard.** `F6` goes to the next mode and `Shift+F6` to the previous one, in the Check-in scope and at the desk; "Date given" takes the focus to the date, and the other modes to the barcode. `Enter` in the date or the time goes to the barcode and sends nothing. Without scripts the control works as any form's, and the header's reading opens the desk in the same mode.

### What the check-in found, in one line (evolution roadmap `W2-15`)

28. **One line for each reading.** The check-in desk and the header's result strip answer a reading with the same line: the code, the Item's title, everything the check-in found, and the next step. The facts come in this order: returned (with both dates when they differ, item 25) or not on loan; recorded as in-house use; overdue; the note the patron wrote about the loan ([notes about loans](loan-notes.md), item 7); the fine charged; the suspension; a lost Item found or still lost; what the finding did to its charges, with the amounts given back or charged ([lost items](lost-items.md), item 15); a waiting hold cancelled because its patron had asked ([holds](holds.md), item 44); a transfer that arrived; the hold it answers, with the pickup branch.
29. **The next step ends the line, and there is only one**, the one that comes first:
    1. an Item that stays lost (`BlockReturnOfLostItems`): keep it at the desk until the loss is settled;
    2. an Item in transit to another branch: send it there;
    3. an Item already waiting for its hold: the hold shelf;
    4. an Item that answers a hold: set it aside, with the button that does it, or keep it apart when the account does not set Items aside ([staff profiles](../operations/staff-profiles.md), item 41);
    5. an Item sent to another branch, or that belongs at another: send it there;
    6. a withdrawn or damaged Item that stays: look at it before it goes back on the shelf, with the status;
    7. any other: back on the shelf, at the desk's branch.
30. **A refusal has its step too:** an unknown barcode is read again, a withdrawn Item stays at the desk, a transfer limit and a branch that does not take the return name the one that does, and a refused return date says how to correct it (item 24). Setting an Item aside answers with a line as well: set aside, where it goes, and the link to its slip ([holds](holds.md), item 50).
31. **No patron in the line.** It does not name who returned the Item or who placed the hold, on the desk as on the strip: their names are on the patron's record and on the hold slip. The title is the Item's, read after the check-in; when that reading fails, the line goes without a title and the check-in stands.
32. The patron record's Return says the same facts, and the step when the Item does not simply go back on the shelf. A line counts as refused in the strip only when nothing was done: a fine or a hold asks for attention, and the return is done.
33. **What the patron has, when the library wants it told.** Two choices, both off at first as in Koha, add a fact to the line of a return that ended a loan, at the staff's desks:
    - `circulation.holds.tell_waiting_holds_at_checkin` (Koha: `WaitingNotifyAtCheckin`): how many holds of the patron wait to be picked up at the desk's branch, so that they leave with them;
    - `circulation.loans.tell_debt_at_checkin` (Koha: `FineNotifyAtCheckin`): what the patron owes in all, the fine of this return included. A credit that covers the debt leaves nothing to tell.

    The facts come after the suspension. They do not name the patron (item 31), and nothing is said when there is nothing to tell. A terminal says neither, since nobody is there to be told, nor does a reading of an Item that was not on loan.

## 2. Origin in Koha

- `C4::Circulation::AddReturn`, `MarkIssueReturned`, `CanBookBeReturned` (`AllowReturnToBranch`; [which branch supplies the rule](branch-rules.md), item 7).
- `C4::Circulation::AddReturn` with `RecordLocalUseOnReturn` (`LocalUse` message, `statistics` type `localuse`).
- `C4::Circulation::AddReturn` with `$return_date`, `_CalculateAndUpdateFine`, `_debar_user_on_return`; `circ/returns.pl` (`SpecifyReturnDate`, `return_date_override`).
- `circ/returns.pl` (`WaitingNotifyAtCheckin`, `FineNotifyAtCheckin`), which name the patron and link to their record; here the line does not (item 31).
- `Koha::Checkouts::calculate_dropbox_date`, `Koha::Calendar::addDuration` (`circ/returns.pl`: `dropboxmode`, `return_date_override_remember`).
- `Koha::CirculationRules::get_return_branch_policy`, `Koha::Item::Transfer::receive`, `ModItemTransfer`.

## 3. Parity

`exigida`. Evidence so far: `crates/elzevir-domain/src/checkin.rs` (pure decision) and `crates/elzevir-store/tests/checkout.rs` (check-in through the command: return to home branch, transfer arrival, `noreturn` rule, overdue, withdrawn, lost). The oracle recording (`scenarios/circulacao/devolucao-renovacao.koha.json`) covers overdue check-in at the same branch and the resulting suspension. Interbranch transfers have yet to be recorded. The return date the desk gives (items 15 to 20) is recorded by `tools/koha-parity/backdated_returns.pl` in `crates/elzevir-store/tests/data/koha-backdated-returns-oracle.tsv` (Koha 26.05.06, 2026-12-21): fourteen cases, under both values of `CalculateFinesOnReturn` and `CalculateFinesOnBackdate`, with a fine the daily run had grown, on a Sunday and on a holiday, before the checkout and after today. `crates/elzevir-store/tests/backdated_returns.rs` gives the same fine, check-in date and suspension in every case with `CalculateFinesOnReturn` on, and the refusals of item 20 where Koha accepts. The return box's date (item 23) is recorded by `tools/koha-parity/return_box.pl` in `crates/elzevir-domain/tests/data/koha-return-box-oracle.tsv` (Koha 26.05.06, 2026-12-21): twenty cases, five days around a Sunday and two closed days under the four values of `daysmode`, all the same in `due_date::return_box_day`. The desk and the header: `crates/elzevir/tests/operate_by_code/return_date.rs` and, in the browser, `e2e/operate-by-code.mjs`. In-house use (items 10 to 13): `crates/elzevir-store/tests/in_library.rs` and `crates/elzevir/tests/holds_to_pull.rs`, and a [desk day](../migration/desk-day.md) on a copy of the oracle with `RecordLocalUseOnReturn` on (2026-12-03): check-ins without a loan, after a loan and after an on-site loan gave 6 of 6 steps the same as Koha, and 2 in-house uses on each side (Koha's `statistics` `localuse` rows). `switch-from-koha` carried the setting into `elzevir.toml`.

## 4. Edge cases

1. Check in at the home branch: stays there without a transfer.
2. Check in an item in transit to another branch: the transfer continues.
3. Check in a lost item without a loan: the item is found and returns to the home branch.
4. A withdrawn Item with `BlockReturnOfWithdrawnItems` on: Koha adds one to `items.localuse` before it refuses, but writes no `statistics` row. The Elzevir records no use, so its count matches Koha's statistics and the circulation report.

## 5. Deviations

[DEV-0009](../../known-deviations.md): a return date after the check-in or before the loan began is refused (item 20).

[DEV-0015](../../known-deviations.md): the same Item read twice at the desk counts no in-house use (item 12).
