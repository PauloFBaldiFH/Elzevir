# Advanced catalog search

> Status: task 9.10, part a, in four steps: a1 (filters: OR inside a facet and a year range), a2 (rows and sort, in two PRs: rows first), a3 (the screen, in two PRs: the panel that works without script, then the script that keeps one state), a4 (oracle proof and benchmark); part b in six: b1 (name and series fields), b2 (audience, literary form and supplementary content), b3 (language of the original, location and collection), b4 ("available now"), b5 (the OPAC: its search, then its panel), b6 (oracle proof and benchmark); part c in eight (see its section). Based on the [study](../../architecture/advanced-search-study.md) Paulo approved on 2026-12-06 (PR #494), [doc 03](../../architecture/03-reconstruction-strategy.md) row 9.10, [search](search.md), [facets](facets.md) and [listing](listing.md).

## 1. Behavior

Items 1 to 20 are part a; items 21 onwards are part b.

### Filters (step a1)

1. **OR inside a facet, AND between facets.** Two values of one facet ask for families with either (`language=por` and `language=spa`: Portuguese or Spanish); values of different facets must all hold. This replaces [facets](facets.md) item 4, where two values of one facet were combined with AND, in the strip and in the panel alike. Koha combines the values of one advanced search tab the same way (`Koha::SearchEngine::Elasticsearch::QueryBuilder::_join_queries`).
2. **A facet's counts leave out its own filters.** With `language=por` active, the language menu still counts Spanish and English as if no language were chosen, while every other facet's filters still apply; the other facets count with every filter. Choosing a second value therefore shows how many families it adds. The total of matching families counts with every filter.
3. **Year range.** `year_from` and `year_to` (four digits, 1000 to 2999) keep the Instances whose year of publication (the `year_of` reading of the date, [facets](facets.md) item 1) falls in the range, both ends included. One end alone is open on the other side. A value that is not a year in that range is ignored, and a range whose start is after its end is read with the two ends swapped. An Instance without a year never passes a range. The range applies with or without text, with the facets, and counts like a filter of its own (it narrows every facet, including year).
4. **Limits** stay those of facets item 4: up to 16 filter values and 200 characters each; the range counts as one more.
5. **URL.** Filters stay `f=facet:value`, repeated. The range is `year_from=` and `year_to=`, carried by the search form as hidden fields and by the next page's link, and shown in the strip as one chip ("Year: 1950–1970", or "from 1950", "until 1970") that removes both ends.

### Rows and sort (step a2)

6. **Rows.** A search has 1 to 8 rows. Row 1 is `q` (text), `in` (field) and `m` (match mode); row *n* from 2 to 8 is `qn`, `inn`, `mn` and `opn` (operator: `and`, `or`, `not`). Unknown names, fields, modes and operators are read as the default (`any`, `all`, `and`). A row whose text has no letter or digit is skipped, and an operator then joins the next row with what is above it. Text is trimmed and cut to 256 characters, as the box is ([listing](listing.md)).
7. **Order.** Rows are read top to bottom and each operator joins its row with everything above: A, `or` B, `and` C is (A or B) and C. `not` keeps what is above and leaves out what the row finds. A first row with nothing above takes `not` as "everything but".
8. **Fields** (part a): `any` (the box's search: words and codes, [search](search.md) item 5), `title`, `author` (every contributor), `subject`, `publisher`, `place`, `note` (summary, notes and the details of [search](search.md) item 2a), `identifier` (ISBN, ISSN and others, normalized), `classification` (exact, or a prefix with `*`), `call-number`; staff only: `barcode`, `inventory`, `record` (Instance number). They are the `SearchField`s the SRU and Z39.50 servers already use, with `Place`, `Classification` and `InventoryNumber` added. Task 9.5 adds `host-item` (the titles of an Instance's hosts) and, for the staff, `host` (a host's Instance number) ([parts and host](parts-and-host.md), item 25).
9. **Modes:** `all` (every word, each completed at the end when `[search] complete_words` is on, as the box), `phrase` (the words together, in order), `any` (at least one word), `start` (the title or the main author starts with the text, compared without accents, case or punctuation; offered only for `title` and `author`). Two more modes come with item 42: `approximate` and `exact`. Code fields compare the whole value and ignore the mode. For `start` the index keeps the Instance's and the Work's titles and the main contributor whole and folded, and the text is folded the same way and compared as their start.
10. **Sort** (`sort=`): `relevance` (default with text), `title` and `title-desc` (default without text, by the Work's title with the sort key of [listing](listing.md) item 7), `author` and `author-desc` (main contributor, folded), `date` and `date-asc` (year of publication, newest or oldest first; Instances without a year last). `newest` puts the records catalogued or imported last first, by the Instance's number, which grows with each new record (Paulo, 2026-12-06). Ties keep the Instance order. Families keep the order of their first hit, so a family sorts by its best Instance.
10a. **The order a search starts in (evolution roadmap item `W4-18`).** The library chooses it, once for the staff's catalog (`staff.catalog.staff_search_order`) and once for the OPAC with its API (`opac.catalog.opac_search_order`; [policy choices](../operations/policy-choices.md), item 119). Relevance, Koha's default, is item 10 as it stands: with words the best match first, without them by title. Any other order holds with words and without, while the address has no `sort=`. The orders of item 49 are offered to the staff only. The choice changes no address: "Default order" in the panel stands for it, a saved search or a shared link follows the library's order of the day, and an address with `sort=` keeps its own. It alone lists nothing on the OPAC, where a search that asks nothing still shows the search page. The feeds, the showcases and the sets for harvest keep their own orders. The switch from Koha reads field and direction together (`defaultSortField` with `defaultSortOrder`, and the two of the OPAC). Koha's date added on the OPAC, newest first, is `newest`. Its order by number of checkouts is not brought, because the index does not count checkouts (the page of the most borrowed titles does), and neither are, on the OPAC, the call number and the oldest added: the search starts by relevance.
11. **One query, one place.** A pure function in `elzevir-app` turns the parameters into rows, filters, range and sort, and those into a `FieldQuery` with the filters, the range and the scope. The listing, the count and the facets all run the same query.

### Screen (step a3)

12. **One search box.** On the catalog screen the header bar is the only text box: the catalog's own search row goes, and the row below the bar keeps "+ New family", the column toggles and Zoom. The bar's form carries the strip's filters, range, rows 2 to 8 and sort as hidden fields, so a search from the bar keeps them.
13. **The filter icon** in the bar is the "Advanced search" button (`Alt+K`), enabled in the Catalog scope. On the catalog screen it opens and closes the panel below the bar; elsewhere it leads to `/equipe/acervo?advanced=1`, which opens with the panel open.
14. **Panel.** A compact card: a heading with its keys (`Alt+K`, `Esc`, `Enter`); rows (operator, field, mode, text, remove), "+ Add row" up to 8 with the expression preview beside it; one line of filters; a footer with the sort, the year range, the family count, "Clear", "Close (Esc)" and "Search". Each filter group is a menu like the facet strip's: a pill with the group's name and a badge with how many values are chosen, which opens on its values with their family counts (item 2) as checkboxes. One menu is open at a time; a click outside or `Esc` closes it, and `Esc` closes the panel only when no menu is open. "Available now" has one value, so it is a checkbox pill on the line instead of a menu. A group without values in the search shown is left out. A menu lists its five values with most families and the chosen ones, then the rest, with a filter box that ignores case and accents when there are more. The groups come in the order of items 28, 31 and 34, with subject, author and series after supplementary content. In the Repository scope the Repository's menus come last: deposit state (staff only), digital collection and file format ([deposit](../repository/deposit.md), stage 5, item 22). The panel draws its own controls, so it looks the same in the staff interface and the OPAC; in a narrow panel each row's text goes under its operator, field and mode, and on a phone an open menu takes the line and opens in place. In the staff catalog the panel comes first, above the catalog's own buttons (new family, columns, zoom). While it is open, the list's strip ([facets](facets.md) item 13: views, saved lists and chips) moves to the panel's foot, above the footer, without its filter menus (the panel's are the same) or its family count; it goes back above the list when the panel closes. Without the script the strip stays above the list. The bar's text is row 1's text, and when row 1's field is not `any` the bar names it ("in Title").
15. **One state.** The panel's state is the only source of truth: the strip's chips, the expression preview, the panel's family count, the strip's count, the group badges and the value counts are drawn from it. A change in the panel updates chips and preview at once and the counts when the server answers (`GET /equipe/acervo/contagem` with the same parameters, returning the family total and the value counts, 300 ms after the last change). A chip's remove button changes the state: the value is unchecked, the range or select cleared, a later row removed, row 1 emptied together with the bar.
16. **The list moves on Search.** `Enter` in any text field of the bar or the panel, or "Search", runs the search, folds the panel and pushes the URL. While the panel's state differs from the list's search, the strip says the list is from the previous search. `Esc` closes the panel and keeps its state; focus returns to the bar. `Alt+K` toggles the panel from anywhere.
17. **Without script** the bar and the panel are two forms: the bar searches its text with what the strip holds, the panel searches everything it holds. Three rows are shown; adding rows needs script. Counts appear after a search.
18. **Phone (under 700 px):** the panel is a full-screen sheet; each row stacks field, mode and text, with the operator between rows; groups are accordions with the number chosen; a fixed bottom button shows "Show N families".

### Proof (step a4)

19. 30 advanced queries (rows with `and`, `or` and `not`, phrases, fields, a year range, two languages) are recorded from the oracle's OPAC advanced search, which builds its query as the staff search does (`C4::Search::buildQuery`), and compared with Elzevir's results, as the 50 reference queries of [search](search.md) §4. The catalog searched is fictional (Paulo, 2026-12-06: no content of a real library in the repository): `tools/advanced-search-recorder/fictional.py` writes 160 invented MARC21 records, which are imported into the oracle with a backup first and removed afterwards, and into Elzevir's test. Only the hits among those records are kept, as their place in the file.
20. `cargo bench -p elzevir --bench opac` gains an advanced page (three rows with `or`), a year range with two languages, and the panel's live count; p95 stays under 50 ms on 1 million records.

### Names and series (step b1)

21. **Fields** (part b), offered to the staff and the OPAC alike, searched as words with the modes `all`, `phrase` and `any` (item 9):
    - `series`: the Instance's series statement as transcribed (`490`, otherwise `830` or `440`, [MARC21 mapping](marc21-mapping.md) §1.3) and the title of each series the Work belongs to (a `bf:relation` whose `bf:relationship` is `series`: its associated resource's main title, part numbers and part names, from `440` and `830` or from "It is a series…", [series](series.md) item 2). Koha's `se` (`Title-series`: `440`, `490`, `830` and the titles in `800` to `811`).
    - `person`: the contributors and the subjects whose agent is a `bf:Person` or a `bf:Family`. Koha's `pn` (`Personal-name`: `100`, `600`, `700` and `800`, whatever the first indicator, so families too).
    - `organization`: the contributors and subjects that are a `bf:Organization`. Koha's `cpn` (`Corporate-name`: `110`, `610`, `710` and `810`).
    - `meeting` ("Event" on screen): the contributors and subjects that are a `bf:Meeting`. Koha's `cfn` (`Conference-name`: `111`, `611`, `711` and `811`).
22. A name field searches the words of the heading as stored (name, dates, numeration). `author` stays every contributor and no subject; `subject` stays every subject, names included; the series stays among the titles (item 8), as Koha's `ti` holds `490` and `830`.
23. The index gains four word fields, `series`, `person`, `organization` and `meeting`, indexed and not stored. The schema change rebuilds the index on the next start ([search](search.md) item 11).
24. Outside this step: series added entries by name (`800` to `811`) are not imported as series relations yet ([MARC21 mapping](marc21-mapping.md) §1.2), so their names and titles are found only where another field holds them; the SRU and Z39.50 servers keep their attribute mapping.

### Audience, form and supplementary content (step b2)

25. **Audience** (`Público-alvo`) holds the target audience as written (`521`, as today) and the coded audience of the Work, each `bf:intendedAudience` of the `maudience` list (from `008/22` of a book), named in the interface's language: preschool, primary, pre-adolescent, adolescent, adult, specialized, general, juvenile. Koha's `aud:a` to `aud:j`. The coded value is indexed as `maudience:` and the code (`maudience:juv`), so it never meets a written audience of the same letters.
26. **Form and genre** (`Forma e gênero`) is the genre facet as it is ([facets](facets.md) item 1): the label of each `bf:genreForm`, which holds the forms read from `655` and from `008` of a book, among them fiction and the other literary forms (`008/33`, Koha's `fic:1`), biography and autobiography (`008/34` and `24-27`, Koha's `bio`), and the nature of the contents that is a genre (`24-27`, Koha's `ctype`). Non-fiction (Koha's `fic:0`) is not offered: `008/33` `0` names no genre, so it has no value to choose.
27. **Supplementary content** (`Conteúdo suplementar`) is a new facet, `supplement`: the code of each `bf:supplementaryContent` of the `msupplcont` list (bibliography and discography from `008/24-27`, index from `008/31`, and any the cataloguer chose), named in the interface's language. A supplementary content that is a link (`856` with second indicator `2`) is a resource, not a value of the list, and stays out.
28. The panel shows these three groups after language, with family counts and "N more…" as the others (item 14); the strip shows the supplementary content facet after audience. Their chips and filters are those of any facet: `f=audience:maudience:juv`, `f=genre:Fiction`, `f=supplement:bibliography`, OR inside a group (item 1). In every group, a chosen value the counts leave out still shows, checked, with 0 families, so the panel never drops a filter of the search shown.

Evidence for step b2 (items 25 to 28):

- `elzevir-app` (unit): `description::concept_codes` keeps one list and property, each code once; `search::document_of` puts the written audience before the coded ones, with their prefix, and passes the supplementary contents.
- `elzevir-search` (unit): coded audiences and supplementary contents are counted as facets, two audiences are either, and a supplementary content narrows them.
- `elzevir-web` (unit and `tests/staff_catalog.rs`): coded audiences and supplementary contents are named in English and Portuguese, a written audience stays as written, an unknown code stays a code; the panel shows the genre group with its chosen value.
- `elzevir-store` (`tests/advanced_fields.rs`): a fictional book with `008/22` `j`, `24` `b`, `31` `1`, `33` `1` and `34` `b` gives the juvenile audience, bibliography and index, fiction and biographies.

### Language of the original, shelving location and collection (step b3)

29. **Language of the original** (`Idioma original`) is a new facet, `original_language`: the code of each `bf:language` of the Work whose `bf:Language` names the part `original` (`041 $h`), named as the language facet names its codes. Koha's `language-original` index. The language facet keeps the languages of the text (`041 $a`).
30. **Shelving location** (`Localização`) is the facet `location`: the number of each Item's shelving place, distinct, named by the place's registered name. **Collection** (`Coleção`) is a new facet, `collection`: the number of each Item's collection, named the same way. A name that two branches use for different places is followed by the branch's name, so the two stay apart. Koha's `mc-loc` and `mc-ccode` limits, which name Koha codes; Elzevir's places are the registered rows a Koha switch maps those codes to ([MARC21 mapping](marc21-mapping.md) §1.4).
31. The panel shows language of the original after language, and shelving location and collection after branch; the strip shows the three after language and branch. A place or collection deleted from the registry since the Item was indexed is named by its number.

### Available now (step b4)

32. **Availability** (`Disponibilidade`) is a new facet, `availability`, with one value, `available`, named "Available now" (`Disponível agora`): an Instance has it while one of its Items can be lent now, the same rule the record page uses to show an Item as available (every status 0, not on loan, not in transit and not waiting on the hold shelf). An Instance with online access has it too: an electronic location that can be a link ([OPAC](../opac/search-and-record.md), items 23 and 24), because a reader can open it now. An Instance without either has no value, so the filter `f=availability:available` keeps the families with an Instance on the shelf or online. Koha's `limit=available`, which never finds a title that exists only online.
33. **The index follows circulation.** Triggers note, inside the command that writes them, the Instance of every Item whose loan, status, Instance, waiting hold or transfer changed; before the command commits, its handler turns each noted Instance into one reindex effect (`catalog.reindex_instance`) and empties the notes. So a checkout, a check-in, a waiting hold, a transfer, a status change or a Koha switch reindexes the Instance in the same transaction that changed it, whichever command wrote it, and a refused command leaves no note.
34. The panel shows availability first, before content; the strip shows it first as well. Its chip and filter are those of any facet.

### The OPAC (step b5, in two PRs: the search, then the panel)

35. **The OPAC's search reads the advanced search.** In the Catalog scope, `/search` reads the same parameters as the staff listing, with the same limits: the rows (item 6), the filters (`f=facet:value`, items 1 and 4), the year range (item 3) and `sort` (item 10). It keeps its own page number ([OPAC](../opac/search-and-record.md) item 2). One function reads the rows for both (item 11), told it is not the staff: a staff-only field (`barcode`, `inventory`, `record`) reads as `any`, so `in=record` typed into the address never finds an Instance by its number. Only the listing's facets filter the catalog (item 32 and [facets](facets.md) item 1). A deposit, digital collection or file format filter in the address is dropped there, because those are the Repository scope's, which reads the same advanced search with its own menus ([deposit](../repository/deposit.md), stage 5, items 6 and 22). Instances hidden from the OPAC are never found.
36. **A search without words lists.** Rows, filters or a range without text list the public Instances that pass them, sorted by title unless `sort` says otherwise, 20 a page. An order alone (`/search?sort=newest`) lists every public Instance in it, which is the "See all" of a Showcase of new titles ([page-builder.md](../interface/page-builder.md), item 33). With nothing asked, the page shows no list, as before.
37. **Chips above the results.** The OPAC has no facet strip, so above the results each row the box does not show, each filter and the range is a chip, named as the staff strip names it, whose link drops it and keeps the rest; "Clear" keeps only the box's text. "Previous" and "Next" carry the whole search. With nothing found, the page says that nothing matches the search.
38. **The panel** (second PR) is the staff panel (items 13 to 18) under the OPAC's header, in the OPAC's palette, wider than the reading column on a wide screen: the bar's filter icon, today disabled, opens it in the Catalog scope (`Alt+K`); elsewhere it leads to `/search?advanced=1`. The panel offers only the public fields and the groups of item 34 and subject (availability, content, carrier, language, language of the original, audience, form and genre, supplementary content, subject, branch, shelving location, collection) with the year range and the sort. Its live count is `GET /search/contagem`, the staff count's twin in the public scope, which needs no sign-in. The bar's form carries the rest of the search as hidden fields, so a new text keeps it (item 12). The answer with the result list alone (an HTMX request) carries no panel, so it counts no facet value; its chips and page links are those of the whole page. In the Repository scope the icon opens the Repository's panel ([deposit](../repository/deposit.md), stage 5, item 22).

### More filters (after the panel's review, 2026-12-06)

39. **Author** (`Autor`) is a new facet, `author`: the heading of each contributor of the Instance and its Work, whatever the agent's kind, in full. Koha's author facet (`au`, from `100`, `110`, `700` and `710`). A subject that is a name stays out: it is the subject facet's.
40. **Series** (`Série`) is a new facet, `series`: the title of each series the Work belongs to (item 21); an Instance with no series relation gives its series statement up to ` ; `, so the volume number does not split the series. Koha's series facet (`se`, from `440 $a` and `490 $a`).
41. The panel shows subject, author and series after supplementary content (item 14), and the strip after subject; both facets are of the listing ([facets](facets.md) item 1), so the staff and the OPAC filter by them alike. The schema change rebuilds the index on the next start ([search](search.md) item 11).

### Approximate and exact search (after the panel's review, 2026-12-06)

42. **Modes `approximate` and `exact`.** `approximate` (`Aproximada`) finds each word with up to one typing error in a word of 4 to 7 letters and up to two in a longer one (a swap of two letters is one error); a word of up to 3 letters is matched as typed. It compares the words without accents or case, in every word field: both as the index stores them (the stem) and whole, since an error at the end of a word stops its stem from being found and would count twice. `exact` (`Campo exato`) finds a record whose field holds exactly the text, compared without accents, case or punctuation, as `start` does: offered for `title`, `author`, `person`, `organization`, `meeting`, `subject`, `series`, `publisher` and `place`, where a field holds whole names or titles. In another field `exact` reads as `all`. The chip says "≈ text" for `approximate` and "exactly “text”" for `exact`. Koha: the `QueryFuzzy` preference (on by default) adds Zebra's `wrdl,fuzzy` to a keyword search, and `ti,ext` and `au,ext` are its exact title and author indexes (`C4::Search`); Elzevir offers both as row modes in the staff interface and the OPAC alike.
43. The index keeps, for each Instance, the folded whole value of each of those fields (the Instance's and the Work's titles, each contributor and subject heading, each series, each publisher and place), so `exact` is one term lookup. The schema change rebuilds the index on the next start ([search](search.md) item 11).

Evidence for items 42 and 43:

- `elzevir-app` (unit): `exact` fits the name and title fields and reads as `all` in another; `approximate` keeps the words.
- `elzevir-search` (unit): `exact` finds a whole title or name and not a part of it; `approximate` finds a word with one or two typing errors and not a short word with one.
- `elzevir-web` (`tests/staff_catalog.rs`): both modes show as chips, are kept in the panel's rows, and the form names the fields that take `exact`; an exact note row reads as words.

### Proof of part b (step b6)

44. Part b is proven like part a (item 19): a fictional catalog of 120 records with Items in a fictional branch, imported into the oracle and recorded from its OPAC, and the same queries run against Elzevir's index. They cover the name and series rows, audience, literary form and biography, supplementary content, language of the original, shelving location, collection, "available now" and the exact mode. The approximate mode has no counterpart to record: Koha's `QueryFuzzy` only adds `wrdl,fuzzy` to the relevance weighting of a keyword search, so it is not a separate search. `cargo bench -p elzevir --bench opac` gains a page with an approximate and an exact row, and the live count of a name row available now.

Evidence for items 39 to 41:

- `elzevir-app` (unit): `search::document_of` gives the series facet the series titles, or the statement cut before ` ; `, and nothing for a statement that is only a number.
- `elzevir-search` (unit): authors and series are counted by family, two authors are either, and a series narrows them.

Evidence for step b3 (items 29 to 31):

- `elzevir-app` (unit): `description::original_languages` keeps the language parts named `original`, each once, and leaves out the other parts.
- `elzevir-search` (unit): language of the original, shelving location and collection are counted as facets and narrow the search together.
- `elzevir-web` (unit): a place shared by name with another branch is followed by its branch, a place alone is not, a place no longer registered is its number, and a language of the original is named as a language.
- `elzevir-store` (`tests/advanced_fields.rs` and `tests/batch.rs`): a fictional record with `041 $a por $h eng` gives Portuguese as its language and English as its original; Items moved to a shelving place and a collection read both back, as the index's document does.

Evidence for step b4 (items 32 to 34):

- `elzevir-app` (unit): `search::document_of` marks an Instance available with one Item on the shelf, and not with its only Item on loan, in transit, waiting for a hold or damaged.
- `elzevir-search` (unit): the availability facet counts only the families with an available Instance, and its filter keeps them.
- `elzevir-web` (unit): the value is named "Available now" and "Disponível agora".
- `elzevir-store` (`tests/availability.rs`): a checkout, a check-in and a status change each leave one `catalog.reindex_instance` effect for the Item's Instance, the notes are empty after each command, and a refused checkout leaves no effect.

Evidence for step b5, the search (items 35 to 37):

- `elzevir-web` (unit, `facets`): a search's address starts at the staff listing or at the OPAC's search.
- `crates/elzevir/tests/opac_advanced.rs` over the fictional catalog of step a4: a title row, a language filter and a year range find what the staff's index search finds; rows and filters without words list; nothing asked lists nothing; a deposit filter typed into the address does not narrow the catalog; each chip drops itself and keeps the rest; the next page keeps the search; `in=record` reads as words and shows no chip of a staff field.

Evidence for step b5, the panel (item 38):

- `crates/elzevir/tests/opac_advanced.rs`: every OPAC page's bar links to `/search?advanced=1`, which opens the panel with the OPAC's address, count and bar, no staff field and the language group of the whole public catalog; after a search the panel is closed and the bar carries the later rows; `GET /search/contagem` answers without a sign-in, a group's own filters leaving its counts.
- Browser check on the fictional catalog (Playwright, not kept): screenshots on the desktop and at 390 px in `/mnt/project-files/elzevir-advanced-search/b5b/`.

Evidence for the panel's layout (item 14, revised twice on 2026-12-06: Paulo found the first OPAC panel cramped and plain, then asked for menus like the strip's instead of lists of checkboxes):

