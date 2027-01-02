# Transfers between branches (v0)

> Status: v0, task 7.9 of [doc 03](../../architecture/03-reconstruction-strategy.md) (Phase 7, approved by Paulo on 2026-11-27). Part a: sending an Item by hand, the transfers to receive and cancelling. Part b: limits between branches (b-1: the registry, transfers, check-in and the Koha migration; b-2: holds). Paulo chose on 2026-12-04 to limit by circulation policy only. Part c: the Koha migration of open transfers (c-1) and the proof of returns at another branch (c-2). Criterion: **return scenarios at another branch match Koha with and without a hold**. Based on Koha 26.05.05.

An Item travels between branches for three reasons: check-in sends it back to its home branch ([check-in](check-in.md), items 4 and 5), a hold sends it to its pickup branch ([holds](holds.md)), or the staff send it by hand. The open transfer is a row of `transfers` without `arrived_at` (migration 48); each Item has at most one. Check-in at the destination closes it ([check-in](check-in.md), item 6). This page adds the manual transfer, the list of what is on its way to a branch, and cancelling.

## 1. Behaviour

1. **Sending by hand** (Koha: `circ/branchtransfers.pl`, `C4::Circulation::transferbook`). The staff scan a barcode at the desk and choose the branch it goes to. The Item leaves from the desk's branch, as Koha's transfer leaves from the logged-in library, whatever branch holds the Item.
2. **Refusals**, before anything changes:
   1. no Item has the barcode (Koha: `BadBarcode`);
   2. the desk's branch or the destination does not exist;
   3. the destination is the desk's branch (Koha: `DestinationEqualsHolding`).
3. **A loan ends first** (Koha: `WasReturned`). An Item on loan is checked in at the desk's branch first, with every effect of check-in: fines, suspensions, a lost Item found ([check-in](check-in.md)). It records no in-house use. The page says that the loan ended. If check-in refuses a withdrawn Item ([check-in](check-in.md)), the transfer is refused too and nothing changes. So is the transfer of a lost Item whose loan goes on because the library chose so ([desk exceptions](desk-exceptions.md), item 26): an Item sent to another branch while still on loan would be in two places. The refusal says to take the lost status off first (section 4).
4. **A hold holds the Item back** (Koha: `CheckReserves`, `ResFound`). After item 3, the hold check-in would find for this Item at the desk's branch ([holds](holds.md), item 14) stops the transfer: nothing is sent, and the page names the hold's pickup branch, or says that a hold here is waiting for this Item. The loan ended by item 3 stays ended, as in Koha. The page then offers **Send anyway** (Koha: `IgnoreHold`), which repeats the transfer without looking at holds. Setting the Item aside for the hold stays at the check-in desk.
5. **Sent** (Koha: `ModItemTransfer`). The Item's current branch becomes the desk's branch and it is in transit at once: any open transfer of the Item is replaced by a new one with reason `Manual`, sent at the moment of the action. Koha keeps the replaced transfer as cancelled; Elzevir keeps no cancelled transfers, as for holds sent in transit.
6. **On their way here** (Koha: `circ/transferstoreceive.pl`). The page lists the open transfers to the desk's branch, oldest first, with the day sent, the branch it comes from, the barcode, the title and call number, and why it travels: sent by hand, back to its home branch, back to where it was, or for a hold. A reason the interface does not know, such as one migrated from Koha, shows as stored.
7. **Late.** A transfer is late when today is after the day it was sent plus the days the library chose (`circulation.transfers.late_after_days`, [policy choices](../operations/policy-choices.md), item 121; Koha: `TransfersMaxDaysWarning`, 3 by default). The row says so.
8. **Cancelling** (Koha: `Koha::Item::Transfer::cancel`). Each row of item 6 can be cancelled: the open transfer ends and the Item stays at the branch it left from. A transfer that is no longer open (it arrived or was cancelled meanwhile) is refused. A hold the Item travelled for goes back to the queue ([holds](holds.md), item 16b).
8a. **Arriving for a hold that is gone** (Koha: `C4::Circulation::AddReturn`, `validTransfer`). An Item sent for a hold (`Reserve`) that arrives when the hold was cancelled or expired, and that answers no other, follows the rule of the return as if it had been returned there: it is sent home, or wherever that rule says, in the same reading, or the desk is told to send it.
8b. **A checkout ends the trip** (Koha: `C4::Circulation::AddIssue`, "Forced branchtransfer"). An Item lent while it was in transit leaves the list of what is on its way, and none is opened for an Item that somebody has. Undoing the checkout reopens the trip.
9. **Screen and permission.** The page is at `/equipe/circulacao/transferencias`, with the circulation permission, and linked from the check-in desk. It shows no patron data. Each send and cancel is a writer command (`circ.transfer`, `circ.cancel_transfer`).

