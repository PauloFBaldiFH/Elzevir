# Point of sale

> Status: v0, evolution roadmap item `W7-03` ([doc 03](../../architecture/03-reconstruction-strategy.md)), under [ADR 0043](../../adr/0043-cash-sessions-and-anonymous-sales.md), item 7. Study: [Koha modules left out of the roadmap](../../architecture/koha-modules-study.md), section 7. Based on: [cash register](cash-register.md), [account](account.md), [receipts](receipts.md) and [module switch](../operations/modules.md). Based on Koha 26.05.06.

A library sells a cloth bag, a used book, a copy. The money goes in the same drawer as the fines, so it has to be in the same sum at the end of the day, and most buyers are nobody the library knows.

## 1. The articles

1. **The module `sales`** is off in every library. With it off, no address below exists. It needs the cash register: it is not switched on while `cash` is off, nor `cash` off while it is on, and each refusal names the other.
2. An **article** has a name of 1 to 100 characters, a price in cents, from zero to the largest amount of a charge, and the branches that sell it, all of them when none is chosen. A price of zero means that the price is asked at each sale.
3. Two articles in use do not have the same [name](../interface/names.md), whatever the accents and the letter case. An article is **archived**, not deleted, and may come back. A change made over an older version is refused.
4. Articles are kept under Administration > Articles for sale, with a permission of its own (`sale_articles`). In Koha an article is a kind of charge marked `can_be_sold`, in the list of the kinds of charge. Here the kinds of charge are a closed list, and an article is not one of them.

## 2. The sale

5. **Selling** is on the page "Sell", in the Circulation hub, for who operates the register (`cash_sessions`). It shows the articles the branch sells, each with its price and a field for how many, a line for the price of those that ask it, the method of payment and the register, chosen as in [cash register](cash-register.md), item 35.
6. A sale has from 1 to 50 articles, each from 1 to 999 times. The price is that of the article now, and may be changed in the sale. The amount is the whole number of cents times the quantity: Koha multiplies in floating point.
7. **What is charged is what was shown.** The form takes along the prices it showed. When one changed meanwhile, the sale is refused, with the new price, and keeps what was typed.
8. **Everything is paid at once**, by one method. Money in cash needs an open session, and the other methods follow item 25 of the cash register.
9. **Who buys** is not asked. A sale to nobody writes the account lines with no patron, tied to the **sale**, which has its number, moment, branch, and who sold. When the card of a patron is typed, the same lines are of that patron and show in their account.
10. The lines are one charge of the kind `SALE` for each article, with its name, quantity and price, and one credit of the kind `PURCHASE` for the total (Koha: the same credit). The credit is the only one that belongs to the session, as a payment does.
11. A form sent twice is one sale. The second sending opens the first.
12. **Change.** The page takes how much was handed, and says how much to give back. It is a help for the person: neither is stored, as in Koha.

## 3. The receipt

13. After the sale comes its page: the number, what was sold, the total, the method, who sold, and "Print". The receipt is that page made for paper, and says that it is not a fiscal document. It names no buyer: when there is one, the page has a link to their account, for who works with patrons.
14. The number of a receipt follows the library's choice ([receipts](receipts.md), items 7 to 13), and the receipt opens by itself when the library chose so for payments.
15. **The list of sales** of a branch, the latest first, 50 to a page with the total, by day, leads to each.

## 4. Giving the money back

16. **A refund** is of one article of a sale, for an amount up to what was paid for it and not given back yet, with its reason, the method, and the register. It writes a `REFUND` and its `PAYOUT`, as the refund handed to a patron does ([account](account.md), items 46 to 48), with no patron when the sale has none. The payout is of today's session.
17. It needs a permission of its own (`refund_sales`; Koha: `anonymous_refund`).
18. A refund is never left as a credit when there is no patron: there is no account to keep it in (Koha: `error_refund_anonymous_ac`). One of a patron may be left as a credit, from the patron's account.
19. A sale is not voided. Giving back all of it says the same and keeps both lines, as in Koha.

## 5. What else reads the accounts

20. A line without a patron is in the sum of the register, in its summary by method and by kind of charge, in the reports about the accounts, and in no list, count, debt or export of patrons. The reports say "no patron" for it.
21. **The database refuses** a line with no patron that is not of a sale. Anonymizing a patron leaves the lines on the record that stays with no name, as it does with a payment.
22. **History.** `sales.sell` and `sales.refund` show in the History of the sale, and in the patron's when there is one. `sales.add_article` and `sales.change_article` show in the article's.

## 6. From Koha

23. The kinds of charge with `can_be_sold` come as articles, with `default_amount` (zero when there is none), the branches they are limited to, and `archived`.
24. The lines with no patron come, each payment of the kind `PURCHASE` with the charges it paid as one sale. The quantity is the note when it is a whole number above zero that divides the amount, and one otherwise. What was given back of a charge comes with it. They go to the session of their cash-up, so the amounts left apart by item 44 of the [cash register](cash-register.md) are no longer left. A sale is known by the payment it came from, so a second run adds nothing. A payment whose charges the dump does not have stays in Koha, and so does a line of a patron who was deleted, as before: the report counts them. An article limited to branches that did not come is left out, because without the limit every branch would sell it.
25. `EnablePointOfSale` switches the module on, when `UseCashRegisters` did the other. With the cash registers off in Koha the module stays off, and the report says why.

## 7. Proof

The sum: `koha-cash-register-oracle.tsv` has the sum of the lines at the register, and a sale adds a `PURCHASE` line to it. Every patron's account is the same before and after the migration, checked by a digest. Three articles sold to nobody show in the takings by method, and one is refunded.

## 8. Out of scope

- The fiscal document, card machines and payment by the internet, which need the contract or the accreditation of each library and state.
- Stock of the articles, which Koha does not have.
- The receipt by e-mail to an address typed at the sale (Koha: `cud-send`): the address of a stranger would be kept with what was sent. The sale of a patron is in their account, where its receipt is, and sends no e-mail either: in Koha only a payment and a write-off do.

## 9. Origin in Koha

`Koha/Charges/Sales.pm`, `pos/pay.pl`, `pos/register.pl` (`cud-refund`), `pos/printreceipt.pl`, `admin/debit_types.pl`, `Koha/Account/Line.pm` (`reduce`, `payout`), `t/db_dependent/Koha/Charges/Sales.t`.
