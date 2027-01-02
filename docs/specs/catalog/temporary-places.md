# The temporary place of an Item

> Status: v0, cataloging study, finding EXEM-2 (Paulo, approved 2027-01-02). Base: [course reserves](../circulation/course-reserves.md), section 1, and [ADR 0039](../../adr/0039-course-rules-as-an-overlay.md), whose idea this uses for any reason; [item batches](item-batches.md), from where a list of Items is taken.

Thirty books go to the October exhibition. The library changes the location of each one, and in November somebody has to remember which shelf each came from. Here the Item keeps its own place, and the other one holds between two days.

## 1. Behavior

1. **A temporary place is a row of its own**, never a change to the Item: the Item, the location, the reason in words (1 to 200 characters, "October exhibition"), the first day, and the last day or none. None means "until somebody ends it".
2. **The date decides.** The place holds from the first day to the last, both included, in the library's time zone. On the day after, the Item's own location answers. No task has to run for that, as with a course.
3. **Which place is the one of today**, in this order: the cart or the processing room that a rule of check-in or checkout sent the Item to ([lost items](../circulation/lost-items.md), item 2b), the one given by hand, the one of a course, and the Item's own. The collection, the circulation policy and the branches are not changed.
4. **One function answers** (`elzevir_domain::temporary_place::place_on`), as for courses. An edit to the Item changes its own location, at any time, and shows when the temporary one ends.
5. **One at a time.** An Item has one temporary place on each day. Another that meets its days is refused, with the place and the days of the one it has; the person ends that one first. One that begins later is accepted.
6. **The location** is one of the Item's home branch, as its own. While the Item has a temporary place, and until somebody says it is back (item 11), its home branch does not change, for the reason of course reserves, item 24.
7. **Who may.** Whoever may change the location of Items in a batch: cataloging, or the permission to change some fields of Items when the library put the location among them ([item batches](item-batches.md), items 40 and 41). A branch outside the account's reach refuses its Items.

### Taking and ending

8. **"Take to…"** is at `/equipe/acervo/exemplares/levar`, from Item batches, with its list, and from the grid of a record, with the barcodes of its Items. It takes barcodes, pasted or read one after the other; the location; the reason; the first day, today at first; and the last day, which may be left empty. At most 1,000 Items at once. Each Item answers for itself, as in a batch: taken, not found, of another branch, withdrawn or lost, or with a place on those days already. What was typed stays after a refusal of the form.
9. **The list** of the same page has the Items that are away or will be, the first to return first, 50 to a page, by branch: the title, the barcode, where it is, where its own place is, the reason and the last day.
10. **End** gives the Item back to its own place from today on, one Item or every Item of one reason and place at once (the list is narrowed to a reason and a place, and "all of this list" takes the other pages too), after a confirmation with the count. One that began today or did not begin is deleted, and only its History stays. **Change the last day** is done the same way.
11. **To put back.** An Item whose temporary place ended goes to a list of its own until somebody says it is back on its shelf, by reading its barcode or by its button. A check-in at a desk of the staff says where it goes and counts as put back; one at a self-service terminal does not (course reserves, item 26d). An Item whose own place is the same, lost or withdrawn is not in it.

### Where it shows

12. **The staff's screens** that say where to find an Item say the place of today: the grid, the list of Items, the list of holds to pull, the next shelf, the check-in, and the record in the OPAC. Under the grid a line says the place, the reason, until when, and where it goes back to. The field of the location keeps the Item's own.
13. **The inventories**, by list and shelf by shelf, count the Item in the place of today: one at the exhibition is not missing from its shelf, and is expected at the exhibition. This holds for the place of a course too, which the inventory did not look at.
14. **The search by location** follows the place of today. The index is written when the catalog changes, so an hourly task sends to it the records with an Item whose place began or ended. Until it runs the search may show yesterday's answer; the pages of the Items never do.
15. **The OPAC** says the location, as of any Item, and never the reason.
16. **What keeps the own place:** exports (MARC, RDF, spreadsheets of the catalog), labels, the counts of the collection, and what the self-service protocol calls the permanent location.

### What happens to it

17. A location that a temporary place names is in use and is not deleted.
18. An Item moved to another record or merged keeps it. One deleted takes it to the bin, and brings it back when it is restored, if the location is still there.
19. **History.** Taking, ending and changing the days show in the History of the Item, with the reason and the days.

## 2. Edge cases

1. The first and the last day are the same: one day. A last day before the first, or before today, is refused.
2. A first day in the past is refused: nothing says now where the book was then.
3. The own location is the same as the temporary one: refused, since nothing would change.
4. An Item without a location of its own: the temporary one holds, and afterwards it has none again.
5. An Item on loan may be taken: the check-in says where it goes.
6. An Item in the cart, when the cart's rule sends it back to its "own" place, goes to the temporary one while it holds.

## 3. Origin in Koha

Koha has two columns, `items.location` and `items.permanent_location`. Nothing says until when, nor why. `Koha::Item::store` copies each new location to the permanent one, except `CART` and `PROC`.

`tools/koha-parity/temporary_place.pl` recorded 10 steps on the oracle (scenario O13 of the study), in `crates/elzevir-store/tests/data/koha-temporary-place-oracle.tsv`:

- changing the location changes the permanent one too, so the old place is lost;
- saying both in one edit, with the permanent one as it was, loses it as well; it takes a second edit to have the two apart;
- with the two apart, a check-in leaves the Item where it is, unless a rule of check-in sends it to the permanent place;
- the cart keeps the permanent place, and a rule of check-in brings the Item back to it;
- the inventory looks for the Item in the place of today (`location`).

## 4. Parity

`livre`, with the recorded facts kept: the place of today is the one the inventory looks at, and the cart comes before any other. The end by date and the reason have no counterpart.

**From Koha.** An Item whose two locations differ, outside `CART` and `PROC` and outside a course that is on, comes with the permanent one as its own and the other as a temporary place without a last day, with the reason "Koha", from the day of the cutover. The switch counts them, and they are in the list of item 9 to be ended. An Item without a permanent location comes with the location it has.

## 5. Tests

Domain: the order of the places and the days (`temporary_place.rs`, with a property test: on the day after the last one, the place is that of an Item without it). Store: `crates/elzevir-store/tests/temporary_places.rs`, with the recorded steps. Web and server: `crates/elzevir/tests/temporary_places_page/`. Browser: `e2e/temporary-places.mjs`.
