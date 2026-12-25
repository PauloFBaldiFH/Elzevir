# The next shelf (v0)

> Status: v0, item `W4-11` (PR 5) of the [evolution roadmap](../../architecture/03-reconstruction-strategy.md#evolution-roadmap-v75-audit). Based on: [shelf order](../catalog/shelf-order.md), [search and record](search-and-record.md), [OPAC visibility](../catalog/opac-visibility.md) and [policy choices](../operations/policy-choices.md). Based on Koha 26.05.06.

Who goes to the shelf for one book looks at the ones beside it. The OPAC gives the same walk to who is at home.

## 1. Behavior

1. **The choice** `catalog.portal.next_shelf`, under Administration > What the public does not see: whether the OPAC offers it, and whether a shelf stays within the item's home library, its shelving location and its collection, each on its own. All four are on in a new library, as in a new Koha.
2. **The way in.** On a record of the OPAC, the call number of each item leads to its shelf: `GET /record/{id}/shelf?item={n}`. An item that is lost or withdrawn, or has no call number, stands on no shelf and has no link.
3. **The order** is the one of [shelf order](../catalog/shelf-order.md), the same the inventory and the call number preview use. The rule is the one the library's call number layout names; when that one does not read the item's number, the first of Dewey, UDC and Library of Congress that does; otherwise the order of the text. Numbers the rule does not read come after the others, as on that page.
4. **What it shows**: up to six titles before and six after, in the order of the shelf, each with cover, title, author and call number, and the title the visitor came from marked in the middle, in words and with `aria-current`. Several copies of a title are one place, the nearest.
5. **What it leaves out**: records and items hidden from the public, whoever asks, and items lost or withdrawn. One on loan stays: it comes back to that place.
6. **Walking on.** "Earlier on the shelf" and "Later on the shelf" show the shelf around the first and the last title, so a step always keeps something of the last one in sight. They are plain links.
7. **Which shelf** is written above: the library, the shelving location and the collection it stays within. An item without a location, or without a collection, stands with the others that have none.
8. **Switching from Koha.** `OPACShelfBrowser`, `ShelfBrowserUsesHomeBranch`, `ShelfBrowserUsesLocation` and `ShelfBrowserUsesCcode` become the four parts of the choice.

## 2. Edge cases

1. The address of an item of another record, of a hidden item, or of one that was deleted answers 404; so does every shelf while the choice is off.
2. No other title on the shelf: the page says so.
3. Search engines are asked to leave the page out, and its links are not to be followed: a shelf has as many pages as items.

## 3. Origin in Koha

- `C4::ShelfBrowser::GetNearbyItems`, `opac-shelfbrowser.inc`; the four preferences above.

## 4. Deviations and choices

- **By `cn_sort` there, by the domain's order here.** Koha sorts by the normalized text of the number. The order of the shelf is Elzevir's own, one for the staff and the public.
- **A page, not a panel in the record.** It works without scripts, has an address to share, and the record does not wait for it.
- **Nothing is stored.** The shelf is read and put in order when asked for ([call number](../catalog/call-number.md), section 22, has the cost: about 0.1 s for a shelf of 100,000 items; a shelf within a library, a location and a collection is a small part of that).

## 5. Parity

`livre`. The behavior was read in Koha's source; there is no recorded scenario. Exit class N2, awaiting N4 for the interface.
