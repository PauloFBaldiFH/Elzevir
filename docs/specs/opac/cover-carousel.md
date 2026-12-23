# Cover carousel on the OPAC home

> Status: task 9.12, approved by Paulo on 2026-12-12 (decision card on the three choices; covers from every source at his request the same day). Task 9.12 of [doc 03](../../architecture/03-reconstruction-strategy.md) (Phase 9, moved from 9.1, part e, on 2026-12-06). Based on [covers](../catalog/covers.md) (task 9.2), [lists in the OPAC](lists.md) (task 9.8), [appearance](../interface/appearance.md) (task 9.1, part e) and the Showcase block of the [page builder](../interface/page-builder.md) (task 9.13, part g, which places this carousel in a page or a site area). Koha has no carousel: the copy's "Novidades" carousel is drawn by Koha Nexus, Paulo's own installer, through `OPACUserJS`. Its settings are a reference for behavior only, and no code is copied.

The OPAC home has shown a strip of the titles catalogued last since task 3.3: their titles, authors and call numbers, with no picture. A reader recognises a book by its cover first, and the home is where the library shows what is new. This task replaces that strip with a carousel of covers, which the library sets on the appearance page.

## 1. Behavior

### What the carousel shows (part a1)

1. **Which titles.** The carousel shows an Instance only when all three hold:
   - the OPAC shows it: it is not hidden from the OPAC, and every rule of OPAC visibility holds, as in search ([OPAC search and record](search-and-record.md)) and the repository scope (task 9.11);
   - it has a **cover from a source**, of either kind of [covers](../catalog/covers.md):
     - an image the server keeps (items 1 to 3 there), whether a librarian sent it, the Koha switch brought it, or Open Library or the Internet Archive gave it and the server kept it;
     - an outside address the reader's browser loads from Google Books or Amazon (items 25 to 27 there), while that source is among `[covers] sources`.
     The cover the server draws from the title alone (item 29 there) does not count, since it is not the book's cover;
   - it has a **usable copy**: at least one Item that is neither lost nor withdrawn. A copy on loan, on hold or in transit still counts, since the reader can place a hold.
2. **Sources.** The library picks one:
   - **New titles** (the default): the Instances catalogued or imported last, newest first, as the search sort "Newest" orders them (the order Paulo chose for the strip on 2026-12-06).
   - **A library list**: a library list that is published ([lists](lists.md), items 8 to 14), in its own order. When the list is unpublished or deleted, the source goes back to new titles and the appearance page says so.
