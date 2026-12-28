# Patron account

> Status: task 3.7, parts a (fine posted at check-in and debt at checkout), b (payment and write-off), c (daily fines), and d (items lost after a long overdue period); task 7.6a, voiding a credit (items 28 to 33). Based on Koha 26.05.05.

## 1. Behavior

1. A patron account is a list of entries. Each is either a debit (the patron owes) or a credit (the patron paid or received a write-off), never both. Amounts are integers in cents. Each debit stores how much remains to pay.
2. Each change to an entry leaves a movement record: `CREATE` when posted, `OVERDUE_INCREASE` or `OVERDUE_DECREASE` with the difference when a fine amount changes.
3. **Fine at check-in.** With `CalculateFinesOnReturn` enabled (default), an overdue check-in computes the fine as in [fines](fines.md) and posts an `OVERDUE` debit. Lost items are not fined.
4. Fine rules, calendar, and branch are those of the branch the loan belongs to ([which branch supplies the rule](branch-rules.md), item 4): where the item was before check-in, unless the library says otherwise, since Koha charges the fine before moving the item to the desk.
5. An open fine for the same loan (`UNRETURNED`) is adjusted instead of duplicated, and only when the amount in cents changes. Payments already made remain paid. The fine balance changes by the difference and never becomes negative; what had been paid over the new amount follows item 5a. A new zero fine is not posted.
5a. **What was paid over a fine that goes down goes back.** A fine paid while it grew may turn out to be worth less: a return with an earlier date, the return box emptied after the payment, closed days recorded later, or another rule. When its new amount is below what was given for it, the difference becomes an `OVERPAYMENT` credit of the patron, at the branch of the fine and about its Item and loan, tied to the fine by a movement of zero.
    - **Only what was given counts:** write-offs, forgiven amounts, discounts and cancellations are not given back (item 47), and neither is what a refund gave back before. A fine that goes down again gives back only what is still over (DEV-0056).
    - **The desk is told** at the return and at the renewal, beside the fine: "Overpaid: 5.00. It stays as the patron's credit." The daily run has nobody to tell; the credit is on the record and in the patron's own account with its day.
    - **The credit waits** like any other (item 40): it pays a debt when the desk uses the credits.
    - Voiding the payment afterwards makes the fine owe what that payment had paid (item 30), and the credit stays beside it, so the patron ends owing what the fine is worth.
