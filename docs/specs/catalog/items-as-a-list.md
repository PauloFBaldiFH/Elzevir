# Items as a list (v0)

> Status: v0, item `W3-17` of [doc 03](../../architecture/03-reconstruction-strategy.md) (evolution wave 3), third pull request. Base: [advanced search](advanced-search.md) and [facets](facets.md) (words and filters), [listing](listing.md), [item batches](item-batches.md), [shelf order](shelf-order.md). The batch actions and the file of this list come with the fourth pull request.

The catalog search answers with titles. Some work is about the copies: the list of what was bought in a year with its prices, the damaged books of a branch, the accession numbers in order. This list answers the same search with one line for each Item.

## 1. Behavior

### The page

1. **Where.** `GET /equipe/acervo/exemplares`, "Items as a list" in the catalog hub. The strip of the [listing](listing.md) has the link "See as items" beside the count of titles, and this page has "See as titles". Both carry the whole search: words, advanced rows, filters, years, acquisition days and order of titles.
2. **Who.** It needs the cataloguing permission, as the item grid and the item batches do, because it shows prices. Without it, the refusal page explains (403), and the listing has no link.
3. **What it finds.** With words, rows or any filter, the search index names every Instance the catalog search finds, for the staff, and the list has the Items of those Instances. With nothing asked, it has every Item.
4. **Filters of the Item.** Branch, shelving location, collection, availability, item status and acquisition days also choose among the Items: "Damaged" lists the damaged copy, and not the good copy of the same title. Values of one filter are alternatives, and every filter in force must hold, as in the search. The meanings are those of [advanced search](advanced-search.md), items 32, 45 and 47: a damaged Item on loan is both damaged and on loan, and a date that is not a calendar date takes part in no range. A title that is available only online has no Item to list. The words and the other filters are about the title: a barcode typed as words lists every Item of its title.
5. **Menus.** The filters are the menus and chips of the listing, always in view, with the ones of the Item first. Their numbers count titles, as everywhere in the catalog, and the page says so. "To fill in" ([quality rules](quality-rules.md), item 19) comes along too: it keeps the Items of the records that miss what the library expects.
6. **Columns.** Barcode, accession number, title, call number, branch with shelving location and collection, status, acquisition date and price. The status has every status the Item has now; an Item without any is "Available now". **It never says who has the Item.** The title opens the catalog at the Item, by its barcode, or at its family when it has none.

### Order and pages

7. **Order.** The headings order the list, and the one in force turns it around: barcode (the usual one), accession number, title, call number, acquisition date and price. Items without the value come last both ways, and ties keep the number of the Item. Accession numbers that are whole numbers go by their value (2, 9, 10), before the ones with letters. Titles go by their sort key, without the initial article. The filters, the words and the pages keep the order.
8. **Shelf order.** The call number orders as the shelf does, by the one function of [shelf order](shelf-order.md), in Dewey: what Dewey places, then what it does not, then what has no call number, as in the [inventory](inventory.md). The place is worked out from each call number, so this order is for lists of up to 20,000 Items. A longer one comes by barcode and says so, with what to do.
9. **Pages.** 50 Items a page, with the total and the page in words. The address (`ordem`, `sentido`, `pagina`) gives the same page again.

## 2. Koha

`catalogue/itemsearch.pl` is a page of its own, with a form of its own: branch, location, item type, collection, the statuses, ranges of call number, accession date and checkouts, and free fields. Here the list is another view of the one catalog search, so a search is typed once.

- `AlwaysShowHoldingsTableFilters` turns on the filters of a title's table of holdings. Here the filters are always in view (item 5).
- The item type is not a filter, because Elzevir has none (Paulo, 2026-11-15); content and carrier are.
- A range of call numbers is the area of the [inventory](inventory.md), item 2, and the call number field of the advanced search.
- The number of checkouts of an Item belongs to the reports.

## 3. Verification

- `crates/elzevir-app/src/items_found.rs`: which filters are of the Item (item 4) and the names of the orders.
- `crates/elzevir-search/src/among.rs`: the index names every Instance of a search, for each scope (item 3).
- `crates/elzevir-store/tests/items_found.rs`: each order both ways, with empty values, free text and a day that does not exist; each filter of the Item; the page and the total; the limit of the shelf order.
- `crates/elzevir/tests/items_found_page.rs`: the page through the running server, with its index and its database: the link both ways, a filter that leaves out the good copy of the same title, the second page, the filter "To fill in", and the refusal without the permission.
