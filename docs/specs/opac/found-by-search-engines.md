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

## 2. Origin in Koha

`opac-detail.tt` writes `schema.org` as RDFa among the elements of the page (`vocab="http://schema.org/"`, `typeof="Book"` or the class of the material, and `Offer` for each item), Open Graph tags (`OPACBaseURL` gives the address), and `COinS` from `Koha::Biblio::get_coins`, in the results when `COinSinOPACResults` is on. Intentional differences:

- **JSON-LD, not RDFa.** The same vocabulary, apart from the page's markup, so a change of the screen never breaks it.
- **No offers** (item 8).
- **`COinS` is always on** (item 7). `COinSinOPACResults` needs no choice.

## 3. Tests

- Unit tests of the description: a book, a serial, content without a class, a record with a title alone, the year in a date, the cut between words, the keys of `COinS`.
- Web, over the 200 records of the staff export: the JSON-LD of a record page is valid JSON with its address at the requested host; no address with a host that is not valid; a title with `</script>` stays inside; the canonical address with another parameter; the rows of the results; a hidden record.
