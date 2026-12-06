# Covers

> Status: v0, task 9.2 of [doc 03](../../architecture/03-reconstruction-strategy.md) (Phase 9, gap G7, inventory item A17). Part a1: local covers, uploaded in the staff record, kept by the server and shown in the OPAC and the staff catalog. Part a2: covers in the RDF export, and the Koha switch of `cover_images`. Part b: Open Library covers, fetched by the server and kept like local ones. Criterion: **the 2 local covers arrive with the switch; records of the copy with an ISBN that Open Library knows show the same cover as Koha; an oversized or invalid image is refused with its reason**.

A cover is the first thing a reader recognises in a list of results, and many small libraries have no time to photograph their books. So Elzevir takes covers from two places: a picture the library sends, and Open Library, a free and open catalogue that holds millions of covers by ISBN. Either way the server keeps the image itself, so the reader's browser only ever talks to the library's own server, and a reader's search is never told to a third party.

**What the oracle copy has** (counted on 2026-12-06, counts only): 2 rows in `cover_images`, both on the same record, with no Item: a PNG and a JPEG, each kept at 366 × 534 pixels with a 140 × 204 thumbnail. That record has no ISBN. `LocalCoverImages` and `OPACLocalCoverImages` are off, so Koha shows neither image today; `AllowMultipleCovers` is on. `OpenLibraryCovers` is on, and 9,025 of the copy's 19,079 records have an ISBN. `AmazonCoverImages`, `OPACAmazonCoverImages` and `GoogleJackets` are also on. Open Library has few covers of Brazilian books, so Google Books and Amazon join part b (Paulo, 2026-12-06): Open Library's covers are kept by the server, while for Google and Amazon the server keeps only the address and the reader's browser loads the image from them, as in Koha, since Google's terms forbid keeping copies and Amazon grants no licence for it. Part b's items are rewritten for the three sources before its code.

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
12. **No outside address.** No page ever points the browser at another site for a cover, and the page security policy keeps loading images only from the server itself.

### RDF (part a2)

13. **Export.** Each cover is written in the Instance's RDF as `bf:coverArt` pointing at a `bf:CoverArt` named `{base}/covers/{id}`, under the same base as the catalogue's other resources, main cover first. When the export knows the server's address (the staff export, which takes the requested host), the `bf:CoverArt` also has `bf:electronicLocator` with the image's address, `{server}/capa/{id}`; the command-line export has no server address and writes the name only. A `bf:coverArt` read from RDF on import is not fetched, and is left out.

### The Koha switch (part a2)