6. With `MaxFine` set, the patron never owes more than it in overdue fines. A new fine or increase stops at the amount remaining under the cap, including outstanding amounts from all overdue fines and the one for the loan. At the cap, nothing changes. The library sets the cap on the policy choices screen (`circulation.debt.overdue_fine_cap`, [policy choices](../operations/policy-choices.md), item 23); with nothing saved, Koha's default applies: no cap.
7. After calculation, the item's open fine becomes `RETURNED`. An open fine with zero amount and no payment is deleted.
8. **Debt at checkout.** The amount owed is the sum of debit balances. Unapplied credits do not reduce it. Above `noissuescharge` (default 5.00), checkout is impossible. The library sets the limit as the choice `circulation.debt.checkout_debt_limit` ([policy choices](../operations/policy-choices.md), item 23): "No limit" (Koha's blank or `0`) never stops, and a limit of 0.00 (Koha's `0.00`, true in Perl) stops at any debt. With `AllowFineOverride` enabled, it asks for confirmation. With `AllFinesNeedOverride` enabled (default), any debt asks for confirmation.
9. The patron record shows the amount owed when applicable. The check-in response shows the posted fine.
10. **Payment and write-off.** On the patron record, staff with circulation permission post a payment (`PAYMENT`) or write-off (`WRITEOFF`) for an amount, with or without selecting debits. Enter the amount with a comma or period and up to two decimal places.
11. The amount must exceed zero and cannot exceed what is owed on selected debits, or all debits if none are selected (Koha: `error_over` in `paycollect.pl`). A selected debit with nothing left to pay rejects the request.
12. The payment becomes a credit for the negative amount, with a `CREATE` movement. It pays selected debits first, oldest to newest, and any remainder goes to other debits, also oldest to newest, as with Koha `pay`. Each debit takes what is owed as long as credit lasts. Each application leaves an `APPLY` movement for the negative amount.
13. The response gives how much was paid or written off and what the patron still owes. The record lists account entries newest to oldest with date, type, item barcode, amount, and outstanding balance.
14. **Daily fines.** The running server recalculates fines on overdue loans at startup and then hourly (Koha runs `fines.pl` by cron, usually daily). For each overdue loan with an item that is not lost, the fine is calculated up to the current time and posted or adjusted as in item 5. It stays `UNRETURNED` and continues growing until check-in closes it (item 7) or a renewal does ([renewal](renewal.md), item 6a).
15. Running more than once in a day changes nothing. A fine only changes when its amount in cents changes. Hourly runs therefore charge the same as daily ones, with only hourly loans updated sooner.
16. A fine is not recalculated on a day when the branch is closed (`ChargeFinesOnClosedDays` off, the default). Rules, calendar, and branch are those in item 4.
17. Loans are scanned by patron and, within each patron, in checkout order (Koha `Getoverdues` sorts by patron). This determines which fine hits the `MaxFine` cap.
18. Each run's result goes to the server log (`fines.charged` with counts of overdue loans and fines posted or kept, or `fines.failed` on failure, with another attempt next hour).
19. Accounts are excluded from the import summary.
20. **Long overdue becomes lost.** With `[circulation.long_overdue]` in `elzevir.toml` (off by default, as in Koha where `DefaultLongOverdueDays` is blank), the same hourly run marks a checked-out item as lost if its due date is between `days` and `max_days` days before today (default 366): earlier than today's midnight minus `days` and no earlier than today's midnight minus `max_days`, counting calendar days without the branch calendar, like `longoverdue.pl`. The item receives `lost_status` (default 1, "lost"). Items already with that status are ignored, and so are those with a status listed in `skip_lost_statuses` (Koha: `DefaultLongOverdueSkipLostStatuses`), such as one the staff is still searching for.
21. Without `charge`, the item only becomes lost. The loan continues and its fine stops growing because daily fines ignore lost items. With `mark_returned`, the loan also ends.
22. With `charge` enabled, in addition to marking lost, the loan's open fine becomes `LOST` (a zero fine with no payment is deleted as in item 7; what is owed of any other is forgiven first when the library chose so, `circulation.debt.forgive_lost_item_fine`, off as in Koha). Unless the library chose not to charge a loss (`circulation.debt.charge_lost_items`, on as in Koha), the patron receives a `LOST` debit for the item's replacement price when positive, and a `PROCESSING` debit for the `lost_item_processing_fee` rule for the item's branch and policy when positive. The loan ends (Koha's `MarkLostItemsAsReturned` includes `cronjob` by default). A loan still open whose `LOST` debit is paid or written off to the last cent ends then, at the branch where the Item is ([return claims](return-claims.md), item 6).
23. No lost-item debit is posted twice for the same loan. If a `LOST` debit already exists for it, nothing is charged again.
24. The branch for the charges and their rules is the one the network chose, where the item is by default (Koha: `LostChargesControl` and `HomeOrHoldingBranch`; [which branch supplies the rule](branch-rules.md), item 9). The recorded return is where the item is. The closed loan goes to history as with check-in, dated on the run's day.
25. The outcome goes to the log (`long_overdue.marked` with how many items were marked lost and how many incurred charges, or `long_overdue.failed` on failure). It runs right after daily fines, as in Koha's cron.
25a. **Categories left alone (`W2-28`, twentieth group).** Each patron category says whether the run never declares its patrons' overdue Items lost, for example teachers who keep a title all year: "Never declare these patrons' overdue Items lost by themselves", on the page of the patron categories, off at first (`patrons.set_category_long_overdue`, migration 325). It shows in the History of the category. The loans stay overdue, with their fines and notices, and the staff can still declare the Item lost by hand. A category created later is not left alone until someone says so. The switch from Koha marks the categories that `DefaultLongOverdueSkipPatronCategories` lists or, when it lists none, those that `DefaultLongOverduePatronCategories` leaves out; as in `longoverdue.pl`, the codes are compared in capital letters and the list to skip has the last word.
26. The patron record shows `LOST` ("Lost item") and `PROCESSING` ("Lost item processing fee") debits like the others, and they count toward the debt in item 8.
27. **Entry types.** The account knows the types installed by every Koha: debits `ACCOUNT`, `ACCOUNT_RENEW`, `ARTICLE_REQUEST`, `LOST`, `MANUAL`, `NEW_CARD`, `OVERDUE`, `PAYOUT`, `PROCESSING`, `RENT`, `RENT_DAILY`, `RENT_DAILY_RENEW`, `RENT_RENEW`, `RESERVE`, `RESERVE_EXPIRED`, and `VOID`, and credits `CANCELLATION`, `CREDIT`, `DISCOUNT`, `FORGIVEN`, `LOST_FOUND`, `OVERPAYMENT`, `PAYMENT`, `PROCESSING_FOUND`, `PURCHASE`, `REFUND`, and `WRITEOFF`. Elzevir posts those in items 3, 5a, 12, 22, 29, 38, 45 and 46, and its own two settlements (item 34). The others arrive through [Koha migration](../migration/koha-circulation.md) and appear in the patron record, OPAC, and API with their respective names. Every debit counts toward the debt in item 8.