- `elzevir-web` (`tests/staff_catalog.rs`): a chosen subject shows checked in its menu; a group is a menu whose summary counts what is chosen; the years are in the footer with their badge; a group without values in the search is left out.
- Browser check on a fictional catalog with Items (Playwright, not kept): the staff and OPAC panels on the desktop, light and dark, with a menu open, and at 390 px, with no horizontal scroll and no script error; opening a second menu closes the first, and `Esc` closes the menu and leaves the panel open; screenshots in `/mnt/project-files/elzevir-advanced-search/panel-v3/`.

### Part c: staff extras (approved to start on 2026-12-06)

Part c comes in eight steps, one PR each: c1 (item status and acquisition date), c2 (call number and acquisition sorts), c3 (Koha's search and record addresses), c4 (saved searches), c5 (browse headings), c6 (spelling suggestion), c7 (the API) and c8 (oracle proof and benchmark).

#### Item status and acquisition date (step c1)

45. **Item status** (`Situação do exemplar`) is a new staff facet, `item_status`. Its values are the OPAC's item statuses ([search and record](../opac/search-and-record.md) item 7), without `available`, which is item 32's: `on_loan`, `in_transit`, `on_hold_shelf`, `lost`, `withdrawn`, `damaged`, `restricted` and `not_for_loan`. An Instance has a value while one of its Items has that status, so one Instance can have several. Each status counts on its own, as Koha's item search filters each one: a damaged Item on loan is both `on_loan` and `damaged`, though the OPAC shows it only as on loan. The panel shows the group after the catalog's groups, in the order above, and the strip has no menu for it. The facet is staff only, like the deposit facet: the OPAC ignores it in the address and never counts it. Koha: `catalogue/itemsearch.pl` (`onloan`, `itemlost`, `withdrawn`, `damaged`, `notforloan`), a separate page there and a panel group here.
45a. **How the Item came** (`Origem do exemplar`) is a staff facet too, `item_source`: `purchase`, `gift` and `exchange` ([gifts](../acquisitions/gifts.md), item 24). An Instance has a value while one of its Items came that way, and an Item whose origin is not known gives none, so the counts never pass a guess for a fact. The panel shows the group after the item status. The OPAC ignores it in the address and never counts it. The index is rewritten when an Item gets its origin and when its entry is corrected; the schema change rebuilds the index on the next start ([search](search.md) item 11). Koha has no such filter.
46. The index follows the statuses as it follows availability (item 33): the same triggers note the Instance, and the same reindex effect rewrites it.
47. **Acquisition date** (`acquired_from`, `acquired_to`, `YYYY-MM-DD`) keeps the families with an Item acquired in the range, ends included. One end alone means "from" or "until". An Item's date is its acquisition date (`952 $d` at the boundary) when it reads as a calendar date. A date that does not read, such as free text from an older system, takes part in no range. A start after the end swaps the two. Staff only, beside the years in the panel's footer, with its own chip and badge. Koha: the `acqdate` index (`952 $d`, `Date-of-acquisition`).
48. The index keeps each Item's date as a number (`20250324`) in a multi-valued field, so a range is one query.

Evidence for step c1 (items 45 to 48):

- `elzevir-app` (unit): `ItemView::statuses` gives each status of an Item, a damaged Item on loan both; `search::document_of` keeps every status of the Items once, in the panel's order, and the acquisition days that read; `acquisition_day` reads only calendar dates written `YYYY-MM-DD` (not 29 February 2025, a month 13 or free text); `DayRange::parse` swaps the ends and ignores an end that does not read.
- `elzevir-search` (unit): the staff count the status facet and the OPAC does not; two statuses are alternatives; the OPAC ignores the status filter and the acquisition range; a range keeps an Instance with any Item in it, ends included, either end alone.
- `elzevir-store` (`tests/advanced_fields.rs`): an imported Item damaged and withdrawn, another lost, give `lost`, `withdrawn` and `damaged`; the free-text acquisition date reads as none.
- `elzevir-web` (`tests/staff_catalog.rs`): the status filter's chip names the status, the range's chip reads its ends in order, the panel checks the chosen status and holds the dates, the search form keeps the range, and an impossible date is left out.
- `elzevir` (`tests/advanced_filters.rs`): on the part b catalog, `item_status:on_loan` finds exactly the Instances with an Item lent, and a check-in takes an Instance out after the next index batch; (`tests/opac_advanced.rs`): the OPAC lists the same with or without a status filter and an acquisition range, shows no chip for them, and has no status group.
- Browser check on a fictional catalog with Items (Playwright, not kept): the staff panel on the desktop, light and dark, with the status menu open, and at 390 px with the dates wrapping, no horizontal scroll and no script error; the range's chip writes the days as the language does (`01/01/2021–31/12/2024` in Portuguese); screenshots in `/mnt/project-files/elzevir-advanced-search/c1/`.

#### Call number and acquisition sorts (step c2)

49. Four more orders, staff only: `call-number` and `call-number-desc` (the shelf key of the call number of the first Item that has one, as the inventory reads call numbers, with Dewey numbers in numeric order), and `acquired` and `acquired-desc` (by the oldest Item's acquisition date ascending, by the newest one descending). Instances without the value come last both ways. Ties keep the Instance order (item 10). Koha: `call_number_asc` and `call_number_dsc` (`1=8007`, `cn-sort`) and `acqdate_asc` and `acqdate_dsc` (`1=32`) in `resort_form.inc` and `C4::Search::getRecords`.
50. The OPAC ignores the four in its address and keeps its default order. Its panel does not offer them, and the index answers a public search that names one in the default order.

Evidence for step c2 (items 49 and 50):

- `elzevir-app` (unit): `search::document_of` keeps the shelf key of the first Item with a call number, and none without one.
- `elzevir-search` (unit): Dewey call numbers come in shelf order (`82` before `869.1` before `869.3`) and reversed, by the oldest acquisition ascending and the newest one descending, ties in Instance order and Instances without the value last both ways; a public search that names one of the four keeps its default order.
- `elzevir-web` (`tests/staff_catalog.rs`): the staff panel offers the four orders and keeps the one chosen.
- `elzevir` (`tests/opac_advanced.rs`): the OPAC lists the same with `sort=call-number`, keeps no such order in its links and does not offer it in its panel.

#### Koha's search and record addresses (step c3)

51. A library that switches from Koha keeps its bookmarks, printed QR codes and links from other sites. `GET /cgi-bin/koha/opac-search.pl` answers `303 See Other` to `/search` with the equivalent search:
   - `idx` and `q` become rows in order, and `op` the operators. The indexes map to fields: `kw` (or none) is any field, `ti` title, `au` author, `pn` person, `cpn` organization, `cfn` meeting, `se` series, `su` subject, `pb` publisher, `pl` place, `nt` note, `nb`, `ns` and `ident` identifier, `callnum` call number, `bc` barcode.
   - The suffix `,phr` becomes the phrase mode, `,ext` exact and `,wrdl` all words. An unknown index is any field.
   - `limit` becomes filters: `ln,rtrn` language, `language-original` original language, `aud` audience, `fic` and `bio` genre and form, `ctype` supplementary content, `mc-loc`, `mc-ccode` and `branch` (also `holdingbranch`, `homebranch`) the location, collection and branch of the switch's Koha codes, and `available` availability. A `limit` without an equivalent (such as `mc-itype`, since Elzevir has no item types) is dropped.
   - `limit-yr` (`1990`, `1990-2000`, `-2000`, `1990-`) becomes the years, and `sort_by` the order: `pubdate_dsc` is `date`, `title_az` is `title`, `relevance` is relevance, and so on. An order with no OPAC equivalent is dropped.
   - The result is the OPAC's search, so a staff-only field or filter never reaches it.
52. `GET /cgi-bin/koha/opac-detail.pl?biblionumber=N` (also `opac-MARCdetail.pl` and `opac-ISBDdetail.pl`) answers `303` to the record page of the Instance the switch brought from that biblionumber. A number the switch did not bring answers `404` with the OPAC's not-found page. Staff addresses (`/cgi-bin/koha/catalogue/detail.pl`, `catalogue/search.pl`) do the same for a signed-in staff member, towards the staff catalog.
53. The translation is one pure function from Koha's parameters to Elzevir's, shared by step c4's switch.

Evidence for step c3 (items 51 to 53):

- `elzevir-app` (unit, `koha_addresses`): each of the 59 recorded Koha OPAC searches of parts a and b that is one Koha address (`tools/advanced-search-recorder/queries.tsv` and `queries-b.tsv`) becomes the Elzevir search recorded beside it, a location code becoming every place it was imported as; an empty operand is skipped with its operator kept in place, as Koha's `buildQuery` does; item types, `fic:0`, unknown codes, `nolimit` values and popularity are dropped; `limit-yr` in its four forms and the `yr,st-numeric` limit of Koha's next pages become years; a barcode row and the call number and acquisition orders reach only the staff.
- `elzevir` (`tests/koha_addresses.rs`): over two fictional records switched with their `biblionumber`, the OPAC's three record addresses lead to the record, an unknown or missing number is the not-found page, the staff's addresses ask for a sign-in, and a search address with a location code and an item type leads to a search that lists only the record at that location.
- `elzevir-web` (`tests/staff_catalog.rs`): a signed-in staff member's `catalogue/search.pl` address leads to the staff listing with a barcode row, a phrase row and the acquisition order; an unknown `biblionumber` is not found.

#### Saved searches (step c4)

54. **Save search** (`Salvar busca`) is a menu in the panel's footer. It saves the search shown, as the address has it, under a name: up to 100 characters, unique without regard to case. The saved form is the search's address parameters (rows, filters, years, acquisition dates, order), printable ASCII as the listing writes them, up to 2,000 characters. Saved searches belong to the library, like saved lists ([batch](batch.md) item 18). A staff member with cataloguing permission saves, updates, renames and deletes them; every staff member uses them. Deleting asks first. A refused change returns to the search shown with the menu open and the reason under the name.
55. The strip's saved menu (`Salvos`) has two parts, Lists and Searches, each in name order with case and accents aside. Choosing a search opens the listing with its parameters and the panel open, marked as opened from it (`saved=N`, which the panel keeps while it searches again). The menu is then titled by its name, and the panel's menu offers to update it with the search shown, rename it, delete it, or save the search shown as a new one.
56. Persistence: a migration with the table `saved_searches`, written only through the command `catalog.change_saved_search` (create, rename, replace, delete), recorded in `audit_log`. It does not count as touching a record.
57. Koha switch: each row of Koha's `search_filters` with `staff_client` becomes a saved search, its `query` (`operators`, `operands`, `indexes`) and `limits` read as the address `idx`, `q`, `op` and `limit` by item 53's translation, as Koha's `edit_filter` reads them back. The oracle copy has none (`SavedSearchFilters` is off), so the switch is proven with fictional rows. Rows that are only for the OPAC are reported and skipped: the OPAC has no saved searches. So are rows shown nowhere, without a name, or whose JSON is not Koha's. A name past 100 characters is cut and reported; a name already saved (from an earlier run or another filter, case aside) is reported and not brought again.

Evidence for step c4, the saved searches (items 54 to 56):

- `elzevir-app` (unit, `saved_searches`): names are trimmed and refused empty, past 100 characters or with a control character; parameters are refused empty, past 2,000 characters or outside printable ASCII.
- `elzevir-store` (`tests/saved_searches.rs`): a search is created, updated, renamed (to its own name in other letters too) and deleted, listed in name order with accents aside, each change in `audit_log` and none in `audit_entities`; a name taken in other letters, a bad name or parameters, and an unknown search are refused.
- `elzevir-web` (`tests/staff_catalog.rs`): the strip's menu links each saved search with the panel open; opened from one, the menu is titled by it and a cataloguer's panel offers update, rename, delete and save as new; someone who only reads opens saved searches but cannot save; a save returns to the listing opened from the new search, a refusal to the search shown with the reason; a missing or wrong token, a reader, a signed-out request, an unknown action or an update without the saved search are refused.
- Screenshots (fictional catalog, pt-BR, desktop light and dark and a phone): `elzevir-advanced-search/c4/` in the project files.

Evidence for step c4, the switch (item 57):

- `elzevir-app` (unit, `koha_migration::search_filters`): a staff filter becomes the search its address is, its location and branch codes as the places they became; OPAC-only, hidden, nameless and unreadable filters (bad JSON, a number for a text) are left out by reason; a long name is cut to 100 characters.
- `elzevir` (`tests/cli.rs`): the switch of a fictional dump with four filters brings one saved search with its title row, its branch and "available now" (the item type has no filter), reports the OPAC-only and the unreadable filter, and does not bring a second filter whose name differs only in case.

#### Browse headings (step c5)

58. **Browse** (`Navegar`) is a mode of row 1 for `title`, `author`, `subject` and `series`. Instead of searching, it lists the field's headings in alphabetical order from the typed text, 20 per page, each with how many Instances carry it. "Previous" and "Next" move along the list. Choosing a heading searches that field in the exact mode (item 42). Headings compare without accents, case or punctuation, as the exact mode does, and show in the form most Instances use. Koha: `scan=1` in `catalogue/search.pl` and `C4::Search::getRecords` (Zebra scan with each term's occurrences).
59. The index keeps each heading in a term field after its field's name, so a page is a walk along the sorted terms from the typed key.

Browsing lists the headings of the whole catalog the viewer may see: the OPAC skips the headings only hidden records carry, and filters do not narrow the list. The filters, years and order in force go with the search that a heading opens, so they apply there. "Previous" near the start shows the first page whole. Without text, browsing starts at the first heading. The mode is offered on row 1 only, in the staff listing and in the OPAC's Catalog scope; elsewhere a browse row searches its words.

Evidence for step c5 (items 58 and 59):

- `elzevir-app` (unit, `browse`): only row 1 browses, only on the four fields, from its text or from the key a "Next" or "Previous" link carries; a key past 1,024 bytes is ignored.
- `elzevir-search` (unit, `browse`): headings fold accents, case and spacing into one key, show in the form most Instances use, and count their Instances; pages of 20 go forward and back by key; the field's headings stay apart from another field's; a removed Instance leaves no heading and a hidden one shows to the staff only.
- `elzevir-web` (`tests/staff_catalog.rs`): the staff page lists the headings, each opening the exact search with the filters in force; "Previous" and "Next" keep the browse and carry the key; only row 1 offers the mode.
- `elzevir` (`tests/opac_advanced.rs`, fictional catalog of step a4): each subject heading counts exactly what its exact search finds; title pages go forward and back, and the typed text starts the page.
- Screenshots (fictional catalog, pt-BR, desktop light and dark and a phone): `elzevir-advanced-search/c5/` in the project files.

#### Spelling suggestion (step c6)

60. When a search with words finds no family, the list says "Did you mean …?" with a corrected search. Each word that the index does not hold is replaced by the index word within the approximate mode's distance (item 42) with the fewest typing errors and, among those, the one that most Instances carry. The suggestion shows only when the corrected search finds something. This works in the staff listing and the OPAC, and in each row's field. Koha's `OPACdidyoumean` suggests authorities, not spellings, so this is new (search is a room-for-improvement area).

The index keeps each word of each searched field folded, as the exact mode folds it, with the lower-case form records write it in, so the suggestion keeps accents ("educasao" becomes "educação"). A word the field holds in any case or accent is kept, as are words of three letters or fewer, words with digits, and the rows in the approximate, exact or browse mode or on a field of codes. Of the words within reach, the one with the fewest errors wins, then the one most records hold, then the first in alphabetical order. The suggestion keeps the filters, ranges and order in force.

Evidence for step c6 (item 60):

- `elzevir-search` (unit, `spelling`): a word the field does not hold becomes the nearest one most records hold, in its written form; a held word in any case or accent stays; each field has its own words and the search box all of them; short words, words with digits, code fields and words out of reach stay.
- `elzevir-app` (unit, `spelling`): each row's unknown words are replaced in its own field; nothing is offered when no word changed or the corrected search finds nothing; approximate, exact, browse and code rows keep their text.
- `elzevir-web` (`tests/staff_catalog.rs`): the staff listing offers the corrected search, filters kept, and offers nothing when the search finds something. A search that finds nothing says so: the Portuguese plural rule puts 0 with 1, so the count and the strip's families had read "Um registro encontrado" and "Uma família" for none.
- Screenshots (fictional catalog, pt-BR, desktop light and dark and a phone): `elzevir-advanced-search/c6/` in the project files.
- `elzevir` (`tests/opac_advanced.rs`, fictional catalog of step a4): a typing error in the box and one in an author row are corrected, each corrected search finds records, and a search with nothing near or with results offers nothing.

#### The API (step c7)

61. `GET /api/v1/search` accepts the OPAC's advanced parameters (rows, modes, operators, filters, years, order), with the same limits and the same answer, and the OpenAPI contract in [api](../opac/api.md) names them. The API never accepts a staff-only field, filter or order.

Evidence for step c7 (item 61):

- `elzevir` (`tests/opac_advanced.rs`, fictional catalog of step a4): the API finds, page after page, the Instances Koha found for the recorded rows, filters and year ranges; title order lists the first page as the OPAC does; the staff's item status filter, acquisition range, call number order and record field change nothing.
- The OpenAPI document names every parameter; `elzevir-web` (`tests/opac.rs`) still checks the answers against it.

#### Proof of part c (step c8)

62. Part c is proven like part b (item 44), on a fictional catalog with Items in the oracle. The recording covers acquisition date ranges and the two acquisition orders from Koha's search (asked through the OPAC, which runs the same `C4::Search` as the staff search without a sign-in), call number order, item statuses compared with `itemsearch.pl`, and the redirects of step c3 replayed from recorded Koha OPAC addresses. The OPAC bench gains a status filter, an acquisition range, a call number order and a browse page.

Evidence for step c8, the bench (item 62):

- `cargo bench -p elzevir --bench opac` on 200,000 records (a 4-core cloud machine, the catalog of steps a4 and b6), p50 and p95: item status filter 2.84 and 5.54 ms; acquisition range 18.79 and 23.58 ms; call number order 14.50 and 536 ms; staff browse page of authors 3.52 and 4.22 ms; OPAC browse page of subjects 19.84 and 24.08 ms; OPAC misspelt search with its suggestion 1.93 and 2.98 ms; API rows with a filter and an order 0.70 and 1.16 ms. The call number order's tail is the plain search page's (p95 531 ms in the same run): the bench's 15 Hubs of 1,000 Works each, not the order. The earlier measures did not move (live count p95 4.56 ms, year range p95 33.82 ms, plain search p95 3.03 ms).
- The browse and spelling terms cost indexing about 5% of its time (254 s without them, 268 s with them, for 200,000 records) and 21% of the index's size (118 to 143 MB).
- As in step b6, the work list page was measured once, not 2,000 times: on this machine it runs past 40 minutes, and that measure is not this task's.

Evidence for step c8, the proof (item 62):

- `crates/elzevir/tests/advanced_extras.rs` imports the fictional catalog of `tools/advanced-search-recorder/fictional_c.py` (`crates/elzevir/tests/data/advanced-search-fictional-c.mrc`: 80 records, 108 Items in the branch `FICB`, each Item acquired on a different day between 1988 and 2026, most with a Dewey call number, some lost, damaged, withdrawn, restricted, not for loan or lent through `952 $q`), lends each Item with `952 $q` through a checkout, and runs the 22 queries of `tools/advanced-search-recorder/queries-c.tsv` against `crates/elzevir/tests/data/koha-advanced-extras.tsv`, recorded from Koha 26.05.05 on 2026-12-07 by `record_c.pl`. **15 of the 22 find exactly what Koha finds**: the acquisition ranges with one end and with words, the six item statuses and two of them together (Koha's `C4::Items::SearchItems` with the filters `catalogue/itemsearch.pl` builds), and the five Koha OPAC addresses of step c3 (title with `title_az`, author with a branch, a phrase with `limit-yr`, a subject with an item type and `pubdate_dsc`, two rows with `or`), each replayed through `koha_search` into the OPAC's search.
- The other 7 differ as items 47 and 49 say, and the test checks each rule over the file rather than listing the records:
  - Koha asks for the two ends of a range (`acqdate,ge` and `acqdate,le`) as two limits, and an Item for each can be a different Item. So Koha also finds the 4 records (8 for a range of one day) with an Item before the range and another after it. Elzevir asks for one Item inside the range.
  - Koha sorts by acquisition with the date of a record's first Item (Zebra's sort register keeps the first value), both ways. Elzevir sorts by the oldest Item going up and by the newest going down. The test checks that Koha's three recorded orders are exactly the first Item's date and Elzevir's exactly the oldest or newest, over all 80 records and over a range.
  - By call number, the 73 records with one come in exactly Koha's order both ways (Koha's `cn_sort` for Dewey and Elzevir's shelf key agree). Koha lists the 7 records without a call number first going up and last going down, as an empty key; Elzevir lists them last both ways, in Instance order.
- How Koha was asked: the acquisition range as `limit=acqdate,ge,st-date-normalized:YYYY-MM-DD` (and `le`), the orders as `sort_by=acqdate_asc`, `acqdate_dsc`, `call_number_asc` and `call_number_dsc`, all within `limit=branch:FICB`. The oracle copy was backed up first and left as it was: the records, the branch, the item type and their queue rows were removed and the counters set back. Koha's own log keeps 188 entries of the import and deletion.

#### The fields of the last search (evolution roadmap, `W4-12`)

64. **Each staff account keeps the last combination of fields it searched by**: the operator, the field and the mode of each row that had text, and the order asked for. **The words, the filters and the ranges are never kept**, so nothing tells what a person looked for. The plain search box and the mode `browse` combine nothing and leave what is stored alone. The table is `staff_search_combinations`, one row for each account, apart from `staff_preferences`: that row carries the revision that guards a form, and a search must not make an open form stale.
65. It is stored when a search answers and the combination differs from the stored one. A search opened by its saved name, a later page, and a page fetched ahead of a click store nothing. The answer does not wait for the writing, and a failed writing does not fail the search. The change is in `audit_log` by its kind and belongs to no History, because nobody asked for it as an act.
66. **It is offered, not imposed.** When the panel searches nothing yet, its foot has the link "Use the fields of my last search: Title, Author". It opens the panel with those rows, waiting for their text, and that order. Without it the panel starts as it always did, so the box never searches in a field nobody chose. The link works without script.
67. The combination belongs to the account and follows it to any computer. After the sign-out nothing of it stays in the browser, and no other account sees it. "Back to the standard", on [My preferences](../interface/account-preferences.md), forgets it.

Koha: `EnableSearchHistory` keeps the searches of each account, with their words, and is off by default. It is not carried over: staff save by name the searches they want to repeat (item 54).

Tests: `elzevir-app` (`search_combination`: what is kept, what is not, forms of another version), `elzevir-store` (`tests/staff_preferences.rs`: kept across a restart, replaced, forgotten, in nobody's History), `elzevir` (`tests/entries/last_fields.rs`: through the server, with two accounts).

#### A million records (the phase 9 check, 2026-12-14)

63. The goal of the task, p95 under 50 ms per page on 1 million records with OR groups and ranges, is measured on the reference machine (the oracle VM, 12 cores, 27 GB) with `cargo bench -p elzevir --bench opac` and its default million records, in a kept catalog (`ELZEVIR_BENCH_DIR`), after one run that leaves SQLite's statistics (`PRAGMA optimize` when the writer stops), as a server that has run before has them.

Evidence for the million records (item 63):

- The bench's catalog repeated the export's 15 uniform titles, so 15 Hubs held 5,000 Works each in a million records, and a page that showed one loaded the whole family: that was the tail of 600 to 800 ms of items 20 and 44, not the search. Each copy now numbers its uniform titles (`numbered_copies`), so each expresses a Hub of its own, as in a real catalog.
- Before the fixes, two runs: everything under the goal (search p95 4.1 ms, advanced page 9.2 ms, live count 10.8 ms, approximate and exact rows 9.7 ms) except the year range with two languages (p95 63.5 ms), the acquisition range (55.6 ms), the OPAC browse page of subjects (63.1 ms), and two pages of other tasks: the filtered page of task 2.10 (98.2 ms) and the work list "Imported today" (103 ms in the first run, 457 ms in the second).
- The four searches spent their time counting facets: a query that matches most of the catalog gives the facet collector nearly every document, and a filtered facet is counted again without its filters (item 2), which for the filtered page is the whole catalog again. Three changes:
  - The collector reads a block of documents column by column (`collect_block`), so a column's index stays in the cache and a column with at most one value per document finds the block's rows in one pass.
  - The whole catalog's counts, every value of every facet, are kept per scope until the next commit; before, only the staff's, and only the 20 values shown. A filtered facet whose other filters leave a plain search takes them from there.
  - A filtered facet counted again counts only itself, not every facet.
- "Imported today" read its 2,000 commands well until SQLite had statistics; then it scanned every Work and Instance entry of `audit_entities` and joined the commands to it. A `CROSS JOIN` keeps the commands as the outer loop: on 200,000 records, 150 ms down to 8 ms for the query.
- After the fixes, two runs on the same catalog, p50 and p95 of the second (the first was the same, apart from a cold disk on its first pages): year range with two languages 9.39 and 29.93 ms; acquisition range 30.41 and 36.39 ms; OPAC browse page of subjects 6.22 and 11.70 ms; filtered page 12.77 and 34.67 ms; work list page 7.83 and 8.71 ms; advanced page 6.22 and 8.89 ms; live count 1.90 and 4.70 ms; search 2.19 and 3.71 ms (first run). Every measure of the bench has its p95 under 50 ms. On the 4-core container, with 200,000 records, the filtered page went from p50 51 to 21 ms, the year range from 34 to 18 ms, and the browse page of subjects from 23 to 4 ms.

## 2. Origin in Koha

`catalogue/search.pl` with `advsearch.tt` (rows of `idx`, `q` and `op`), `search_indexes.inc` (the indexes), `resort_form.inc` (sort), and `C4::Search::buildQuery` or `Koha::SearchEngine::Elasticsearch::QueryBuilder::build_query_compat`, which joins the rows into one query string and the limits with `AND`, OR-ing the values of one limit field (`_join_queries`), and reads `yr,st-numeric` as a year or a range (`_fix_limit_special_cases`). The oracle runs Zebra.

`limit=available` is read by `C4::Search::buildQuery` as `(not-onloan-count,st-numeric >= 1) and (lost,st-numeric=0)`: a record with an Item not on loan and an Item not lost, which need not be the same Item, and which leaves damaged, withdrawn, not-for-loan, in-transit and waiting Items in. Elzevir keeps the rule the record page shows (item 32), so a family it calls available has an Item a patron can take now. Step b6 found exactly this difference (§3).

## 3. Parity

`livre` (search and interface). Evidence for step a1:

- `elzevir-app::search` (unit): parsing the range (open ends, swapped ends, out-of-range years, non-digits).
- `elzevir-search` (unit): two values of one facet return the union; values of two facets the intersection; a facet's counts leave out its own filters and keep the others; the range keeps both ends and drops Instances without a year; the range narrows the facets.
- `elzevir-web` (unit and `tests/staff_catalog.rs`): the range from the URL, its chip and hidden fields, the next page's link, and an active value's sibling still linked to add an OR.

Evidence for step a2, rows:

- `elzevir-app::advanced_search` (unit): rows joined top to bottom with `and`, `or` and `not`; empty rows skipped; a leading `not`; unknown names read as defaults; a mode that does not fit its field; staff-only fields outside the staff; a classification prefix; text trimmed and cut; the rows written back to the address.
- `elzevir-search` (unit): author, subject, title, place and classification rows against an index, with `or`, `not`, a leading `not`, and "starts with" over accents, case and punctuation.
- `elzevir-web` (unit and `tests/staff_catalog.rs`): each row the box does not show is a chip that drops its row; the form and every filter link keep the rows; the box shows row 1's text.

Evidence for step a2, sort:

- `elzevir-app::search` (unit): each order read by name, an unknown name ignored, and the default (relevance with words or rows, title without).
- `elzevir-search` (unit): every order on an index, with accents, case and punctuation ignored by the title key, ties in Instance order both ways, Instances without an author or a year last both ways, and a later page in the same order.
- `elzevir-web` (`tests/staff_catalog.rs`): the order kept by the form and the links; an unknown order not carried.

Evidence for step a3, the panel without script:

- `elzevir-web` (`tests/staff_catalog.rs`): the panel holds the search shown (row 1 from the box, later rows with their operators, an empty third row, checked values, a filter without a group kept hidden, the range and the sort), opens with `advanced=1` and is closed otherwise; "Close" keeps the search and "Clear" empties it.
- `elzevir-web` (`tests/staff_login.rs` and the bar's unit test): the bar's filter icon leads to the panel with `Alt+K`, and no scope takes `K`.

Evidence for step a3, the panel's one state (items 14 to 16):

- `elzevir-web` (`tests/staff_catalog.rs`): `GET /equipe/acervo/contagem` answers the family total, its text and the value counts of the parameters given, and refuses without a session; the panel carries what its script needs (the row limit, the fields of each kind, the chips' messages, a later row's template, "+ Add row" and the preview hidden without script) and the strip carries the note that the list is from the previous search, with a button that sends the panel.
- Browser check on a fictional catalog (Playwright, not kept): a checked value adds its chip at once and the counts follow from the server; "+ Add row" up to 8; the preview reads `((A or B) and C) not D`; a later row's chip removes it and numbers the rows below again; the range's chip empties both years; `Esc` keeps the state and the strip says the list is old; `Enter` in the box sends the whole state, without empty fields in the address.

Evidence for a group's longer list (item 14):

- `elzevir-web` (unit, `advanced_panel`): a group shows its five values with most families and a chosen value wherever it ranks, and lists the rest.
- Browser check on a fictional catalog with eleven languages (Playwright, not kept): "6 more…" opens the list with its filter box focused; "ital" leaves Italian; `Enter` there does not search; checking it adds its chip and the group's badge counts two.

Evidence for step a3, the single box and the phone sheet (items 12, 14 and 18):

- `elzevir-web` (`tests/staff_catalog.rs`): the catalog has no search row of its own; the header is asked for with the search shown, and arrives holding row 1's text, naming its field ("in Author") when it is not `any`, and carrying the rest as hidden fields; `/equipe/busca` in the Catalog scope keeps the rest of the search, and a plain search stays plain; without script the plain header holds the same; the phone sheet's groups carry the number chosen and its button the family count, also in the live count's answer.
- Browser check on a fictional catalog (Playwright, not kept): typing in the bar types row 1 and `Enter` there sends the whole state; the bar stops naming the field when row 1 goes back to `any`; at 390 px the open panel covers the screen, its groups start folded with their badges, and "Show N families" stays at the bottom.

Evidence for step a4, the proof:

- `crates/elzevir/tests/advanced_search.rs` imports the fictional catalog (`crates/elzevir/tests/data/advanced-search-fictional.mrc`) and runs the 30 queries of `tools/advanced-search-recorder/queries.tsv` against `crates/elzevir/tests/data/koha-advanced-search.tsv`, recorded from Koha 26.05.05 on 2026-12-06. **29 of the 30 find exactly what Koha finds.** The one difference is listed in the test: `marés` not in subject `navegação` also finds the 16 records published by "Edições Maré", because Elzevir's Portuguese stemmer joins `marés` and `maré` and Zebra does not ([search](search.md) §4).
- How Koha was asked: the OPAC's advanced search (`idx`, `q`, `op`, `limit`, `limit-yr`), in RSS. Zebra joins two values of one limit with AND, so "two languages" is two searches whose hits are joined, which is what Elzevir's OR inside a group means (item 1). The oracle's OPAC finds nothing by `Dewey-classification`, so the classification row was left for part b; ISBNs are given without hyphens, as Koha's `nb` index needs.
- `crates/elzevir/tests/advanced_filters.rs` (step b6, item 44) imports the fictional catalog of `tools/advanced-search-recorder/fictional_b.py` (`crates/elzevir/tests/data/advanced-search-fictional-b.mrc`), with its codes named and each Item with `952 $q` lent through a checkout. It runs the 33 queries of `tools/advanced-search-recorder/queries-b.tsv` against `crates/elzevir/tests/data/koha-advanced-filters.tsv`, recorded from Koha 26.05.05 on 2026-12-06. **30 of the 33 find exactly what Koha finds**, including the exact title and author rows. The three differences are the "available now" queries, listed in the test: Koha also finds 35 records (7 with the name row, 11 with location and years) that have no Item on the shelf. In 33 of them an Item is damaged, withdrawn or not for loan, which Koha counts as available. In the other 2, one Item is on loan and the other lost, and Koha's two conditions are met by different Items. A check over the file confirmed Koha's set is exactly "an Item not on loan and an Item not lost" (§2). The oracle copy was left as it was: the branch, item type, records and their queue rows were removed. Koha's own log keeps the 283 deletion entries.
- The whole-catalog "available" query was asked within the fictional branch (`limit=branch:FICB`), because paging through the oracle's 18,919 records took too long; the fictional records are all in that branch.
- `cargo bench -p elzevir --bench opac` on 200,000 records (step b6, same machine and catalog as step a4): the live count of an approximate and an exact title row p50 0.67 ms, p95 1.69 ms; the live count of a name row available now p50 0.66 ms, p95 1.56 ms; the page with the approximate and exact rows p50 11.90 ms, p95 827 ms. As in step a4, the page's tail is the bench's 15 Hubs of 1,000 Works each, not the search, which the counts show. The earlier measures did not move (live count p95 3.96 ms, year range p95 32.43 ms). The run measured only the advanced search: on this machine the work list page of the full bench ran past 40 minutes, and that measure is not this task's.
- `cargo bench -p elzevir --bench opac` on 200,000 records (`ELZEVIR_BENCH_RECORDS=200000`, a 4-core cloud machine): live count p50 1.89 ms, p95 4.70 ms; year range with two languages p50 18.56 ms, p95 44.22 ms; advanced page with three `or` rows p50 18.69 ms, p95 695 ms. The slow tail is not the search: the bench repeats the 200-record export 1,000 times, so 15 Hubs hold 1,000 Works each, and a page that shows one of them loads the whole family. The plain search page has the same tail on this catalog (p50 17.26 ms, p95 595 ms), and the live count, which runs the same query without loading families, stays under 5 ms.

Evidence for step b1, names and series (items 21 to 24):

- `elzevir-app` (unit): `description::series_titles` reads only the relations of relationship `series`, with part numbers and names, and skips one without a main title; `search::document_of` sends persons and families, organizations and meetings, as contributors and as subjects, to their fields, and the series statement and titles to `series` and to the titles.
- `elzevir-search` (unit): each name row and the series row find only their own field (a title is not a series, a contributor kept only as author is not a person), with the `phrase` and `any` modes.
- `elzevir-store` (`tests/advanced_fields.rs`): a fictional record with `100`, `490`, `600` (person and family), `610`, `650`, `710`, `711` and `830` fills the four fields.
- The oracle proof of these fields is step b6's (§3).

## 4. Edge cases

1. A facet with every one of its values chosen equals no filter on it, except for families with no value for that facet, which it leaves out.
2. A range with only invalid ends is no range.
3. Removing the last value of a facet leaves its other filters' facets as they were.
4. Rows that are only the search box (row 1, `any`, `all`) run as the box, with its code scanning ([barcode scanning](barcode-scan.md)); any other rows search without scanning, as filters do.
5. Removing row 1's chip empties the box and keeps the later rows; removing a later row numbers the rows below it again.
6. Outside the staff (part b), a staff-only field reads as `any`.
7. `relevance` without words or rows gives every hit the same score, so it lists in Instance order.

## 5. Deviations

None (area with discretion). "Available now" is stricter than Koha's `limit=available` (§2). An acquisition range holds for one Item, and the acquisition orders read the oldest or newest Item rather than the first; records without a call number come last both ways (item 62).
