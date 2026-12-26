# OPAC: search and record display (v0)

> Status: v0, task 1.9. Loans, transfers, and holds in availability came with task 3.8e. Based on [doc 03](../../architecture/03-reconstruction-strategy.md) §1.2 (item 4) and §2.3, [architecture vision](../../ARCHITECTURE_VISION.md) B.5, [interface](../../UI_BIBFRAME_INTERACTION_SPEC.md) §8, and [search](../catalog/search.md).

## 1. Behavior

### Home: `GET /`

Shows search in the header, noticeboard, the 12 newest Instances visible in OPAC, and the patron account area ([interface, §23](../../UI_BIBFRAME_INTERACTION_SPEC.md#23-opac-home-page)). Failure to read Instances leaves the box empty and does not take down the page.

### Search: `GET /search?q=&page=`

In the Catalog scope the search also reads the advanced search's rows, filters, year range and sort, and shows them as chips above the results ([advanced search](../catalog/advanced-search.md), items 35 to 37).


1. Trim text and truncate to **256 characters**. Ignore the rest. Empty text with nothing else asked displays the page without a list.
1a. **A number opens its record.** An ISBN or an ISSN typed alone, with or without hyphens and spaces and with its check digit right, opens the record (303) when one record of the catalog has it and the search finds nothing else. An ISBN finds the record under either of its forms, ten digits or thirteen. Several records, as the volumes of a set, show the list; so does a number that is of no record, a wrong check digit, a number that only a note has, and a search with a filter, an order or another page. A record hidden from the OPAC answers as one that does not exist. What is a number is decided by the function the staff search uses ([barcode scan](../catalog/barcode-scan.md), item 5a).
2. **20 results per page.** `page` ranges from 1 to **500**. Anything below 1 becomes 1, above 500 becomes 500, and nonnumeric becomes 1. The limit prevents a crafted URL from making the index skip millions of documents.
2a. Hidden Instances are left out of the results, the total and the facets as soon as the staff hide them, even before the index catches up: the database decides ([OPAC visibility](../catalog/opac-visibility.md), item 7).
3. Each result shows title, main author, date, content and carrier with icon, call number, and availability, laid out as in item 16. The first four are stored in the index and require no SQLite query ([search](../catalog/search.md), item 4).
4. **Availability for the whole page comes from a single SQLite query.** `CatalogReader::item_statuses` reads the status of all items of the page's Instances. An item is available if it is neither not for loan, damaged, lost, withdrawn, nor restricted, and is neither checked out, in transit, nor on the hold shelf (`ItemState::is_available`). The row says "N of M available," "No items available," or "No items." A record with online access (item 22) says "Available online" in place of "No items available" or "No items", and a link "Open online" takes the reader to its first electronic location; with copies available it keeps "N of M available" and adds the same link. The page's electronic locations come from a second single query (`CatalogReader::online_access`), so a page still costs two reads whatever its size.
5. "Previous" and "Next" links carry URL-encoded text. "Next" appears only if there are more results and the next page does not exceed 500.
6. **HTMX:** on the results page, the header form requests `/search` with `hx-get`. On other pages it submits normally. With the `HX-Request` header, the response is only the list (`<section id="results">`), which replaces the previous list. Without it, the response is the full page. The URL goes into history (`hx-push-url`), so back and reload work without JavaScript.

### Record: `GET /record/{id}`

7. Shows title, Work title (if different), other titles (variant, parallel, abbreviated), authors, category, publication (place, publisher and date), classification, subjects, identifiers, languages, summary, notes (contents separately, typed notes with general notes), and the copies: library, location, call number, and status, laid out as in items 17 to 19. Status is shown in order: lost; checked out, with the due date; in transit; set aside for a patron (waiting on the hold shelf); most severe of the other marked statuses (withdrawn, damaged, restricted, not for loan); otherwise "Available." It never says who has the item or who the hold is for. The "Save record" menu downloads the record in RIS, BibTeX, MODS, or Dublin Core ([citation and interchange](../catalog/citation-and-interchange.md), item 2).
8. A nonnumeric `id` or missing Instance returns **404** with the "Record not found" page. A record that was public and was deleted returns **410** with the "Record withdrawn from the catalog" page ([record bin](../catalog/record-bin.md), items 57 and 58). One merged into another returns **301** to the page of the one that stayed ([record merge](../catalog/record-merge.md), items 39 and 40).
9. **Fragment cached by version.** The record's fields (item 18), without the copies and the canvas, are rendered once per **record version** (`instances.row_version`) and language and kept in memory. Each request reads only the version (one primary-key query). If the cached version matches, return the cached body without reading the record. The version increases when the Instance changes and when an item is added (`AddItem`). Future commands that change the Work or items must increase it too. The **copies** are read and built for each request (one query for the Instance's items), because loans, transfers, and holds change without changing the record.
10. Read the version **before** the record. If the record changes between reads, the new body is stored under the old version and rendered again on the next request. An old body is never stored under a new version.
11. The cache holds up to **10,000 bodies** and starts empty again when full. A body is a few kB, so the cache is tens of MB. The language is part of the key, so a record read in two languages has two bodies ([language](language.md), item 7).

### Errors and limits

12. Index or catalog failure returns **503** with short text and no detail for the visitor.
13. OPAC reads only `SearchIndex`, `CatalogReader` and, for the canvas of item 21, `CatalogListing`. None has access to patrons. A loan supplies only the due date, and transfers and holds only that they exist (vision B.5, LGPD).
14. Reads run off the HTTP server threads (`spawn_blocking`), so SQLite and Tantivy do not block other requests.

### Server indexer

15. `elzevir serve` opens the index at `<data-dir>/index` and maintains an `elzevir-indexer` thread that calls `index_pending` **once a second**. A cataloged record appears in search within about one second. Failure is written to the terminal and retried next cycle. The cursor moves only on commit, so nothing is lost. `ELZEVIR_SERIAL=index` applies here as in [search](../catalog/search.md), item 10.

### Visual language

The OPAC uses the visual language of the staff compact card and canvas ([listing](../catalog/listing.md), item 27 and items 45a to 45l), so a reader and a cataloguer see a record the same way. It adds no read: everything below comes from the data of items 3, 7 and 9.

16. **Result card.** Each result is a card with the Work's blue outline: the placeholder cover on the left (the same four colours as the staff card, chosen by the Instance id), then the title as the link, the main author as a purple authority chip, and a line with the publication date and the content and carrier badges. On the right are the availability sentence of item 4 and the call number as a pill in the colour of the shelf signal: green when a copy is available, the "on loan" colour when every copy is out, and neutral when the record has no copies. Below 46rem the availability moves under the text.
17. **Record page is the canvas.** The record page is the staff family view, read only: the staff record toolbar (the title as `<h1>`, then "Save record" and "Place a hold"), then the family canvas of item 21. Only a published deposit adds a block: its "Digital files" (docs/specs/repository/deposit.md, stage 5, item 9) follow the canvas. There is no other card or list on the page.
18. **The record's own fields live in its blocks.** The visited Work's block shows, after its title, the authors and subjects as purple authority chips with the icon of their kind, classification, genre and form, audience, languages, summary and contents. The visited Instance's block shows, after its title and placeholder cover, other titles, publication written as "Place : Publisher, Date", type, series statement, identifiers and notes. These two blocks are the cached fields of item 9, rendered once per record version.
19. **Copies.** The visited Instance's Items are pills in the colours and icon of their shelf signal (listing.md, item 20): branch, shelf and call number separated by bars, with the status text of item 7 at the end, read for each request. An Item's public note (`952$z`) goes on a line of its own inside its pill, also read for each request; the staff note never shows ([item batches](../catalog/item-batches.md), item 19). The signal is the staff card's (`ItemView::signal`), except that a lost copy shows as lost even while on loan, as its status text does. With no Items, the pill says "This record has no copies."
20. **Covers.** A result card and a canvas Instance show the main cover where there is one ([covers](../catalog/covers.md), items 9 and 10), and otherwise the placeholder with the title.
21. **Family canvas.** The canvas draws the record's family as the staff canvas does ([listing](../catalog/listing.md), items 27 to 45l): Authorities, Hub, Work, Instance and Items columns joined by the same cords and labels, drawn by the module shared with the staff listing (`elzevir-cords.js`), and lit along a block's chain on hover. The family is the record's Hub when it has one, else its Work (`opac::family`, read through `CatalogListing`). Instances hidden from the OPAC are left out, and so is a Work left with none. A family of more than 12 public Works (`CANVAS_WORKS`) is drawn in part: the 12 Works around the record's own, in listing order, and below the Work column "N more works in this family", a search for the Hub's title, because a uniform title can gather hundreds of Works and a page of hundreds of blocks is slow to send and to read. The visited Instance is marked "You are here" (`aria-current`), the other Instances link to their own records, and each authority links to a search for its heading. Nothing in it edits, moves, exports or lends, and its Item pills carry no barcode and no inventory number. It is read for each request, like the copies, because other Instances and Items of the family change without this record's version. When the family is not found (a Work that moved into or out of a Hub since the fields were cached), the page draws only the visited Work and Instance blocks until the record is rendered again.

### Online access

21a. **Walking through the results.** A record opened from the results shows "Previous result", "Back to the results" and "Next result" (Koha: `OpacBrowseResults`, always on here). At the end of a page the walk goes on to the neighboring page of the same search. The browser's tab keeps the list, and the server is told nothing: what a visitor searched for is theirs. A record opened any other way, or without scripts, shows no such links. The walk is over the results as they were when the record was opened.
22. **Electronic locations on the record.** The visited Instance's block shows, after the notes, "Online access" with one link per electronic location of the Instance, in record order, and then "Related resources" with one link per related resource (`bf:supplementaryContent` with a `bf:electronicLocator`), each followed by its notes. Both come from the model ([complete BIBFRAME](../catalog/complete-bibframe.md), item 29, part 5e), never from the MARC record, and are part of the cached fields of item 9: a statement edit raises the record version. Every location shows: a record with several `856` fields shows several links (Koha's `GetMarcUrls` lists them all, too). An electronic location is the resource itself, so the link text is its address, as Koha's when `$y`, `$3` and `URLLinkText` are empty. A related resource is not the resource, so it never counts as online access; its notes (`$3`, `$z` and `$y` on import) follow its link as text.
23. **Only a safe web address becomes a link.** An address becomes a link only when it starts with `http://` or `https://` (any case), names a host, has at most 2,048 characters, and holds no space, control character or `"`, `<`, `>`, `\`, `` ` `` or `^`. Anything else (a `javascript:` or `file:` address typed in the staff form, a relative path, an address with a space) shows as plain text and does not count as online access (`elzevir_app::description::is_link_address`). The link opens in the same tab and carries `rel="noopener noreferrer"`, so the outside site neither controls the OPAC tab nor learns which record the reader came from.
24. **Online access is availability.** An Instance with at least one electronic location that passes item 23 is available online. Search indexes it under the same value as an Item on the shelf ([advanced search](../catalog/advanced-search.md), item 32), so the "Available now" filter finds a title that exists only online, and the copies area of the record page says "Available online" in place of "This record has no copies." when it has no Items. The index field that holds this value is named `available_now` since this rule, so an index built under the older rule has another schema and is dropped and filled again from the outbox the next time it is opened ([search](../catalog/search.md)): no step for the operator.
25. **Hidden records stay hidden.** A record hidden from the OPAC ([OPAC visibility](../catalog/opac-visibility.md)) shows neither its page nor its links, and is not found by the filter, exactly as before: online access adds nothing to what the public can reach.

