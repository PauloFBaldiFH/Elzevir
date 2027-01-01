# Listing facets and filters

> Status: task 2.10, parts a (index and application), b (listing strip), and c (worklists). Based on [doc 03](../../architecture/03-reconstruction-strategy.md) (Phase 2 table, row 2.10), [interface](../../UI_BIBFRAME_INTERACTION_SPEC.md) §20 item 8, [search](search.md), and [listing](listing.md).

## 1. Behavior

### Facets

1. These facets, each with a stable name in the URL:

   | Facet | Name | Value in the index |
   |---|---|---|
   | Branch | `branch` | home branch number for each item of the Instance, with no duplicates |
   | Content | `content` | content name (`bf:content`) given by the description |
   | Carrier | `carrier` | carrier name (`bf:carrier`) |
   | Genre | `genre` | label of each `bf:genreForm` of the Work (LCGFT label for an IRI, complete BIBFRAME item 12) |
   | Audience | `audience` | target audience as written (`521`), in full, and `maudience:` followed by the code of each `bf:intendedAudience` of the `maudience` list (`008/22`; [advanced search](advanced-search.md) item 25) |
   | Supplementary content | `supplement` | code of each `bf:supplementaryContent` of the `msupplcont` list (`008/24-27` and `31`; advanced search item 27) |
   | Language | `language` | code of each language of the Work |
   | Language of the original | `original_language` | code of each language of the Work whose part is `original` (`041 $h`; [advanced search](advanced-search.md) item 29) |
   | Shelving location | `location` | number of each Item's shelving place, with no duplicates (advanced search item 30) |
   | Collection | `collection` | number of each Item's collection, with no duplicates (advanced search item 30) |
   | Availability | `availability` | `available` while one Item of the Instance can be lent now (advanced search items 32 and 33) |
   | Subject | `subject` | heading of each Work subject, in full |
   | Author | `author` | heading of each contributor, in full ([advanced search](advanced-search.md) item 39) |
   | Series | `series` | title of each series of the Work, or else the series statement up to ` ; ` (advanced search item 40) |
   | Year | `year` | first four consecutive digits in the publication date, from `1000` to `2999` |

   There is no item type facet because Elzevir has no item type (Paulo, 2026-11-15).
2. **Each facet counts families rather than records.** A family is a Hub with its Works or a Work without a Hub, as in the listing. A family with three Instances in Portuguese counts as 1 for `language=por`. The total of matching families is also returned. A value a record carries more than once counts once for its family: a person with two roles in a Work is one author of it (Paulo, 2026-12-18; until then a family with a single Instance counted once for each time the heading was written).
2a. **The OPAC calls them works** (finding B-12 of the operation audit). The public's list shows each edition as a line, and its filters count families, so "13 results" stood beside "4 families". The OPAC's panel says "4 works", and that the numbers count works while the list shows each edition. The staff's listing shows families and keeps the word.
3. Each facet returns up to 20 values, highest count first, breaking ties alphabetically by value. An active filter value is always included, even if outside the top 20.

### Filters

4. A filter is a facet and a value, matched in full. Filters on different facets are combined with AND. Two values of the same facet are combined with OR: `language=por` and `language=eng` ask for families with an Instance in either language, and a facet's counts leave out its own filters (task 9.10, [advanced search](advanced-search.md) items 1 and 2; until then this item said AND). A publication year range (`year_from`, `year_to`) narrows like one more filter ([advanced search](advanced-search.md) item 3). Up to 16 filters per request apply. Extra filters and values longer than 200 characters are ignored.
5. Search with text and filters uses text matching as before ([search](search.md)), with filters narrowing the results. With no text and with filters, listing comes from the index: all Instances that pass the filters, grouped by family as in search. Without text or filters, listing follows the database's alphabetical order ([listing](listing.md)).
6. The OPAC does not use filters in this part. Task 9.11 gave its Repository scope one filter, the digital collection ([deposit](../repository/deposit.md), stage 5, item 6).

### Listing strip (part b)

