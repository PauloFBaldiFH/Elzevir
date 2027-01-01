# Catalog search: index and indexer (v0)

> Status: v0, task 1.8 (parts 1 and 2). Based on [doc 03](../../architecture/03-reconstruction-strategy.md) §1.2 (items 3 and 8) and §2.3, [architecture vision](../../ARCHITECTURE_VISION.md) B.5, [interface](../../UI_BIBFRAME_INTERACTION_SPEC.md) §8, and [import](import.md). Part 2 compares 50 reference queries with Koha.

## 1. Behavior

### Document

1. **One document per Instance**, built from the model (`document_of`), never from MARC (vision A.1). Doc 03 called for extraction generated from Koha's `mappings.yaml`. That file describes MARC tags, and the architecture vision approved later removed MARC from the core. Field names and roles follow Koha's, but extraction reads `InstanceView` and `ItemView`.
2. Word fields: Instance title, Work title, the other titles of the Work and Instance (variant, parallel, abbreviated, collective, key; [complete BIBFRAME](complete-bibframe.md), item 29, part 5a), the titles before and after a serial that changed its name ([linking entries](linking-entries.md), item 12), the title of the Hub (which a uniform title, `130` or `240` at the boundary, names) and those of the original, the translations, the other editions and the related or contained works of the Work (`765`, `767`, `775`, `740` and `787`), so that a translation is found by its original title (finding B-5 of the operation audit), the Instance series statement (`seriesStatement`, as Koha's title index includes series), contributors and subjects, each with its variant forms (the headings that merges removed, and the forms of an imported authority record), publisher, place of publication (as in Koha's word index), Work summary, Instance notes (general, contents, and local; task 2.1), and typed Work and Instance notes (bibliography, language, and the others from part 5b). Titles count twice. Words are lowercased, stripped of accents, and processed by the Portuguese stemmer (Snowball), in that order: `coração` finds `Coracao`, and `anuários` finds `Anuário`. Removing the accent before stemming gives the word typed without accents the same stem as the accented word.
2a. **What "More details" shows** (finding BF-2 of the cataloguing study; Paulo, 2026-12-31). The words of the properties of that disclosure of the OPAC record ([search and record](../opac/search-and-record.md), item 7b) are searched too, by the search box and by the "note" field: the thesis by its degree, institution and year, the responsibility, dates, duration, scale, system requirements and the others of the closed list, at any depth of the value. They weigh half of the other words, so a title or a name that says the word comes first. What is not on that list is not searched, so custody, acquisition and the notes of the staff stay out for everyone. What to know:
    - Of the edition statement and the physical description, only the words of three letters or more, without digits, are searched ("comemorativa", not "2. ed." nor "23 cm"). Otherwise a search for volume 2 of a work would bring every second edition.
    - A term of an official list (colour content, illustrations, form of notation) is not found by its name, which depends on the language of the page.
    - The field changes the schema of the index, so an index of an earlier version is dropped and filled again when it is opened, and again on the way back.
2b. **Accents apart from their letters.** In Unicode an `ã` is one character, or an `a` followed by a tilde. Both look the same, and MARC-8, ISO 5426 and some files in UTF-8 bring the second. Text is joined (NFC) before it is split into words, in every index and in what is typed; an accent that no single character has with its letter is dropped, as every accent is. Records also enter the catalog joined ([character conversion](../marc/character-conversion.md), item 16), so this is for what was recorded before that.
2c. **Irregular plurals** (finding B-6 of the operation audit). The stemmer joins `gato` and `gatos`, but it kept `ação` and `ações`, or `animal` and `animais`, as two words. After the accents go and before the stem, a plural is written as its singular: in `-ões`, `-ais`, `-éis`, `-ens`, `-ins`, `-ons` and `-uns` by the ending, and in `-ães`, `-óis` and `-is` (`pães`, `lençóis`, `perfis`) by a closed list, since most words with those endings are no plural (`mães`, `heróis`, `lápis`). Words of four letters are not read by the ending (`pais`, `leis`), and some names stay as they are, or `Minas Gerais` would come for `geral`, `Morais` for `moral` and `Martins` for `Martim`. In every index, and in what is typed. What is still two words: `português` and `portugueses`, `inglês` and `ingleses`.
    - A work only named inside another record by an added title (`730`, or `700` with `$t`) is not found by it yet: the model does not keep that title. It comes with the related Hubs of the cataloguing plan.
3. Code fields matched in full: identifiers (ISBN and ISSN without hyphens or spaces, uppercase `X`), barcode, accession number, call number (case-insensitive), classification, location, and language.
3a. Facet fields, counted using Tantivy columns ([facets](facets.md), task 2.10): the family (Hub, otherwise Work), the home branch of each item, the branch where it is now ([the branches in the OPAC](../opac/branches.md), item 2), content, carrier, genre, audience, language, full heading of each subject, and year.
4. Stored fields for building the list without accessing SQLite (B.5): Instance, Work, Hub, title, main author (first contributor), date, category (Instance, otherwise Work), classification, and call numbers. Availability stays out of the index. It comes from SQLite in one query per page (task 1.9).