### See references

Evolution roadmap item `W2-31`. A reader who types a form of a name or subject that the library did not adopt finds the titles, and is told under which heading they are.

26. **Every form finds the same titles.** A record is found by the variant forms of its agents and subjects as by their headings ([search](../catalog/search.md), item 2). The forms are those the authority list reads ([authorities](../catalog/authorities.md), item 35): the headings that merges removed and the forms of an imported authority record (its `4XX`). A search box word searches every word field, so a title that carries one of the forms in its own words is found by that form alone.
27. **"You searched for X; see Y".** Above the results of the first page, when the words typed are a variant form of an authority, one line names the heading, as a link to its titles (the Author facet for an agent, the Subject facet for a subject), and says which of the two it is and how many titles the public sees. The words match the form when they are the same words in any order, case, accents and punctuation ignored, with or without the years of a person's dates. Part of a form is not the form: "Lia" says nothing.
28. **When there is no line.** The heading itself has every word typed (the reader already used the adopted name, whatever the order); no title the public sees carries the heading (an authority without titles, or only with hidden records); a page after the first; the Repository scope; a search of more than one row, of a field other than all, Author or Subject, or in a mode other than all the words. Under the Author field only agents are named, and under the Subject field only subjects.
29. **Several headings.** One line for each heading that has the form, the most used first, up to five agents and five subjects. When the form is also the adopted heading of another authority, a line says so first, with its own link: the results hold the titles of both, and the reader chooses.
30. **The notice never costs the search.** It comes from the authorities' index, which holds names only, no patrons (item 13). If that index is absent or cannot be read, the results show without it. The search text is shown as typed and escaped.