28. **Voiding a credit** (Koha: "Void payment"). On the patron record, staff with circulation permission void a credit that is not void yet: a payment, a write-off, or any other credit, including one that came from Koha. An optional note, of at most 1,000 characters, goes with it.
29. The void is a `VOID` debit for the credit's amount, made positive, at the desk's branch, with the note and a `CREATE` movement. The credit gets the status `VOID`, its whole amount becomes outstanding again, and it is then applied to the `VOID` debit (an `APPLY` movement), so both end with nothing outstanding.
30. Every debit the credit had paid (each `APPLY` movement of the credit before the void) owes again what it was paid, with a `VOID` movement of that amount, positive, from the credit to the debit. A debit paid by the credit and since deleted is skipped.
31. A void credit is not voided twice, and a debit is not voided (Koha: `IsNotCredit` and "already void"). The answer gives what the patron owes now.
32. The record shows a void credit with "(void)" after its type, and offers to void only credits that are not void.
33. Voiding is a write of its own (`circ.void`) and goes to the audit log like a payment.
34. **Settlement without money.** Beside payment and write-off, the patron record offers two settlements for the amount typed, with or without selected debits: **replacement** (`REPLACEMENT`, the patron brought a copy in place of the material owed) and **compensation** (`COMPENSATION`, the patron settled with something other than money, such as work for the library). Each is a credit of its own type, with the same limits as a payment (item 11) and applied the same way (item 12), through the same write (`circ.pay`).
35. A settlement is not money received: it is neither a payment nor a write-off, and the [receipt](receipts.md) says money was received only for a payment. The record shows it as "Settled by replacement" or "Settled by compensation", and it can be voided like any credit (item 28).
36. Koha installs no such types. A library makes them in Koha as credit types (`account_credit_types`) and uses them with a manual credit; the Elzevir has them from the start and does not take them from Koha: on the switch, a credit of a type Koha did not install, even named `REPLACEMENT` or `COMPENSATION`, still arrives as `CREDIT` ([migration](../migration/koha-circulation.md), item 10).
37. **The same form sent twice (`W2-07`).** Every page of the patron record names its account form with 256 random bits (`send`), and a payment, write-off or settlement sends that name with the amount. The writer keeps the name with the credit, and a unique index allows each name once.
    - **Sent again, the same**: pressing the button twice, or going back and sending again (a reload never sends the form: [operating by code](../catalog/barcode-scan.md), item 31). Nothing is recorded; the answer says "Already recorded", with the amount, the day and the time, and offers the receipt of the first. It is not an error: the answer is a neutral line, with status 200.
    - **Sent again, different**: the page of before, opened again with "back", with another amount, action or patron. Nothing is recorded; the answer says what that form had recorded and asks the person to check the account and fill it in again. Choosing other lines for the same amount counts as the same request, because the credit is the same.
    - **Refused before**: a form refused for its amount or its lines left nothing on the account, so its name is still free.
    - **No name, or a name no page wrote**: refused (status 400), and nothing is recorded.
    - Two sendings at the same time: the writer takes one after the other, so one is recorded and the other gets the first answer.
    - The replay of a day of Koha (`desk-day.md`) sends no form and has no name. Voiding needs none: a void credit is not voided twice (item 31).
    - Koha: `members/paycollect.pl` answers a payment with a redirect, so reloading does not send the form again, but it keeps no name of the form, and the same form sent twice is two payments. The first sending decides as in Koha, so no parity rule changes.

