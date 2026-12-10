# Advanced search: study and proposal

> Status: approved by Paulo on 2026-12-06 (PR #494), with the four recommendations of §7. The work is task 9.10 in [doc 03](03-reconstruction-strategy.md); each part starts with its specification in `docs/specs/catalog/advanced-search.md`. Search is an area with room for improvement (CLAUDE.md, "Koha parity"), so Koha is the reference for scope and the oracle for result sets, not for the screen.

## 1. Goal

Elzevir has one search box and a facet strip ([search](../specs/catalog/search.md), [facets](../specs/catalog/facets.md)). The box searches every word field at once, and each facet narrows by one value. A cataloger cannot say "this title by that author," "Portuguese or Spanish," "published 1950 to 1970," or "only what is on the shelf now." Koha's advanced search can. This study proposes an advanced search with Koha's reach, expressed in the BIBFRAME model and the Tantivy index, with a modern screen:

- It opens **below the search box** on the catalog screen, and from the **filter icon** in the search bar on every staff and OPAC page (today a disabled "coming soon" button, [interface](../UI_BIBFRAME_INTERACTION_SPEC.md) §22 item 13 and §23 item 1).
- It is the same search, not a second screen: results land in the same family list (interface §8), and the strip shows what the advanced search asked for as removable chips.

## 2. What exists today

### Elzevir

| Piece | State | Where |
|---|---|---|
| Search box | words (AND, stemmed, accent-folded, completed at the end) plus exact codes (ISBN, barcode, inventory number, call number, classification, `82*` prefix) | [search](../specs/catalog/search.md) items 5 and 5a |
| Facet strip | 8 facets (branch, content, carrier, genre, audience, language, subject, year), AND between and **within** facets, counts by family, up to 16 filters | [facets](../specs/catalog/facets.md) items 1 to 12 |
| Worklists | Entire catalog, My recent, Imported today, Saved lists | facets items 13 to 17, [batch](../specs/catalog/batch.md) item 18 |
| Field query tree | `FieldQuery` (`Term`, `And`, `Or`, `Not`) over 12 `SearchField`s with `WordMatch` (all, any, phrase) and `Truncation`; built today by the SRU and Z39.50 servers | `crates/elzevir-app/src/field_search.rs`, `crates/elzevir-search/src/fields.rs` |
| Sort | relevance with text; family title sort key without text | [listing](../specs/catalog/listing.md) items 7 and 8 |
| Availability | outside the index; read from SQLite for the page only | search item 4, [OPAC](../specs/opac/search-and-record.md) item 4 |

The field query tree is the important finding: the engine for "field + operator + field" already exists and is tested through SRU and Z39.50. The advanced search is mostly a new way to build that tree, plus new index fields and filters.

### Koha (26.05.05, `catalogue/search.pl`, `advsearch.tt`, `search_indexes.inc`, `subtype_limits.inc`, `resort_form.inc`, `Koha::SearchEngine::Elasticsearch::QueryBuilder`)

1. **Search for:** three rows by default, `[+]` adds more. Each row after the first has an operator (`and`, `or`, `not`) and an index. Indexes: keyword (`kw`), author (`au`) with personal (`pn`), corporate (`cpn`) and conference (`cfn`) names, title (`ti`), series title (`se`), subject (`su`) with broader, narrower and related terms (`su-br`, `su-na`, `su-rl`, expanded mode only), barcode (`bc`), shelving location code (`location,wrdl`), standard number (`ident`), ISBN (`nb`), ISSN (`ns`), call number (`callnum`), notes (`nt`), publisher (`pb`), publisher location (`pl`), publication date (`yr`), acquisition date (`acqdate`) and curriculum. Most have an "as phrase" variant (`,phr`).
2. **Scan indexes:** with one row, browse the index alphabetically from the typed term instead of searching.
3. **Apply field weights** (Elasticsearch only) and **search the entire MARC record**.
4. **Item type** tab ("Limit to any of the following"), configurable to collection or shelving location (`AdvancedSearchTypes`). Values checked in one tab are combined with OR (`_join_queries` groups `mc-` limits by field).
5. **Limits:** year range (`yyyy-yyyy`), language and language of original.
6. **Subtype limits** from MARC fixed fields: audience (`aud`, 008/22), fiction and biography (`fic`, `bio`), format (`l-format`, 007: regular print, large print, braille, CD, cassette, VHS, DVD, CD software, website), additional content types (`ctype`, 008/24-27).
7. **Location and availability:** only items available now (not on loan and not lost), and one library or a library group (`SearchLimitLibrary`: home or holding branch).
8. **Sort:** relevance, popularity, author, call number, publication date, acquisition date, title, each ascending or descending.
9. Around it: "Fewer options / More options," "Clear fields," "Go to item search" (`itemsearch.pl`), search history, saved search filters (`search_filters`), and redirect to the record when there is one result (`RedirectToSoleResult`).

How Koha combines rows: it joins operands, operators and indexes into one query string in row order and adds the limits with `AND` (`build_query_compat`). Precedence between mixed `and` and `or` is the search engine's parser's (Zebra's CCL or Elasticsearch's query string), which the form never shows.

### The oracle copy (read only, aggregate counts, 2026-12-06)

These counts decide which filters are worth building first. They come from `koha-mysql` on the copy of the library's catalog (18,919 records, 30,034 items, no patrons). No record or personal data left the VM.

| Fact | Count | Consequence |
|---|---|---|
| `SearchEngine` | Zebra | Result sets for the oracle scenarios come from Zebra |
| `QueryAutoTruncate`, `QueryStemming`, `QueryFuzzy`, `QueryWeightFields` | all on | Elzevir already completes, stems and weighs; fuzzy is new (§6, item 9) |
| `defaultSortField` / `OPACdefaultSortField` | `acqdate`, descending | Koha's default sort is newest acquisition first |
| `RedirectToSoleResult` | on | One result opens the record |
| `AdvancedSearchTypes`, `OpacAdvancedSearchTypes` | `itemtypes` | Only the item type tab is used |
| `OpacAdvSearchMoreOptions` | `pubdate,itemtype,language,subtype,sorting,location` | The OPAC shows every group |
| `EnableSearchHistory`, `search_filters` rows | off, 0 | History and saved filters are unused today |
| Leader 06-07 `am` (language material, monograph) | 18,876 of 18,919 | Material type matters less than audience, form and language here |
| Audience coded in 008/22 (`a` to `g`, `j`) | 2,837 records | Today's audience facet reads only `521`, present in **3** records |
| Literary form 008/33 coded fiction (`1`, `f`, `j`, `p` and others) | about 3,500; non-fiction `0`: 4,447 | Fiction or non-fiction is a useful filter |
| Biography 008/34 (`a` to `d`) | about 480 | Small but cheap once genre is indexed |
| `041 $h` (language of the original) | 2,551 records | "Language of original" is worth a filter |
| Languages in 008/35-37 | 20 distinct, `por` 18,101, `eng` 451 | A short list, best shown with counts |
| Year in 008/07-10 | 16,429 records, 1854 to 2026 | A range works for 87% of the catalog |
| Series `490` / `830` | 5,012 / 1,396 records | A series index is worth having |
| Corporate `110`/`710`, meeting `111`/`711` | 1,237 / 14 records | Organization matters, meeting barely |
| Item branches, locations, collections, item types | 1, 5, 0, 8 distinct | Location is the useful item filter at this library |
| Items with `dateaccessioned` | 30,034, all in 2025 and 2026 | The dates are the migration's, so acquisition-date sort means little for this library |
| Items withdrawn / on loan / lost | 1,015 / 0 / 0 | The copy has no loans, so availability scenarios need prepared loans |

## 3. Proposal

### 3.1 One search, two doors

1. **One search box (Paulo, 2026-12-06).** On the catalog screen the header bar is the only text box: the catalog's own second search row goes, and the bar carries "Search" and "Advanced search" (`Alt+K`). The row below the bar keeps only the view toggles (Authorities, Hub, Zoom). The bar's text **is** the panel's first row, in both directions: typing in either changes both, and when that row's field is not "Any field" the bar names it ("in Title"). The panel opens directly below, above the strip.
2. **Filter icon in the bar** (staff and OPAC): it is the "Advanced search" control. On the catalog screen it opens and closes the panel. On any other page it goes to the catalog screen with the panel open (`/equipe/acervo?avancada=1`, `/search?avancada=1`). It is enabled only in the Catalog scope; in the Patrons and Check-in scopes it stays disabled until those scopes have their own filters.
3. **One state, everything drawn from it (Paulo, 2026-12-06).** The panel's state (rows with operator, field, mode and text; every filter group; ranges; sort) is the only source of truth. The chips below the panel, the expression preview beside the rows, the family count in the panel and in the strip, the group badges and the per-value counts are all computed from that state; none keeps a copy. Any change in the panel (text, operator, field, mode, checkbox, select, range) updates chips and preview at once, and the count as soon as the server answers (§6.1). Removing a chip with its `×` changes the state: the matching checkbox is unchecked, the range or select is cleared, a row after the first is removed, the first row is emptied together with the bar, and preview and count follow. Chips are live whether the panel is open or folded.
4. **The list moves only on "Search."** `Enter` in any text field of the bar or the panel, or the "Search" button, runs the search and folds the panel. While the state differs from the search the list shows, the strip says so ("the list below is from the previous search").
5. **The URL is the state.** Every row, filter and sort travels in the query string, so back, reload, bookmarks and shared links work, and the panel works without JavaScript (interface §22 item 10). Script only adds rows beyond the default three, updates the live count and handles shortcuts.

### 3.2 Search rows

Each row has an operator (from the second row), a field, a match mode and text.

**Operators:** `and`, `or`, `not` (Koha's three). Elzevir makes the order explicit instead of leaving it to a parser: rows are read top to bottom, and each operator joins its row to everything above it, so A, `or` B, `and` C means (A or B) and C. A one-line summary under the rows writes the query with parentheses in plain language, so what runs is what the person reads. Up to 8 rows.

**Match modes** (one select per row, hidden for code fields):

| Mode | Meaning | `WordMatch` |
|---|---|---|
| All words (default) | every word, any order, each completed at the end | `All` + completion |
| Exact phrase | the words together, in order (Koha `,phr`) | `Phrase` |
| Any word | at least one | `Any` |
| Starts with | the field starts with the text (title, series, author) | new: prefix on a sort-key field |

**Fields**, with their BIBFRAME source and their index field (existing fields from `crates/elzevir-search/src/schema.rs`; "new" means a schema change):

| Field (pt-BR label) | Koha | BIBFRAME | Tantivy | Who |
|---|---|---|---|---|
| Any field (`Qualquer campo`) | `kw` | every word field and every code | today's box query | all |
| Title (`Título`) | `ti` | Instance `bf:title` (`bf:Title`, `bf:VariantTitle`, `bf:ParallelTitle`, `bf:AbbreviatedTitle`, `bf:KeyTitle`), Work `bf:title` | `title`, `work_title`, `other_title` | all |
| Series (`Série`) | `se` | Instance `bf:seriesStatement`, Work relationship to a `bf:Series` Work | new `series` (words); today the series is folded into `other_title` | all |
| Author or contributor (`Autor`) | `au` | Work and Instance `bf:contribution` / `bf:agent` | `contributor` | all |
| Person (`Pessoa`) | `pn` | agent of class `bf:Person` (and `bf:Family`) | new `contributor_person` | all |
| Organization (`Entidade`) | `cpn` | agent of class `bf:Organization` (and `bf:Jurisdiction`) | new `contributor_organization` | all |
| Event (`Evento`) | `cfn` | agent of class `bf:Meeting` | new `contributor_meeting` | all |
| Subject (`Assunto`) | `su` | Work `bf:subject` (topic, place, agent, work, temporal) | `subject` | all |
| Publisher (`Editora`) | `pb` | Instance `bf:provisionActivity` (`bf:Publication`) `bf:agent` | `publisher` | all |
| Place of publication (`Local de publicação`) | `pl` | `bf:provisionActivity` `bf:place` | `place` | all |
| Notes and summary (`Notas e resumo`) | `nt` | Work `bf:summary`, `bf:note`, `bf:tableOfContents`; Instance notes visible to the scope | `summary`, `public_note` | all |
| ISBN, ISSN or other number (`ISBN / ISSN`) | `ident`, `nb`, `ns` | `bf:identifiedBy` (`bf:Isbn`, `bf:Issn`, others) | `identifier`, normalized as today | all |
| Classification (`Classificação`) | none | Work `bf:classification` (`bf:ClassificationDdc`, `bf:ClassificationUdc`, others) with `*` prefix | `classification` | all |
| Call number (`Número de chamada`) | `callnum` | Item `bf:shelfMark` | `call_number_key` | all |
| Barcode (`Código de barras`) | `bc` | Item `bf:identifiedBy` `bf:Barcode` | `barcode` | staff |
| Inventory number (`Tombo`) | none | Item inventory number (`bf:identifiedBy` local) | `inventory_number` | staff |
| Record number (`Número do registro`) | none | Instance id | `instance` | staff |

Left out on purpose: "search the entire MARC record" (MARC stays at the boundary; "Any field" already covers every model field), "apply field weights" (always on: titles count twice), and curriculum (no model property, no use in the oracle). Koha's `su-br`, `su-na` and `su-rl` need broader and narrower links between subject authorities, which Elzevir does not store yet; they wait for authority hierarchy (§5, outside).

### 3.3 Filters

A filter group narrows the rows' result. **Values inside one group are combined with OR, groups with AND**, as Koha does for item types and as most catalogs do ("Portuguese or Spanish," "Book or Audiobook"). This differs from today's strip (facets item 4, AND inside a facet) and is the first decision for Paulo (§7): the recommendation is to make the strip follow the same rule, so the panel and the strip never disagree on one screen.

Each group shows only values present in the catalog, with family counts from the facet code (facets items 2 and 3), so nothing offers a choice that returns zero.

| Group (pt-BR) | Koha | BIBFRAME | Tantivy | Who |
|---|---|---|---|---|
| Material type (`Tipo de material`): grid of official types with their SVG icons | item type tab | Work class and `bf:content`; Instance class, `bf:media`, `bf:carrier` ([complete BIBFRAME](../specs/catalog/complete-bibframe.md) items 14 and 17a) | `content`, `carrier` (fast) | all |
| Audience (`Público-alvo`) | `aud` subtype | Work `bf:intendedAudience` (`maudience` concepts, from 008/22) and the written audience (`521`) | `audience` holds only `521` today; new: the concept labels in the same facet | all |
| Literary form and genre (`Forma e gênero`): fiction, non-fiction, biography, poetry, theatre, and the other genres present | `fic`, `bio`, `ctype` | Work `bf:genreForm` (LCGFT, from 008/24-27, 33, 34 and `655`) and `bf:supplementaryContent` (bibliography, index) | `genre`; check that statement-based genres reach it, and add `supplementary_content` | all |
| Language (`Idioma`) and language of the original (`Idioma original`) | `ln`, `language-original` | Work `bf:language`; original: `bf:Language` with `bf:part` "original" (from `041 $h`) | `language` (fast); new `original_language` | all |
| Publication year, from and to (`Ano de publicação`) | `yr` (`yyyy-yyyy`) | `bf:provisionActivity` `bf:date`, read as `year_of` does | `year` is a string facet; new `year_number` (u64, indexed and fast) for a range | all |
| Branch (`Biblioteca`) | `branch:`, library groups | Item `bf:heldBy` (home branch) | `branch` | all |
| Shelving location (`Localização`) | `location` / `loc` tab | Item `bf:sublocation` | `location` exists as a code; new: fast facet with its registered name | all |
| Collection (`Coleção`) | `ccode` tab | the branch's collection, exported as a second `bf:sublocation` (complete BIBFRAME §4 item 2) | new `collection` | all |
| Available now (`Disponível agora`) | `available` | Item status and circulation state (`ItemState::is_available`) | new `available` (u64, fast), see §4.3 | all |
| Item status (`Situação do exemplar`): on loan, lost, damaged, withdrawn, not for loan, in transit, on hold shelf | item search | Item status and circulation state | new `item_status` (facet) | staff |
| Acquisition date, from and to (`Data de aquisição`) | `acqdate` | Item acquisition date (`items.acquired_on`) | new `acquired_on` (u64 day numbers, fast, one per item) | staff |
| Hidden from the OPAC (`Oculto no OPAC`) | none | Instance flag ([OPAC visibility](../specs/catalog/opac-visibility.md)) | `opac_hidden` | staff |

Large print, which Koha reads from 007, needs `bf:fontSize` on the Instance. It joins the format group only when the model stores it; braille is already the `bf:Tactile` Instance class and tactile content.

### 3.4 Sort

| Order (pt-BR) | Koha | Index |
|---|---|---|
| Relevance (`Relevância`), default with text | `relevance` | score, ties by lowest Instance (search item 6) |
| Title A–Z / Z–A (`Título`), default without text | `title_az`, `title_za` | new `title_key` (string fast field, the family sort key of listing item 7) |
| Author A–Z / Z–A (`Autor`) | `author_az`, `author_za` | new `author_key` from the main contributor |
| Publication date, newest or oldest first (`Data de publicação`) | `pubdate_dsc`, `pubdate_asc` | `year_number` |
| Call number (`Número de chamada`) | `call_number_asc`, `call_number_dsc` | new `call_number_sort` (first call number, normalized for shelf order) |
| Acquisition date, newest or oldest first (`Data de aquisição`), staff | `acqdate_dsc`, `acqdate_asc` | `acquired_on` (newest item of the Instance) |

Results stay grouped by family (interface §8). A family sorts by its best Instance for the chosen order: the newest matching year when sorting newest first, the family key for title. Popularity (number of checkouts) waits until circulation counts are kept per Instance in the index; Koha keeps them in `biblioitems.totalissues`.

Koha's default sort on the oracle is acquisition date, newest first. Elzevir keeps relevance with text and title without text (listing), because the migrated acquisition dates all fall in 2025 and 2026 (§2). The library can change the default in `elzevir.toml` (`[search] default_sort`).

## 4. How it runs

### 4.1 One query model, built in one place

A pure function in `elzevir-app` turns the request into a query, and the request has hard limits (CLAUDE.md, "All external input"):

```text
AdvancedSearch {
    rows:    1..=8   × { operator, field: SearchField, matching: WordMatch | StartsWith, text ≤ 256 chars }
    filters: ≤ 32 values in ≤ 12 groups, each value ≤ 200 chars
    years:   optional range, 1000..=2999, from ≤ to
    sort:    one of §3.4
    scope:   Staff | Opac            (fields and groups marked "staff" refused in Opac)
}
→ FieldQuery (rows, left to right) AND each group (OR of its values) AND ranges
```

It reuses `FieldQuery` and `SearchField`, which gain the new fields (series, person, organization, event, classification, inventory number). SRU, Z39.50 and the advanced search then answer the same field the same way, and one test suite covers all three. An empty row is skipped. A row whose text has no word and no code (only punctuation) is skipped, as the box does today (search item 5). A request with nothing left lists the catalog with its filters, as the strip does (facets item 5).

### 4.2 Index changes

New fields: `series`, `contributor_person`, `contributor_organization`, `contributor_meeting`, `original_language`, `collection`, `supplementary_content`, `year_number`, `title_key`, `author_key`, `call_number_sort`, `available`, `item_status`, `acquired_on`; `location` becomes a fast facet; `audience` also receives the coded audience labels. A schema change rebuilds the index on open (search item 11). The 2026-11-13 measurement indexed 1 million records in 40 s, so the rebuild costs one start-up of that length.

### 4.3 Availability in the index

"Available now" cannot be a filter on the page only: with 20 results per page, the filter must apply before counting and paging. Koha indexes loan state for the same reason (`not-onloan-count` in Zebra, `available:true` in Elasticsearch). The proposal: circulation commands that change an item's availability (checkout, check-in, lost, found, withdrawn, transfer, hold set aside) add a `catalog.reindex_instance` effect to the outbox in the same transaction, and the indexer rebuilds that one document within a second (OPAC item 15). The record page and the list keep reading the exact state from SQLite, so a one-second lag only affects which records the filter returns. This is the third decision for Paulo (§7).

### 4.4 Performance

The criterion stays p95 < 50 ms per page on 1 million records, measured with `cargo bench -p elzevir --bench opac` on new cases: three rows with `or`, a phrase row, a year range with two languages, and "available now" with a word. The filtered page measured 48 ms p95 in 2026-11 (facets §3), so ranges and OR groups must be measured before the screen ships, not after.

### 4.5 Privacy and scope

The OPAC never offers barcode, inventory number, record number, item status, acquisition date or hidden records, and the server refuses them in the OPAC scope even when typed into the URL. Patron data never enters the index (interface §18).

## 5. Koha behavior: kept and changed

| Koha | Elzevir |
|---|---|
| Rows with `and`, `or`, `not`, precedence left to the engine | Same operators, read top to bottom, with the parenthesized summary on screen |
| Separate "as phrase" index entries | One match-mode select per row |
| Item type tab with images | Material type grid from official lists with SVG icons; no item types (Paulo, 2026-11-15) |
| Subtype limits from MARC codes | The same meanings from BIBFRAME properties (audience, genre and form, carrier) |
| Values in one tab OR-ed, limits AND-ed | Same rule for every group, and the strip follows it (decision 1) |
| Language select of every language Koha knows | Only languages present, with counts |
| Year as typed text `yyyy-yyyy` | Two number fields; one alone means "from" or "until" |
| Only available, libraries and library groups | Available now, branch, location and collection; library groups wait for groups in the branch registry |
| "More options" and "Fewer options" | No toggle: all groups visible on desktop, accordions on a phone |
| Scan indexes | Later: "Browse" headings for title, author, subject and series (§6, part c) |
| Search history, saved filters | Later: save a search as a named worklist next to the saved lists (§6, part c) |
| `RedirectToSoleResult` | One family opens focused in the list, without leaving the screen (interface §3) |
| Item search as a separate page | Item criteria (status, acquisition date, location, call number, barcode) in the same panel for staff |
| Field weights checkbox, whole MARC record | Not offered (§3.2) |
| `QueryFuzzy` | Later: when a search finds nothing, offer a spelling suggestion from the index terms (§6, part c) |
| No live count | Live family count while filling in the panel |

## 6. Screen

### 6.1 Desktop (staff, catalog screen)

```text
┌ Catalog ─[ dom casmurro                     in Title ][⧩ Advanced search Alt+K][Search]┐  ← the only text box
[✓ Authorities] [✓ Hub] [Zoom Alt+Z]
┌ Advanced search ─────────────────────────────────────────────────────────────────┐
│ Search for                                                                        │
│        [Title          ▾] [All words  ▾] [dom casmurro                      ] ✕   │
│  [and▾][Author         ▾] [All words  ▾] [machado                           ] ✕   │
│  [or ▾][Subject        ▾] [Exact phrase▾] [literatura brasileira             ] ✕   │
│  + Add row            (Title: dom casmurro AND Author: machado) OR Subject: "…"   │
│ ┌ Material type ─────────────────────┐ ┌ Audience ──────┐ ┌ Form and genre ──────┐│
│ │ [📖 Text 18.8k] [🎧 Audio] [🗺 Map] │ │ ☐ Juvenile 922 │ │ ☐ Fiction 3,5k        ││
│ │ [📀 Video] [⠿ Tactile] …           │ │ ☐ General 1,2k │ │ ☐ Biography 480 …     ││
│ └────────────────────────────────────┘ └────────────────┘ └──────────────────────┘│
│ ┌ Language ────────┐ ┌ Year ─────────┐ ┌ Where ───────────────┐ ┌ Items (staff) ─┐ │
│ │ ☐ Portuguese 18k │ │ from [1950]   │ │ Branch    [Any ▾]    │ │ Status [Any ▾] │ │
│ │ ☐ English 451    │ │ to   [1970]   │ │ Location  [Any ▾]    │ │ Acquired from… │ │
│ │ Original [Any ▾] │ │               │ │ ☐ Available now      │ │ ☐ Hidden OPAC  │ │
│ └──────────────────┘ └───────────────┘ └──────────────────────┘ └────────────────┘ │
│ Sort [Relevance ▾]          1,234 families      [Clear]  [Close Esc]  [Search ⏎] │
└───────────────────────────────────────────────────────────────────────────────────┘
[Entire catalog][My recent]… 1,234 families  [Title: dom casmurro ✕][Year 1950–1970 ✕] Edit advanced search
```

- The panel spans the catalog column's width and pushes the list down; it is not a dialog, so the list stays in view while editing (interface §20 item 4 keeps dialogs for merging only).
- Group cards wrap in a responsive grid: four per line at 1,440 px, two at 1,024 px.
- Material type uses toggle chips with the icon and the count. The other groups use checkboxes when they have up to 8 values, otherwise a searchable list with the 8 most frequent shown first.
- `Enter` in any field searches. `Esc` closes the panel and returns focus to the search box; a filled panel is not cleared by closing (interface §20 item 11: pending edits are never discarded silently). `Alt+K` opens and closes the panel from anywhere: it is not among the shortcuts taken or reserved in interface §22 item 6, and unlike `Alt+F`, `Alt+E`, `Alt+V`, `Alt+S`, `Alt+B`, `Alt+T` and `Alt+H` it opens no browser menu in Firefox on Windows.
- The live count asks the server for the family total (no rows) 300 ms after the last change, with HTMX. Without script, the count appears after "Search."
- Colors follow the catalog domain (teal) in light and dark (interface §22 item 8).
- An interactive prototype of this section (one HTML file over a generated fictional catalog, desktop and phone) and its screenshots are attached to the pull request thread; they are illustrations, not the binary. A Playwright script checks the rules of §3.1 items 1 to 4 on it: one visible text box, bar and first row in step, chip `×` unchecking or clearing the panel control, preview and count recomputed after each change, `Esc` keeping the state, `Enter` searching.

### 6.2 Phone (390 px)

```text
┌──────────────────────────────┐
│ ← Advanced search      Clear │
│ [Title            ▾]         │
│ [All words        ▾]         │
│ [dom casmurro              ] │
│     ( and | or | not )       │
│ [Author           ▾]         │
│ [machado                   ] │
│ + Add row                    │
│ ▸ Material type        (1)   │
│ ▸ Audience                   │
│ ▸ Form and genre             │
│ ▸ Language             (2)   │
│ ▸ Year           1950–1970   │
│ ▸ Where                      │
│ ▸ Sort           Relevance   │
│┌────────────────────────────┐│
││   Show 1,234 families      ││
│└────────────────────────────┘│
└──────────────────────────────┘
```

- The filter icon opens the panel as a full-screen sheet. Each row stacks field, mode and text; the operator is a segmented control between rows.
- Groups are accordions (`<details>`) with the number of chosen values on the closed line.
- A sticky bottom button carries the live count. The chips after the search scroll sideways in one line.
- The staff top bar already overflows at 390 px (noted in task 9.1a); the sheet does not depend on that fix, but the screenshots of the first part will show it until it is fixed.

### 6.3 OPAC

The same panel under the OPAC header, with the public fields and groups only, the OPAC's palette, and the record list of `/search`. The OPAC has no facet strip today (facets item 6), so the chips after a search appear above the results.

## 7. Decisions for Paulo

1. **OR within a group, AND between groups**, in the panel and in the strip (changes facets item 4). Recommended.
2. **Rows read top to bottom**, each operator joining its row to everything above, with the summary on screen. Recommended over copying the engine's precedence.
3. **Availability in the index**, reindexing an Instance on each circulation change (§4.3). Recommended; the alternative (no "available now" filter) loses a Koha feature the OPAC shows today.
4. **Where it goes in doc 03:** as task 9.10 at the end of Phase 9 (catalog and OPAC), in the parts below. Recommended, since Phase 9 is the catalog and OPAC phase and 9.3 (subjects from `690` and `653`) feeds the subject field.

## 8. Phases

Each part is a vertical slice under the seven implementation rules: specification first (a new `docs/specs/catalog/advanced-search.md`), real index fields with search tests, the screen in the real binary on desktop and phone in light and dark with screenshots, and proof against the oracle.

| Part | Delivers | Proof |
|---|---|---|
| a. Rows and core filters (staff) | The query model (§4.1) over today's fields plus classification and inventory number; operators and match modes; the panel below the search row and from the filter icon; URL state and chips; OR inside groups (decision 1) for material type, language, branch; year range (`year_number`); sort by relevance, title, author and date | 30 advanced queries recorded from the oracle's staff search (rows, `or`, `not`, phrase, year range, language) compared with Elzevir's results, as the 50 reference queries of search §4; p95 benchmark |
| b. BIBFRAME depth and the OPAC | Series, person, organization and event indexes; coded audience; literary form, biography and supplementary content; language of the original; location and collection; "available now" through the outbox (decision 3); the OPAC panel | Oracle queries for each new index and filter (`se`, `pn`, `cpn`, `aud`, `fic`, `language-original`, `location`), with loans prepared on a copy and restored afterwards for availability; OPAC scope refuses staff fields |
| c. Staff extras | Item status and acquisition date; call number and acquisition sort; browse headings ("Scan"); saved searches as worklists; spelling suggestion on zero results; old Koha OPAC links (`opac-search.pl?idx=…&q=…`) redirected to the equivalent Elzevir search; the same request in `/api/v1` | Oracle queries for item status and acquisition date; redirect tests from recorded Koha URLs; API contract in `api.md` |

## 9. Outside this study

- Patron advanced search (the Patrons scope of the filter icon): its own study, under the catalog and patrons boundary (interface §18).
- Subject broader, narrower and related terms (Koha `su-br`, `su-na`, `su-rl`): they need hierarchy between subject authorities first.
- Library groups as a branch filter: they need groups in the branch registry.
- Popularity sort: it needs checkout counts per Instance in the index.
- Large print: it needs `bf:fontSize` in the model.
- Geographic search on a map (Koha's `geolocation`): no data in the oracle copy calls for it.
