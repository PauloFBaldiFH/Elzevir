# Holds

> Status: task 3.8, parts a (place, queue, and cancel on the patron record), b (check-in finds the hold and staff set the item aside), c (checkout prompts before lending an item for another patron's hold and fills the borrower's hold), d (cancel a hold past its pickup deadline), and e (OPAC shows the held or in-transit item, [search and record](../opac/search-and-record.md), items 4 and 7). Item 19 (suspending holds on the patron record) approved by Paulo on 2026-11-27 in Phase 6 because cutover imported suspended holds as active. Based on Koha 26.05.05.

## 1. Behavior

1. A hold is a patron's request for an Instance (any of its items, a "record-level hold") or one of its items (an "item-level hold") for pickup at a chosen branch.
2. An Instance's holds form a queue. Each unfilled hold has a position, 1, 2, 3..., with no gaps. A new hold goes to the end of the queue.
3. **Place a hold.** On the patron record, staff with circulation permission enter the barcode of an item, choose "this item" or "any item from the record," and select the pickup branch. The hold is rejected in this order (the order of Koha's `POST /api/v1/holds`):
   1. the pickup branch is unsuitable for the item (item-level hold) or for every item of the Instance (record-level hold), under item 5;
   2. the patron is suspended (`restricted`);
   3. the patron owes more than `maxoutstanding` (default 5.00), counting debits and credits (`debt_limit`), only when the patron places the hold through the OPAC or API ([patron account](../opac/patron-account.md), item 23; [API](../opac/api.md), item 16). At the desk, debt does not reject, as in Koha's staff screen (`reserve/placerequest.pl`, which only calls `CanItemBeReserved` and `CanBookBeReserved`). Paulo decided this on 2026-11-27 after the [desk-day rehearsal](../migration/desk-day.md);
   4. the patron already has `maxreserves` holds (default 50; `hold_limit`);
   5. circulation rules do not allow the hold (item 4). For a record-level hold, one item in the Instance allowing it is enough. The rejection shown is the last item's.
4. **Rules for an item** (Koha: `CanItemBeReserved`), checked with the patron's branch (`ReservesControlBranch` = `PatronLibrary`), patron category, and item policy, in this order:
   1. the patron already has a hold on this item: reject (`itemAlreadyOnHold`);
   2. `holds_per_record` (default 1 when there is no rule): zero rejects (`noReservesAllowed`). A patron already with that many holds on the Instance is rejected (`tooManyHoldsForThisRecord`);
   3. `holds_per_day`, when set: reject a patron who has already placed that many holds today (`tooManyReservesToday`);
   4. `reservesallowed`: missing or zero rejects (`noReservesAllowed`), blank imposes no limit, and a number counts the patron's holds on items covered by the rule's policy (or all holds if the rule applies to any policy) and rejects when the count reaches that number (`tooManyReserves`). Record-level holds have no policy and count only for the any-policy rule;
   5. `max_holds` (by branch and category), when set: reject a patron already holding that many holds (`tooManyReserves`);
   6. `holdallowed` (by branch and policy, default "from any branch"): "not allowed" rejects (`notReservable`). "From the item's branch only" rejects when the patron's branch differs from the item's (`cannotReserveFromOtherBranches`). "From the local group" does the same because Elzevir does not yet have branch groups (`branchNotInHoldGroup`).
5. **Pickup branches** (Koha: `Koha::Item::pickup_locations`): none if item 4.6 would reject. Otherwise use `hold_fulfillment_policy` (default "any"): any branch, the item's branch only, the branch where it is now only, or no branch for "hold group" and "patron group," which depend on groups that do not exist yet.
6. Item status is not checked when placing a hold. Checked-out, lost, or unavailable items can be held, as in Koha with `AllowHoldsOnDamagedItems` and `AllowHoldsOnPatronsPossessions` enabled (the defaults). So can an item the patron already has checked out.
7. The hold records the date it was placed, pickup branch, and, for an item-level hold, the item. It is not ready for pickup when placed, even with the item on the shelf (`ReservesNeedReturns` enabled, the default).
8. **Cancel.** Staff cancel a hold on the patron record. The hold leaves the queue and goes to hold history with the cancellation date. Holds behind it move up.
9. History retains the patron only if the patron keeps reading history, as with returned loans.
10. The patron record lists holds oldest to newest, with queue position (or "waiting for pickup until D" or "in transit"), title, item (item-level hold or hold already set aside), pickup branch, and date.
11. A rejection shows the reason. A placed hold shows its queue position.
12. **Set aside.** A hold set aside for the patron leaves the queue (position 0) and has an item: "waiting" at the pickup branch or "in transit" to it. Other holds are renumbered 1, 2, 3..., and a new hold goes after only those that have not been set aside.
13. **Which hold an item fills** (Koha: `CheckReserves`). An item with a positive "not for loan" status fills none. Among Instance holds at record level or for this item, first use one already set aside with the item (waiting or in transit). Otherwise use the lowest queue position the rules allow the item to fill, checked using the hold patron's branch and the item's policy. `holdallowed` "not allowed" prevents it. "From the item's branch only" allows it only when the patron's branch is the item's branch. "From the local group" prevents it since groups do not exist. `hold_fulfillment_policy` "item's branch" requires pickup at the item's branch, "branch where it is now" requires pickup where it is (the check-in branch), and "group" prevents it.
14. **On check-in** (Koha: `AddReturn`), the item, if not withdrawn, looks up a hold under item 13 while already at the check-in branch. If it finds one:
    1. a hold waiting at another branch goes back to the queue at position 1 (the others move down one), stops waiting, and forgets the item unless it is an item-level hold. Check-in treats it as a hold not yet set aside;
    2. the item is not sent back to the home branch (item 7 of `check-in.md`). An arriving transfer still arrives;
    3. the check-in screen says the item fills a hold and where it will be picked up, without patron data, and offers "Set aside for hold." A hold already waiting there is only reported.
15. **Set aside** (Koha: `ModReserveAffect`, confirmed on the check-in screen). The item must belong to the hold's Instance and, for an item-level hold, must be the requested item. If pickup is at the check-in branch, the hold becomes waiting. It stores the date it started waiting (the existing one if already waiting) and the last day for pickup, that day plus `holds_pickup_period` (pickup branch, patron category, item policy, or without a rule, 7 days from `ReservesMaxPickUpDelay`), in calendar days. The item's open transfer arrives. Otherwise the hold is in transit and the item goes from the check-in branch to the pickup branch with reason `Reserve`, replacing any open transfer. The screen gives the last day or destination.
16. **At checkout, a hold for another patron** (Koha: `CanBookBeIssued`). The item looks up a hold under item 13 at the branch where it is before checkout. If it belongs to another patron, checkout asks for confirmation after the other prompts: the item is waiting for that hold's pickup (`RESERVE_WAITING`), in transit for it (`TRANSFERRED`), or can fill it (`RESERVED`). The message does not identify the other patron. If confirmed, checkout happens and the other patron's hold stays as it was.
17. **At checkout, the borrower's hold** (Koha: `MoveReserve`, `Koha::Hold::fill`). After checkout, fill the hold found by item 16 when it belongs to the borrower. Otherwise use the patron's first hold on the Instance (by position, with those set aside at position 0 first) that is record-level or for this item. Fill it when already assigned this item. If assigned another item or none, fill it only when `fill_other_biblio_holds_policy` (patron's branch, item policy, or yes without a rule) is not false. The filled hold goes to history as `FILLED` with the item checked out, and the queue is renumbered.
18. **Expired pickup period** (Koha: `CancelExpiredReserves`, `misc/cronjobs/holds/cancel_expired_holds.pl`). With `expire_waiting = true` in `[circulation.holds]` in `elzevir.toml` (off by default, like `ExpireReservesMaxPickUpDelay`), the server cancels each waiting hold whose last pickup day is before today in the library time zone, at startup and then hourly. It goes to history as cancelled, with the item, and the queue is renumbered. A closed day does not defer cancellation (`ExpireReservesOnHolidays` enabled, the default). The item stays where it is. Its next check-in looks for the next hold (`ExpireReservesAutoFill` disabled). Hourly and daily runs cancel the same holds because only the date matters.
19. **Suspended** (Koha: `Koha::Hold::suspend_hold`, `resume`, `SuspendHoldsIntranet` enabled by default). On the patron record, staff suspend a hold not yet set aside with an optional end date, and resume a suspended one. A suspended hold keeps its queue position and keeps counting against item 4 limits, but:
    1. no item fills it through item 13. Check-in and checkout proceed to the next in the queue, and an item that could fill only this hold fills none (`_Findgroupreserve` requires `suspend = 0`);
    2. it does not block renewal (`Koha::Item::current_holds` requires `suspend = 0`);
    3. it is filled when the patron who placed it borrows the item (item 17), as in Koha, where `MoveReserve` ignores suspension.

    A hold set aside (waiting or in transit) is not suspended. The rejection says it was already set aside (`CannotSuspendFound`). Suspending again changes the end date. Resuming a hold that is not suspended changes nothing. The record shows "Suspended" or "Suspended until D," with the position. With an end date, the server's hourly run resumes it when that date comes, in the library time zone (Koha: `AutoUnsuspendReserves`, `suspend_until <= hoje`, with `AutoResumeSuspendedHolds` enabled by default). Without an end date, it waits for staff.

## 2. Origin in Koha

- `Koha::REST::V1::Holds::add`, `Koha::Patron::can_place_holds`.
- `C4::Reserves::CanBookBeReserved`, `CanItemBeReserved`, `CalculatePriority`, `AddReserve`, `FixPriority`.
- `Koha::Item::pickup_locations`, `Koha::Biblio::pickup_locations`, `C4::Circulation::GetBranchItemRule`.
- `Koha::Hold::cancel`.
- `C4::Reserves::CancelExpiredReserves`, `Koha::Hold::cancel`.
- `Koha::Hold::suspend_hold`, `Koha::Hold::resume`, `C4::Reserves::AutoUnsuspendReserves` (`misc/cronjobs/holds/auto_unsuspend_holds.pl`), `C4::Reserves::_Findgroupreserve`, `Koha::Item::current_holds`, `C4::Reserves::MoveReserve`.
- `C4::Reserves::CheckReserves`, `ModReserveAffect`, `C4::Circulation::AddReturn`; `Koha::Hold::set_waiting`, `set_transfer`, `revert_found`; `circ/returns.pl`.
- Tests: `reference/koha/t/db_dependent/Reserves.t`, `Holds.t`.

## 3. Parity

`exigida`. Evidence: `crates/elzevir-domain/src/hold.rs` (each item 4 rejection, pickup branches), `crates/elzevir-store/tests/checkout.rs` (queue, positions after cancellation, debt), and `crates/elzevir/tests/patrons.rs` (place and cancel on the patron record and set aside on check-in). Part b has coverage in `crates/elzevir-domain/src/hold.rs` (item 13), `crates/elzevir-store/tests/checkout.rs` (items 14 and 15: set aside waiting, return to queue, transit and arrival. Items 16 and 17: confirmation, filling the borrower's own hold, `fill_other_biblio_holds_policy`. Item 18: the last day still waits, the following day cancels), and `crates/elzevir/src/config.rs` (`expire_waiting` key). Item 18 has no recording because Koha cancellation is a server-side cron job beyond the web recorder's reach. `crates/elzevir/tests/holds_aside_oracle.rs` replays `scenarios/circulacao/reservas-devolucao.koha.json` (recorded by `tools/holds-recorder/set_aside.py` with `circ/returns.pl`). Check-in finds the record-level hold, and setting it aside makes it waiting at position 0, with the item and the same last day as Koha with `holds_pickup_period` blank (7 days) and with 3. Then the patron who placed it borrows the item without hold confirmation and the hold is filled. Confirmation for another patron is not recorded because the oracle has only one example patron. Transit to another branch is not recorded because the oracle has just one branch. Item 19 has coverage in `crates/elzevir-domain/src/hold.rs` (suspended hold is not filled), `crates/elzevir-store/tests/checkout.rs` (check-in moves to the next hold, resume, set-aside hold rejected, another hold rejected, end date in the hourly run, renewal allowed, and patron borrows their own hold), and `crates/elzevir/tests/patrons.rs` (suspend and resume on the patron record). In the oracle it is verified through `parity-koha` ([Koha parity](../migration/koha-parity.md)) with six suspended holds deliberately set up on 2026-11-27 (suspended only, suspended until a date with another hold behind it, suspended item-level hold, resumed hold, suspended until a past date, first in the queue suspended). Cutover imported all five suspended holds as suspended, `verify-koha` found no unexplained difference, and renewals 6/6 and holds on check-in 6/6 returned the same response as Koha. `crates/elzevir/tests/holds_oracle.rs` replays `scenarios/circulacao/reservas.koha.json` (recorded by `tools/holds-recorder/record.py` through Koha's REST holds API). No holds allowed, record-level hold, second hold on the same record, duplicate item-level hold, daily limit, total limit, cancellation, and remaining queue give the same responses and positions as Koha. Pickup branch is excluded from the recording because the oracle has only one branch.

## 4. Edge cases

1. Instance with no items: record-level hold is rejected by pickup branch because no item serves it.
2. Debt equal to `maxoutstanding`: no rejection (Koha compares with "greater than").
3. Unused credit lowers the debt in item 3.3, unlike checkout, which looks only at debits.
4. Two record-level holds for the same patron on the same Instance: the second is rejected by the `holds_per_record` default.
5. Item for an in-transit hold checked in at pickup branch: the transfer arrives and check-in points to the same hold. Setting it aside makes it waiting.
6. Setting aside a hold already waiting there keeps the date it started waiting.
7. Withdrawn item: check-in is rejected first (`BlockReturnOfWithdrawnItems`). Even without the block it does not look for a hold.
8. Hold suspended until a past day (the date is accepted, as in Koha): the next hourly run resumes it.
9. Setting aside a suspended hold (using the check-in button that found it before suspension) lifts the suspension because a hold set aside is never suspended.

## 5. Configuration

`maxoutstanding`, `maxreserves`, `ReservesControlBranch`, `ReservesNeedReturns`, `AllowHoldsOnDamagedItems`, `AllowHoldsOnPatronsPossessions`, `ReservesMaxPickUpDelay` (7), `ExcludeHolidaysFromMaxPickUpDelay` (off), `ConfirmFutureHolds` (0), `LocalHoldsPriority` (none), `TrapHoldsOnOrder` (on), `HoldsAutoFill` (off, staff confirm), `ExpireReservesOnHolidays` (on), `ExpireReservesAutoFill` (off), and `ExpireReservesMaxPickUpDelayCharge` (0) follow Koha defaults until they come to `elzevir.toml`. The rules in items 4 and 5 are ordinary circulation rules. `ExpireReservesMaxPickUpDelay` is `expire_waiting` in `[circulation.holds]` (item 18).

## 6. Outside this part

- Future-dated holds (`AllowHoldDateInFuture`), patron-requested expiration date, notes, minimum priority, and manual position change.
- Suspending all of a patron's holds at once (`SuspendAll`). Patrons suspend and resume them one at a time through OPAC and the API ([patron account](../opac/patron-account.md), item 25a; [API](../opac/api.md), item 16a).
- Holds by material type and item group, branch groups, and transfer limits between branches.
- Hold fee (`HoldFeeMode`), age restriction, and patrons placing holds online.
- Overriding the rules (`AllowHoldPolicyOverride`).
- Cancelling or requeueing another patron's hold when confirming checkout (`cancelreserve`), hold fee charged on fulfillment, expired-hold charge (`expire_reserves_charge`), patron-requested hold expiry, and expiry deferred on closed days.
- Computed hold queue (`RealTimeHoldsQueue`), pick list, pickup desk (`desk_id`), and patron notices (task 3.9).