38. **Manual charge and manual credit (`W2-12`).** Staff with the manual charges and credits permission ([staff profiles](../operations/staff-profiles.md), item 41) put two entries on a patron's account by hand:
    - a **manual charge** (`MANUAL`), which the patron owes whole from the start;
    - a **manual credit** (`CREDIT`), an amount in the patron's favour that no payment brought.

    Each takes an amount above zero, a **reason** of 1 to 500 characters, and the barcode of the Item it is about, when there is one. The entry is posted at the desk's branch with its `CREATE` movement. Koha: `members/maninvoice.pl` and `mancredit.pl`, whose reason is optional.
39. **Who reads the reason.** The staff and the patron: it follows the entry's name on the patron record and in the patron's own account on the OPAC and in the API, as Koha's description does on its OPAC, and the form says so beside the field. The note of a void (item 28) stays with the staff.
40. **A credit waits.** A manual credit pays nothing by itself, unless the library chose so (`circulation.debt.auto_use_credits`, Koha: `AccountAutoReconcile`, off). With the choice on, right after a manual charge or a manual credit is posted, and after each refund or restored fine of a found lost Item ([lost Items](lost-items.md), items 11 to 14), the credits waiting pay the debts as described next, and the desk is told how much they paid. A growing fine, one that gives back what was overpaid (item 5a), and a refund the staff give by hand (item 46) use no credit by themselves, as in Koha. While a patron has both a credit with something left and a debt, the record offers **Use credits**: each credit, oldest first, pays the debts, oldest first, while either lasts, with an `APPLY` movement for each debt it reaches. It takes the permission to receive payments, and applies every kind of credit with something left, not only manual ones. With no credit or no debt left, it is refused and nothing changes. Koha: `members/pay.pl` (`apply_credits`), `Koha::Account::reconcile_balance`.
41. **The two forms.** `/equipe/leitores/{id}/conta/debito` and `/equipe/leitores/{id}/conta/credito` are pages of their own, opened from the Account section of the record. A refusal keeps what was typed; an entry posted returns to the Account section, which says what was posted and what the patron owes. Each form has a name (item 37), so the same form sent twice posts one entry. Leaving with something typed asks first. The charge form may come from a request to another library, and then the charge is tied to it ([interlibrary loan](interlibrary-loan.md), items 81 to 83).
42. **Refusals**, each with nothing posted: an amount that is not above zero, or not an amount; no reason, or one too long; a barcode no Item has; a patron who does not exist; an account without the permission, whatever the form it built.
43. **The Account section is always there.** The patron record has it even with no entry, and it says so. A manual credit has a receipt and can be voided like any credit (item 28); a manual charge is paid, written off or settled like any debit.
44. **Erasing the person.** Anonymizing a patron clears the reasons and void notes of their account and of the audit log; the amounts stay ([LGPD](lgpd.md), item 5).

45. **Discount (`W2-12`).** Staff with the discount permission take part or all of what a charge still owes off it, with a reason of 1 to 500 characters: a `DISCOUNT` credit for the amount, applied to that charge alone (`CREATE` and `APPLY` movements). It is offered on every charge that still owes, paid in part or not, and is never more than what the charge owes. Koha: `Koha::Account::Line::reduce` with `DISCOUNT`, offered on a charge nothing was paid of.
46. **Refund (`W2-12`).** Staff with the refund permission give back what was paid of a charge, with a reason and one of two destinations:
    - **handed to the patron**: a `REFUND` credit and a `PAYOUT` debit for the same amount, which the credit pays, so both end with nothing outstanding;
    - **left as credit**: the `REFUND` credit. When the charge still owes at least the amount, the credit goes to that charge; otherwise it waits on the account (item 40), tied to the charge by a movement of zero.

    Koha: `Koha::Account::Line::reduce` with `REFUND`, then `payout` unless the refund is an account credit.
