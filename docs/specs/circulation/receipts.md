# Receipts

> Status: task 7.6, part c, of [doc 03](../../architecture/03-reconstruction-strategy.md) (Phase 7). Based on Koha 26.05.05 `members/printfeercpt.pl` and its default letter `ACCOUNT_CREDIT`. The print engine is the embedded Typst of [labels](../catalog/labels.md) and [patron cards](patron-cards.md).

## 1. Behavior

1. `GET /equipe/leitores/{id}/conta/{line}/recibo` gives the receipt of the patron's credit `line` as a PDF (`recibo.pdf`, shown in the browser to be printed). It requires the circulation permission, as the account on the record does ([account](account.md), item 10). A line that is not a credit of that patron, or a patron that does not exist, gives 404. Any credit has a receipt: a payment, a write-off, a settlement ([account](account.md), item 34), one that came from Koha, and a void one.
2. **Heading:** the name of the branch where the credit was made, when known, the credit's day in the interface's language, and the title, "Payment receipt" for a payment or the credit type's name followed by "receipt" for the others. A void credit is marked "Void" under the title.
3. **Patron:** the credit's number (items 7 to 10), then "Received with thanks from" and the patron's name for a payment, the only credit that is money received ([account](account.md), item 35), or the credit type's name, "for" and the name for the others, then the card number. No ID number, contact details or address.
3a. **Payment method:** under the card number, the method the payment was received in, when it was said ([account](account.md), item 51).
4. **Amounts:** the charges the credit paid, each with its type, the title of its Item when it has one, and the amount it paid, in the order it paid them (its `APPLY` movements). Then the part of the credit not used yet, when there is one and the credit is not void, the credit's total, and what the patron owes now, as on the record ([account](account.md), item 8).
5. **Editable template:** Typst composes the receipt from a `.typ` template. The default is a strip 80 mm wide, as receipt printers take, as long as the receipt. To change it, the library copies the template and names the copy in `elzevir.toml`:

   ```toml
   [printing]
   receipts = "modelos/recibo.typ"
   ```

   The template receives in `sys.inputs.data` the `receipt`: `title`, `branch`, `day`, `number`, `patron`, `cardnumber`, `method` (the whole line, or none), `void`, `paid` (each with `what` and `amount`), `available`, `total`, `owed`, and `texts`, the words around the data in the interface's language (`number`, `cardnumber`, `paid`, `available`, `total`, `owed`, `void`). Every amount comes written out. The rules of labels apply: no files, packages or date, and only Typst's fonts.
6. **Where to print:** each credit on the patron record has a "Receipt" link, which opens the receipt in a new tab. Opening a receipt goes to the audit log as an opening of the record, as the checkout slip does.

## 2. The number of a receipt, and the receipt printed by itself

Evolution roadmap item `W7-02`, part 5. The three choices are in the group "Debt and fines" ([policy choices](../operations/policy-choices.md), items 91 to 93) and do not depend on the cash register.