### Limits between branches

10. **The registry** (Koha: `admin/branch_transfer_limits.pl`, `branch_transfer_limits`). For each circulation policy, the library lists the pairs of branches, from and to, between which its Items may not travel (migration 89, `transfer_limits`). The page `/equipe/circulacao/limites` needs the circulation policy permission ([staff profiles](../operations/staff-profiles.md), item 43d) and is linked from the transfers page. It shows one policy at a time as a grid, a row per branch an Item leaves from and a column per branch it goes to; a ticked box lets the Items go, as in Koha, and saving makes every unticked pair a limit of that policy (`circ.set_transfer_limits`), replacing its former ones. A pair of one branch with itself is never a limit. Elzevir has no switch like `UseBranchTransferLimits`: with no limits, Items go anywhere. Limits someone else changed while the page was open are not saved over ([interaction patterns](../interface/interaction-patterns.md), 1.10, item 7).
11. **The rule** (Koha: `Koha::Item::can_be_transferred` with `BranchTransferLimitsType` `itemtype`). An Item may not go from one branch to another when its policy has that pair as a limit. It may always stay where it is.
12. **Check-in** (Koha: `CanBookBeReturned`, `Wrongbranch`). After the withdrawn check, a check-in is refused when the Item may not go from the desk's branch to the branch it returns to by its `returnbranch` rule ([check-in](check-in.md)). It is refused even when a hold wants the Item, as in Koha, and never when the Item stays at the desk. Nothing changes and the desk says so, as when the network does not take the return at the desk's branch ([which branch supplies the rule](branch-rules.md), item 7).
13. **Sending by hand** (Koha: `transferbook`, `NotAllowed`). A limit between the desk's branch and the destination refuses the transfer before anything changes (see section 4).
14. **From Koha.** The switch brings `branch_transfer_limits` only as Koha applies them: when `UseBranchTransferLimits` is on and `BranchTransferLimitsType` is `itemtype`, with each item type as its circulation policy. Otherwise the rows are counted in the report as left out, with the reason. A row without a branch or item type, or naming one branch twice, is left out as incomplete; one naming a branch or item type the Elzevir does not have is counted at the writer. A second run keeps the limits already there.
15. **Placing a hold** (Koha: `CanItemBeReserved`, `cannotBeTransferred`). Last of the rules for an Item ([holds](holds.md), item 4.7), a hold is refused when the Item may not go from the branch where it is now to the pickup branch. For a record hold, one Item that may go is enough, and the refusal shown is the last Item's ([holds](holds.md), item 3.5). The staff see that the Item may not travel there; the OPAC and the API ask for another pickup branch (`pickup`).
16. **Which hold an Item fills** (Koha: `CheckReserves`). At check-in and checkout, the Item passes over a hold picked up where it may not go from where it is ([holds](holds.md), item 13), as Koha does, and looks at the next one. A hold already set aside with the Item is still found.

### From Koha

17. **Open transfers** (Koha: `branchtransfers`, `Koha::Item::get_transfer`). The switch brings each Item's open transfer, neither arrived nor cancelled, that Koha follows: the most recently sent, then the oldest asked for. It comes with its branches, its moment of sending and its reason as stored (empty when Koha has none), and replaces the transfer a hold in transit opens ([Koha circulation](../migration/koha-circulation.md), item 5). The report counts, by `branchtransfer_id`, the rows left out: without an Item, a branch or a readable day sent; asked for but never sent (`datesent` empty), since the Elzevir has no queued transfers; behind the one that comes; naming an Item or a branch the Elzevir does not have. Arrived and cancelled transfers are not read. A second run keeps a transfer already there and counts it.

