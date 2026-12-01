# One field for everything: barcode and ISBN scans (v0)

> Status: v0, task 2.8. Basis: [interaction spec](../../UI_BIBFRAME_INTERACTION_SPEC.md) §6.3 and §20 item 1, [listing](listing.md), [matching](record-matching.md) (ISBN key), [items](items.md), and [creation](record-creation.md). Task criterion: **scanning the ISBN of an existing book opens its grid**.

The most frequent desk task is adding an item to a book the library already has. With the book in hand, the operator scans the back-cover ISBN or an item's barcode in the search field and goes to the correct item grid.

## 1. Behavior

### The rule in one function

1. Listing search (`GET /equipe/acervo?q=`) first goes through the pure app-layer function `listing::scan`, which classifies the text. This function owns the rule and the screen follows it.
2. Only the first page of a search goes through the rule. A request with `from` continues a text search.
3. Treat text as **a code** when it has 1 to 64 characters after trimming and no spaces in the middle. Otherwise, use text search.
4. Decision order for a code:
   1. **An item barcode** (identical character for character): open that item's family and its Instance grid, with the cursor on the item's row.
   2. **Valid ISBN already registered**: open the Instance family and grid. An ISBN is valid when it contains only digits, hyphens, and `X` and the check digit matches (ISBN-10 or ISBN-13 with prefix 978 or 979). The comparison uses the matching key ([matching](record-matching.md)). ISBN-10 and ISBN-13 for the same book match with or without hyphens. If several Instances share an ISBN, use the oldest, as in matching.
   3. **Valid ISBN absent from the database**: run text search normally. For catalogers, open "+ New family" with the ISBN normalized to 13 digits in the identifiers field.
   4. Any other code: use text search as before (accession number, call number, ISBN with an incorrect check digit).
5. Barcode takes precedence because an item barcode can also be a valid ISBN. The item is the more specific result.

### Screen

6. A match returns the listing itself with a single family already open and the Instance marked as found. The count says "1 record."
7. Catalogers get the item grid open ([items](items.md), item 17). For a barcode, move the cursor to that item's row. Other users see the expanded family without a grid.
8. The server reports the result in `#families` attributes (`data-scan`, `data-scan-instance`, `data-scan-item`, `data-scan-isbn`). The page script opens the grid or form. JavaScript only acts on the server's decision.
9. If another grid or form has unsaved changes, ask the usual question before switching ([editing](editing.md), item 32).
10. `GET /equipe/acervo/nova?isbn=` returns a new-family form with the ISBN filled in. Apply the same validation and ignore an invalid ISBN. Inheritance from the previous record still applies ([creation](record-creation.md), item 17).

### Read

11. The app layer asks the listing port (`CatalogListing::scanned`) for the code's owner: family head (Hub or Work), Instance, and, for a barcode, item. Read directly from the database using the unique `items.barcode` index and the `match_keys` key. This bypasses the search index, so an item saved a second ago is already findable.

## 2. Origin in Koha

- Catalog search by barcode and ISBN: `catalogue/search.pl` (`bc` and `nb` indexes), which shows results. A single result opens the detail (`catalogue/detail.pl`).
- ISBN normalization: `C4::Koha::NormalizeISBN` and `GetVariationsOfISBN`.
- "Add item": `cataloguing/additem.pl?biblionumber=`.

## 3. Parity

`livre` (interface and search). Intentional difference: Koha opens the record detail. Elzevir opens the item grid directly, where the work happens.

Tests: `crates/elzevir-app/src/listing.rs` (decision rule, case by case), `crates/elzevir-store/tests/listing.rs` (barcode and ISBN-10/13 lookup on oracle records), and `crates/elzevir-web/tests/staff_catalog.rs` (page attributes and form with ISBN).

## 4. Out of scope for this version

- External drafts (Z39.50, SRU, AI) for an ISBN absent from the local database: Phase 4, behind `DraftSource` (interaction spec §17).
- Duplicate warning when entering an existing ISBN inside the new-family form (§6.3 item 5). Today a scan in search resolves it before the form opens.
- Scanned ISSN (serials).