7. **Ways of numbering** (`circulation.debt.receipt_numbering`; Koha: `AutoCreditNumber`). By the line of the account, which is what a library starts with: the number is that of the line, with gaps, because charges share the count. Or a number of its own: `1, 2, 3` for the whole library, `2026-0001` by year, or the prefix of the branch, the year, the month and the count (`CTR2026120001`). The year and the month are those of the library's clock when the credit is written, and the branch is the one where it was made. The count has four digits at least in the last two ways.
8. **Which credits take one** (`circulation.debt.numbered_credits`; Koha: the mark `credit_number_enabled` of each credit type). Payments, until the library says otherwise. All the types share one series, as in Koha. A credit made by the server or at a terminal is numbered like the others; one with no branch takes no number when the way is by branch.
9. **Given once.** The number is given in the transaction that writes the credit, stays with it when it is voided, and does not change when the library chooses another way. A command that is refused spends no number. Each series keeps how far it went (`receipt_series`), so a series left and taken up again goes on. After `9999` comes `10000`, then `10001`. The series of the whole library, when it starts, goes on from the greatest line that is a credit, because those lines are the numbers the receipts had until then.
10. **What a credit without a number shows.** While the library numbers its receipts, a receipt of a credit that has no number says "Account line" and the number of the line, never "Receipt no.", so that nobody takes one for the other. The patron's record shows the number in the link of the receipt ("Receipt 2026-0001"). The number is also a field of the reports about account lines, so the accounting office can list a period by it.
11. **The prefix of a branch** is the one of its barcodes ([automatic barcodes](../catalog/automatic-barcodes.md)), which the switch fills with Koha's code. A branch without one uses its own number and a dash (`3-2026120001`).
12. **From Koha.** The switch brings the way, the marked types, the numbers already given (`accountlines.credit_number`) as they are, and lets each series go on from the greatest of them. A number in no known form is kept and moves no series.
13. **Printed by itself** (`circulation.debt.open_receipt_after_payment`; Koha: `FinePaymentAutoPopup`; off at first). After a payment received on the patron's record, the page sends the receipt to the browser's printing, once for each receipt: a page loaded again, a payment that was recorded already, a write-off and a settlement print nothing. The focus stays where it was and the link stays on the page. Koha opens a window instead, which browsers block. Without scripts, or in a browser that saves every PDF to a file, only the link works; where the browser keeps its PDF viewer apart from the page, the receipt opens in a tab if the browser lets it.

## 3. Origin in Koha

- `Koha::Account::Line::store` (the number, `AutoCreditNumber`), `Koha::Account::CreditType` (`credit_number_enabled`), and `members/paycollect.pl` with `FinePaymentAutoPopup`.
- `members/printfeercpt.pl` (the receipt of one credit, letter `CREDIT_<type>` or else `ACCOUNT_CREDIT`), and the links on `members/boraccount.pl`.
- The default `ACCOUNT_CREDIT` letter in `installer/data/mysql/en/mandatory/sample_notices.yml`: branch, today's date, transaction number, operator, payment type, "Received with thanks from" for `PAYMENT`, the credit's offsets, the total, change given and the account balance.

## 4. Parity

The **number** of a receipt is recorded from Koha and at N3: `tools/koha-parity/receipt_number.pl` recorded 28 steps on the oracle (`koha-receipt-number-oracle.tsv`), and `crates/elzevir-store/tests/receipt_numbers.rs` gives the same numbers, but for the steps of DEV-0042.

The rest is `livre` (receipts are outside required parity; the account lines they read are compared in [account](account.md)). Evidence:

- `elzevir-print`: the default template typesets one page, with and without branch, charges or unused part;
- `crates/elzevir-store/tests/checkout.rs`: what a receipt reads for a payment that paid two debits, for a void credit, and `None` for a debit or another patron's credit;
- `crates/elzevir/tests/patrons.rs`: the link on the record, the PDF, and 404 for a debit;
- the template configuration test;
- `crates/elzevir/tests/receipt_numbers_page`: the numbers on the record, and the receipt sent to the printer only by a payment just made;
- `crates/elzevir/tests/koha_cash.rs`: the choices and the numbers through the whole switch;
- `e2e/receipt-print.mjs`: the PDF printed once, in Chromium with its own viewer.

## 5. Edge cases

1. A credit that paid nothing yet (from Koha, or a credit left over): no charges, and all of it is left to use.
2. A void credit: marked void, with the charges it had paid and the `VOID` debit it was applied to, and nothing left to use.
3. A charge of a type this version does not know: left out of the list, as on the record.

## 6. Deviations

- **A receipt number is never given twice** ([DEV-0042](../../known-deviations.md)): item 9.

- Koha prints the day the receipt is printed; the Elzevir prints the credit's day, so a receipt printed again says the same. Koha's operator and change given are not printed: who received is in the History of the credit, and Elzevir gives no change ([account](account.md), section 6). Koha's balance counts unused credits; the receipt shows what is owed, as the record does, and the unused part of this credit apart.
- Koha's letters are edited per type and branch in its notices tool; the Elzevir has one template, edited as a Typst file.
