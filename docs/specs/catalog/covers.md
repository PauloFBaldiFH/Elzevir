# Covers

> Status: v0, task 9.2 of [doc 03](../../architecture/03-reconstruction-strategy.md) (Phase 9, gap G7, inventory item A17). Part a1: local covers, uploaded in the staff record, kept by the server and shown in the OPAC and the staff catalog. Part a2: covers in the RDF export, and the Koha switch of `cover_images`. Part b: covers found by ISBN in three outside sources, as Koha's copy shows them: Open Library, kept by the server like a local cover (b1), and Google Books and Amazon, whose address the server keeps and whose image the reader's browser loads from them (b2). Part c: a cover drawn at once while a picture loads (c1), and covers for records without an ISBN, searched by title, author, publisher and year at Open Library and the Internet Archive, or chosen by the staff (c2). Criterion: **the 2 local covers arrive with the switch; records of the copy with an ISBN that an outside source knows show the same cover as Koha; an oversized or invalid image is refused with its reason**.

A cover is the first thing a reader recognises in a list of results, and many small libraries have no time to photograph their books. So Elzevir takes covers from a picture the library sends and, by ISBN, from three outside sources. Open Library is a free and open catalogue whose covers the server keeps, so showing them tells nobody else what a reader looks at. Open Library has few covers of Brazilian books, so Google Books and Amazon follow it (Paulo, 2026-12-06). Their terms do not let the server keep their images, so, as in Koha, the server keeps only the address and the reader's browser loads the picture from them.

**What the oracle copy has** (counted on 2026-12-06, counts only): 2 rows in `cover_images`, both on the same record, with no Item: a PNG and a JPEG, each kept at 366 × 534 pixels with a 140 × 204 thumbnail. That record has no ISBN. `LocalCoverImages` and `OPACLocalCoverImages` are off, so Koha shows neither image today; `AllowMultipleCovers` is on. `OpenLibraryCovers` is on, and 9,025 of the copy's 19,079 records have an ISBN. `AmazonCoverImages`, `OPACAmazonCoverImages` and `GoogleJackets` are also on. Open Library has few covers of Brazilian books, so Google Books and Amazon join part b (Paulo, 2026-12-06): Open Library's covers are kept by the server, while for Google and Amazon the server keeps only the address and the reader's browser loads the image from them, as in Koha, since Google's terms forbid keeping copies and Amazon grants no licence for it.

## 1. Behavior

### The model (part a1)

1. **What a cover is.** A cover is the Instance's `bf:coverArt`, a `bf:CoverArt` resource that the server keeps as an image. An Instance has 0 to 10 covers in an order; the first is its **main cover**, the one that lists show. Each cover has its source: **local** (sent by the library, or brought by the switch) or **Open Library** (with the Open Library cover number). The Work, the Hub and the Item have no covers in this version (section 6).
2. **Two sizes.** The server keeps each cover twice: the **image**, at most 600 × 800 pixels, and the **thumbnail**, at most 140 × 200 pixels, each scaled down to fit inside both limits with its proportions kept, and never scaled up. Koha uses the same limits. A JPEG stays a JPEG; any other image is kept as a PNG, so a transparent background survives. An animated GIF keeps its first frame. The picture is decoded and written again, so it carries no metadata (such as the place where a phone took the photo), and a photo turned by its camera's orientation tag is kept upright.
3. **Where it is kept.** Covers are kept in the database, so the backup carries them. Removing an Instance removes its covers.

### Sending a cover (part a1)

4. **The staff page.** The record's menu in the staff catalog has "Covers", which opens `/equipe/acervo/instancia/{id}/capas`. It shows the covers in their order, each with its source, its size in pixels, and the buttons "Make main" (not on the first) and "Remove", and a form to send a new cover with "Add as the main cover" checked. It needs the cataloguing permission, as editing the record does. It works without JavaScript.
5. **What is accepted.** A PNG, JPEG, GIF or WebP file of up to 5 MiB, recognised by its first bytes, never by its name or the type the browser declares, as for the images of news and pages. It is refused, with the reason on the page and nothing kept, when:
   - it is larger than 5 MiB ("larger than 5 MB");
   - it is another kind of file, including SVG, which can carry a script ("not a PNG, JPEG, GIF or WebP image");
   - it cannot be read as an image, such as a truncated file ("the image is damaged");
   - it is wider or taller than 10,000 pixels, or has more than 40 million pixels, which is checked before the picture is decoded, so a small file that would unpack into gigabytes is refused at once ("too many pixels: at most 10,000 on a side");
   - the Instance already has 10 covers ("at most 10 covers").