### Shipments

A network sends its Items in a bag, once a day or so, and Koha shows the transfers one by one, with nothing that says what went together. Evolution roadmap item R-04, exit class N2 ([ADR 0033](../../adr/0033-which-branch-pulls-a-hold.md) decides who pulls; this is how it travels).

18. **What a shipment is.** Items that leave a branch for another together, with a number, who formed it and when (`shipments` and `shipment_items`). Each Item goes on travelling by its own transfer (item 5), with everything the desk does about it unchanged; a library that forms no shipment loses nothing.
19. **Forming one.** The page `/equipe/circulacao/remessas` shows, for a branch, the open transfers from it that are in no shipment, whatever sent them, grouped by destination and ticked, up to 1,000 of each. The button takes the ticked ones, 1,000 at most, and opens the page of the shipment, which prints as the list that goes in the bag. When any of them already left in another shipment, arrived or was cancelled, nothing is formed and the list is shown again, so two desks never put one Item on two lists.
20. **Undoing one.** While no Item of it was read at the destination, the shipment may be undone; its transfers wait for another.
21. **Receiving** is reading the barcodes at the check-in desk of the destination, as today: the reading ends the transfer, sets the Item aside for its hold and prints the slip ([check-in](check-in.md), item 6). The shipment follows by itself: each Item read is marked, on any desk of that branch.
22. **Finishing.** When every Item was read the shipment is finished. When the bag is empty and some were not, the destination finishes it with a button: the missing ones stay in transit, since nobody knows where they are, and show as not arrived at both branches. One read later is marked as read.
23. **Read and not on the list.** The page of a shipment also shows the Items from the same branch read at the destination between its leaving and its end that were on no list.
24. **An Item that leaves the list.** When its transfer is cancelled, or another takes its place because it was sent elsewhere, the line stays and says so: the paper in the bag has it. An Item deleted from the catalog later keeps its line too, read from the bin.

The pages need the permission of the transfers page (item 9) and name no patron. An account limited to some branches ([staff profiles](../operations/staff-profiles.md), item 42a) forms and undoes shipments of its branches, and finishes those that come to them. The command is `circ.shipment`. What is done to a shipment shows in the History of each of its Items; finishing it, in that of the missing ones.

### The network in one look

25. **What waits at each branch.** Where there is more than one branch, the transfers page ends with a table of them all: the holds each is to pull the copy of, when one branch pulls for each hold ([holds to pull](holds-to-pull.md), item 16); the Items sent from it on no shipment (item 19); those on their way to it; and how many of these are late (item 7). Each number opens its list. They are numbers of Items and name no patron, so every account that opens the page sees them all, also one limited to some branches.
26. **Where the request is.** The patron's record and account say, for a hold in transit, which branch the copy left and when, and for one in the queue, which branch was asked for the copy ([holds](holds.md), item 10).

## 2. Edge cases

1. An Item on its way back to its home branch, sent by hand from its home branch's desk: the return transfer is replaced, and the Item leaves from the desk (item 5). An Item in transit for a hold is replaced the same way, as in Koha; the hold stays in transit.
2. An Item on loan that another patron holds: the loan ends (item 3), then the hold stops the transfer (item 4).
3. A transfer to the desk's branch of an Item on loan: refused before the loan ends (see section 4).
4. Two desks cancel the same transfer: the second is refused (item 8).
5. A transfer sent on the 20th is late from the 24th, not on the 23rd (item 7).
6. A limit from the north branch to the central one: an Item of that policy whose home is the central branch cannot be checked in at the north desk, while one going the other way can (items 11 and 12).
7. A hold picked up at the north branch, placed before a limit from the central branch to the north one: checked in at the central desk, the Item passes it over for the next hold; checked in at the north desk, it fills it (item 16).
8. A record hold whose only Item may not reach the pickup branch is refused; a second Item of another policy, or a pickup at the branch where the Item is, lets it through (item 15).

## 3. Out of scope