47. **How much may be given back.** What was given for the charge, less what came back when it went down (item 5a) and the refunds already made of it, by the staff or by finding the lost Item (`LOST_FOUND`, `PROCESSING_FOUND`), and never more than its amount less every discount and refund (Koha: "Combined reduction"). What the library let go is not something given: write-offs, forgiven amounts, discounts and cancellations do not count. A void credit counts for nothing.
48. A payout, a void and a credit take neither discount nor refund. A discount or a refund is voided like any credit (item 28): the charge owes again what the discount took, and a payout owes again what was handed, because the patron has the money.
49. Both have pages of their own, `/equipe/leitores/{id}/conta/{line}/desconto` and `.../reembolso`, which name the charge, its amount and what may still be discounted or given back; the refund starts with the whole amount. They follow items 39 (the patron reads the reason), 41 and 42. A discount keeps the state of a fine still growing: the fine goes on growing from its amount, and the discount stays ([DEV-0021](../../known-deviations.md)).

50. **Payment methods (`W2-13`).** The library keeps a register of the methods it receives payments in ("Cash", "Card", "Pix"), each a name of 1 to 100 characters, unique whatever the case of the letters A to Z (`circ.change_payment_method`, `GET /equipe/circulacao/formas-de-pagamento`, in Administration). Elzevir ships none. It takes the permission of money and patron blocks ([staff profiles](../operations/staff-profiles.md), item 41). It is not the list vendors are paid by ([vendors](../acquisitions/vendors.md), item 18): other people keep it, for other payments. Koha: the authorised values of `PAYMENT_TYPE`.
51. **The method of a payment.** While the register has a method, the payment form offers them beside the amount, starting at "Not stated". Only a payment has a method: a write-off, a replacement and a compensation receive no money (item 35), so the desk leaves it out of them and the writer refuses it. The account line keeps the **name** the method had, so renaming or removing a method changes no payment. A method removed while the form was open is refused, and nothing is recorded; Koha records a code its list no longer has, unless it requires the type. Koha: `accountlines.payment_type`.
52. **Where it shows.** After the name of the payment on the patron record, and on its receipt ([receipts](receipts.md), item 3a). The patron's own account in the OPAC shows it too: it is their payment. The REST API does not carry it yet.
53. **Cash register (`W7-02`).** Opening, counting, and closing a drawer is a module of its own, off at first ([cash register](cash-register.md), [ADR 0043](../../adr/0043-cash-sessions-and-anonymous-sales.md)): while it is on, a payment, a void, and a refund handed to the patron say at which register the money enters or leaves, and money in cash needs an open one. Decision F-12 had left it out, and Paulo reversed it on 2026-12-24. There is no change to give: the amount is what stays with the library. What was received by method is a [report](../operations/reports.md), items 9a to 9d. The payment type of SIP2 message `37` is in item 56.
54. **Requiring the method.** The choice `circulation.debt.require_payment_method` ([policy choices](../operations/policy-choices.md), item 28; Koha: `RequirePaymentType`, off) refuses a payment that does not state its method. Nothing is recorded, and the answer says that the library requires it and where that was decided. It asks nothing of a write-off, a replacement or a compensation. As in Koha, while the choice is on and the register is empty no payment is received; the answer then says who adds a method, and where.
55. **From Koha.** The switch brings the `PAYMENT_TYPE` values to the register and the method of each entry ([switch](../migration/koha-circulation.md), item 10a), and saves the choice as the library had it.
56. **Payment at a self-check terminal (`W4-16`).** Message `37` of [SIP2](sip2.md) (items 32 and 32a) posts the same payment (`circ.pay`) with what is of a terminal:
    - **More than what is owed** is taken, and what is over stays as the patron's credit, unless the terminal is set to refuse it; then no more than the patron's balance is. A charge named that was paid meanwhile takes nothing, and the money goes to the others. The desk keeps the limits of item 11.
    - **The method** is `SIP` and the two digits the terminal sends (`SIP00` is cash), as Koha records it. Where the method is required (item 54), one that the register does not have by that name is refused.
    - **The name of the sending** (item 37) comes from the terminal and the number it gives the payment, so a payment sent twice is recorded once.

## 2. Origin in Koha

