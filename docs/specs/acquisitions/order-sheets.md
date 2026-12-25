# Order sheets (v0)

> Status: v0, evolution item `W4-14` of [doc 03](../../architecture/03-reconstruction-strategy.md) (wave 4, approved by Paulo on 2026-12-23 with PR #1789). Base: [baskets and order lines](orders.md), [budgets, funds and currencies](budgets.md), [reports, "Report files"](../operations/reports.md).

A public library buys through a process that lives outside the library system: the basket goes to the purchasing office as a spreadsheet, prices and quantities come back changed, and the file is kept with the process. This specification covers the spreadsheet of a basket: which columns it has, who chooses them, and how it is written. The way back, the documents of the process and the library's own fields are the next parts of the same item.

## 1. Behavior

### Exporting (part 1)

1. **What is exported.** The lines of one basket, or of every basket of a closed basket group, that are not cancelled (Koha: `GetOrders` leaves the cancelled ones out), in the order of the baskets and of their lines. The first row has the headings and each line is one row. There is no row of totals, so that the file can be read back. Koha: `GetBasketAsCSV`, `GetBasketGroupAsCSV`.
2. **Who exports.** Whoever opens the basket's page (`orders` or `all_orders`; [orders](orders.md), item 4), which already shows the lines, and whoever opens the group's page (`basket_groups`), which already prints them.
3. **The columns.** A closed list, each with a heading in both languages:
   - the line: its number, status, day it was created, copies ordered and received, fund code, fund name and budget, currency, list price, discount and tax rate, replacement price and unit price as typed, retail price and estimated cost with and without tax, tax value, total with tax, whether the price is uncertain, expected date, and the two notes;
   - the record: title, author, publisher, date, edition, series and first ISBN. A line whose record was deleted keeps the title;
   - the basket: number, name, contract name and number, billing and delivery branch;
   - the group: name, billing branch and delivery place;
   - the vendor: name, account number and postal address.
4. **How values are written.** Amounts and percentages keep every decimal place stored, with no mark between thousands, so that reading them back changes nothing: in a text file with the library's decimal mark, in a spreadsheet as numbers. A replacement or unit price left empty on the line is empty in the file, because it follows the list price ([orders](orders.md), item 16). Dates are written as the library writes them, and "yes" and "no" in the interface's language. An ISBN, a code or a note is always text, so leading zeros stay. In a text file, a text that a spreadsheet program would run as a formula gets an apostrophe before it, as in the report files.
5. **The kinds of file.** Excel (`xlsx`), OpenDocument (`ods`), and text separated by semicolons, by commas or by tabs. Koha writes text only, separated as its profile says.
6. **The standard columns.** Without a model, the file has Koha's default columns (contract, line number, creation day, ISBN, author, title, date, publisher, series, note for the vendor, copies, retail price, delivery and billing branch) and the ones a line needs to come back whole: list price, currency, discount, tax rate, fund, replacement and unit price, uncertain price, expected date and note for staff. Koha sorts these rows by publisher; Elzevir keeps the order of the basket, which is the order of the page.

### Column models (part 1)

7. **A model** has a name (1 to 100 characters, unique without regard to case), a kind of file, and one or more columns in the order chosen. A column appears once. Each may have a heading of the library's own (up to 100 characters); without one it takes the heading of the interface's language. Two columns of a model never share a heading, without regard to case. Koha: `csv_profiles` of type `sql` used for `export_basket`, whose columns are database field names typed by hand.
8. **Keeping them.** Models are the library's, for every staff member with `orders` or `all_orders`, on one page (`/equipe/aquisicao/modelos-de-planilha`), as the reasons for cancelling are ([orders](orders.md), item 19). The form lists every column with the position it takes, empty for a column left out, and its heading; equal positions keep the order of the list, and the heading typed for a column left out is not kept. A position that is not a whole number from 1 on is refused, naming the column. A model changed by someone else since it was read is refused as stale. Deleting a model changes no file already exported.
9. **Choosing one.** The basket's and the group's pages have a form with the model (the standard columns first) and the kind of file (the model's own first), and a button that downloads. A model deleted meanwhile answers "not found", and never another model's columns.

## 2. Edge cases

1. A basket with no line that is not cancelled exports the headings alone.
2. A title that starts with `=` is text in a spreadsheet and gets an apostrophe in a text file; a negative number cannot occur, because amounts are zero or more.
3. A model kept by a later version with a column this version does not know shows and exports the columns it knows.

## 3. Origin in Koha

Koha 26.05.06: `C4::Acquisition::GetBasketAsCSV`, `GetBasketGroupAsCSV`, `acqui/basket.pl` and `acqui/basketgroup.pl` (`op=export`), `acqui/csv/basket.tt`, `acqui/csv/basketgroup.tt`, `Koha::CsvProfiles`.

## 4. Parity

Not a parity area: the file is for people and other programs, and no rule reads it. The values come from the stored prices, which are proven against the oracle ([orders](orders.md), item 28).

## 5. Out of this version

- Koha's own CSV profiles do not come with the switch: their columns are names of Koha's tables, which have no counterpart here.
- Columns for Koha's `sort1` and `sort2`, which lines do not have.
