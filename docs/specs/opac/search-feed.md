# Following a search (v0)

> Status: v0, item `W4-11` (PR 7) of the [evolution roadmap](../../architecture/03-reconstruction-strategy.md#evolution-roadmap-v75-audit). Based on: [search and record](search-and-record.md) and [advanced search](../catalog/advanced-search.md), items 35 to 38. Based on Koha 26.05.06.

Whoever studies a subject wants to know when the library has something new about it, without searching again every week and without leaving an address with the library. A feed does that: the visitor's own program asks for it.

## 1. Behavior

1. **On the results.** Every search has "Follow this search (RSS)" under its results, also when it found nothing, since that is when there is most to wait for. A browse of headings has none. The address of the page itself also works in a program that reads feeds, which finds the feed in it.
2. **`GET /search/rss`** takes the same parameters as `/search`: the words, the rows of the advanced search, the filters, the years and the scope. Without any it is the feed of new titles of the whole catalog. The order and the page asked are ignored.
3. **RSS 2.0**, with the 50 titles last catalogued first. Each has the title, the first contributor and the date, and the address of its record, which is also its identity: a title that changes is not announced again.
4. **The name of the feed** is the library's and what was searched, with the filters by their names, so that several feeds can be told apart.
5. **What everyone sees.** The feed is always the one of a visitor who is not signed in, whoever asks: a program that reads feeds has no session, and what it keeps may be read by others. A record hidden from the public is not in it.
6. **Nothing is recorded.** The library does not know who follows what. The feed does not count as a search without results.
7. All addresses are at the host the visitor reached; without a valid one the answer is 400. Search engines are asked to stay out, as of every search ([found by search engines](found-by-search-engines.md), item 13).
8. A program may keep the answer for fifteen minutes, and is asked not to come more than once an hour.
9. **Switching from Koha.** The address of a feed of Koha's (`opac-search.pl` with `format=rss`, `rss2` or `atom`) leads to the feed of the same search here, as its other searches do ([advanced search](../catalog/advanced-search.md), item 51), so whoever followed one goes on following it.

## 2. Origin in Koha

- `numSearchRSSResults` (50), `opac/opac-search.pl` with `format=rss2`, and `opac-opensearch.tt`.

## 3. Deviations and choices

- **Last catalogued, not last acquired.** Koha orders by the date of acquisition of the items, which an electronic title does not have.
- **No covers from other sites and no link to place a hold** in each title: the record has both.
- **RSS only.** Koha also has Atom, with addresses for pages that do not exist. Every program that reads one reads the other.
- **The number is fixed.** A program keeps what it has read, so a longer feed only weighs more. A busy library that catalogs more than 50 titles of one search in an hour loses the oldest in the feed, never in the search.

## 4. Parity

`livre`. The behavior was read in Koha's source; there is no recorded scenario. Exit class N2, awaiting N4 for the interface.