## 2. Origin in Koha

`opac-search.pl` and `opac-detail.pl`. Koha calculates result availability item by item from the MARC stored in the index (`searchResults` in `C4::Search`) and does not cache the record page. Elzevir reads page statuses in one query and caches the record body by version. Availability rules follow Koha (`notforloan`, `damaged`, `itemlost`, `withdrawn`, `restricted`, checked out, in transit, and waiting for hold, as in `item-status.inc`). Koha displays several statuses at once. Elzevir shows one, in the order in item 7. `OPACShowCheckoutName` stays off, so the name of whoever has an item never appears.

Electronic locations (items 22 to 25): Koha's OPAC detail and result pages list each `856 $u` under "Online resources" (`C4::Biblio::GetMarcUrls` and `MARC21slim2OPACResults.xsl`), with `$y`, else `$3`, else the `URLLinkText` preference, else the address as the link text, and `$z` as a note. Koha's availability ignores them: a record with only an `856` says "No items available" and `limit=available` never finds it. Elzevir counts online access as availability, which is the improvement this item makes. What Elzevir does differently, and why:

- The link text of a plain electronic location is its address. The model keeps `$y` and `$z` only for a related resource, following the Library of Congress conversion ([complete BIBFRAME](../catalog/complete-bibframe.md), item 29, part 5e); keeping them for every location is a change of the MARC mapping, outside this item.
- Koha prefixes `http://` (or `ftp://`, or `$2`) to an address without a scheme. Elzevir keeps only web addresses in the model, so there is nothing to prefix.
- `OPACURLOpenInNewWindow` and `URLLinkText` are not institutional choices here yet: the link opens in the same tab, which the browser can always change, and the text is the address. `OPACTrackClicks` (counting clicks through a redirect) is not carried: it records what a reader opens, which the [LGPD rules](../circulation/lgpd.md) keep out of the catalog. `Show856uAsImage` is covered by the cover rules ([covers](../catalog/covers.md)).
- Koha's item-level `952$u` (`itemuri`) is not imported by the migration yet, so Item electronic locations do not show; the Instance's do. Access through a proxy for a special library is evolution wave 4 (`W4-11`).

