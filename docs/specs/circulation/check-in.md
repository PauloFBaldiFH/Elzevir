# Check-in

> Status: task 3.5, parts a, c, and d. Suspension is in [suspension](suspension.md) and fines in [the patron account](account.md) (3.7). Holds found at check-in are in [holds](holds.md), items 13 to 15 (3.8b). Based on Koha 26.05.05.

## 1. Behavior

1. The `circ.checkin` command requires circulation permission and receives the barcode, desk branch, and time in the library's time zone. Trim spaces from the barcode.
2. Rejections with no writes: unknown barcode (Koha: `BadBarcode`) and withdrawn item (`withdrawn` differs from 0 with `BlockReturnOfWithdrawnItems` enabled, the default).
3. If there is a loan, it ends and moves to closed loans with the check-in date and desk branch. The patron remains recorded only when their reading history is retained ([patrons](patrons.md), §5). The response identifies who had the item and whether it was overdue (due date before check-in, Koha: `is_overdue`). Overdue check-in can suspend the patron ([suspension](suspension.md)).
4. Check-in still happens without a loan (Koha: `NotIssued`). The item goes to the desk branch and follows the transfer rules.
5. A lost item is found (lost returns to 0, Koha: `WasLost`). With `BlockReturnOfLostItems` enabled (off by default), it remains lost, the loan continues, and there is no transfer.
6. The item is now at the desk branch.
7. Its return destination comes from the `returnbranch` rule for the item's home branch and policy (Koha: `CircControlReturnsBranch` = `ItemHomeLibrary`, the default):
   - no rule, or `homebranch`: the home branch;
   - `holdingbranch`: the branch where it was before check-in;
   - `noreturn`: stays where it was checked in;
   - `returnbylibrarygroup`: the home branch, because Elzevir has no library groups.
8. Transfers:
   - an open transfer to the desk branch arrives (Koha: `TransferArrived`);
   - an open transfer to another branch continues, and the response says where the item should go (`WrongTransfer`);
   - with no open transfer and a different return branch, send the item there (`AutomaticItemReturn` enabled, the default). If disabled, the response only reports the need (`NeedsTransfer`). The reason is `ReturnToHome` or `ReturnToHolding`.
   - an item filling a hold is neither sent nor flagged (Koha: `ResFound`). The hold determines what to do with it.
9. Closed loans and transfers are excluded from the import summary.

## 2. Origin in Koha

- `C4::Circulation::AddReturn`, `MarkIssueReturned`, `CanBookBeReturned` (`AllowReturnToBranch` = `anywhere`, the default, accepts any branch).
- `Koha::CirculationRules::get_return_branch_policy`, `Koha::Item::Transfer::receive`, `ModItemTransfer`.

## 3. Parity

`exigida`. Evidence so far: `crates/elzevir-domain/src/checkin.rs` (pure decision) and `crates/elzevir-store/tests/checkout.rs` (check-in through the command: return to home branch, transfer arrival, `noreturn` rule, overdue, withdrawn, lost). The oracle recording (`scenarios/circulacao/devolucao-renovacao.koha.json`) covers overdue check-in at the same branch and the resulting suspension. Interbranch transfers have yet to be recorded.

## 4. Edge cases

1. Check in at the home branch: stays there without a transfer.
2. Check in an item in transit to another branch: the transfer continues.
3. Check in a lost item without a loan: the item is found and returns to the home branch.

## 5. Deviations

None.
