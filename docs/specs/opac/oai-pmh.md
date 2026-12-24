# OAI-PMH harvesting of the public catalog (v0)

> Status: v0, task 4.6a. Based on [doc 03](../../architecture/03-reconstruction-strategy.md), Phase 4, task 4.6, [OPAC](search-and-record.md), [OPAC visibility](../catalog/opac-visibility.md), [MARC writing](../marc/writing.md), and the [OAI-PMH 2.0](https://www.openarchives.org/OAI/openarchivesprotocol.html) protocol. Task criterion: **an external client finds and harvests records visible in the OPAC, with hidden records excluded**.

Task 4.6 has three parts, each in its own PR:

- **4.6a, OAI-PMH** (this spec): harvest OPAC records through `/oai`.
- **4.6b, SRU server**: search OPAC through SRU 1.2/2.0 with CQL, in its own spec.
- **4.6c, Z39.50 server**: the same search through Z39.50, using BER from [task 4.3](../catalog/z3950-client.md), in its own spec.

An OAI record is an **Instance**, just as a Koha record is a `biblio`. It is the unit MARC export writes and OPAC displays at `/record/{id}`.

## 1. Behavior

### Configuration

1. The `[oai]` section of `elzevir.toml` enables the repository. With no section or `enabled = false`, `/oai` returns **404**, like Koha with `OAI-PMH` disabled (the default).
2. Keys:
   - `enabled` (default `false`);
   - `repository_identifier`: identifier prefix (Koha's `OAI-PMH:archiveID`). Required when enabled, 1 to 64 characters consisting of letters, digits, `.`, `-`, and `_`;
   - `base_url`: public `/oai` address reported by `Identify`, `http://` or `https://`, with no query or fragment. Required when enabled because a server behind a proxy does not know its own address, and the `Host` header comes from the client;
   - `repository_name`: name reported by `Identify` (Koha's `LibraryName`), 1 to 200 characters. Required when enabled;
   - `admin_email`: one or more addresses. Required when enabled because OAI-PMH requires at least one;
   - `max_count`: records per page, 1 to 1,000 (default **50**, like `OAI-PMH:MaxCount`).
   An unknown key or invalid value prevents server startup with a message for the field.

### Request and response

3. `GET /oai?verb=…` and `POST /oai` with an `application/x-www-form-urlencoded` body (up to 8 KiB) accept the same arguments. The response is `text/xml; charset=utf-8` with status 200 even with an OAI error, as the protocol requires. The route is in OPAC, with no session.
4. The response follows the OAI-PMH 2.0 schema: `responseDate` (now in UTC, `AAAA-MM-DDThh:mm:ssZ`), `request` with the `base_url` and accepted arguments (omitting them for `badVerb` or `badArgument`), and the verb element or `error` elements.
5. Validation before any read:
   - missing, repeated, or unknown verb: `badVerb`;
   - repeated argument, unknown for the verb, missing required argument, or value longer than 256 characters: `badArgument`;
   - `resumptionToken` combined with any argument besides `verb`: `badArgument`;
   - `from` or `until` outside `AAAA-MM-DD` and `AAAA-MM-DDThh:mm:ssZ`, different granularities for the two, or `from` after `until`: `badArgument`;
   - `metadataPrefix` outside the item 8 list: `cannotDisseminateFormat`.
   Multiple errors are returned together, as in Koha's `validate_request`.

### Identifiers, datestamps, and deleted records

6. A record identifier is `<repository_identifier>:<id da Instância>`, like Koha's `<archiveID>:<biblionumber>`. An identifier with another prefix or a remainder that is not a positive integer gives `idDoesNotExist`.
7. The **record datestamp** (`datestamp`) is the last time the Instance version increased (`instances.row_version`), in UTC with seconds. This is the version used by the OPAC cache, so everything changing the displayed record counts: Instance and Work edits, renaming a linked authority, adding an item, or the hidden flag. The new migration stores this date in its own table, populated by the same writer command. Existing Instances use the migration time.
8. An Instance **hidden from OPAC** appears as **deleted**, with header only, `status="deleted"`, and the date it was hidden, never metadata. A harvester that already has the record removes it, and OAI gives out no hidden data. Identify declares `deletedRecord` = `persistent`. The deleted marker stays while the Instance is hidden. When it becomes visible again, the complete record is returned with the date of its return. One merged into another record appears as deleted too, until the merge is undone ([record merge](../catalog/record-merge.md), item 43).
8a. A **deleted Instance** ([record bin](../catalog/record-bin.md), item 59) is the same deleted header, dated by its deletion, in its place in the list, and stays there for ever, also after it is deleted for good, because the number is never given again. Restored, it is a complete record again, dated by its return. Koha: `deletedbiblio`, with `OAI-PMH:DeletedRecord` = `persistent`.

### Verbs

9. **Identify**: `repositoryName`, `baseURL`, `protocolVersion` 2.0, `adminEmail` (one per address), `earliestDatestamp` (earliest date from item 7, or `0001-01-01T00:00:00Z` when there are no records, as in Koha), `deletedRecord` `persistent`, and `granularity` `YYYY-MM-DDThh:mm:ssZ`. It has no `description`, as in Koha, and no `compression`.
10. **ListMetadataFormats**: `oai_dc`, `marc21`, and `marcxml`, in that order, with Koha schemas and namespaces, then `bibframe` (item 16a), with the namespace of the ontology and the schema the Open Archives Initiative publishes for RDF, `http://www.openarchives.org/OAI/2.0/rdf.xsd`. With `identifier`, return the same list for an existing record or `idDoesNotExist`.
11. **ListSets**: `noSetHierarchy` because v0 has no sets. `set` in `ListIdentifiers` or `ListRecords` also gives `noSetHierarchy`.
12. **GetRecord** (`identifier`, `metadataPrefix`): the record in the requested format. A hidden record returns only the deleted header. A missing record gives `idDoesNotExist`.
13. **ListIdentifiers** and **ListRecords** (`metadataPrefix`, `from`, `until`, `set`, or just `resumptionToken`): records dated between `from` and `until` inclusive, **in ID order**, up to `max_count` per response. A date-only `from` means `T00:00:00Z` and a date-only `until` means `T23:59:59Z`, as in Koha's `ResumptionToken`. No records gives `noRecordsMatch`.
14. **Continuation**: when more records remain, the response ends with `<resumptionToken cursor="N">`, where `N` is the number of records already returned in earlier responses. The token follows Koha's form, `<prefixo>/<cursor>/<from>/<until>/<set>/<próximo id>`, and only carries state. The next page rereads the database starting at the next ID, so a record that changes during harvest appears with its new date. On the last page of a continued list, the token is empty (`<resumptionToken cursor="N"/>`), as the protocol requires. An unreadable token, unknown prefix, negative cursor or ID, or more than 512 characters gives `badResumptionToken`.

### Metadata

15. `marc21` and `marcxml` are the same **MARCXML** for one record (`<record xmlns="http://www.loc.gov/MARC21/slim">`), generated by [MARC writing](../marc/writing.md) for the Instance, **without item fields** (`952`), like Koha in simple mode (`include_items` disabled). The record carries `942 $n` for the hidden flag, as in export.
16. `oai_dc` is **Simple Dublin Core**, derived from that MARC using the rules of Koha's `MARC21slim2OAIDC.xsl`, in this order:
    - `dc:title`: `245 $a $b $f $g $h $k`;
    - `dc:creator`: each `100`, `110`, `111`, `700`, `710`, `711`, and `720`, with its subfields;
    - `dc:type`: `collection` when leader 07 is `c`, `manuscript` when leader 06 is `d`, `f`, `p`, or `t`, and type by leader 06 (`text`, `cartographic`, `notated music`, `sound recording`, `still image`, `moving image`, `three dimensional object`, `software, multimedia`, `mixed material`) in one element, space-separated, then one per `655` with subfields;
    - `dc:publisher` (`260`/`264` `$a $b`) and `dc:date` (`$c`), `260` entries first, then `264`;
    - `dc:language`: `008` positions 35 to 37;
    - `dc:format`: each `856 $q`;
    - `dc:description`: first `$a` from each `520`, each `521`, and other `501` to `599` except `506`, `530`, `540`, and `546` (`500` is excluded as in the XSL, which requires a tag greater than 500);
    - `dc:subject`: `600`, `610`, `611`, `630`, `650`, and `653`, `$a $b $c $d $q`;
    - `dc:coverage`: `752 $a $b $c $d`;
    - `dc:relation`: `530 $a $b $c $d $u`, and `$o $t` from linking fields `760` to `787`;
    - `dc:identifier`: first `$u` from each `856`, and `URN:ISBN:` with the first `$a` from each `020`;
    - `dc:rights`: first `$a` from each `506` and each `540`.
    Join subfields with one space. Fields repeat in record order within each tag. Omit elements that would be empty.

16a. `bibframe` is the record **as the catalog holds it** (`W4-17`), in RDF/XML: one `rdf:RDF` with the Work and the Instance the [export](../catalog/complete-bibframe.md) writes (item 28), never made from the MARC. It carries `xsi:schemaLocation`, so that a response with it validates. What the public does not see stays out:
    - the **Items**, as in `marc21` and `marcxml` (item 15), and the subscriptions' summary holdings, which hold the staff's notes;
    - a link to a part or a host (`bf:hasPart`, `bf:partOf`) that is hidden from the OPAC or deleted.
    The covers are there, and so is the published deposit with its public files and its digital collections, as an open access `bf:Item` ([deposit](../repository/deposit.md), items 23 to 25).
    The IRIs start at `server.iri_base`, as in the staff's export, or else at `/bibframe` under `server.public_address`, or else under the host of the repository's `base_url`. They never follow the host of the request: a harvester keeps what it read.

### Limits, logging, and performance

17. A response has at most `max_count` records. A request never reads more than `max_count + 1` rows per page. Each record's date comes from the same page query. Its MARC is built one at a time, with no whole page kept in memory beyond the response.
18. Database failure gives **503** with short text, as in OPAC. Failure building a record (invalid MARC) returns the record as deleted and logs the error so harvesting can continue. `bibframe` does not go through MARC, so such a record still goes out in it.
19. Each request logs `oai.request` with verb, format, outcome (`answered`, an OAI error code, or `unavailable`), and records returned, without the client address.

## 2. Origin in Koha

- `opac/oai.pl` and `Koha::OAI::Server::Repository` (validation by `HTTP::OAI::Repository::validate_request`, formats `oai_dc`, `marc21`, `marcxml`, `OAI-PMH:archiveID`, `OAI-PMH:MaxCount`, `OAI-PMH:DeletedRecord`).
- `Koha::OAI::Server::Identify`, `ListMetadataFormats`, `ListSets`, `GetRecord`, `ListBase` (`ListIdentifiers`, `ListRecords`), `ResumptionToken`, and `DeletedRecord`.
- `Koha::OAI::Server::Repository::get_biblio_marcxml`: a record suppressed in OPAC or hidden by `OpacHiddenItems` is returned as deleted without metadata.
- `koha-tmpl/intranet-tmpl/prog/en/xslt/MARC21slim2OAIDC.xsl` and `subfieldSelect` from `MARC21slimUtils.xsl`.
- Intentional differences:
  - typed configuration in `elzevir.toml` with explicit `base_url` instead of building the address from the request;
  - no sets (`oai_sets`) or extra formats file (`OAI-PMH:ConfFile`) in v0;
  - BIBFRAME, which Koha's repository does not offer without a stylesheet of the library's own;
  - Dublin Core joins subfields and parts of `dc:type` with a space (Koha's `xsl:value-of` joins the text without a separator, or with whitespace from indented MARCXML), does not repeat `520` and `521` in `dc:description`, omits empty elements, and omits `type="original"`, which the `oai_dc` schema does not have;
  - the date is the record version's date instead of `timestamp` from the `biblio_metadata` table;
  - the last page of a continued list carries an empty token.

## 3. Parity

`livre`: OAI-PMH is outside required parity. Koha is the reference for formats, identifier, and token, and the protocol for the rest.

Tests: `insta` snapshots of every verb and error, a full paged harvest with a hidden record in the middle (deleted header, no metadata), `from`/`until` at day and second boundaries, a modified token, and `bibframe` beside the staff's export of the same record, with a shown and a hidden part and with no Item, and Dublin Core for the MARC import test records compared with Koha XSL output recorded as a fixture.

## 4. Outside this task

- Sets (`ListSets` with `oai_sets`), extra formats by configuration, and items in MARCXML.
- SRU and Z39.50 (4.6b and 4.6c).
- Response compression and a browser display XSLT (Koha's `OAI.xslt`).