See references (items 26 to 30): Koha finds a bibliographic record by the see-from forms of its authorities only with `IncludeSeeFromInSearches`, off by default, which copies the `4XX` into the index (`Koha::Filter::MARC::EmbedSeeFromHeadings`), and says nothing on the results page. The reader learns the adopted form only in the authority search (`opac-authorities-home.pl`), a separate page that lists "see" and "see also". Elzevir always indexes the forms and says the heading where the reader searched. "See also" (the `5XX`) and the OPAC's authority pages are not part of this item.

## 3. Parity

`livre` (OPAC and search allow discretion). Evidence:

- `crates/elzevir-web/tests/opac.rs` (fake catalog and index): availability and escaped title in listing; HTMX receives only the list; pages with encoded text and invalid `page`; empty text; record with items and statuses, rendered once per version and rerendered on version change; loan, transit, and hold appear without a new version and remove the item from available count; 404 for missing, nonnumeric, or negative ID.
- `crates/elzevir/tests/opac_online_access.rs` on the 200 test database records (the Pass 2 probe `p2_opac_electronic_locator`, inverted): the record page links each electronic location, the results say "Available online" with the link, and the "Available now" filter finds a title with no copies; a hidden record shows neither.
- `crates/elzevir/tests/see_references.rs` on a fictional authority with two variant forms: the three forms bring the same titles; both variant forms show the heading and its link; no line for the heading, for part of a form, for an authority without titles or only with hidden records; two lines for a form that is also another heading. `e2e/see-references.mjs` proves the same in a browser.
- `crates/elzevir/tests/opac.rs` on the 200 test database records with real SQLite and Tantivy: search, open the record, add a lost item, and see the record page change.
- `crates/elzevir-store/tests/catalog.rs`: `AddItem` increases version. `item_statuses` returns statuses for multiple Instances in one call.
- `crates/elzevir-store/tests/checkout.rs`: a waiting hold, transit, and loan reach `item_statuses` and `items`.
- `crates/elzevir-web/src/opac.rs`: every status has Fluent text (content and carrier badges in `icons.rs`).