### Query

5. Entered text is used simultaneously as:
   - words: all must appear (AND), in any word field. Syntax the query parser does not understand is ignored and never becomes an error;
   - exact code: ISBN (with or without hyphens, and in its other form of ten or thirteen digits), barcode (its letters in any case), accession number, call number, or classification. An exact code weighs more than any word or title, so it appears first;
   - classification prefix: `82*` or `869.3*` (digits and periods before a final `*`).
5a. **Word completion** (Koha: `QueryAutoTruncate`, enabled by default in both). With `[search] complete_words` enabled (the default; `false` disables it), each word in the search box matches words starting with it, in addition to its own stem: `histor` finds "história" and "historiografia," and `do` finds "dos." All completed words must appear. The words as entered still contribute to relevance. Quoted text is not completed, as in Koha. This applies to the OPAC, staff, and API search boxes. SRU and Z39.50 field searches only complete words if the client requests truncation ([SRU](../opac/sru.md), item 10a; [Z39.50](../opac/z3950.md), item 10). Search in the Repository scope is the catalog search with a filter, so it completes words in the same way ([deposit](../repository/deposit.md), stage 5, item 2; until task 9.11 the digital repository did not complete words).
5b. **"ISBN" before the number.** `ISBN 978-85-…`, `ISBN-13: 978…` and `ISSN 0100-204X` are read as the number alone, as they are written on a back cover. Before anything that is no number the word is a word.
5c. **A quotation mark with no pair** is read as a space: one alone is not a phrase, and it stopped the words from being completed.
5d. **The second try** (finding B-10 of the operation audit). Every word must appear (item 5). When the search box finds nothing so, the page tries again without the linking words (`de`, `da`, `o`, `and` and the others of a closed list) and, if that finds nothing either, without the year and the word "livro" too. What is found shows with a line that says so and names the words left out: "No record has all the words of “capitães de areia”. These are the results without: de." The box, the filters and the links of that page are of the search with fewer words. A phrase in quotes, the rows of the advanced search, and the searches of the API, SRU and Z39.50 are not tried again. When no try finds anything, the page offers a correction as before ([advanced search](advanced-search.md), item 60).
6. Results by relevance, breaking ties by lowest Instance number, also from one page to the next while the index changes. Up to `limit` results.
6a. **The title named comes first** (finding B-7 of the operation audit). A book about a work repeats its title in the subjects, the notes and the summary, so by words alone six study guides came before the novel. What weighs, from the most: a code typed whole; a cancelled number, where the library wants them found; an Instance whose title is the text typed, with or without its initial article, or the text typed without the words of its author; an Instance or a Work whose title begins with the words typed; and then the words. The title only orders: what is found is what items 5 to 5d say. Titles compare without accents, case or punctuation.

### Indexer

7. `index_pending` reads `effect_outbox` in order from the **cursor** saved in the index, in batches (8,192 effects by default: each batch is one Tantivy commit, so fewer batches make a bulk run faster; task 9.9). Each `catalog.reindex_instance` rebuilds the document for that Instance. An Instance repeated in the batch is read once. The document for an Instance that no longer exists is removed. Other effects are skipped.
8. Each batch is committed in Tantivy **together with the cursor** (commit payload). After a crash, the index has both the batch and the cursor, or neither. Running again does not redo anything.
8a. **A write that fails changes nothing.** With the disk full, for example, the batch is not committed and is tried again at the next run. The writer that failed is let go of, and the next batch starts another: Tantivy's writer does not survive a failure, and would go on removing the documents it is given to replace without adding the new ones. This holds for the seven indexes. The log says which index failed and why (`disk_full`, `database`, or `search`).
9. The index has one writer (`IndexWriter` behind a `Mutex`) and one shared reader (`IndexReader`), reloaded after each commit.
10. **`ELZEVIR_SERIAL=index`**: the batch documents are built on one thread, and the Tantivy writer uses one indexing thread (up to 8 without the switch).
11. An on-disk index created with a different schema (different fields) is deleted and recreated on open. With no cursor, the indexer rereads the whole outbox. The index is derived from the database, so nothing is lost.
11a. **A damaged index is made again when the server starts.** Opening an index reads each of its files once and compares it with its checksum. When a file is missing, cut short, or not what was written, or the cursor is not a number, its files go to `index/damaged/<name>`, in place of the ones of an earlier time, and a new index is filled from the outbox. The server starts either way. The log (`index.remade`) and [the health of the system](../operations/system-health.md), item 9a, say which index and why. A folder in use by another process, or that the system refuses, is not damage: opening it fails as before. The commands that index (import, switch from Koha, restore) do the same.
11b. **An index ahead of the database is made again when the server starts.** After a power cut the database may lose its last moments, which the index already had. New changes would take the numbers of the lost ones, and the index would pass them over. So a cursor beyond the last effect of the database empties the index.
11c. **A record that cannot be read does not hold the others.** It is tried once more, and then left behind: the index keeps what it had of it, and its number goes in the commit with the cursor. It is tried again with every later batch, until it is read. The log (`indexer.record_unread`) and the health of the system give the number. More than 100 of them is not a damaged record but a database this version does not understand, and the run stops with an error.
12. `stored_documents()` returns all stored documents as ordered JSON. Two databases indexed from the same effects have the same list, whether serial or parallel.