6. **Order.** A new cover becomes the main cover when "Add as the main cover" is checked, and the last otherwise. "Make main" moves a cover to the front and keeps the others in their order. "Remove" removes one cover.
7. **Changes are recorded.** Adding, removing and reordering write the audit log with the Instance and the cover, and raise the Instance's `row_version`, so the OPAC's cache shows the change at once.

### Showing a cover (part a1)

8. **Addresses.** `GET /capa/{id}` answers a cover's image and `GET /capa/{id}/miniatura` its thumbnail, with its media type, `X-Content-Type-Options: nosniff` and a cache of one year, since a cover never changes (a new picture is a new cover). An unknown cover gives 404. The cover of an Instance hidden from the OPAC gives 404 unless a staff session asks for it, as the record does.
9. **OPAC results.** Each result shows its main cover's thumbnail on its left. A record without a cover shows the placeholder: a box of the same size with the title, as the staff catalog already draws one. The cover is decorative in the list, since the title beside it is the link, so it has an empty description.
10. **OPAC record.** The record page is the family canvas ([OPAC search and record](../opac/search-and-record.md), item 21). The record's own Instance block shows the main cover's image beside its fields, with the description "Cover of {title}". The other covers follow as thumbnails, each a link to its image. The family's other Instances show their main cover's thumbnail, and an Instance without a cover, the record's own included, shows the placeholder, as on the staff card (item 11).
11. **Staff catalog.** The record card and the compact list show the main cover's thumbnail where they draw the placeholder now, and the placeholder when there is none.
12. **Outside addresses.** A page points the browser at another site only for a cover of Google Books or Amazon (items 25 to 27), and the page security policy allows images only from the server itself and from the hosts of the sources that are on.

### RDF (part a2)

13. **Export.** Each cover is written in the Instance's RDF as `bf:coverArt` pointing at a `bf:CoverArt` named `{base}/covers/{id}`, under the same base as the catalogue's other resources, main cover first. When the export knows the server's address (the staff export, which takes the requested host), the `bf:CoverArt` also has `bf:electronicLocator` with the image's address, `{server}/capa/{id}`; the command-line export has no server address and writes the name only. A `bf:coverArt` read from RDF on import is not fetched, and is left out.

### The Koha switch (part a2)