14. **What comes.** `migrate-koha` and `switch-from-koha` read `cover_images` after the catalog. Each row with a record (`biblionumber`) becomes a local cover of the Instance that record became, prepared as in item 2 from the row's `imagefile`, in the order of `imagenumber`. That is the order Koha shows them in: `$biblio->cover_images` lists a record's covers by `imagenumber`, the OPAC record shows them all, and the results show the first. A cover of one of the record's Items (Koha's upload tool fills both `biblionumber` and `itemnumber`) is among them, so it comes as a cover of the Instance too, and the report counts how many did.
15. **What does not come.** A row is counted in the report with its reason, and without its content, when it has only an Item (`itemnumber` without `biblionumber`: Elzevir has no Item covers), when its record did not become an Instance, when the Instance would pass 10 covers (the first 10 in Koha's order come), and when its image is refused by item 5. The dump's images may total 512 MiB at most; a larger dump is refused before anything is written.
16. **Again.** Running the switch again removes the covers an earlier run brought (Koha's `imagenumber` is kept at the edge, in `koha_keys`, kind 8) and leaves the ones the library sent in Elzevir, which then come first; Koha's covers follow in their order. All the covers are written in one command, under the cataloguing permission, and the audit log records how many, never an image.
17. **Koha's settings.** Covers come whatever `LocalCoverImages` and `OPACLocalCoverImages` say (Koha's default for both is off), and Elzevir shows a stored cover always (section 5). The report says when Koha had them off, so the library knows the covers will start to show.

### Open Library (part b)

18. **On by default.** `[covers] open_library = true` in `elzevir.toml`, as on the copy. With `false`, the server never calls Open Library; covers it already fetched stay.
19. **Which ISBN.** An Instance is looked up by its first valid ISBN, in the order of its identifiers. The ISBN is written as Koha writes it for Open Library: as an ISBN-10 without hyphens, or as an ISBN-13 without hyphens when it starts with 979 and has no ISBN-10.
20. **Which Instances.** An Instance is looked up when it has a valid ISBN, has no cover of any source, and was not looked up for the same ISBN in the last 30 days. An Instance whose Open Library cover the library removed is never looked up again for that ISBN, so a wrong cover does not come back.
21. **The run.** The background server looks up covers when it starts and then every hour, with the overdue notices. It asks Open Library's Books API (`/api/books?bibkeys=ISBN:…&jscmd=data&format=json`) for up to 50 ISBNs at a time, and fetches each cover it names by its cover number at the medium size, which is the size Koha shows. Covers by number are not limited by Open Library, while covers by ISBN are, which is why the run asks the Books API first.
22. **Politeness.** At most one request per second and 600 requests per run, so a catalogue of 9,000 ISBNs is covered in a few hours, once. Each request names the program, `Elzevir/{version}`, and the address in `[covers] contact` when the library sets one, as Open Library asks of applications. An answer of 403 or 429 stops the run until the next hour. Nothing about a reader is ever sent: only ISBNs.
23. **What is kept.** A cover Open Library sends is prepared and refused by the same rules as a local one (items 2 and 5). A Books API answer with no cover for the ISBN is remembered for 30 days (item 20). A network failure or an answer that is not JSON stops the run and remembers nothing, so the next hour tries again. Limits: 1 MiB for a Books API answer, 5 MiB for an image, 30 seconds for a request.
24. **Staff page.** An Open Library cover shows its source and its cover number. Removing it is item 20.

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
12. An ISBN-13 starting with 978 is looked up as its ISBN-10; one starting with 979 as itself.
13. Open Library answers no cover: the Instance is not asked again for 30 days, and is asked again at once if its first valid ISBN changes.
14. Open Library answers 429 in the middle of a run: the run stops; what it kept stays; the rest waits for the next hour.
15. An Open Library cover the library removed does not come back; an uploaded cover is still accepted.
16. With `open_library = false`, a run makes no request.

## 3. Origin in Koha

- `Koha::CoverImage::new` and `_scale_image` (the two sizes, 600 × 800 and 140 × 200), `Koha::CoverImages`, `Koha::Biblio::cover_images`, `Koha::Item::cover_images`.
- `tools/upload-cover-image.pl` (permission `tools.upload_local_cover_images`, `AllowMultipleCovers` and "replace"), `opac/opac-image.pl` (the first image of a record, or a blank GIF), `catalogue/image.pl`.
- `C4::Koha::GetNormalizedISBN` and `_isbn_cleanup` (the ISBN sent to Open Library), `koha-tmpl/opac-tmpl/bootstrap/js/openlibrary.js` (`GetCoverFromIsbn`, the Books API with `jscmd=data` and the medium cover), `includes/cover-images.inc`.
- Tests: `t/db_dependent/Koha/CoverImages.t`.

## 4. Parity

`livre` (interface). Two rules follow Koha and are proved on the oracle, inside a transaction undone at the end and with fictional records only: the order of a record's covers (the first of `cover_images` is the one Koha shows), and the ISBN Koha sends to Open Library for each kind of ISBN text (`GetNormalizedISBN` on fictional values: hyphens, ISBN-10 with X, 978, 979, invalid, several values joined by `|`). The answers are recorded in `crates/elzevir-store/tests/data/` and the tests compare Elzevir's choices with them. The order of covers is recorded in `koha-covers-oracle.sql` (2026-12-06): three fictional records whose covers were stored out of `imagenumber` order come back in `imagenumber` order, a cover of an Item that names its record is among the record's, and a cover of an Item alone is not; the switch gives each Instance the same order. The criterion's "same cover as Koha" is checked on the copy itself and reported only as counts: for a sample of its ISBNs, the cover number Koha's script would show and the one Elzevir keeps.

## 5. Deviations and choices

- Koha scales by the width whenever the width is too large, so a thumbnail can be taller than 200 pixels (140 × 204 on the copy). Elzevir fits both limits.
- Koha keeps the image in the type the upload form declares; Elzevir keeps JPEG as JPEG and everything else as PNG, and strips metadata.
- Koha shows Open Library covers from the reader's browser, which tells Open Library what each reader looks at. Elzevir fetches them in the server and keeps them.
- Koha sends only the first ISBN to Open Library, valid or not; Elzevir sends the first valid one (item 19), so a record whose first ISBN is wrong still gets a cover.
- Koha has separate switches for local covers in the staff interface and the OPAC. Elzevir shows a stored cover everywhere: a library that does not want one removes it.
- Koha's limit on covers per record is none; Elzevir keeps 10.
- Uploading a cover needs the cataloguing permission rather than a permission of its own.

## 6. Out of this version

- Covers of Items, Works and Hubs, and Koha's zip of many covers with `idlink.txt`.
- Covers from Syndetics, Coce and custom URLs (doc 03, out of Phase 9). Google Books and Amazon come in part b.
- Open Library's book search in the OPAC (`OpenLibrarySearch`).
- Cropping or turning a cover in the browser.
