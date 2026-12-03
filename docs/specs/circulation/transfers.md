# Transfers between branches (v0)

> Status: v0, task 7.9 of [doc 03](../../architecture/03-reconstruction-strategy.md) (Phase 7, approved by Paulo on 2026-11-27). Part a: sending an Item by hand, the transfers to receive and cancelling. Part b: limits between branches. Part c: the Koha migration of open transfers and the proof of returns at another branch. Criterion: **return scenarios at another branch match Koha with and without a hold**. Based on Koha 26.05.05.

An Item travels between branches for three reasons: check-in sends it back to its home branch ([check-in](check-in.md), items 4 and 5), a hold sends it to its pickup branch ([holds](holds.md)), or the staff send it by hand. The open transfer is a row of `transfers` without `arrived_at` (migration 48); each Item has at most one. Check-in at the destination closes it ([check-in](check-in.md), item 6). This page adds the manual transfer, the list of what is on its way to a branch, and cancelling.

## 1. Behaviour

1. **Sending by hand** (Koha: `circ/branchtransfers.pl`, `C4::Circulation::transferbook`). The staff scan a barcode at the desk and choose the branch it goes to. The Item leaves from the desk's branch, as Koha's transfer leaves from the logged-in library, whatever branch holds the Item.
2. **Refusals**, before anything changes:
   1. no Item has the barcode (Koha: `BadBarcode`);
   2. the desk's branch or the destination does not exist;
   3. the destination is the desk's branch (Koha: `DestinationEqualsHolding`).
3. **A loan ends first** (Koha: `WasReturned`). An Item on loan is checked in at the desk's branch first, with every effect of check-in: fines, suspensions, a lost Item found ([check-in](check-in.md)). It records no in-house use. The page says that the loan ended. If check-in refuses a withdrawn Item ([check-in](check-in.md)), the transfer is refused too and nothing changes.
4. **A hold holds the Item back** (Koha: `CheckReserves`, `ResFound`). After item 3, the hold check-in would find for this Item at the desk's branch ([holds](holds.md), item 14) stops the transfer: nothing is sent, and the page names the hold's pickup branch, or says that a hold here is waiting for this Item. The loan ended by item 3 stays ended, as in Koha. The page then offers **Send anyway** (Koha: `IgnoreHold`), which repeats the transfer without looking at holds. Setting the Item aside for the hold stays at the check-in desk.
5. **Sent** (Koha: `ModItemTransfer`). The Item's current branch becomes the desk's branch and it is in transit at once: any open transfer of the Item is replaced by a new one with reason `Manual`, sent at the moment of the action. Koha keeps the replaced transfer as cancelled; Elzevir keeps no cancelled transfers, as for holds sent in transit.
6. **On their way here** (Koha: `circ/transferstoreceive.pl`). The page lists the open transfers to the desk's branch, oldest first, with the day sent, the branch it comes from, the barcode, the title and call number, and why it travels: sent by hand, back to its home branch, back to where it was, or for a hold. A reason the interface does not know, such as one migrated from Koha, shows as stored.
7. **Late.** A transfer is late when today is after the day it was sent plus 3 days (Koha: `TransfersMaxDaysWarning`, 3 by default). The row says so.
8. **Cancelling** (Koha: `Koha::Item::Transfer::cancel`). Each row of item 6 can be cancelled: the open transfer ends and the Item stays at the branch it left from. A transfer that is no longer open (it arrived or was cancelled meanwhile) is refused.
9. **Screen and permission.** The page is at `/equipe/circulacao/transferencias`, with the circulation permission, and linked from the check-in desk. It shows no patron data. Each send and cancel is a writer command (`circ.transfer`, `circ.cancel_transfer`).

## 2. Edge cases

1. An Item on its way back to its home branch, sent by hand from its home branch's desk: the return transfer is replaced, and the Item leaves from the desk (item 5). An Item in transit for a hold is replaced the same way, as in Koha; the hold stays in transit.
2. An Item on loan that another patron holds: the loan ends (item 3), then the hold stops the transfer (item 4).
3. A transfer to the desk's branch of an Item on loan: refused before the loan ends (see section 4).
4. Two desks cancel the same transfer: the second is refused (item 8).
5. A transfer sent on the 20th is late from the 24th, not on the 23rd (item 7).

## 3. Out of scope

- Limits between branches (`UseBranchTransferLimits`): part b.
- Open transfers from Koha (`branchtransfers`): part c.
- Cancellation reasons and the history of cancelled and arrived transfers: Elzevir keeps neither.
- A configurable late threshold (`TransfersMaxDaysWarning`): fixed at Koha's default.
- Setting the Item aside for the hold from this page (Koha: `SetTransit`), cancelling the hold from here (`KillWaiting`, `KillReserved`), recalls and stock rotation.

## 4. Parity

Transfers are not a parity area of doc 04 by themselves, but they feed the hold queue and check-in. Differences from Koha:

- A transfer to the branch it leaves from is refused before anything changes. Koha ends the loan and looks for a hold first, then does not send the Item.
- A withdrawn Item on loan that check-in refuses: Koha leaves the loan, records `WasReturned` and opens a transfer that is not yet sent; Elzevir refuses.

Evidence in part a: `crates/elzevir-app/src/transfers.rs` (item 7), `crates/elzevir-store/tests/transfers.rs` (items 2 to 8 and edge cases 1, 2 and 4) and `crates/elzevir/tests/holds_to_pull.rs` (the page, permission, item 4's button and item 9).

On the oracle on 2026-12-03, `tools/koha-parity/transfer-setup.sql` added a fictional second branch `B2` and a fictional patron whose record hold on Item 7 is picked up there, on a backed-up copy. The desk day ([desk-day](../migration/desk-day.md)) then lent Item 7 to the sample patron and sent Items by hand: Item 8 twice to `B2` (the second replaces the first), Item 9 to its own branch, Item 7 on loan (the loan ends, the hold keeps it), Item 7 again ignoring the hold, and Item 10 from `B2` to `B2`. Koha answered `ok WasTransfered`, `ok WasTransfered`, `no DestinationEqualsHolding`, `no WasReturned; Reserved`, `ok WasTransfered; Reserved` and `no DestinationEqualsHolding`, and the Elzevir gave the same answers and balances: 7 of 7 steps the same. The copy was restored after.

## 5. Origin in Koha

- `circ/branchtransfers.pl`, `circ/transferstoreceive.pl` and their templates.
- `C4::Circulation::transferbook`, `C4::Items::ModItemTransfer`, `Koha::Item::request_transfer`, `Koha::Item::Transfer::cancel`.
- Tests: `t/db_dependent/Circulation/transferbook.t`, `t/db_dependent/Koha/Item/Transfer.t`.
