# Found by search engines and reference managers (v0)

> Status: v0, item `W4-11`, part 2, of the [evolution roadmap](../../architecture/03-reconstruction-strategy.md#evolution-wave-4-reports-opac-and-visible-operations). Based on [search and record](search-and-record.md), [OPAC visibility](../catalog/opac-visibility.md) and Koha 26.05.06 (`COinSinOPACResults`, `OpacMetaDescription`, `OpacMetaRobots`, and the `schema.org` data of `opac-detail.tt`).

Whoever looks for a book starts at a search engine, and whoever shares one pastes its address in a message. Both see only what the page says to programs. This item makes each public record say what it is.

## 1. Behavior

### On the record page

1. **The record in the words of `schema.org`.** The page of a record carries one JSON-LD description (`<script type="application/ld+json">`), made from the same view of the Instance that the page shows, never from its MARC record. What the record does not have is left out.
2. **Its class** follows the content the description gives: text and tactile text are a `Book`, a serial a `Periodical`, notated music `SheetMusic`, moving images a `Movie`, still images a `VisualArtwork`, cartography a `Map`, a dataset a `Dataset`. Anything else is a `CreativeWork`: a general class that is true is better than a precise one that is not.
3. **Its properties.** `name`; `alternateName`, the other titles; `author`, the first contributor; `contributor`, the others, since the view does not say what each one did; `publisher`; `datePublished`, the first year written in the date; `bookEdition` and `isbn` of a book; `issn` of a periodical; `inLanguage`, the web's tag of each language, for the languages most libraries hold; `genre`; `about`, the subjects, a person, an organization and a place as such; `isPartOf`, the series; and `description`, the summary.
4. **Its addresses.** `@id` and `url` are the record's own address at the host the visitor reached, `https://{host}/record/{id}`, and `image` its cover. Without a valid host they are left out ([citation](../catalog/citation-and-interchange.md), item 5, has the same rule).
5. **The description of the page** (`<meta name="description">`) is the first contributor, the publisher with the date, and the summary, up to 160 characters, cut between words. A record with none of them has no description.
6. **The preview of a shared link.** The title, the description, the cover and the library's name are given as Open Graph (`og:`), which messaging programs read to draw the preview. `<link rel="canonical">` names the record's own address, whatever language or parameter it was read with, so a search engine keeps one entry for each record.

### For reference managers

7. **`COinS`.** The record page and each row of the results and of a list carry what Zotero and similar programs read to save a title (OpenURL, ANSI/NISO Z39.88: an empty `<span class="Z3988">` whose `title` has the keys): the title, the first contributor and the year; on the record page also the publisher, the place, the ISBN and the ISSN. A serial is given as a journal. Koha has a choice for it (`COinSinOPACResults`, on by default) because its results had to read each record again; here the row already has them, so it is always there, and the choice has nothing to choose.

### What is never told

8. A record hidden from the OPAC has no page and is in no result, so it tells nothing. Whether a copy is available is left out: a search engine would show for weeks what was true for an hour. Nothing says who borrowed or looked for what.
9. **No text of the record becomes markup.** The JSON-LD has no `<`, so a title with `</script>` cannot end it; every other value is an attribute, escaped like any text of the page.

### What the library chooses

10. **Found, or not.** The library chooses whether search engines may show its OPAC. It starts as **yes**: a public catalogue that nobody finds serves nobody. This is the reverse of Koha, whose `OpacMetaRobots` starts at `noindex,nofollow`; a library that comes from Koha keeps what it had there ([doc 03](../../architecture/03-reconstruction-strategy.md#evolution-wave-4-reports-opac-and-visible-operations), `W4-11`, part 7).
11. **When not**, every page carries `<meta name="robots" content="noindex,nofollow">` and the site map answers 404. The addresses stay open in `robots.txt`: a search engine that may not read a page never sees the request to leave it out, and may go on showing its address.
12. **Where.** The page Appearance ([appearance](../interface/appearance.md), item 6) has the group "Search engines", with the choice and the **library's description**, up to 300 characters on one line, which the home page gives as its description and in the preview of its link (Koha `OpacMetaDescription`, there on every page; here a record describes itself, item 5). `POST /equipe/admin/aparencia/buscadores` runs `appearance.discovery`, with the permission **portal and appearance**, the version it read and an entry in the History of the appearance. A description too long is refused, and the form keeps what was typed. Two columns of the `appearance` row keep it: `search_engines` and `description`. It is on this page, with the languages and the forms of dates, and not in the choice registry, because it is about how the OPAC presents itself and changes no rule of the desk or of a protocol.

### What a search engine reads

13. **`GET /robots.txt`** asks every program to stay out of the staff interface, the patron accounts, the interfaces for programs, the searches (whose filters have no end) and the other forms of a record (reference and files), and gives the address of the site map.
14. **`GET /sitemap.xml`** lists the blocks of records. A block covers 10,000 record numbers, so a record never moves from one to another and no answer grows with the catalogue.
15. **`GET /sitemap/{block}`** lists the records of a block that everyone sees, each with its address and when it last changed, the same as the header of [OAI-PMH](oai-pmh.md), item 7. A record hidden by its own mark or by a rule, or deleted, is not there. A block without records is 404. The two answer even when `[oai]` is off.
16. All addresses are at the host the visitor reached; without a valid one the answer is 400, and `robots.txt` leaves out the site map. While the OPAC is [closed for maintenance](maintenance.md) they answer 503, like its pages, which tells a search engine to come back later.

### The browser's own search box

17. **`GET /opensearch.xml`** (OpenSearch 1.1, `<link rel="search">` on every page of the OPAC) lets a browser add the catalogue to its search boxes, under the library's name, of which the format takes 16 characters. It does not depend on the choice of item 10: it is for whoever is already here.

### Switching from Koha

18. `COinSinOPACResults` has nothing to bring: item 8 is always so.
19. `OpacMetaDescription` becomes the description, cut at 300 characters. `OpacMetaRobots` with `noindex` or `none` that the library wrote asks search engines to leave the OPAC out. Koha's own text (`noindex,nofollow`) brings nothing, because it is how every Koha starts and says nothing of what the library wants: the OPAC is then found, as in a new Elzevir.

## 2. Origin in Koha

`opac-detail.tt` writes `schema.org` as RDFa among the elements of the page (`vocab="http://schema.org/"`, `typeof="Book"` or the class of the material, and `Offer` for each item), Open Graph tags (`OPACBaseURL` gives the address), and `COinS` from `Koha::Biblio::get_coins`, in the results when `COinSinOPACResults` is on. Intentional differences:

- **JSON-LD, not RDFa.** The same vocabulary, apart from the page's markup, so a change of the screen never breaks it.
- **No offers** (item 8).
- **`COinS` is always on** (item 7). `COinSinOPACResults` needs no choice.

- **A site map**, which Koha makes with a script of the server (`misc/cronjobs/sitemap.pl`) that somebody has to schedule. Here it is read from the catalogue at each request.
- **`noindex` is off by default** (item 10).

## 3. Tests

- Unit tests of the description: a book, a serial, content without a class, a record with a title alone, the year in a date, the cut between words, the keys of `COinS`.
- Web, over the 200 records of the staff export: the JSON-LD of a record page is valid JSON with its address at the requested host; no address with a host that is not valid; a title with `</script>` stays inside; the canonical address with another parameter; the rows of the results; a hidden record.
- Unit tests of the description of the library (one line, limit) and of the blocks of the site map: numbers at the edges of a block, a block with hidden records only, numbers that are no block.
- Store: the choice over the version read, who may change it, the limits in the database, the migration run twice.
- Web: `robots.txt`, the site map and the pages with the choice on and off, a hidden record out of the site map, the description escaped, a description too long, OpenSearch with a name that needs escaping.