3. **How many.** The library picks a count from 4 to 24, 12 by default. The carousel takes the first titles of the source that pass item 1, up to the count. A title appears once, even when it is in a list twice.
4. **Read through search.** The titles come through the search port, with the OPAC's visibility and two new index fields of each Instance: whether it has a cover from a source (a kept cover, or an outside address), and whether it has a usable copy. A change of an Item's status already reindexes its Instance (the triggers of the "available now" filter); adding, removing or bringing a cover, and the hourly run keeping or dropping an outside address, reindex it too, whichever command makes the change (triggers on `covers` and `cover_links` note the Instance as the availability triggers do), so both fields stay current. Turning Google or Amazon off in `[covers] sources` takes effect after a restart, as the rest of `elzevir.toml`: the reader then skips a title whose only cover comes from a source turned off. The carousel keeps its titles in memory until the next commit of the index, so a busy home does not search on each visit. What it keeps goes by the change a search already sees: a visit between a commit and the moment searches see it does not keep the earlier titles as the new ones.
5. **Too few titles.** With fewer than 4 titles that pass item 1, the home shows the strip of new titles of today, by text, in place of the carousel. A library that has no covers yet keeps the home it has.
6. **Which image.** Each cover is shown as everywhere else in the OPAC (covers.md, items 27 and 29): a kept cover comes first, as the server's thumbnail (`/capa/{id}/miniatura`) or image (`/capa/{id}`); otherwise the outside address, loaded by the reader's browser with `referrerpolicy="no-referrer"`, Google's `zoom=1` and Amazon's `LZZZZZZZ` size for the larger covers of Coverflow and Spotlight; the small picture stays when the larger one does not come. Under every picture lies its sketch, the simplified drawing of the real cover the server made when it kept the cover or the address, so the carousel shows at once, and still shows each book when Google or Amazon is slow or out of reach (a library's own network without internet). The page security rules already let in the hosts of the sources turned on, and no other.

   **One shape.** Every cover of a carousel has the same 2:3 shape, whatever the shape of its picture (Paulo, 2026-12-21). The picture fills the shape, cut evenly at the two sides or at the head and foot. A picture that would lose more than a fifth of itself, such as that of a square book, is shown whole instead, in the middle of the shape, over a blurred copy of itself that fills the rest; no picture is stretched. Without scripts every picture fills the shape. The Showcase block (page-builder.md, item 33) draws its covers the same way.

### Models (part a3)

7. **Three models.** The library picks how the carousel moves:
   - **Strip**: a row of covers of the same height that scrolls sideways with snapping, as the strip of today. Previous and next buttons move it by one screen.
   - **Coverflow** (the default, Paulo, 2026-12-21): one cover in the middle, larger, with the others tilted at its sides; previous and next bring the neighbour to the middle, and a click on a cover at the side brings it there before its link is followed. The covers loop, so the last titles wait at the left of the first. This is the 3D model of Koha Nexus.
   - **Spotlight**: one cover at a time, at the image size, with its title, author and date beside it and a row of small covers below to pick another.
8. **Each cover is a link** to its record page (`/record/{id}`), with the title as the image's text alternative, and the title and first author under or beside it as text. A cover image that fails to load leaves its sketch with the title on it, or, for a cover kept before sketches existed, the title in a box of the same size.
9. **Moving by itself.** "Turns by itself" is on by default (Paulo, 2026-12-21), and the library may turn it off. When on, the carousel moves to the next cover every 5 seconds, and:
   - a "Pause" button comes first in the carousel, and its choice is kept for the reader's visit;
   - it stops while the pointer is over it or the focus is inside it;
   - it never moves by itself when the reader's system asks for reduced motion.
   WCAG 2.2, item 2.2.2, asks for a way to pause anything that moves by itself for more than 5 seconds; the button gives it.
10. **Keyboard and screen readers.** The carousel is a region with a heading ("New on the shelves", or the list's name) and `aria-roledescription` "carousel". Tab reaches the previous and next buttons and each link in order; the left and right arrow keys move it when the focus is inside, and the focus follows the cover. In Coverflow and Spotlight, a cover reached by Tab comes to the middle. The cover in the middle (Coverflow, Spotlight) has `aria-current`, and a polite live region says "Title 3 of 12" when the reader moves it, never when it moves by itself.
11. **Without scripts.** Every model is drawn by the server as a list of links. Without scripts, Strip is a row that scrolls with snapping, and Coverflow and Spotlight are drawn as Strip. The buttons appear only with scripts, as today.
12. **Reduced motion.** With reduced motion, moves are instant: no slide, no tilt, no fade. Coverflow is drawn flat.
13. **Phones.** Below 40 rem wide, Coverflow shows the middle cover and half of each neighbour, and Spotlight puts the text under the cover. Swiping moves every model, as scrolling does.

### Settings (part a2)

14. **The appearance page.** `GET /equipe/admin/aparencia` gains a "Home carousel" group: the model (three choices with a small drawing each), the source (new titles, or a published library list chosen by name), the count (4 to 24) and "Turns by itself". The group shows how many titles the carousel shows now (those that pass item 1, up to the count), and says when they are fewer than 4 (item 5) or when the chosen list is no longer published (item 2). The source offers only published library lists.
15. **Permission and command.** Changing the carousel needs **administration**, as the rest of the appearance (appearance.md, item 5). `appearance.carousel` saves the four settings with the version it read; a stale version is refused and the form keeps what was chosen. The command goes to `audit_log` with the person who ran it.
16. **Storage.** Four columns of the `appearance` row (a new migration): `carousel_model` (`strip`, `coverflow`, `spotlight`), `carousel_list_id` (a library list, or empty for new titles), `carousel_count` (4 to 24) and `carousel_moves` (0 or 1), with `CHECK`s. Deleting the list empties `carousel_list_id` (a trigger on `record_lists`). The server reads them with the rest of the appearance (item 7 there). The default changed on 2026-12-21 from Strip, still, to Coverflow that turns by itself: a migration gives it to a library that never saved the carousel, which the audit log tells, and leaves a saved choice as it is, even when it is the old default.

### The Koha switch

17. **Nothing to bring.** Koha has no carousel. The copy's carousel lives in `OPACUserJS`, which the switch already reports as not carried over (appearance.md, item 9), and its nightly list in a file of Koha Nexus outside the database. After the switch the carousel shows new titles with the defaults of items 7 and 9, which a library changes on the appearance page.

## 2. Edge cases

1. An Instance gets its first cover: it may enter the carousel after the next commit of the index.
2. The last usable copy of a title is lost or withdrawn: it leaves the carousel after the next commit.
3. A title of the chosen list is hidden from the OPAC: the carousel skips it and takes the next one of the list.
4. The chosen list holds 30 titles and the count is 12: the first 12 that pass item 1, in the list's order.
5. Every title of the chosen list fails item 1: fewer than 4 titles, so the home shows the text strip (item 5), and the appearance page says the list gives no title.
6. A title with two Instances catalogued last, of the same Work: both may show, since each is a manifestation with its own cover.
7. The reader turns autoplay off with "Pause" and opens a record: back on the home, it stays paused for the visit.
8. A cover is removed while a reader has the home open: its link still works, and its image answers 404 and shows the title box (item 8).
9. A title's only cover is an Amazon address, and the reader has no internet: the carousel shows its sketch with the title (item 8), and the title stays in the carousel, since the server cannot know what the reader's browser reached.
10. A title has a kept cover and a Google address: the kept cover shows, and the browser asks Google nothing for it.
11. The library turns Google off in `[covers] sources` and restarts: titles whose only cover is a Google address leave the carousel, and item 5 may bring back the text strip.
12. A square picture (1:1) keeps its whole width, with its blurred copy above and below; one of 5:7 loses 7% of its width and has no blurred copy.
13. A library saved Strip, still, before the default changed: it keeps it.

## 3. Origin

- Koha 26.05.05 has no carousel. Its OPAC home (`opac-main.tt`) shows news and HTML customizations only.
- The copy's carousel (read on the oracle VM on 2026-12-06): Koha Nexus writes it into `OPACUserJS` with a nightly job that lists the newest titles by `biblio.datecreated` and `biblionumber`, with an ISBN or a local cover, a copy that is not lost or withdrawn, not suppressed, deduplicated by ISBN-10, 12 of them. The job was not installed on the oracle, so its carousel is empty there.
- Koha Nexus's own description: a flat strip that loops and a 3D coverflow, turning by itself every 3.5 seconds, each cover opening its record, covers from Amazon.

## 4. Parity

No Koha behavior to match, so no oracle proof. The proof is the "done when" of doc 03: a browser test for each model, by keyboard and with reduced motion; a test that a title without a cover from a source, hidden from the OPAC or with no usable copy never shows; that new titles follow creation order and a list its own order; and that no image of the home comes from a host other than the server and the cover sources turned on.

## 5. Choices

1. **Covers from every source** (Paulo, 2026-12-12): kept covers and the Google Books and Amazon addresses alike (item 1), since Open Library has few covers of Brazilian books, and Koha Nexus too uses Amazon covers. Google's terms forbid keeping its pictures and Amazon gives no license to keep them, so, as on the record page, the reader's browser loads them from the source, and the sketch the server keeps (covers.md, item 29) stands in while they load or when they never do. The first draft counted kept covers only, so that the home loaded nothing from another site; Paulo chose more titles over that.
2. **Coverflow that turns by itself, by default** (Paulo, 2026-12-21; the first version was a Strip that stayed still). It moves every 5 seconds, with a Pause button, and stops under the pointer, with the focus inside and with reduced motion (item 9), as WCAG 2.2.2 asks; Koha Nexus moves every 3.5 seconds, always. The Showcase block never moves by itself (page-builder.md, item 33).
3. **Text strip when there are too few covers** (item 5), in place of an empty or half-empty carousel.

## 6. Out of this version

- The carousel in a page or a site area: task 9.13, part g (Showcase).
- Sources from digital collections and saved searches: task 9.13, part g.
- More than one carousel on the home, or a carousel per branch.
- An "available now" filter (on the shelf): every usable copy counts (item 1).

## 7. Parts

- **a1** reading: the two index fields (cover from a source, usable copy), the app reader of both sources with the count, the cache until the next commit, and the fallback of item 5. Tests with a fictional catalog.
- **a2** settings: the migration, `appearance.carousel`, the "Home carousel" group on the appearance page with its count of titles.
- **a3** drawing: the three models in the OPAC home, the script (buttons, keys, swipe, Pause, live region), reduced motion and phones, and the browser tests of doc 03.
