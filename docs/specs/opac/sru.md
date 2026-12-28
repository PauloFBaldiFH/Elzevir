# SRU server for the public catalog (v0)

> Status: v0, task 4.6b. Based on [doc 03](../../architecture/03-reconstruction-strategy.md), Phase 4, task 4.6, [OAI-PMH](oai-pmh.md) (4.6a), [search](../catalog/search.md), [OPAC visibility](../catalog/opac-visibility.md), and [draft sources](../catalog/draft-sources.md) (Elzevir's SRU client). Protocol: SRU 1.1, 1.2, and 2.0 with CQL, [diagnostics](https://www.loc.gov/standards/sru/diagnostics/diagnosticsList.html) `info:srw/diagnostic/1`. Task criterion: **an external client finds and harvests records visible in the OPAC, with hidden records excluded**.

An SRU client (another Koha, Elzevir itself, a union catalog) searches the public catalog in CQL and receives MARCXML or Dublin Core. It uses OPAC search, with the same index and hidden Instances excluded.

## 1. Behavior

### Configuration

1. The `[sru]` section of `elzevir.toml` enables the server. Without the section, or with `enabled = false`, `/sru` returns **404**.
2. Keys:
   - `enabled` (default `false`);
   - `base_url`: public `/sru` address, `http://` or `https://`, with no query or fragment, up to 512 characters. Required when enabled. `explain` takes the host, port, and path (the "database") from it;
   - `title`: catalog name in `explain`, from 1 to 200 characters. Required when enabled;
   - `default_records`: records per response when the client does not supply a count (default **10**), from 1 to `max_records`;
   - `max_records`: maximum per response (default **50**), from 1 to 1,000. A larger request receives that maximum without an error.
   An unknown key or invalid value prevents server startup with a message for the field.

### Request

3. `GET /sru?…` and `POST /sru` with an `application/x-www-form-urlencoded` body (up to 8 KiB) accept the same parameters. The response is `text/xml; charset=utf-8` with status **200** even when carrying a diagnostic, as SRU requires. The route is in OPAC, with no session.
4. Accepted parameters: `operation`, `version`, `query`, `startRecord`, `maximumRecords`, `recordSchema`, `recordPacking`, `recordXMLEscaping`, `queryType`, `resultSetTTL`, `stylesheet`, `httpAccept`, `sortKeys`, and extension parameters (`x-…`). The last three, `resultSetTTL`, and `stylesheet` are read and ignored (no stored result sets or stylesheet). Another parameter gives diagnostic **8** with its name. A repeated parameter gives **6**. A value longer than 2,048 characters gives **6**.
5. **Version**: `version` 1.1 or 1.2 responds in the SRU 1.x envelope (`http://www.loc.gov/zing/srw/`), and 2.0 in the SRU 2.0 envelope (`http://docs.oasis-open.org/ns/search-ws/sruResponse`). With no `version`, use 1.2. Another version gives **5**, with `1.2` in details, in the 1.2 envelope.
6. **Operation**: `searchRetrieve` or `explain`. Without `operation`, use `searchRetrieve` if there is a `query` (SRU 2.0 lacks the parameter) and `explain` otherwise. `scan` and any other value give **4**.
7. `searchRetrieve`:
   - `query` is required (**7**, with `query` in details);
   - `queryType`, when supplied, must be `cql` (**6**);
   - `startRecord` (default 1) and `maximumRecords` (default `default_records`) are integers ≥ 1 and ≥ 0 (**6** with the name). `maximumRecords = 0` only counts;
   - `startRecord` beyond the total, when the total is above zero, gives **61**;
   - `recordSchema` (default `marcxml`): `marcxml`, `marc21`, `info:srw/schema/1/marcxml-v1.1`, `dc`, or `info:srw/schema/1/dc-v1.1`. Another gives **66** with the name;
   - `recordPacking` (1.x) or `recordXMLEscaping` (2.0): `xml` (default) or `string`, which sends the record as escaped text. Another gives **71**. In 2.0, `recordPacking` (`packed`/`unpacked`) is accepted and ignored.

### CQL

8. The query is CQL 1.2: `índice relação termo` clauses or just `termo`, joined by `and`, `or`, and `not` (case-insensitive, left to right) and grouped with parentheses. A quoted term accepts `\"` and `\\`.
9. **Indexes** (names from Koha's `pqf.properties`, unprefixed names use the `dc` set):

   | CQL index | Search field |
   |---|---|
   | `cql.serverChoice`, `dc.any`, unindexed term | everything, like the OPAC search box (words and exact codes) |
   | `dc.title`, `bath.keyTitle`, `bath.uniformTitle` | Instance and Work titles, and other titles |
   | `dc.creator`, `dc.author`, `dc.editor`, `dc.pname`, `bath.name`, `bath.personalName`, `bath.corporateName`, `bath.conferenceName` | contributors |
   | `dc.subject`, `bath.topicalSubject`, `bath.geographicName`, `bath.genreForm` | subjects |
   | `dc.publisher` | publisher |
   | `dc.description`, `dc.note`, `bath.notes` | summary and notes |
   | `dc.identifier`, `dc.isbn`, `dc.issn`, `bath.isbn`, `bath.issn` | identifiers (ISBN without hyphens) |
   | `dc.date` | publication year |
   | `dc.language` | language code |
   | `dc.barcode`, `koha.barcode` | barcode |
   | `rec.id`, `dc.resourceIdentifier` | Instance number |

   A known set (`cql`, `dc`, `bath`, `rec`, `koha`) with an index outside the table gives **16** with the name. Another prefix gives **15**. Koha indexes for items by local code (type, branch, location) are excluded. The core has no local codes.
10. **Relations**:
    - word fields (title, contributor, subject, publisher, notes): `=` and `all` require all words, `any` any word, `adj`, `==`, and `exact` the phrase. Words go through OPAC normalization (no accents or case, stemming);
    - everything (`serverChoice`): `=`, `all`, and `adj` work like the OPAC box, and `any` matches any word;
    - codes (identifier, year, language, barcode, number): `=`, `==`, and `exact` match the whole value.
    Another relation gives **19** with the relation. A modifier (`=/stem`) gives **20**. A Boolean modifier and `prox` give **37**.
10a. **Truncation**: `*` without `\` at the start or end of a term, quoted or not, truncates as Z39.50 attribute 5 does ([Z39.50](z3950.md), item 10). `dc.title=brasi*` finds "Brasil" and "brasileiro," `*ileiro` matches the end, and `*asil*` the middle. Without `*`, a word matches only its own stem. An unindexed term (`cql.anywhere`, `dc.anywhere`, or just the term) ending in `*` without the `any` relation works like the OPAC search box with word completion ([search](../catalog/search.md), item 5a). `"historia do brasil*"` completes all three words and also finds a typed ISBN.
11. An empty term (`""`, or just `*`) gives **27**. `*` in the middle of a term and `?` without `\` give **28**. Unmatched parentheses give **13**. `sortBy` gives **80**. Prefix assignment (`>dc="…"`) and anything else outside the grammar give **10**.
12. **Limits**: up to 64 clauses and 16 levels of parentheses. More gives **10**.

### Results

13. Search uses OPAC scope: **hidden Instances are excluded** from totals and records. Order is by relevance, as in OPAC.
14. Each record is the Instance as written by [MARC export](../marc/writing.md), **including items** (952), as Koha's Z39.50/SRU server delivers it, but without what is the staff's in them and in the rest of the record ([what the public does not see](../catalog/opac-visibility.md), items 11a and 11b; DEV-0032 and DEV-0053). In Dublin Core, use the [OAI-PMH](oai-pmh.md) crosswalk, item 16, in `srw_dc:dc` (`info:srw/schema/1/dc-schema`).
15. The index is updated after writes. An Instance hidden, removed, or no longer writable as MARC between search and reading is returned as a **surrogate diagnostic** in place of its record (`recordSchema` `info:srw/schema/1/diagnostics-v1.1`, diagnostic **64**), without any of its data.
16. `numberOfRecords` is the total. `nextRecordPosition` appears if more records follow the page. Each record carries `recordSchema` (the requested name, normalized: `marcxml` or `dc`), `recordPacking` (1.x) or `recordXMLEscaping` (2.0), `recordData`, and `recordPosition`.
17. A diagnostic carries `uri` (`info:srw/diagnostic/1/N`), `details` when present, and `message` (description from the SRU list). Database or index failure gives **1** ("General system error") without detail, and the log records the cause.

### Explain

18. `explain` returns a ZeeRex record (`http://explain.z3950.org/dtd/2.0/`): `serverInfo` (SRU protocol, version, host, port, and database from `base_url`), `databaseInfo` (the `title`), `indexInfo` (sets and each index in the table in item 9), `schemaInfo` (`marcxml` and `dc`), and `configInfo` (`default_records`, `max_records`).

### Logging

19. Each request emits `sru.request` with operation, version, outcome (`answered` or diagnostic number), total, and records sent. Records returned as surrogate diagnostics emit `sru.record_unavailable` with Instance numbers. The query stays out of the log.

## 2. Origin in Koha

Koha serves SRU through Zebra (`publicserver` in `koha-conf.xml`) and `misc/z3950_responder.pl` (`Koha::Z3950Responder`), which handles Z39.50 and SRU on the same port through YAZ and translates CQL using `etc/z3950/pqf.properties`. The responder searches through the OPAC engine (`Koha::SearchEngine::Search`) and returns records with items, optionally including each item's status (`--add-item-status`). Intentional differences:

- **Hidden records**: Koha's Z39.50/SRU server does not filter `OpacHiddenItems` or `opac_suppression`. Elzevir searches in OPAC scope and checks again on read (items 13 and 15), as the task criterion requires;
- **`=` with words** requires all words in any order. In Koha, `pqf.properties` turns it into a phrase (`4=1`) for Zebra. "Teodora Lemos" finds "Lemos, Teodora";
- **Indexes**: only those in the item 9 table, which have a field in Elzevir's index. Koha indexes by item code are excluded;
- **Route** `/sru` on the web server instead of a separate port.

## 3. Parity

`livre` (search). Evidence:

- `elzevir-app::sru` (unit): CQL grammar, indexes, relations, and each diagnostic, parameters, and versions;
- `crates/elzevir/tests/sru.rs` with the 200 example records:
  - `explain` with and without `operation`;
  - search by title, author (words and phrase), barcode, year, ISBN with hyphen, Instance number, `and`/`or`/`not` and parentheses, over the Tantivy index;
  - pages with `startRecord` and `nextRecordPosition`, `maximumRecords=0`;
  - MARCXML with 952 and Dublin Core, `recordPacking=string`;
  - SRU 2.0 in the OASIS envelope;
  - hidden Instance excluded from total and records;
  - diagnostics 4, 5, 6, 7, 8, 10, 13, 16, 19, 27, 28, 61, 66, and 71;
  - **Elzevir's SRU client** (`elzevir-sources`) searching the Elzevir server in 1.2 and 2.0 and receiving records;
  - 404 without the section.

## 4. Outside this task

- `scan` (term list for an index) and stored result sets (`resultSetId`).
- Sorting (`sortBy`, `sortKeys`).
- Item status added to 952 (Koha's `--add-item-status`).
- SRU authority search.
- Z39.50: task 4.6c, which reuses field search from this task.