- `C4::Circulation::AddReturn`, `_CalculateAndUpdateFine`, `_FixOverduesOnReturn`.
- `C4::Overdues::UpdateFine`, `Koha::Account::add_debit`, `Koha::Account::Line::adjust`.
- `misc/cronjobs/fines.pl`, `C4::Overdues::Getoverdues`.
- `misc/cronjobs/longoverdue.pl`, `C4::Circulation::LostItem`, `C4::Accounts::chargelostitem`, `Koha::Checkout::branch_for_fee_context`.
- `Koha::Account::pay`, `add_credit`, `Koha::Account::Line::apply`, `members/paycollect.pl`.
- `Koha::Account::Line::void`, `members/boraccount.pl` (`cud-void`).
- Test: `reference/koha/t/db_dependent/Koha/Account/Line.t` ("adjust() tests").
- `Koha::Account::add_debit`, `members/maninvoice.pl`, `members/mancredit.pl`; `Koha::Account::reconcile_balance`, `members/pay.pl` (`apply_credits`).
- `Koha::Account::Line::reduce`, `Koha::Account::Line::payout`, `members/boraccount.pl` (`cud-discount`, `cud-refund`).
- `members/mancredit.pl`, `Koha::Account::CreditType` (credit types a library makes), `Koha::Account::pay` with `type`.
- Test: `reference/koha/t/db_dependent/Koha/Account/Line.t` ("void() tests").
- `C4::Circulation::CanBookBeIssued` (`DEBT`), `Koha::Patron::is_patron_inside_charge_limits`, `Koha::Account::non_issues_charges`.
- Test: `reference/koha/t/db_dependent/Overdues.t` ("UpdateFine tests").

## 3. Parity

`exigida`. Evidence so far: `crates/elzevir-domain/src/account.rs` (the `MaxFine` sequence in `Overdues.t`, rule reading, debt), `crates/elzevir-store/tests/checkout.rs` (fine posted at check-in, confirmation and rejection for debt, oldest-first payment, write-off of selected debits, amount limits, daily fine growing and stopping on a closed day), and `crates/elzevir/tests/patrons.rs` (account on the record, payment and write-off through the form). `crates/elzevir/tests/checkin_oracle.rs` replays `scenarios/circulacao/multa-conta.koha.json` (recorded by `tools/fines-recorder/record.py`): two overdue check-ins spanning a weekend give the same fines as Koha, debt asks for the same confirmation (`DEBT`), payment without selected lines settles in the same order, and writing off the selected line leaves the same balances. `fines.pl` does not run through the web, so daily fines are compared only by the calculation, which is the same as check-in. `longoverdue.pl` does not run by web either. Loss after a long overdue period is verified by store tests against behavior read in Koha's code. Voiding (items 28 to 33): `crates/elzevir-store/tests/checkout.rs` (a payment that paid two debits, a write-off, the refusals, edge cases 8 to 10), `crates/elzevir/tests/patrons.rs` (the button and the note on the record) and, on the oracle on 2026-12-03, a [desk day](../migration/desk-day.md) of 10 steps with the `void` step: a write-off and a payment that came from Koha, two payments of a lost Item's charges voided newest first, and a payment that paid three debits, all 10 the same as Koha's, account lines included. Settlements (items 34 to 36): `crates/elzevir-store/tests/checkout.rs` (both types applied as payments, the limit, edge case 11, a void), `crates/elzevir/tests/patrons.rs` (the two buttons), `crates/elzevir-app/tests/koha_migration.rs` (a Koha credit named `REPLACEMENT` arrives as `CREDIT`) and, on the oracle on 2026-12-03, a desk day of 9 steps with `pay` steps of each `credit`: a replacement and a compensation of a lost Item's charges, a write-off, three voids and a compensation of the whole debt, all 9 the same as Koha's with the two credit types made there, account lines included. A fine paid and then brought down (item 5a) is compared with the ten cases of `crates/elzevir-store/tests/data/koha-overpaid-fines-oracle.tsv`, recorded by `tools/koha-parity/overpaid_fines.pl`: nine leave the same lines and the same balance as Koha, and the other is DEV-0056.

## 4. Edge cases

