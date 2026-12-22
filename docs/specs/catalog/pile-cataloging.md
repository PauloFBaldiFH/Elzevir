# Processing a pile of books (v0)

> Status: v0, evolution roadmap item W3-10, part 2 (S-BLK-07 of the v7.5 audit). Based on [barcode scanning](barcode-scan.md), the [capture station](capture-station.md), [creation](record-creation.md) and the [item grid](items.md). Criterion: **ten books, five the catalog has and five it does not, are processed with a barcode reader and the keyboard only, with fewer keys per Item than without the mode, and the focus is always where the next reading goes**.

A cataloger with a pile of books in hand repeats one sequence: read the ISBN, find or describe the book, read the barcode of each copy, save, take the next book. Every step already has its screen. This mode joins them, so that the end of one step is the start of the next.

## 1. Behavior

### The mode

1. The catalog bar has **"Process a pile"** (`P`) for accounts with the `cataloguing` permission. It turns the mode on and off. The mode is kept in this browser tab only: it survives loading pages and going to other screens, and ends with "Finish", with the button, or with the tab.
2. While it is on, a strip under the catalog bar says the next step in one sentence, which a screen reader announces, and counts the books and Items saved since it was turned on.
3. Turning it on goes to the catalog without filters, because a filter kept in the search would hide a book the catalog has, and puts the focus in the header's search field, in the catalog scope, empty.

### The sequence

4. **Read the ISBN** in the header's field. The rule that says what was read is the one of [barcode scanning](barcode-scan.md), item 4, unchanged: the catalog is always asked before the sources.
5. **A book the catalog has** opens its item grid with a new row waiting for its barcode, after the Items it already has. A row that waits and receives nothing is not saved ([items](items.md), item 19). When the library uses automatic barcodes the row is an Item to be numbered, so `Ctrl+Enter` alone saves it.
6. **The barcode of an Item the catalog has** opens the grid on that Item, as without the mode: the book was already processed.
7. **A book the catalog does not have** opens the new family with the [capture station](capture-station.md) already searching every source. The focus is in the station's ISBN, with its text selected, so that another reading replaces it instead of joining it. `↓` goes to the first draft that arrived and, with `↑`, walks the drafts of all sources in the order shown; `Enter` approves the draft under the focus. The focus never goes to a draft by itself: sources answer at different times, and an answer must not move the hand of who is choosing.
8. **By hand.** With no source configured, no draft found, or a source that does not answer, `Esc` closes the station and the form is filled by hand. The mode needs no source and no AI provider.
9. **Create** (`Ctrl+Enter`) goes through the same approval, the same matching and the same duplicate warning as without the mode ([capture station](capture-station.md), items 11 to 14; [creation](record-creation.md), items 29 to 34). The page then opens the new Instance's grid by itself, with the first row waiting. The same happens when the Instance goes to a Work the warning found.
10. **Read the barcodes** and `Ctrl+Enter`. After the save the focus goes back to the header's field, empty, and the strip says how many Items the book got. The grid stays in sight until the next reading.
11. A refused save keeps the focus on the refused cell, with its reason, and the book is not counted until it is saved. A barcode read twice in the pile is refused this way, whichever books it was read for.
12. **Leaving a book.** `Esc` closes the form or the grid, asking first when something typed would be lost, and the focus goes back to the header's field. `Ctrl+Enter` in a grid where nothing was read does the same.
13. A text that is no ISBN and no barcode in the catalog runs the text search, as always. The strip says that it was not recognized, and the text stays selected in the field, so the next reading replaces it.
14. The counts are of this tab, not of the library: a book is counted once, however many times its grid is saved, and a book with no new Item is not counted. What was done is in the History of each record, as with any other edit.

### Labels

15. Once the pile has a new Item, the strip offers **Print labels** and **Add to label batch** with every new Item saved in the pile, in the order they were saved, whichever book they belong to. They open the print form and the batch chooser of [labels](labels.md), items 56 and 61, which say what each label lacks, such as a call number. The strip says how many Items they take: at most the last 4,000, which is what one address holds, so a longer pile is printed in parts.
16. Opening them changes nothing in the pile: coming back to the catalog, the mode is on and the Items are still offered. Finishing the pile forgets them; what was added to a label batch stays there.

## 2. Origin in Koha

Koha has no such mode. Its label batches are filled Item by Item or by a list of barcodes, and its quick spine label (`labels/spinelabel-print.pl`) takes one barcode at a time. The nearest are `cataloguing/additem.pl` with "Add & duplicate", which stays in one record, and `cataloguing/addbooks.pl`, which searches the catalog and the reservoir and leaves each step to a click.

## 3. Parity

`livre` (interface). It adds no write of its own: every record and Item is saved by the commands of [creation](record-creation.md) and [items](items.md).

Tests: `e2e/pile-cataloging.mjs` (ten books with a simulated source, the keys counted with and without the mode, a source that does not answer, a repeated barcode, cataloging by hand) and `crates/elzevir-web/tests/staff_catalog.rs` (the button and the strip only for who catalogs).

## 4. Out of scope for this version

- Opening the print dialog by itself (`SpineLabelAutoPrint` of Koha's quick spine label) and a first location for new Items (`NewItemsDefaultLocation`): choices of the library, in a pull request of their own.
- Order lines and receiving with the book in hand: `W3-22`.
