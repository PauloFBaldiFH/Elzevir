# Recall: asking for a loan to be returned sooner

> Status: evolution card `H-01a`, under [ADR 0042](../../adr/0042-recall-and-booking-beside-the-hold-queue.md). Pull request 1 (items 1 to 27): the recorded scenarios, the rules, the act, the new due date and the renewal. Pull request 2: the fine, the notices, the OPAC, the API and SIP2. Pull request 3: the switch from Koha. Based on Koha 26.05.06.

A patron waits for a book that is on loan for a long term. The library asks for it back: the loan ends sooner, the borrower may not renew it, and the book goes to the hold queue when it returns.

## 1. The module

1. Recall is the module `recalls` ([modules](../operations/modules.md)), **off by default**. While it is off nothing on this page exists: no page, no button, no permission, no choice, and a loan is renewed and returned as before. It cannot be turned off while a recall is open: the page says how many there are and leads to the list of item 22.
2. With the module on and no recall made, every rule of holds, checkout, renewal and check-in answers as before.
3. The six kinds of rule Koha has for recalls (`recalls_allowed`, `recalls_per_record`, `on_shelf_recalls`, `recall_due_date_interval`, `recall_overdue_fine`, `recall_shelf_time`) are the rules of this module. `recall_shelf_time` is not used: a hold has its own days on the shelf ([holds](holds.md), item 12a).

## 2. What a recall is

4. A recall is **an act on a hold**: "ask for this loan to be returned sooner". It names one hold and one loan. It has no place in a queue and no pickup, expiry or notice of its own when the book arrives: those are of the hold (ADR 0042, items 1 and 2).
5. **Which loan.** For a hold of one Item, the loan of that Item. For a hold of any Item of the record, among the loans of Items that the hold could take, the one due first (Koha: `Koha::Recall::checkout`, `order_by date_due`). A loan that an open recall already names is passed over while there is another; when every one is named, it is the one due first again (item 10). An on-site loan, which ends the same day, and a loan of the patron who holds are never it.
6. **It is open** while the hold is in the queue and the loan is out. It ends by itself when the Item is returned, when the hold is set aside, cancelled, or ends, and when the staff withdraw it. Nothing runs to end it.

## 3. Who may recall

7. In this order, the first reason refuses and nothing is written:

   | Reason | When | Koha |
   |---|---|---|
   | The hold is not in the queue | It was set aside, filled or cancelled | the recall is not made from a hold |
   | The hold is suspended, or begins on a later day | The patron does not want the book now | the same |
   | The rules allow no recall | `recalls_allowed` has no value or is 0 | the same |
   | The patron has reached the limit | Open recalls of the patron are `recalls_allowed` or more | the same |
   | The limit for one title was reached | Open recalls of the patron on the record are `recalls_per_record` or more; no value counts as 0 | the same |
   | A copy is on the shelf | `on_shelf_recalls` is `all` and the hold could take an Item that is not on loan | `all` asks that every Item of the record is on loan |
   | Nothing is on loan | No loan of item 5 | the same |
   | This hold already recalled this loan | An open recall names both | the same |
   | The hold is not the first | Another hold that asked for nothing comes before it, and the choice of item 9 is off | Koha has no queue of recalls and holds together |

   The rules are read at the scope of the hold: the branch whose rules decide it ([which branch supplies the rule](branch-rules.md)), the category of who holds, and the policy of the Item on loan.
8. **The first of the queue recalls** (ADR 0042, item 3). The first is the first hold that is neither suspended nor for a later day and has no open recall of its own: with two copies out and two people waiting, the second may ask for the second copy. The book that comes back goes to that patron, so the one who asked is the one who gets it.
9. **The choice "a recall goes first"** (`circulation.recalls.recall_goes_first`, off by default). With it on, any hold of the queue may recall, and a hold that recalls goes to the front of its queue, as in Koha, where a recall is looked at before the holds. The hold moves by the same write that makes the recall, with its History, and each hold it passed says that another one passed it ([holds](holds.md), item 58). It needs no `reorder_holds` permission, as the choice is the library's.
10. A second hold may recall the same loan, as in Koha. The due date changes only if it becomes earlier still.

## 4. The new due date

11. **The day** (Koha: `Koha::Recalls::add_recall`). Today plus `recall_due_date_interval` days, at the hour the loan was already due. With no value, or 0, five days. Closed days are not skipped: Koha counts plain days, and so does Elzevir.
12. **Only when sooner.** The loan changes only when that moment is before its due date. A loan due before it, or already late, keeps its date; the recall is made and stops the renewal all the same.
13. **Which rule.** The interval is read at the branch where the hold is picked up, the category of the borrower, and the policy of the Item, as in Koha.
14. It spends no renewal and charges nothing. The loan keeps the date it had before, shown while the recall is open.
15. **Withdrawn or ended, the date stays.** As in Koha, a recall that is withdrawn gives the borrower no days back; the loan may be renewed again, by its rules.