7. Each filter in the listing URL appears as `f=faceta:valor` (`/equipe/acervo?q=&f=language%3Apor`), repeated alongside `q`, `after`, and `from`. An `f` parameter without `:`, an unknown facet, or a value outside the bounds in item 4 is ignored.
8. A strip directly below search, with no sidebar (interface §20, item 8), contains:
   - the number of matching families;
   - a menu for each facet with values (`<details>`, with no script), each value with its name and family count. Clicking adds the filter, while a value already active is highlighted with no link. With 16 filters, no value can add another;
   - each active filter as a chip that removes only itself on click, and "Clear filters."
9. Names for each value: the registered branch, shelving place and collection name (followed by the branch when two branches share it), interface labels for content and carrier, the LC name for a language and a language of the original, interface labels for a coded audience, a supplementary content and availability ("Available now"), and genre, a written audience, subject, and year as they are in the index.
10. The search form carries filters as hidden fields, so a new search keeps them. With filters, an entered code is just text (barcode scanning item 8 in [barcode scanning](barcode-scan.md) applies without filters).
11. The strip appears in listing, search, and filtered search. It does not appear on the page for a scanned code (the family alone) or among the next page's rows. The next page carries the same filters.
12. Facets for the whole catalog (no text and no filters), shown on every browse page, are cached by index reader generation and recalculated after each commit.
    - 12a. The counts of any other search are kept by what was asked (the words, the advanced rows, the filters, the years, the acquisition days, the scope and the facet counted alone) until the next commit, in at most 20 MiB; past that, the search asked longest ago leaves first. A search repeated before a commit shows the same counts without counting again ([report](../../performance/2026-12-otimizacao.md), step 6).

### Worklists (part c)

13. The strip starts with segmented buttons (interface §20, item 8): **Entire catalog**, **Catalogued last**, **Newest published** and **Most relevant**. "Entire catalog" leads to the listing without text, filters or order. The other three keep the search shown and set its order ([advanced search](advanced-search.md) item 10): `sort=newest`, `sort=date` and `sort=relevance`, and the one in force is marked (`aria-current`). Otherwise, outside a list, "Entire catalog" is marked. On a list's page none is marked, and the three lead to the whole catalog in their order. Paulo, 2026-12-06: these replace the **My recent** and **Imported today** buttons. Those lists keep their addresses (items 14 to 17) but have no button.
14. Each list is a view of the listing with its own address: `/equipe/acervo?list=recent` and `?list=imported-today`. Unknown list names are ignored. Lists do not combine with text or filters. With `q` or `f`, search applies. Searching through the form leaves the list, and the buttons lead to the list without text or filters.
15. **My recent**: families the signed-in user touched (created, edited, linked an authority to, or saved items for), read from `audit_log` through the entities of each command (the same source as [history](history.md)): a Work through its family, an Instance through its Work's family. Most recently touched family first. Families one command touched together keep the order of their numbers, so a page never repeats or skips one. Families touched by the user's 2,000 latest commands are included.
16. **Imported today**: families of Instances from a file (`catalog.import_record` and `catalog.add_record` with a source record) since today's midnight in the library's time zone, most recent first, among the day's 2,000 latest import commands. The time zone is `[library] time_zone` in `elzevir.toml` (IANA name such as `America/Sao_Paulo`), otherwise the system time zone.
17. Families that no longer exist are removed from the list. The page has 30 families, as in the listing. The next page loads the same way (`from=`), without the strip. In a list, the strip has only the buttons, with no count or facet menus.
18. **To fill in** is the last menu of the strip, offered to the staff while the library expects something of a record: any expected property, or one of them. It is not a facet of the index: the database says which records miss a property ([quality rules](quality-rules.md), items 19 to 22), so its options carry no counts, and it combines with the text and the filters like one more. This settles what "incomplete" means without the category-based profiles that left with complete BIBFRAME ([ADR 0003](../../adr/0003-complete-bibframe.md)). **Quarantined** is not a list of the strip: what was deleted is in [the bin](record-bin.md).

## 2. Origin in Koha

Koha shows facets in OPAC and staff search (`C4::Search::getRecords` with `Koha::SearchEngine::Elasticsearch::QueryBuilder::build_query`, which requests aggregations; configurable facets in `admin/searchengine/elasticsearch/mappings.yaml` with `facet: 1`: author, subject, geographic subject, series, item type, home branch, current branch, location, language). It counts bibliographic records, and a new filter narrows the search (`limit=`). Elzevir counts families, has no item type, and adds content, carrier, genre, audience, and year.

