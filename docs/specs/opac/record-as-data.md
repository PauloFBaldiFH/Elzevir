# The address of a record as data (v0)

> Status: v0, item `W4-11`, part 3, of the [evolution roadmap](../../architecture/03-reconstruction-strategy.md#evolution-wave-4-reports-opac-and-visible-operations). Based on [complete BIBFRAME](../catalog/complete-bibframe.md), items 28 and 28b (the staff's export), and [OPAC visibility](../catalog/opac-visibility.md).

A catalogue kept in BIBFRAME should be read in BIBFRAME by anyone, not by the staff alone. The address of a public record is its name on the web: a person who opens it gets the page, and a program that asks for data gets data.

## 1. Behavior

1. **Three forms besides the page**, at the record's own address when asked for in `Accept`, and at an address of their own:
   - BIBFRAME in Turtle: `text/turtle`, `/record/{id}.ttl`;
   - BIBFRAME in RDF/XML: `application/rdf+xml`, `/record/{id}.rdf`;
   - the words of `schema.org` in JSON-LD, the ones the page carries ([found by search engines](found-by-search-engines.md), items 1 to 4): `application/ld+json`, `/record/{id}.jsonld`.
2. **The page wins a tie.** A form is given only to who prefers it to a page, by the weights (`q`) of `Accept`. A browser, and a program that takes anything (`*/*`), get the page.
3. **Told apart.** The answer has `Vary: Accept` and, for a form, `Content-Location` with its own address. The page names the three with `<link rel="alternate">`, and "Save record" offers the two of BIBFRAME.
4. **What everyone sees, and no more**, whoever asks:
   - a record the public does not see has no data, as it has no page; a merged one leads to the one that stayed, a withdrawn one says so;
   - the Items the rules hide are not there, nor the hosts and parts the public does not see;
   - of an Item: its library, shelving location, collection, call number, copy, issue and public note. Its barcode, inventory number, policy, condition, date of acquisition and staff note stay with the library, and so does whether it is available, which is true for an hour;
   - notes typed "internal", at any depth, and how the resource came to the library, and from whom, are taken out, by the rule of every public copy ([what the public does not see](../catalog/opac-visibility.md), item 11b);
   - the summary holdings of subscriptions stay out, because the public page does not show the received list either.
5. **From the model**, like every BIBFRAME export, never from the stored MARC record.
6. **The names inside the data.** The IRIs start as the staff's export starts them: the configured base, or `/bibframe` at the host reached. With the second, `/bibframe/instances/{id}` answers `303` to the record, so the name of an edition leads to it.
7. A host that is no host name gives no IRI: the answer is 400.

## 2. Origin in Koha

`opac-detail.pl` has RDFa of `schema.org` in the page, and `Koha::REST::V1::Biblios` gives a public record in MARC (`/api/v1/public/biblios/{id}`, by `Accept`), never in RDF. The MARC of a public record leaves Elzevir by OAI-PMH, SRU and Z39.50.

## 3. Out of scope

- A page or an address for the names of Works, Hubs, Items and authorities inside the data.
- RDF of the results of a search or of a list.

## 4. Tests

- Unit: which form each `Accept` gets; the addresses of the forms.
- Web, over the 200 records of the staff export: each form, by `Accept` and by address; what is left out of an Item; a browser gets the page; the name of an edition; a hidden record.