## 4. Performance

Criterion in doc 03: p95 under **50 ms for search** and **30 ms for a record**, over **1 million records**.

Measured with `cargo bench -p elzevir --bench opac` (`ELZEVIR_BENCH_RECORDS` changes the size): repeat the 200-record file up to 1 million, omitting barcodes to avoid collisions between copies. Each word query finds thousands of records, the difficult case for sorting and counting. Requests go through the entire router, including rendering: 2,000 searches (the 50 reference queries on pages 1 to 3) and 2,000 records spread across the catalog, first uncached, then cached.

Measurement on 2026-11-13 in the development container (4 cores, 15 GB, `release` build, database and index on disk):

| Request | p50 | p95 | p99 | Maximum | Criterion |
|---|---|---|---|---|---|
| Search | 0.90 ms | **4.56 ms** | 5.98 ms | 11.39 ms | p95 < 50 ms |
| Record, first request | 0.17 ms | **0.31 ms** | 0.41 ms | 1.29 ms | p95 < 30 ms |
| Record, cached | 0.04 ms | **0.06 ms** | 0.08 ms | 0.14 ms | p95 < 30 ms |

Building the catalog took 399 s of import (about 2,500 records/s with the database already large) and 40 s of indexing. With 20 thousand records, search p95 is 0.61 ms. Cost grows with the number of matching results rather than catalog size itself. The criterion is met with a factor of 10 to spare. There was no optimization beyond the design (list read from index, availability in one query, cached record body).

## 5. Outside this version

- Availability with loans and holds (Phase 3).
- Library and location names: the table shows codes until the registry with descriptions exists in the interface.
- Notes (500, 505, 590) on the record page, which depend on model notes ([search](../catalog/search.md), §4).

Two lines once listed here exist and left this list. Facets, filters, and sorting other than by relevance: `crates/elzevir-web/src/facets.rs` and the `sort` parameter read in `crates/elzevir-web/src/opac.rs` ([advanced search](../catalog/advanced-search.md), items 35 to 37). The Portuguese interface: the pt-BR Fluent pack in `crates/elzevir-web-templates/locales/pt-BR/main.ftl`.
