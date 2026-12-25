# What the public searched for and did not find (v0)

> Status: v0, item `W4-09` of the [evolution roadmap](../../architecture/03-reconstruction-strategy.md#evolution-wave-4-reports-opac-and-visible-operations), delivered in three parts (§6). Based on [search and record](search-and-record.md), [advanced search](../catalog/advanced-search.md) and [LGPD](../circulation/lgpd.md). Written before the code. Koha has no equivalent without a report in SQL.

A search that finds nothing says one of three things: the library does not have the book, the catalog calls it by another name, or a record has a mistake. Today nobody sees it. Elzevir counts the words, **without who searched**, and staff turn each one into a purchase suggestion, a search term of an authority, or noise.

## 1. Behavior

### What is counted (part 1)

1. **Only the search page of the OPAC**, `/search`, in the Catalog scope, when it finds nothing. The staff's searches, the REST API, SRU, Z39.50, OAI-PMH, the live count of the advanced search panel and the search of library pages count nothing.
2. **Only when the words are why.** A search with a filter, a period of years, a digital collection, a heading browsed or more than one row of words is not counted: it may find nothing because of them. One row in a field ("Title: …") is counted by its words.
3. **The first page only.** A page past the last one finds nothing either, and says nothing about the catalog.
4. **The same words within ten minutes count once**, whoever sends them. A page loaded again, or somebody who corrects an accent and tries again, is one search. The server remembers the term and the moment in memory for the day; it cannot tell two people apart, so two readers in the same ten minutes also count once. The count is a sign of what is missing, not a measure of use.
5. **The words as they compare:** lower case, without accents, with one space between words and without punctuation around them, from 3 to 80 characters. "Memórias Póstumas." and "memorias postumas" are one term.
6. **What may name somebody is never kept**, not even in memory:
   - words with seven digits or more, which may be an ID number (CPF), a card or a phone, with or without other words beside them;
   - words with no letter, such as a card number typed in the wrong box;
   - anything with `@`, and addresses of the internet.

   The one exception is a whole ISBN of thirteen digits that starts with 978 or 979 and has the right check digit: it is the most useful line for whoever buys, and no ID number, card or Brazilian phone has that form. An ISBN of ten digits and an ISSN are left out, because a phone has as many digits. The price is small: a title that is only a number, or a period of years such as "1939-1945", is not counted either.
7. **A term searched once is never shown.** Somebody may type their own name, and no rule recognizes a name. What staff may see starts at two searches in the period shown. This is the reader's rule, in the one query that reads the table, and not the screen's.

### What is kept (part 1)

8. **One row per day and term**, with how many searches: `missed_searches (day, term, searches)`. There is no column for the patron, the session, the network address or the hour, and the table has no row number, which would tell the order of the searches. A day keeps up to 500 different terms, so a robot that searches at random fills a day and never the database; past the limit, the terms already there go on counting. The day is the library's, in its time zone.
9. **A search is never a write.** The page counts in memory, and the server sends the counts to the writer every quarter of an hour, when there are any, and once more when it stops. A server that is cut off, by a power failure, loses up to a quarter of an hour, and the screen says so. A count that could not be written waits for the next time.
10. **The log keeps nothing of it.** The audit log has a moment on each line, so the command `opac.keep_missed_searches` is logged with an empty payload: neither the terms nor how many there were. The server's own log says only that a write failed.
11. **For 180 days**, unless the library chooses another period (item 19). The same command deletes the days past it.

### The screen and its three actions (part 2)

12. **The page "Searches without a result"** (`/equipe/portal/buscas-sem-resultado`) is in the Portal hub, for whoever holds **news and pages**, the permission of whoever keeps the portal. It lists the terms of item 7 with how many searches, on how many days and the last of them, the most searched first, 50 a page, with the true total. The period is the last 30 days, 90 or everything that is kept (item 21), with 90 as it opens; the period and the page are in the address.
13. **What it finds today.** Beside each term the page says how many records the same search finds now, as the public sees them. A term that finds something was solved since then, by a book bought or a term added, and stays on the list until its days go: the count is of the past.
14. **What is not in it.** The page says that a search made in the last quarter of an hour may not be there yet, that a power failure loses those, and that words searched only once and numbers that look like documents are never shown.
15. **Suggest a purchase**, for whoever holds the purchase suggestions, opens the staff's form of a [suggestion](../acquisitions/suggestions.md) with the term as its title, or as its ISBN when it is one. Nothing is saved until the form is.
16. **Lead to an authority**, for whoever catalogs, opens a page that finds agents and subjects by the start of the words of their headings, the first 25 of each class, with how many there are. Choosing one adds the term to its **search terms** ([authorities](../catalog/authorities.md)): who searches those words finds its records from then on. It is the same edit as in the authority's block, with its History and its undo, and it is refused when somebody changed the authority meanwhile, when it has no room for another term, and when the term is already there.
17. **Noise** takes the term off the list and stops counting it. The page says so with "Count again" beside it, and the noise page lists the terms marked, with the day. **The mark also expires**, at the end of the same period as the counts (item 19): a term is noise often because it is somebody's name, and a mark that stayed would be the name kept for ever. After that a term still searched comes back to the list.
18. **The log says who marked and when, never the words**, for the same reason: `opac.mark_missed_noise` and `opac.count_missed_again` are logged with an empty payload. There is no entity with a History here. The purchase suggestion and the authority keep theirs.

### The period (part 3)

19. **A choice of the library**, `catalog.portal.missed_search_days` in the choice registry: from 0 to 365 days, and 180 while the library saves none. **Zero counts nothing**, for the library that does not want these counts at all. The words marked as noise follow the same period.
20. **On the page "What the public does not see"** (`/equipe/admin/visibilidade`), under Administration, in a form of its own, for whoever holds the catalog's policy. "Preview" says how many terms have a search or a mark past the period typed. The change shows in the History of the catalog settings, with an undo, and "Go back to 180 days" empties the choice.
21. **It holds at once.** The list of item 12 shows nothing older than the period from the next page on, offers 30 and 90 days only while they are shorter than it, and says the period, with a link to the choice for whoever may change it. The rows go at the next turn of the writer, a quarter of an hour at most, or when the server stops. A longer period brings nothing back.
22. With zero, a search is still held in memory until that turn, which then drops it: nothing reaches the disk.

### What the library says to who found nothing (part 3)

23. **A block** of news and pages in the place "OPAC search without a result" ([appearance](../interface/appearance.md), item 10), so it has the editor, the preview, the permission, the History and the texts in other languages that blocks have. It shows under "nothing found" and the corrected words, in the visitor's language. It is Markdown, for every branch, and there may be several.
24. **`{words}`** in it becomes what was searched, in the text or in the address of a link, so the library can point to another catalog with the search already made: `[Search in WorldCat](https://worldcat.org/search?q={words})`. In the text the words are plain text and in an address they are percent-encoded, so what somebody types never becomes markup nor an address of its own. Up to 200 characters.
25. **Where it shows.** Under a search of the catalog with words that found nothing, also with filters. Not when the words show headings to browse, not in the digital repository, whose searches are of another collection, and not on the staff's search.
26. **From Koha.** The switch brings `OPACNoResultsFound` as such a block, converted from HTML as the other blocks are, with `{QUERY_KW}` as `{words}`. An empty one brings nothing, and one that cannot be kept is listed with its reason. Koha writes the words of the query without its operators, joined by `+`; here they are the words as typed.

## 2. Privacy

27. **Declared.** `data/elzevir/personal-data.json` declares both tables under `without_personal_data`, with every column and the reason ([LGPD](../circulation/lgpd.md), item 27a). A store test fails when one gains a column, so nobody adds a patron or an hour without a new decision.
28. **What is left to chance, said plainly.** A reader who types their own name twice, more than ten minutes apart, makes a term that staff can see. It is a name with no patron behind it: nothing says that whoever searched is that person. The period deletes it, and so does marking it as noise (item 17).

## 3. Origin in Koha

None for the count. The text of the page is `OPACNoResultsFound` (`opac-search.pl`, the branch of no hits, and `opac-results.tt`). Koha logs searches only for signed-in patrons (`search_history`, `EnableOpacSearchHistory`), with the patron, which is another thing: a history of the reader's own. Elzevir has no such history of the public.

## 4. Parity

Outside parity areas.

## 5. Out of this version

- The most searched terms, with or without a result.
- Searches that found something and were left behind.
- The branch or the language of the search.

## 6. Parts

| Part | What it delivers |
| --- | --- |
| 1 | The count, what is kept and what is not, the period, with the privacy tests |
| 2 | The page in the Portal hub, with a purchase suggestion, a search term of an authority, and noise |
| 3 | The period as a choice, and the library's own text for a search without a result |

## 7. Tests

- Unit: the form that is kept; the fictional ID numbers, phones, cards and addresses that are not; the day in the library's time zone; the same words within ten minutes; the limit of a day; what could not be written waits.
- Store: a term is shown from its second search on; the row has only the day, the words and the count; the logged command is empty; the limit of a day holds after the server starts again; the period; noise, its expiry and its empty log.
- Page: who opens it and who does not; the period and the pages; what each term finds today; the three actions, with the permission each asks for; noise and counting again.
- Web: which searches count and which do not, over a real index; the counts are written when the server stops.