1. Check-in at the due date: no entry.
2. Debt equal to the limit: asks for confirmation without rejecting (Koha compares with "greater than").
3. Rule amount with more than two decimal places: round to the nearest cent (`0.005` becomes 0.01).
4. Payment of the exact debt: settles everything and the credit has no remaining balance.
5. Amount entered with three decimal places or a thousands separator: rejected before reaching the writer.
6. Due exactly `days` days earlier at midnight: not marked lost yet (Koha compares with "less than").
7. Item without replacement price or processing fee: becomes lost and its loan ends, with no debit.
8. Voiding a payment that paid two debits and left part unused: both debits owe again what it paid them, and the unused part is gone with the rest.
9. Voiding a write-off: the same as a payment; the debit owes again.
10. Voiding a credit a second time, voiding a debit, or a line of another patron: refused, nothing changes.
11. A replacement for more than is owed on the selected debits: refused as a payment would be; a replacement of a lost Item's charge alone leaves its processing fee owed.
12. A manual credit larger than the debt, then **Use credits**: the debt is settled and the credit keeps the rest for the next debt.
13. Two credits and two debts: the older credit is used up before the newer one is touched, and the older debt is settled first.
14. **Use credits** pressed twice: the second finds nothing to use and is refused.
15. The barcode of an Item in the bin or deleted: refused (Koha takes the barcode of a deleted item and keeps no link to it).
16. A charge of 10.00, a discount of 2.00, a payment of 8.00 and a refund of 8.00 handed to the patron: nothing is owed, no credit waits, and the account has five lines.
17. A refund of a charge only written off: refused, because nobody gave anything for it (Koha gives it: [DEV-0022](../../known-deviations.md)).
18. A refund handed to the patron of a charge that still owes at least the amount: posted, and the charge keeps what it owes (Koha puts the refund on the charge and then stops with an error, because nothing is left to pay out).
19. A fine of 8.00 paid whole, and a return dated on the third day late: the fine becomes 3.00 and 5.00 waits as a credit. Dated before the due date: the fine becomes 0.00, stays on the account beside its payment, and 8.00 waits.
20. A fine of 8.00 with 6.00 written off and 2.00 paid that becomes 1.00: 1.00 goes back, because only 2.00 was given.
21. A fine of 8.00 with 2.00 written off and 6.00 paid that becomes 5.00 and then 3.00: 1.00 goes back, and then 2.00 (Koha gives nothing the second time: DEV-0056).
22. A fine of 8.00 paid whole, with 2.00 refunded in cash, that becomes 3.00: 3.00 goes back.

## 5. Configuration

Elzevir has no `finesMode`. A fine is charged when its rule has a fine value. A library that charges no fines leaves `fine` blank. The switch does that for a Koha library whose `finesMode` is not `production`: its `fine` values stay out of the rules, and the report lists them ([cutover](../migration/koha-cutover.md), item 7c). Other preferences follow Koha defaults until they come to `elzevir.toml`.

Long overdue:

```toml
[circulation.long_overdue]
days = 60          # obrigatório; liga a perda por atraso longo
lost_status = 1    # situação de perda gravada no exemplar
charge = true      # cobra reposição e taxa e termina o empréstimo
max_days = 366     # vencimentos mais antigos que isso são ignorados
mark_returned = false  # sem charge, termina o empréstimo mesmo assim
```

The branches and types that `longoverdue.pl` filters by its options do not exist here. In Koha a listed category that no longer exists stops the whole run; here the category itself carries the mark, so nothing can go missing.

## 6. Outside this part

- Paying out a credit without a refund (Koha: "Issue payout").
- The point of sale, a card of its own (`W7-03`). The payment method (item 50) and the cash register (item 53) are here. Out: change. The printed receipt is in [receipts](receipts.md), and the receipt by e-mail (`AutomaticEmailReceipts`) in [messages about the account](account-messages.md).
- Cancelling a charge (`CANCELLATION`).
- The note of a line coming from Koha: the switch does not bring notes.
- A note on a payment or settlement (only a void takes one), and the Item a replacement brought.
- The other types a library may give a manual charge or credit in Koha (`account_debit_types`, `account_credit_types`), with their default amounts, and the additional fields of an entry.
- Check-in of a lost item: refunding replacement price (`lostreturn`) and reinstating the fine ([lost Items](lost-items.md), items 9 to 16), and default item-type replacement cost (`useDefaultReplacementCost`).
- `fines.pl` options (`--maxdays`, `--verify-issue`, report file).
- Fine exemption on check-in (`exemptfine`). The backdated check-in is in [check-in](check-in.md), items 15 to 21 (evolution roadmap `W2-14`).
- Debt limits for categories and guarantors (`NoIssuesChargeGuarantees`).