## 2. Origin in Koha

Koha indexes from MARC with Zebra or Elasticsearch (`Koha::SearchEngine::Elasticsearch::Indexer`, `admin/searchengine/elasticsearch/mappings.yaml`) and reindexes through a queue (`background_jobs` with `update_elastic_index`). Elzevir indexes the model, and its queue is `effect_outbox`.

## 3. Parity

`livre` (search is an area with discretion), compared with Koha in 50 queries (§4). Evidence:

- `crates/elzevir/tests/search.rs`, on the 200 imported records of the test database:
  - same documents serially and in parallel (1, 4, and 8 threads; batches of 3, 7, 64, and 1,024 effects);
  - reindexing finds nothing to do, and the cursor is at the last effect;
  - words match without accents and regardless of case, and subject and author also match;
  - barcode, call number, classification, and ISBN with or without hyphens come first;
  - `310*` returns only classifications starting with `310`;
  - disk index: documents and cursor survive close and reopen.
- `elzevir-search` (unit, `storage_tests.rs`): each of the seven indexes with a disk that fills up and empties again, and nine ways of damaging an index.
- `crates/elzevir/tests/index_repair.rs`, with the server running: the seven indexes damaged at once, an index ahead of the database, and a record that cannot be read.
- `crates/elzevir/tests/accents.rs`: one record in MARC-8, in UTF-8 with the accents joined, and in UTF-8 with them apart, found by the same words and with one author.
- `crates/elzevir/tests/search_shelf.rs`: 382 fictional records (`tests/data/search-shelf.tsv` and 240 equal books) and 91 searches with the records each brings first and in which order (`search-shelf-searches.tsv`); a translation by its original title in five fields, to the public and to the staff; and the second try on the page. Before items 2c and 6a, 53 of the 91 searches brought what they should.
- `elzevir-search` (unit, `ranking_tests.rs`, `plurals.rs`): five classics, each with two editions and six guides, by title and with the author before or after; twelve pages of 240 equal books while records change between pages; the plurals that join and the words that do not.
- `elzevir-app` (unit, `fewer_words_tests.rs`): what each try leaves out, and what is not tried again.
- `elzevir-app::search` (unit): batches follow the outbox, a duplicate Instance becomes one document, and a deleted Instance becomes a removal.

## 4. Reference queries (part 2)

`tools/opac-search-recorder/record.pl` records what Koha's OPAC finds for each query in `queries.txt` (25 title, 13 author, 8 subject, 4 ISBN), page by page, keeping only biblionumbers 1 to 200, the records from the test database. It uses only the public OPAC, with no login or patron data. Recorded on 2026-11-13 with Koha 26.05.05, in `crates/elzevir/tests/data/koha-opac-search.tsv` (query, whole catalog total, biblionumbers up to 200).

The `reference_queries_find_what_koha_finds` test compares the sets. **47 of the 50 queries find exactly the same results** as Koha (45 before notes, task 2.1). The 3 differences are listed in the test:

| Query | Only Koha finds | Only Elzevir finds | Why |
|---|---|---|---|
| `discurso do rei` | 187 | | local note (`590`) "reimpressão": Koha truncates `rei` and finds the prefix, while Elzevir compares stems |
| `gramatica` | 179 | | summary with "gramatical" (Koha truncates at `gramat`) |
| `historia da arte` | | 146 | summary with "histórica," which has the same stem as "história" |

All three come from the way words are compared. Koha truncates and Elzevir stems. The extra result is relevant, so it stays.

Without the stemmer and without the summary there were 6 differences. Stemming after removing accents is what works. In the opposite order, `populacao` and `População` get different stems and three title queries no longer find the book.

## 5. Edge cases

1. Empty query or invalid syntax only: no results (or only exact codes), no error.
2. New index: cursor 0.
3. Saved cursor that is nonnumeric (corrupt index): the index is made again from 0, and says so in the log and in the health of the system (item 11a). Before, the server did not start.
4. Two indexers in one directory: the second cannot open (Tantivy lock).
5. Index created before a new field, or before a value was written another way (its schema says which): rebuilt from scratch on open.

## 6. Deviations

None (area with discretion).

## 7. Out of scope

- Running the indexer on its own in `elzevir serve` / `elzevir worker`: tasks 1.9 and 1.11.
- Grouping results by family (Hub or Work), facets, and cursor pagination: task 1.9 and Wave 1a.
