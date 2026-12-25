# The full text by the institution's subscription (v0)

> Status: v0, item `W4-11` (PR 6) of the [evolution roadmap](../../architecture/03-reconstruction-strategy.md#evolution-roadmap-v75-audit). Based on: [search and record](search-and-record.md), items 22 to 24, [found by search engines](found-by-search-engines.md), items 7 and 8, and [appearance](../interface/appearance.md). Based on Koha 26.05.06.

A specialized library pays for journals and databases that open only from inside the institution. Its patrons read at home. Two services solve this, and the institution already has them when it has the subscriptions: a proxy, which opens the site as if the patron were inside, and a link resolver, which says where the full text of a title is. Elzevir sends people to them. It is neither of the two.

## 1. Behavior

1. **Nothing at first.** Without an address, the OPAC is as before. A public library has nothing to do here.
2. **The proxy.** An electronic location of a record whose site goes through the proxy opens by it: in "Open online" of the results, the lists and the page of the most used titles, and in "Online access" and "Related resources" of the record, where the text is still the address the cataloger wrote, followed by "(by the institution's subscription)".
3. **How the address is made.** The address of the title goes at the end of the proxy's, as it is, which is what EZproxy asks for in `login?url=`. When the proxy's address has `{url}`, the address of the title takes its place, encoded, for the services that ask for that.
4. **Which sites.** One to a line, by name: `jstor.org` serves `www.jstor.org` and any other part of it, and never `notjstor.org`. A name with `www.` or `*.`, or an address copied from the browser, is understood. A site that is not on the list opens directly, so that free material never asks for a password.
5. **The record does not change.** The proxy is of the institution and not of the title: the record, MARC, RDF, the API and what search engines read keep the address of the title.
6. **The link resolver.** The page of a record has a link to the resolver among its tools, "Find the full text" or the words the library writes.
7. **What it takes** is what the page already says to reference managers (`COinS`, OpenURL 1.0): title, first author, year, publisher, place, ISBN and ISSN. Nothing about who asks, and the browser does not say which page it came from.
8. **For which titles.** The library ticks the kinds of content, all at first. With some of them only, a record that does not say its kind has no link.
9. A resolver's address with a query of its own (`?sid=…`) keeps it.
10. **Where it is set**: "Full text by subscription" on the Appearance page, with its permission and its History. A change shows at the next request.

### Switching from Koha

11. While `OPACShowOpenURL` is on, `OpenURLResolverURL` becomes the resolver and `OpenURLText` its words, without them when they pass 60 characters. An address that is not of the web is left out, and the report of the switch says so.
12. The resolver is offered for every kind of title: `OPACOpenURLItemTypes` has codes of item types, which say nothing of the content here. The report of the switch asks to choose the kinds.

## 2. Refusals

1. An address that is not of the web, or longer than 500 characters.
2. A proxy without sites, and sites without a proxy.
3. A line that is not the name of a site: the message has the line.
4. More than 1,000 sites, words longer than 60 characters, and a resolver for no kind of title.

What was typed stays on the page in every one.

## 3. Origin in Koha

- `OPACShowOpenURL`, `OpenURLResolverURL`, `OpenURLText`, `OpenURLImageLocation`, `OPACOpenURLItemTypes` and `Koha::Biblio::get_openurl`. Koha has no proxy.

## 4. Deviations and choices

- **On the record, not on each result.** Koha also shows the link in the results. A row of the results has no ISBN nor ISSN here, and without them a resolver guesses by the title.
- **Words, not a picture.** `OpenURLImageLocation` loads a picture from an address outside the library in every visit, which tells that address who is reading what; and a picture has no words for who does not see it.
- **By kind of content, not by item type**, since what a resolver knows about is titles, and an electronic title has no item.
- **No switch apart.** Koha has a yes or no beside the address. Here the address is the switch.

## 5. Parity

`livre`. The behavior was read in Koha's source; there is no recorded scenario. Exit class N2, awaiting N4 for the interface.
