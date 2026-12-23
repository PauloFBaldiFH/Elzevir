# Receipts

> Status: task 7.6, part c, of [doc 03](../../architecture/03-reconstruction-strategy.md) (Phase 7). Based on Koha 26.05.05 `members/printfeercpt.pl` and its default letter `ACCOUNT_CREDIT`. The print engine is the embedded Typst of [labels](../catalog/labels.md) and [patron cards](patron-cards.md).

## 1. Behavior

1. `GET /equipe/leitores/{id}/conta/{line}/recibo` gives the receipt of the patron's credit `line` as a PDF (`recibo.pdf`, shown in the browser to be printed). It requires the circulation permission, as the account on the record does ([account](account.md), item 10). A line that is not a credit of that patron, or a patron that does not exist, gives 404. Any credit has a receipt: a payment, a write-off, a settlement ([account](account.md), item 34), one that came from Koha, and a void one.
2. **Heading:** the name of the branch where the credit was made, when known, the credit's day in the interface's language, and the title, "Payment receipt" for a payment or the credit type's name followed by "receipt" for the others. A void credit is marked "Void" under the title.
3. **Patron:** the credit's number, then "Received with thanks from" and the patron's name for a payment, the only credit that is money received ([account](account.md), item 35), or the credit type's name, "for" and the name for the others, then the card number. No ID number, contact details or address.
3a. **Payment method:** under the card number, the method the payment was received in, when it was said ([account](account.md), item 51).
4. **Amounts:** the charges the credit paid, each with its type, the title of its Item when it has one, and the amount it paid, in the order it paid them (its `APPLY` movements). Then the part of the credit not used yet, when there is one and the credit is not void, the credit's total, and what the patron owes now, as on the record ([account](account.md), item 8).
5. **Editable template:** Typst composes the receipt from a `.typ` template. The default is a strip 80 mm wide, as receipt printers take, as long as the receipt. To change it, the library copies the template and names the copy in `elzevir.toml`:

   ```toml
   [printing]
   receipts = "modelos/recibo.typ"
   ```

   The template receives in `sys.inputs.data` the `receipt`: `title`, `branch`, `day`, `number`, `patron`, `cardnumber`, `method` (the whole line, or none), `void`, `paid` (each with `what` and `amount`), `available`, `total`, `owed`, and `texts`, the words around the data in the interface's language (`number`, `cardnumber`, `paid`, `available`, `total`, `owed`, `void`). Every amount comes written out. The rules of labels apply: no files, packages or date, and only Typst's fonts.
6. **Where to print:** each credit on the patron record has a "Receipt" link, which opens the receipt in a new tab. Opening a receipt goes to the audit log as an opening of the record, as the checkout slip does.

## 2. Origin in Koha

- `members/printfeercpt.pl` (the receipt of one credit, letter `CREDIT_<type>` or else `ACCOUNT_CREDIT`), and the links on `members/boraccount.pl`.
- The default `ACCOUNT_CREDIT` letter in `installer/data/mysql/en/mandatory/sample_notices.yml`: branch, today's date, transaction number, operator, payment type, "Received with thanks from" for `PAYMENT`, the credit's offsets, the total, change given and the account balance.

## 3. Parity

`livre` (receipts are outside required parity; the account lines they read are compared in [account](account.md)). Evidence:

- `elzevir-print`: the default template typesets one page, with and without branch, charges or unused part;
- `crates/elzevir-store/tests/checkout.rs`: what a receipt reads for a payment that paid two debits, for a void credit, and `None` for a debit or another patron's credit;
- `crates/elzevir/tests/patrons.rs`: the link on the record, the PDF, and 404 for a debit;
- the template configuration test.

## 4. Edge cases

1. A credit that paid nothing yet (from Koha, or a credit left over): no charges, and all of it is left to use.
2. A void credit: marked void, with the charges it had paid and the `VOID` debit it was applied to, and nothing left to use.
3. A charge of a type this version does not know: left out of the list, as on the record.

## 5. Deviations

- Koha prints the day the receipt is printed; the Elzevir prints the credit's day, so a receipt printed again says the same. Koha's operator and change given are not printed: the Elzevir keeps no cash register ([account](account.md), section 6). Koha's balance counts unused credits; the receipt shows what is owed, as the record does, and the unused part of this credit apart.
- Koha's letters are edited per type and branch in its notices tool; the Elzevir has one template, edited as a Typst file.