## 5. The renewal

16. **A recalled loan is not renewed** (Koha: `recalled`), at the desk, on the OPAC, through the API, at a terminal, or by the daily run. The reason comes after the limits and before the hold. No desk exception and no limit override passes it, as in Koha: who decides otherwise withdraws the recall.
17. Only the loan the recall names is stopped. In Koha a recall of any copy stops every loan of the record until one comes back ([known deviations](../../known-deviations.md), DEV-0096).

## 6. The return

18. The Item that comes back is answered by the queue, by the rules of check-in with nothing added ([holds](holds.md), items 13 to 15). By default Koha would give the book to who recalled, even with a hold before it; here it goes to the first of the queue ([known deviations](../../known-deviations.md), DEV-0097; ADR 0042, item 3).

## 7. At the desk

19. **The queue of the title** (`/equipe/circulacao/filas/{instance}`). The hold that may recall has the button "Ask for the book back". It opens a page that says which Item will be asked for, when it is due now, when it will be due, and that the borrower may not renew; confirming makes the recall. When the book is already due before that day, the page says that the date does not change.
20. A hold with an open recall says so on its row, with the due date, and offers "Withdraw the request".
21. **The patron's record.** The loan says "Asked back: was due D" beside its due date, and no name of who asked.
22. **The list** (`/equipe/circulacao/pedidos-de-devolucao`, in the Circulation hub): every open recall, the late ones first and then by due date, with the title, the barcode, the due date and the one before it, and the day it was asked for. 50 on a page, with the total and the range. Neither this list nor the page of item 19 (`/equipe/circulacao/pedidos-de-devolucao/{hold}`) names a patron: who waits is in the queue of the title, and the borrower on the Item's record, each one link away.
23. **Refusals** state the fact, the value, the source and the next step: the limit with the rule that sets it; the position of the hold and the choice of item 9; the copy on the shelf.
24. **Permission.** `manage_recalls` (Koha: `recalls.manage_recalls`), a permission of the module. The switch to this version gives it to whoever could reorder holds, so nobody loses or gains more than that; the queue still asks for its own permission.
25. **History.** `recalls.ask` and `recalls.withdraw` show in the History of the hold, of its patron, of the Item, and of the borrower, whose line does not say who asked. Each of the two patrons leaves the line once the loan or the hold that put them there has ended ([LGPD](lgpd.md), item 35b).

## 8. Personal data

26. The borrower never learns who asked. No page the borrower sees, no message, and no line of the borrower's History shown to them names the other patron.
27. The recall keeps the hold, the loan, the two dates, and the moment. It names no patron: the hold and the loan do, for as long as each may ([LGPD](lgpd.md)).

## 9. Edge cases

1. The loan is due today at 23:59 and the interval is 3: the date stays.
2. The loan is due in three days at 00:01 and the interval is 3: both moments are the same, and nothing changes.
3. Two copies are out, due in 9 and in 12 days: the one due in 9 is asked for. A second recall, by another hold, asks for the one due in 12. A third asks again for the one due first.
4. The hold is moved down the queue after the recall: the recall stays open, and the book goes to the first.
5. The borrower returns the book and the next patron borrows it before the hold is set aside: the recall ended with the first loan.
6. Two desks ask at the same time for the same hold: the second is told that the loan was already asked for.
7. The one who recalled borrows another copy, and the checkout is undone: the hold is back with its recall, open again while the loan is out.
8. The rule is changed after the recall: the loan keeps the date it got.

## 10. Origin in Koha

`Koha/Recalls.pm` (`add_recall`), `Koha/Recall.pm` (`checkout`), `Koha/Item.pm` (`can_be_recalled`, `check_recalls`), `Koha/Biblio.pm` (`can_be_recalled`), `C4/Circulation.pm` (`CanBookBeRenewed`, `AddReturn`, `CanBookBeIssued`), `recalls/*.pl`, `t/db_dependent/Koha/Recalls.t`, `t/db_dependent/Koha/Recall.t`.

## 11. Proof

`crates/elzevir-domain/tests/data/koha-recalls-oracle.tsv`, recorded on the oracle (Koha 26.05.06, 2026-12-31) by `tools/koha-parity/recalls.pl` inside a transaction it undoes: the new due date by interval, hour and branch; when a recall is allowed; a hold and a recall on one Item; the renewal; the checkout; the fine by the state of the recall; and the days on the shelf.

## 12. Outside this part

- Asking for the book back without a hold. Koha keeps the two apart; here the hold is what says who waits and where.
- A moment "late" written on the recall by a nightly task (Koha: `overdue_recalls.pl`). It is read from the due date.