- The pickup branches offered on the hold forms: every branch is offered, and a branch the Item may not reach is refused when the hold is placed (item 15). Koha leaves it out of the list (`Koha::Item::pickup_locations`, `opac-reserve.pl`).
- The computed hold queue (`HoldsQueue`): Elzevir has none ([holds](holds.md), section 6).
- Limits by collection (`BranchTransferLimitsType` `ccode`, Koha's default): in the Elzevir a collection belongs to one branch, so only policies limit (Paulo, 2026-12-04).
- A checkout of an Item lent to another patron at a branch it may not return from (Koha: `RETURN_IMPOSSIBLE`). Koha's limits of a floating collection are in [balancing the collection](rotation.md), items 19 to 24.
- Transfers asked for but not sent, and Koha's queue of transfers of one Item (rotating collections, and [rotation](rotation.md), which here asks nothing until the Item leaves): only the one Koha follows comes, and only when sent (item 17).
- Cancellation reasons and the history of cancelled and arrived transfers: Elzevir keeps neither.
- Setting the Item aside for the hold from this page (Koha: `SetTransit`), cancelling the hold from here (`KillWaiting`, `KillReserved`), recalls and stock rotation.

## 4. Parity

Transfers are not a parity area of doc 04 by themselves, but they feed the hold queue and check-in. Differences from Koha:

- A transfer that a limit forbids is refused before anything changes; Koha ends the loan and looks for a hold first, then does not send the Item.
- A transfer to the branch it leaves from is refused before anything changes. Koha ends the loan and looks for a hold first, then does not send the Item.
- A withdrawn Item on loan that check-in refuses: Koha leaves the loan, records `WasReturned` and opens a transfer that is not yet sent; Elzevir refuses.
- A lost Item on loan that the library keeps on loan when it is read (Koha: `BlockReturnOfLostItems`): `transferbook` does not look at the answer of the return, as with the withdrawn Item above, and goes on with the transfer; Elzevir refuses. Read in Koha's behavior with the withdrawn Item, and not recorded for the lost one.
- A hold to a pickup branch the Item may not reach: Koha's REST API refuses it as an unsuitable pickup branch, because `pickup_locations` leaves the branch out; Elzevir checks the pickup branch without limits ([holds](holds.md), item 5) and refuses with `cannotBeTransferred`, as Koha's staff desk does (`reserve/placerequest.pl` calls `CanItemBeReserved` and `CanBookBeReserved`).

Evidence in part a: `crates/elzevir-app/src/transfers.rs` (item 7), `crates/elzevir-store/tests/transfers.rs` (items 2 to 8 and edge cases 1, 2 and 4) and `crates/elzevir/tests/holds_to_pull.rs` (the page, permission, item 4's button and item 9).

Evidence in part b-1: `crates/elzevir-domain/src/checkin.rs` (item 12), `crates/elzevir-store/tests/transfers.rs` (items 10 to 13 and edge case 6), `crates/elzevir/tests/holds_to_pull.rs` (the limits page and its permissions) and `crates/elzevir/tests/cli.rs` (item 14).

On the oracle on 2026-12-03, `tools/koha-parity/transfer-setup.sql` added a fictional second branch `B2` and a fictional patron whose record hold on Item 7 is picked up there, on a backed-up copy. The desk day ([desk-day](../migration/desk-day.md)) then lent Item 7 to the sample patron and sent Items by hand: Item 8 twice to `B2` (the second replaces the first), Item 9 to its own branch, Item 7 on loan (the loan ends, the hold keeps it), Item 7 again ignoring the hold, and Item 10 from `B2` to `B2`. Koha answered `ok WasTransfered`, `ok WasTransfered`, `no DestinationEqualsHolding`, `no WasReturned; Reserved`, `ok WasTransfered; Reserved` and `no DestinationEqualsHolding`, and the Elzevir gave the same answers and balances: 7 of 7 steps the same. The copy was restored after.

Part b-1, on the oracle on 2026-12-03: `tools/koha-parity/transfer-limits-setup.sql` added the fictional branch `B2`, switched the limits on by item type with one limit (type `BK` from `B2` to `MAIN`), and put Item 9, at home in `MAIN`, at `B2`. The switch brought the limit (1 set). In the desk day, Item 8 went from `MAIN` to `B2`, Item 10 could not go from `B2` to `MAIN` (`no NotAllowed`), the check-in of Item 9 at `B2` was refused (`refused`, Koha's `Wrongbranch`), and Item 7 was lent, sent by hand and checked in at the branch it left. Koha and the Elzevir gave the same answers and balances: 6 of 6 steps the same. The copy was restored after.

Evidence in part b-2: `crates/elzevir-domain/src/hold.rs` (items 15 and 16, edge cases 7 and 8) and `crates/elzevir-store/tests/transfers.rs` (items 15 and 16, edge case 7).

Part b-2, on the oracle on 2026-12-04: `tools/koha-parity/hold-limits-setup.sql` added the fictional branch `B2`, switched the limits on by item type with type `BK` limited both ways between `MAIN` and `B2`, put Item 9 at `B2`, and gave a fictional patron of `MAIN` a hold on the record of Item 10 to pick up at `B2`. The switch brought both limits and the hold. In the desk day, the sample patron held Item 9 and its record for pickup at `MAIN` (`cannotBeTransferred` both times) and the record of Item 8 (`ok priority 1`); the check-in of Item 10 at `MAIN` passed over the hold at `B2` (`not_on_loan; none`), and the one of Item 8 found the new hold. Koha and the Elzevir gave the same answers: 5 of 5 steps the same. The copy was restored after.

Evidence in part c-1: `crates/elzevir-app/src/koha_migration/transfers.rs` (item 17: the transfer Koha follows, never sent, incomplete), `crates/elzevir-store/tests/koha_migration.rs` (the transfer replaces the one a hold in transit opened; a second run keeps it) and `crates/elzevir/tests/cli.rs` (the report, an arrived transfer not read, an Item or branch the Elzevir does not have).

Part c-1, on the oracle on 2026-12-04: `tools/koha-parity/open-transfers-setup.sql` added the fictional branch `B2`, put Item 9 there and gave Koha five transfers: Item 8 sent by hand to `B2`, two open ones of Item 9 back to `MAIN` (by hand three days ago, then `ReturnToHome` two days ago), one of Item 10 asked for but never sent, and one of Item 7 that arrived. The switch brought 2 transfers and left out 2 (`branchtransfer_id` 2, behind the other of Item 9; 4, never sent). The desk day's `where` steps on Items 8, 9 and 7 gave `at MAIN; to B2 Manual`, `at B2; to MAIN ReturnToHome` and `at MAIN; none` on both: 3 of 3 steps the same. The copy was restored after.

Part c-2, the criterion of task 7.9, on the oracle on 2026-12-04: `tools/koha-parity/returns-setup.sql` added the fictional branch `B2` and a fictional patron of `MAIN` whose record hold on Item 10 is picked up at `B2`. The desk day's `checkin` steps named the desk's branch (`desk`), and `where` steps read each Item after:

- **Without a hold.** Item 8, lent at `MAIN` to the sample patron, came back at `B2` (`ok; none`) and travelled home (`at B2; to MAIN ReturnToHome`). Checked in again at `B2`, the transfer went on (Koha: `WrongTransfer`); checked in at `MAIN`, it arrived (`at MAIN; none`). Item 7, not on loan, checked in at `B2` was sent home too.
- **With a hold.** Item 9, lent, then held by the fictional patron for pickup at `MAIN`, came back at `B2` and found the hold (`ok; Reserved borrowernumber …`) without a transfer (`at B2; none`), since the hold decides where it goes. Item 10, lent with the checkout confirmed over the hold, came back at `B2`, its hold's pickup branch, and found it, without a transfer either.

Koha and the Elzevir gave the same answers and balances: 16 of 16 steps the same. The copy was restored after.

## 5. Origin in Koha

- `circ/branchtransfers.pl`, `circ/transferstoreceive.pl` and their templates.
- `C4::Circulation::transferbook`, `C4::Items::ModItemTransfer`, `Koha::Item::request_transfer`, `Koha::Item::Transfer::cancel`.
- `admin/branch_transfer_limits.pl`, `C4::Circulation::IsBranchTransferAllowed`, `C4::Circulation::CanBookBeReturned`, `Koha::Item::can_be_transferred`.
- Tests: `t/db_dependent/Circulation/transferbook.t`, `t/db_dependent/Koha/Item/Transfer.t`, `t/db_dependent/Circulation/Returns.t`.