14. **What comes.** `migrate-koha` and `switch-from-koha` read `cover_images` after the catalog. Each row with a record (`biblionumber`) becomes a local cover of the Instance that record became, prepared as in item 2 from the row's `imagefile`, in the order of `imagenumber`. That is the order Koha shows them in: `$biblio->cover_images` lists a record's covers by `imagenumber`, the OPAC record shows them all, and the results show the first. A cover of one of the record's Items (Koha's upload tool fills both `biblionumber` and `itemnumber`) is among them, so it comes as a cover of the Instance too, and the report counts how many did.
15. **What does not come.** A row is counted in the report with its reason, and without its content, when it has only an Item (`itemnumber` without `biblionumber`: Elzevir has no Item covers), when its record did not become an Instance, when the Instance would pass 10 covers (the first 10 in Koha's order come), and when its image is refused by item 5. The dump's images may total 512 MiB at most; a larger dump is refused before anything is written.
16. **Again.** Running the switch again removes the covers an earlier run brought (Koha's `imagenumber` is kept at the edge, in `koha_keys`, kind 8) and leaves the ones the library sent in Elzevir, which then come first; Koha's covers follow in their order. All the covers are written in one command, under the cataloguing permission, and the audit log records how many, never an image.
17. **Koha's settings.** Covers come whatever `LocalCoverImages` and `OPACLocalCoverImages` say (Koha's default for both is off), and Elzevir shows a stored cover always (section 5). The report says when Koha had them off, so the library knows the covers will start to show.

### Outside sources (part b)

18. **Which sources.** `[covers] sources` in `elzevir.toml` lists the outside sources in the order they are tried, from `"open_library"`, `"google"` and `"amazon"`. The default is all three in that order. An empty list turns lookups off: the server calls no outside source, and covers it already has stay. `[covers] contact` is an optional address that the requests name, as Open Library asks of applications. The Koha switch writes `sources` from Koha's `OpenLibraryCovers`, `GoogleJackets` and `OPACAmazonCoverImages`, in Elzevir's order, keeping only those that were on (item 28).
19. **Which ISBN.** An Instance is looked up by its first valid ISBN, in the order of its identifiers, written as Koha writes it for these sources: as an ISBN-10 without hyphens, or as an ISBN-13 without hyphens when it starts with 979 and so has no ISBN-10. Amazon is asked only for an ISBN-10, since its addresses are made from one.
20. **Which Instances.** An Instance is looked up when it has a valid ISBN, has neither a stored cover nor an outside address, and was not looked up for the same ISBN in the last 30 days. An Instance whose outside cover the library removed is never looked up again for that ISBN, so a wrong cover does not come back; a cover the library sends is still accepted.
21. **The run.** The background server looks up covers ten minutes after it starts and then every hour, in a task of its own, so the other hourly work never waits for it and a server opened for a moment asks nobody. A run reads the catalog in Instance order and takes up to 50 Instances at a time and asks the sources in order, each for the Instances still without a cover: Open Library once for the 50 (item 22), Google Books once for the 50 (item 25), and Amazon once for each ISBN-10 (item 26). The first source that has a cover gives it; an Instance no source has a cover for is remembered for 30 days (item 20).
22. **Open Library.** The run asks the Books API (`/api/books?bibkeys=ISBN:…&jscmd=data&format=json`) and fetches each cover it names by its cover number at the medium size, the size Koha shows. Covers by number are not limited by Open Library, while covers by ISBN are, which is why the run asks the Books API first. The image is prepared and refused by the same rules as a local one (items 2 and 5) and kept as a cover of source Open Library with its cover number.
23. **Politeness.** At most one request per second and 600 requests per run, so a catalogue of 9,000 ISBNs is covered in a few days, once. Each request names the program, `Elzevir/{version}`, and the contact when the library sets one. An answer of 403 or 429 from a source stops the run until the next hour. A network failure, a time-out or an answer that cannot be read also stops the run and remembers nothing for the Instances of that batch, so the next hour tries again. Nothing about a reader is ever sent by the server: only ISBNs. Limits: 1 MiB for an API answer, 5 MiB for an image, 30 seconds for a request.
24. **Staff page.** An outside cover shows its source: Open Library with its cover number, Google Books or Amazon with the address the browser loads. "Remove" removes it and blocks the ISBN as item 20 says. The database refuses an address on another host than the source's own, whatever the code asks.
25. **Google Books.** The run asks the address Koha's script asks, `https://books.google.com/books?bibkeys=ISBN:…&jscmd=viewapi`, for the 50 ISBNs at once, and keeps the `thumbnail_url` it gives for each ISBN that has one, when it is an `https://books.google.com/books/content` address. No key is needed. The server fetches the list-size picture once, only to draw its sketch (item 29), and never keeps it.
26. **Amazon.** The address is the one Koha's templates write, `https://images-na.ssl-images-amazon.com/images/P/{ISBN-10}.01.MZZZZZZZ.jpg`. Amazon answers a 1 × 1 GIF of 43 bytes when it has no cover, so the run fetches the address once and keeps it only when the answer is a JPEG; the image is not kept, only its sketch (item 29).
27. **Showing an outside address.** A stored cover always comes before an outside address. An Instance with only an outside address shows it where it would show a stored cover (items 9 to 11): Google's `zoom=5` thumbnail in lists and the same address with `zoom=1` on the record page; Amazon's `TZZZZZZZ` size in lists and `MZZZZZZZ` on the record page. The image is loaded with `referrerpolicy="no-referrer"` and `loading="lazy"`, so the source learns which picture is asked for but not the page or the reader's search. If the image does not load, the OPAC's script puts the placeholder back in its place; without scripts the browser shows its own sign of a missing picture. An outside address is checked again after 30 days, and dropped when the source no longer has it.
28. **Koha's settings.** `import-koha-prefs` and `switch-from-koha` read `OpenLibraryCovers`, `GoogleJackets` and `OPACAmazonCoverImages`. With none of them on, `sources` is written empty and the report says so. `AmazonCoverImages` (the staff interface) is not read: Elzevir shows the same covers to staff and readers.

### The drawn cover and covers without an ISBN (part c)

Paulo asked for both on 2026-12-06: a cover drawn at once while an outside picture loads, and covers for books without an ISBN, matched by title, author, publisher and edition. About half the copy's records have no ISBN (9,025 of 19,079 have one).

29. **The drawn cover.** Every place that shows a cover (items 9 to 11 and 27) draws, at once and in the page itself, a cover made by the server from the Instance: an SVG pattern whose shapes and colors come from a stable hash of the title, so a book gets the same drawing on every page that shows it, with the title over it. The drawing is made of numbers only, never of the record's text, so it is written into the page as it is. The colors come from a fixed palette that keeps the white lettering readable in the light and the dark theme. It is decorative (hidden from screen readers, since the title beside it is the link) and asks the server nothing. A kept cover or an outside address is drawn on top of it: until the picture arrives, and whenever it never does, the drawn cover shows. Once the picture has loaded, the OPAC's script hides the drawn cover, so a picture narrower than the box shows no drawing at its sides; without scripts, the drawing stays around such a picture.

    **The cover's sketch.** When the server has seen the cover's picture, the page draws the picture's own sketch in place of the title pattern: a simplified, blurred likeness of the real cover that shows at once and stays if the picture never loads. Each cover the server keeps (sent by the library, switched from Koha, or from Open Library) and each outside address (Google Books, Amazon) is kept with the colours of its picture on a 6 by 9 grid, 4 bits per channel (162 hexadecimal digits). The database refuses anything else, and the page checks the digits again before drawing them. The page draws each cell as a square of an inline SVG of about 1 KB, which the stylesheet blurs. The title is hidden on the sketch while the picture loads and shows on it when the picture fails. On the record page the sketch keeps the 2 by 3 place of the cover. Covers and addresses kept before the sketch existed have none and keep the title pattern; an outside address gets its sketch at its next lookup (item 27).
30. **Which Instances are searched.** An Instance with no valid ISBN, no cover and no outside address is searched when it has a title, a main contributor (a primary Agent of its Work), a publisher and a year of publication, and was not searched with the same text in the last 30 days. The text searched is the title, the contributor's name, the publisher and the year, folded to lowercase without accents; its fingerprint is remembered, so changing any of the four searches again at once. An Instance whose found cover the library removed is not searched again with the same text (item 20).
31. **Open Library search.** The run asks the Open Library search (`/search.json`) for editions whose title, author, publisher and year of publication match, with one request per Instance. The contributor is the heading of the Work's first primary Agent written as a name ("Assis, Machado de, 1839-1908" is searched as "machado de assis"), and the year is the first four-digit year of the date. A cover is kept only when the answer has exactly one Work with exactly one matching edition, and that edition has a cover: its title equals the Instance's title, one of its publishers equals the publisher, and the year of its date equals the year, after folding. It is fetched by its cover number and kept as in item 22. Anything else (no edition, several editions, an edition without a cover) is a miss.
32. **Internet Archive.** When Open Library misses, the run asks the Internet Archive's search (`/advancedsearch.php`) for books (`mediatype:texts`) with the same four values: the title as a phrase, every word of three letters or more of the contributor and of the publisher, and the year. A cover is kept only when exactly one item answers and its title and year equal the Instance's after folding, and one of its publishers holds the publisher as whole words, since the Archive writes the place before it ("São Paulo : Editora Exemplo"). Its picture (`/services/img/{identifier}`) is fetched, prepared and kept as in item 22, as a cover of source Internet Archive with the item's identifier. It is usually the first scanned page.
33. **The staff chooses.** The staff covers page has "Look for covers" for an Instance without a cover. The server asks both searches with the Instance's values, relaxing the publisher and the year, and shows up to 12 candidates with their picture, title, publisher, year and source; choosing one keeps it as in items 31 and 32. The candidates' pictures are loaded by the staff member's browser, so that page alone lets in images from `covers.openlibrary.org` and `archive.org`. This is the way for the many editions a strict search refuses.
34. **Sources and politeness.** `"internet_archive"` joins the names of `[covers] sources`, and the default list becomes `open_library`, `google`, `amazon`, `internet_archive`. Koha has no switch for it, so a list written from Koha's preferences (item 28) adds it after the sources Koha had on, and leaves it out when Koha had none on. The searches of items 31 and 32 run only for the sources listed, in their order, after the ISBN lookups of the same run, and count toward the same limits (item 23).
35. **Koha.** Koha has no cover without an ISBN (`OpenLibrarySearch` is a search of Open Library's catalogue, not of covers), so there is nothing to switch and no oracle proof: the rules are proved on recorded answers of both searches.

## 2. Edge cases

1. An image of 5 MiB and one byte, a text file renamed `.png`, an SVG, and a PNG cut in the middle are refused with their reasons, and nothing is kept.
2. A PNG of 1 × 20,000 pixels, and a 1 KB PNG that declares 30,000 × 30,000 pixels, are refused before they are decoded.
3. A JPEG of 1,200 × 1,600 is kept as a JPEG of 600 × 800 with a thumbnail of 140 × 187 (rounded); a PNG of 366 × 534 has a thumbnail of 137 × 200, where Koha's is 140 × 204 (section 5).
4. A PNG of 100 × 150 is kept at 100 × 150, image and thumbnail, never enlarged.
5. A transparent PNG keeps its transparency; a JPEG with the orientation tag "turned 90°" is kept upright, and the stored file has no metadata.
6. The eleventh cover is refused; removing one lets a new one in.
7. "Make main" on the third of three covers gives the order 3, 1, 2.
8. The cover of a record hidden from the OPAC gives 404 to a reader and the image to a staff session.
9. A record with two Koha covers gets them in the order of `imagenumber`, even when they were stored in another order; running the switch again leaves two, not four; a cover the library sent before the second run stays and comes first.
10. A Koha cover on an Item only is counted with its reason; a cover of an Item that also names its record comes as a cover of the record, as Koha shows it there.
11. An Instance whose first ISBN is invalid and second is valid is looked up by the second.
12. An ISBN-13 starting with 978 is looked up as its ISBN-10; one starting with 979 as itself, and never at Amazon.
13. No source has a cover: the Instance is not asked again for 30 days, and is asked again at once if its first valid ISBN changes.
14. A source answers 429 in the middle of a run: the run stops; what it kept stays; the rest waits for the next hour.
15. An outside cover the library removed does not come back; an uploaded cover is still accepted.
16. With `sources = []`, a run makes no request.
17. Open Library has no cover and Google Books has one: the Instance keeps Google's address and Amazon is not asked.
18. Amazon answers its 43-byte GIF: no address is kept.
19. A Google answer whose `thumbnail_url` is on another host is not kept.
20. The library uploads a cover for an Instance that shows a Google address: the uploaded cover shows, and the address is no longer used.
21. The same title gets the same drawn cover in the OPAC and the staff catalog, whatever its case; changing the title changes it.
22. An outside picture that never loads, or loads slowly, leaves the drawn cover in its place, with and without scripts.
23. "Dom Casmurro" by Machado de Assis, published by Ática with no year: not searched (item 30); with a year that four Ática editions share: no cover (item 31), and the staff can choose among them (item 33).
24. An Open Library edition with the same title, author and year but another publisher is a miss.
25. Two Internet Archive items match: no cover.
26. A record without an ISBN that has a cover the library sent is never searched.
27. A cover with a sketch whose picture never loads, as with no internet for an outside address, leaves the sketch, with the title on it.
28. A Google picture that does not come when the run asks for its sketch leaves the address kept without a sketch; a 403 or 429 stops the run (item 23).

## 3. Origin in Koha

- `Koha::CoverImage::new` and `_scale_image` (the two sizes, 600 × 800 and 140 × 200), `Koha::CoverImages`, `Koha::Biblio::cover_images`, `Koha::Item::cover_images`.
- `tools/upload-cover-image.pl` (permission `tools.upload_local_cover_images`, `AllowMultipleCovers` and "replace"), `opac/opac-image.pl` (the first image of a record, or a blank GIF), `catalogue/image.pl`.
- `C4::Koha::GetNormalizedISBN` and `_isbn_cleanup` (the ISBN sent to the three sources), `koha-tmpl/opac-tmpl/bootstrap/js/openlibrary.js` (`GetCoverFromIsbn`, the Books API with `jscmd=data` and the medium cover), `js/google-jackets.js` (`GetCoverFromIsbn`, `jscmd=viewapi` and `thumbnail_url`), the Amazon addresses in `opac-results.tt` and `opac-detail.tt` (`TZZZZZZZ` and `MZZZZZZZ`), `includes/cover-images.inc`.
- Tests: `t/db_dependent/Koha/CoverImages.t`.

## 4. Parity

`livre` (interface). Two rules follow Koha and are proved on the oracle, inside a transaction undone at the end and with fictional records only: the order of a record's covers (the first of `cover_images` is the one Koha shows), and the ISBN Koha sends to Open Library for each kind of ISBN text (`GetNormalizedISBN` on fictional values: hyphens, ISBN-10 with X, 978, 979, invalid, several values joined by `|`). The answers are recorded in `crates/elzevir-store/tests/data/` and the tests compare Elzevir's choices with them. The order of covers is recorded in `koha-covers-oracle.sql` (2026-12-06): three fictional records whose covers were stored out of `imagenumber` order come back in `imagenumber` order, a cover of an Item that names its record is among the record's, and a cover of an Item alone is not; the switch gives each Instance the same order. The criterion's "same cover as Koha" is checked on the copy itself and reported only as counts: for a sample of its ISBNs, the cover number Koha's script would show and the one Elzevir keeps.

## 5. Deviations and choices

- Koha scales by the width whenever the width is too large, so a thumbnail can be taller than 200 pixels (140 × 204 on the copy). Elzevir fits both limits.
- Koha keeps the image in the type the upload form declares; Elzevir keeps JPEG as JPEG and everything else as PNG, and strips metadata.
- Koha shows Open Library covers from the reader's browser, which tells Open Library what each reader looks at. Elzevir fetches them in the server and keeps them.
- Koha asks Google Books from the reader's browser on every page, sending the ISBNs of what the reader looks at. Elzevir asks once from the server and keeps the address; the browser then loads only the picture, with no referrer.
- Koha's Amazon images are written into every page whether or not Amazon has a cover, and its blank GIF is replaced in the browser. Elzevir checks once and keeps only addresses that have a cover.
- Koha tries each source independently and can show several at once; Elzevir shows one cover, the first source in `sources` that has one.
- Koha sends only the first ISBN to the sources, valid or not; Elzevir sends the first valid one (item 19), so a record whose first ISBN is wrong still gets a cover.
- Koha has separate switches for local covers in the staff interface and the OPAC. Elzevir shows a stored cover everywhere: a library that does not want one removes it.
- Koha's limit on covers per record is none; Elzevir keeps 10.
- Uploading a cover needs the cataloguing permission rather than a permission of its own.
- Koha draws a blank image where a record has no cover; Elzevir draws a cover made from the title, so a list never has holes while pictures load (item 29).
- Koha finds no cover for a record without an ISBN; Elzevir searches by title, author, publisher and year, keeping a cover only on a single exact match, and lets the staff choose otherwise (items 30 to 33).

## 6. Out of this version

- Covers of Items, Works and Hubs, and Koha's zip of many covers with `idlink.txt`.
- Covers from Syndetics, Coce and custom URLs (doc 03, out of Phase 9).
- Outside addresses in the RDF export: they are not the library's resources.
- Open Library's book search in the OPAC (`OpenLibrarySearch`).
- Cropping or turning a cover in the browser.
