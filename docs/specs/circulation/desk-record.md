# A minimal record at the desk

> Status: item `W3-18` of the [evolution roadmap](../../architecture/03-reconstruction-strategy.md#evolution-roadmap-v75-audit). Sections 1 to 4 are its first part (permission, command, page and list); section 5, the flow in the patron's record, is the second. Based on Koha 26.05.06.

A patron is at the desk with a book of the library that nobody has cataloged. The desk writes down the little it can read on the cover, sticks a label on the book, and lends it. The record stays out of the public search and waits for the cataloger.

## 1. The record

1. **What the desk types.** The title and the Item's barcode, both required; the author and the ISBN, when they are at hand; and the circulation policy, which decides for how long the book is lent. The branch is the session's active branch, and the page says which one it is.
2. **What is created**, in one command: a Work with the title and the author as its main contributor, its Instance with the title and the ISBN, and one Item with the barcode, the policy, the branch as home and holding branch, and today as its accession date. They are the same classes as any other record, with nothing special about them.
3. **Hidden from the public** from the first moment, by the record's own mark ("Hidden from the OPAC", [creating from the screen](../catalog/record-creation.md)). [What the public sees](../catalog/opac-visibility.md) already reads that mark in the OPAC, the API, the protocols and the covers. The staff finds the record at once, by title or by barcode.
4. **No default value applies.** The library's default values of a new record ([creating from the screen](../catalog/record-creation.md), items 37 to 46) start the cataloger's form, where a person reads them before saving. Nobody would read them here.

## 2. When the desk is stopped

5. **A field missing or badly written**: no title, no barcode, no policy, an ISBN whose check digit is wrong, a barcode longer than 64 characters or with a space in the middle, which no reader would type again ([codes](../catalog/barcode-scan.md), item 3). The page names each field, and keeps everything that was typed.
6. **The barcode is taken.** The page names the record that has it, with a link, and nothing is created. This is never confirmed: a barcode is one Item.
7. **What the desk may confirm.** Three findings stop the creation once, say what was found, and let the person go on with "Create anyway":
   - **the barcode written another way**: an Item whose barcode differs only in letter case, spaces, hyphens or zeros at the start. Usually the label is worn and the reader or the hand got it wrong, and the book is already in the collection;
   - **the ISBN of a stored record**: the title is cataloged and this may be one more copy of it, which a cataloger adds to its record;
   - **the book's ISBN as the barcode**: the code on the back cover is on every copy of the edition, and a second copy could not be told from the first. A library that really uses it as the label confirms.

   The button confirms the findings the page shows, and only them: a new one after a correction stops the creation again. `Enter` in a field never confirms, and the focus is in the field of the barcode, not on the button ([codes](../catalog/barcode-scan.md), items 13 and 14). All are read by the writer, in the transaction that creates the record, so two desks cannot pass each other.
8. **Sent twice.** The same form sent again finds the barcode on a record that was created at the desk with the same title and still waits for the cataloger. The answer is the first one's, "created", and nothing is written. A different title is item 6.
9. **No active branch.** An installation without branches, or a session whose account works at none, is told that the Item needs a branch and where branches are created.
10. **A branch outside the account's reach** is refused by the writer, as every command of a desk ([staff profiles](../operations/staff-profiles.md), item 42a).

## 3. Who may

11. **The permission** is `fast_cataloging`, "Create a minimal record at the desk" ([staff profiles](../operations/staff-profiles.md), item 43j). Whoever may catalog may do it too, as in Koha, whose pages ask for `fast_cataloging` or `edit_catalogue`.
12. The page is `/equipe/circulacao/registro-minimo`, in the Circulation hub, as Koha's "Fast cataloging" link is on its circulation page. It opens with `?codigo=` for a code that was read: a valid ISBN fills the ISBN field, and any other code the barcode.
13. **After creating**, the page says the title and the barcode, and is ready for the next book.

## 4. The cataloger's list

14. **The list.** `/equipe/acervo/registros-minimos` ("Minimal records to review", Catalog hub, cataloging permission) shows fifty to a page, the one that waits longest first: the title, which opens its record in the catalog, the barcode, the day, who created it, and what it misses of what the library expects ([quality rules](../catalog/quality-rules.md)). The Catalog hub has its count under "Pending" while there is one.
15. **How a record leaves:**
    - **by being shown to the public**: with "Reviewed: show in the OPAC" beside it, or in the record's form, by turning off "Hidden from the OPAC";
    - **by "Reviewed: keep hidden"**, for a record the library does not want in the OPAC;
    - **with the record**, when it goes to the bin. Restoring it does not bring it back to the list.

    It does not leave by itself when it stops missing what the library expects, as a title received does: it would stay hidden with nobody told. The list says what is missing, and a person decides.
16. Both reviews are lines of the record's History. Asking for a record that already left writes nothing and says so.
17. **A record created here is counted once.** If the same record is later received on an order, it keeps its place in this list and does not enter the other.

## 5. In the patron's record

18. **Where it is offered.** A code read in the barcode box of the patron's record that is neither a barcode of the collection nor a patron's card is refused as before, and under the refusal the page offers the minimal record: closed, under the line "The book is the library's and nobody has cataloged it?". Whoever may not create one reads there whom to ask. A refusal of any other kind offers nothing. Where the library looks for the text in the catalog ([desk search](desk-search.md)), what was found comes first and the minimal record after it: the book is usually one of those, and it may still be one that nobody cataloged.
19. **The next reading is not lost.** While the offer is closed the focus stays in the barcode box: usually the code was misread, and reading it again lends the book. The code goes into the form already, a valid ISBN in the ISBN field, words in the title and anything else in the barcode's (item 12). With the ISBN of the back cover the barcode is still to be read, from the label the desk sticks on the book.
20. **"Create and lend" is two commands**, one after the other: the record, at the branch of the desk, and then the loan, by the same path and with the same checks as a code read in the box. The on-site box, the box that marks the loan to renew itself ([automatic renewal](automatic-renewal.md), item 1), the list of codes and another date chosen for the loan ([checkout](checkout.md), item 33) stay as they were, and the loan follows them. The answer says until when the book is lent and that it has a minimal record now. The loan is one of the service in progress like any other, so it can be undone there ([checkout](checkout.md), items 38 to 45); the record stays.
21. **When the desk is stopped** (items 5 to 7), nothing is created or lent. The form comes back open, with everything typed, the reasons, and the focus in the field to correct; "Create anyway and lend" confirms the findings, as in item 7.
22. **When the loan is refused**, the record stays: the book is the library's whatever happens to this loan. The page gives the refusal with its reasons and what can still open it, as for any code, and says that the record was created. Confirming the loan does not create it again.
23. **Sent twice**, the form answers with the first record (item 8), and the loan with "already lent to this patron" ([codes](../catalog/barcode-scan.md), item 21).

The list of codes to lend at once and the header do not offer it: they answer about many readings, and the record is written one book at a time.

## 6. Source in Koha

- `Koha::BiblioFrameworks` with `is_fast_add` (framework `FA`): `cataloguing/addbiblio.pl` and `cataloguing/additem.pl` accept `fast_cataloging` in it, besides `edit_catalogue` and `edit_items`.
- `circ/circulation.pl` offers "Fast cataloging" when the barcode does not exist and the framework does, and `additem.pl` goes back to the patron with the new barcode (`circborrowernumber`).

## 7. Parity

`livre`: interface. The rules of the loan do not change. Intentional differences: Koha shows the record in its OPAC at once, unless the framework is set otherwise, and keeps no list of what was created this way; and it looks for a repeated ISBN or title, but not for a barcode written another way.

## 8. Out of scope

- Choosing the shelving place, the call number or the kind of material at the desk: the cataloger does it with the book back in hand.
- Reading the title from an outside catalog by the ISBN (copy cataloging has its own plan, ADR 0032).

Tests: `crates/elzevir-app/src/desk_record.rs` (what is typed and what is created), `crates/elzevir-store/tests/desk_records.rs` (every finding, the repeated form, the list and how a record leaves it), `crates/elzevir/tests/desk_record_page.rs` (the page, its permission, the public search and the list through the server), `crates/elzevir/tests/desk_record_loan.rs` (section 5), and `e2e/desk-record.mjs` (the focus, the reader's `Enter` and the keyboard).