## 3. Parity

`livre` (search and interface). Evidence:

- `elzevir-search` (unit): documents with and without Hubs count per family, one-facet and two-facet filters, two values of one facet, active value outside the top 20 appears, year extracted from date, filters without text.
- `elzevir-app::listing`: search with filters produces a page of families. Excess filters and overlong values are omitted.
- `crates/elzevir/tests/search.rs`: counts match a count made directly in the database over its 200 test records.
- `elzevir-web` (unit): URL filters and URLs for adding and removing, value names. `crates/elzevir-web/tests/staff_catalog.rs`: browse strip, filter alone triggers a search, chip, hidden field, active value with no link, unknown filter ignored, next-page rows have no strip.
- `elzevir-search`: cached whole-catalog counts change after a commit.
- `elzevir-search`: a filtered search's kept counts change after a commit; the cache alone (`facet_cache.rs`): the same search only, a new generation, the limit in bytes, the search asked longest ago.
- `elzevir-store` (unit): "My recent" groups by family in most-recently-touched order, limited to the user. "Imported today" includes file imports after the supplied instant and excludes records created on screen. `elzevir-app::worklist`: pages without gaps or duplicates. `crates/elzevir-web/tests/staff_catalog.rs`: list buttons, selected list, list for the signed-in user, next page with `list=`.

Performance (2.10 criterion: p95 < 50 ms on 1 million records): `cargo bench -p elzevir --bench opac` measures the browse and search pages with the strip, a filtered page (just `language:por`, and words with `language:por`), and the first through tenth pages of "Imported today." `ELZEVIR_BENCH_DIR` keeps the built catalog and runs the measurement again without importing.

Measurement from 2026-11-19, on a 4-core machine, 1 million records, 2,000 pages each, with a warm system cache:

| Page | p50 | p95 | p99 |
|---|---|---|---|
| Browse | 12.6 ms | **18.4 ms** | 31.4 ms |
| Search | 13.5 ms | **21.7 ms** | 115.0 ms |
| Filtered | 30.8 ms | **48.0 ms** | 54.7 ms |
| "Imported today" | 15.0 ms | **19.8 ms** | 24.8 ms |

Before this measurement, the filtered page reached a p95 of 120 ms and "Imported today" reached 78 ms. Three changes brought both below the criterion:

- **Segments of up to 64 thousand documents.** Facets for a filter matching almost the whole catalog (985 thousand families) count each document. The executor spreads index segments across cores, but Tantivy's merge policy made a segment of 800 thousand, which one core had to handle. Elzevir uses the same policy with each merge capped at 64 thousand documents. Counting dropped from 90 ms to 43 ms, and word searches did not slow down. An existing index only gets smaller segments when rebuilt.
- **Facets counted while the page loads.** Counting runs in its own thread while the search and the families for the page are read. Since the optimization of December 2026 they are counted after the page's rows, on the same thread: the counts already use every core, and under concurrent requests the extra thread only added memory ([report](../../performance/2026-12-otimizacao.md), step 1).
- **Counts by numbered values** (December 2026). A segment counts by the position of each value in its own column, and the segments are added up by a number given to each value once, so a count no longer allocates one counter per distinct value or reads a text for every value counted. The counts are the same ([report](../../performance/2026-12-otimizacao.md), step 2).
- **Partial index of imports** (`audit_imports`, migration 43). "Imported today" used to read the JSON for each of the latest 2,000 commands to see if it had a source record: 50 ms. The index stores that condition, and the query dropped to 0.6 ms.

The filtered page is 2 ms from the limit. A cold index, immediately after startup, is slower on the first requests.

By task 9.10 the index had many more facets, and the filtered page had grown to a p95 of 98 ms on the reference machine (12 cores, 1 million records, 2026-12-14). The collector now reads blocks of documents column by column, the whole catalog's counts are kept per scope with every value until the next commit (a filtered facet whose other filters leave a plain search reads them from there), and a filtered facet counted again counts only itself: the filtered page's p95 is 34.67 ms ([advanced search](advanced-search.md), item 63).
