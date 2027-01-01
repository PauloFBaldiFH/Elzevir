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
10. **ListMetadataFormats**: `oai_dc`, `marc21`, and `marcxml`, in that order, with the namespace and the schema of each, then `bibframe` (item 16a), with the namespace of the ontology and the schema the Open Archives Initiative publishes for RDF, `http://www.openarchives.org/OAI/2.0/rdf.xsd`. With `identifier`, return the same list for an existing record or `idDoesNotExist`.
11. **ListSets**: every set the library offers (items 11a to 11h), in `setSpec` order and in one answer: `setSpec`, `setName` and, for each paragraph of the description, a `dc:description` in one `setDescription`. A library with no sets answers `noSetHierarchy`, here and to `set` in a list. A `resumptionToken` here gives `badResumptionToken`, since none is ever sent.
12. **GetRecord** (`identifier`, `metadataPrefix`): the record in the requested format. A hidden record returns only the deleted header. A missing record gives `idDoesNotExist`.
13. **ListIdentifiers** and **ListRecords** (`metadataPrefix`, `from`, `until`, `set`, or just `resumptionToken`): records dated between `from` and `until` inclusive, **in ID order**, up to `max_count` per response. With `set`, only the records of that set (item 11c). A date-only `from` means `T00:00:00Z` and a date-only `until` means `T23:59:59Z`, as in Koha's `ResumptionToken`. No records gives `noRecordsMatch`.
14. **Continuation**: when more records remain, the response ends with `<resumptionToken cursor="N">`, where `N` is the number of records already returned in earlier responses. The token follows Koha's form, `<prefixo>/<cursor>/<from>/<until>/<set>/<próximo id>`, and only carries state. The next page rereads the database starting at the next ID, so a record that changes during harvest appears with its new date. On the last page of a continued list, the token is empty (`<resumptionToken cursor="N"/>`), as the protocol requires. An unreadable token, unknown prefix, negative cursor or ID, or more than 512 characters gives `badResumptionToken`.

### Sets

11a. A **set** (`W4-17`) has a `setSpec`, a name, a description (optional, its paragraphs separated by an empty line) and a **search of the OPAC**, written as the OPAC's address carries it (`q=…&f=…`). The `setSpec` has up to 80 characters, as in Koha: levels separated by `:`, each of letters without accents, digits and `-_.!~*'()`. The name has up to 200 characters and the description up to 4,000. A library keeps up to 200 sets.
11b. **What is in it.** The records the public finds with that search, no more and no less: a digital collection (`escopo=repositorios&f=digital_collection:…`), a branch (`f=branch:…`), a type of content (`f=content:…`) and any saved search are the same one rule, and what the OPAC does not show is in no set. The order of the search (`sort`) is ignored. A search the OPAC would only partly read (a filter or a field it does not have, a year that is not one, the repository's scope where there is no repository) or that would list the whole catalog **changes nothing in the set**, which would otherwise hold more than the library chose.
11c. **Listing and leaving.** `set=a` brings the records of `a` and of every set below it (`a:b`). The header of a record names each set it is in. The records of a set stay written, so one that leaves it goes out in the lists of that set as **deleted**, with only the set asked for in its header and the date it left, for as long as it stays out, while the whole repository still has it. Entering or leaving also moves the record's own datestamp (item 7), because its header changed. A header deleted for the whole repository (items 8 and 8a) names no set outside the list of one.
11d. **When it is read.** Before an answer to a request with no `resumptionToken`, and only when the search index or a set changed since the last reading. It is written through the writer, at most 2,000 records at a time, so that no desk waits for a large set. The sets are therefore as recent as the OPAC's search, with nothing to schedule. An index being filled again has less than the catalog, so until it reaches the point of the last reading the sets stay as they are. A record hidden meanwhile goes out as deleted at once, before the index knows it (item 8).
11e. **When the reading fails**, the answer has the sets as last read, and the log says why (`oai.sets_unread`). A harvest does not stop for it.
11f. **An empty set** is in `ListSets`, and listing it gives `noRecordsMatch`, as does a set that does not exist where others do.
11g. **A set deleted**, or given another `setSpec`, moves the datestamp of its records. A harvest of it under way gets `badResumptionToken`, and starts again. The protocol has no way to announce a set that ended; its records stay in the repository.
11h. **Who changes them.** The permission is the one of the catalog's policies (`catalog_policy`; Koha: `parameters.manage_oai_sets`). Refusals name what is wrong: a `setSpec` the protocol does not take or that another set has, a name that is empty or too long, a long description, a search that cannot be read, more sets than the limit, a set that no longer exists, and one changed meanwhile. What people change is in the History of the settings; what the server reads again is logged with counts only.
11i. **The screen**, Administration › "Harvest by other catalogs" (`/equipe/admin/coleta`). It lists every set by `setSpec`, with its name, what is in it in words, and how many records the public finds with its search now, linked to the same search in the OPAC. It says the address to harvest from or, with `[oai]` off, that nobody can harvest yet: sets can be prepared before it is turned on. A set whose search the OPAC no longer reads whole (item 11b) is marked, because it stopped following the catalog.
    - **What is in it** is chosen from the digital collections, the branches, their collections, the types of content and the saved searches (only those the OPAC reads whole), or is another search: the address of one made in the OPAC, pasted whole, or plain words. Its page, order and empty parts are left out. Something chosen in the list wins over what is typed.
    - "See how many records" counts without saving and links to them in the OPAC. Saving refuses with the reason, on the field to correct, and keeps what was typed. When someone else changed the set meanwhile nothing is saved: what was typed stays, and saving again is a decision.
    - Deleting asks once more, and says that no record is deleted and that whoever harvests is not told (item 11g).
    - Every change is a line of one History (`/equipe/admin/coleta/historico`), with the name, the `setSpec` and the search the set was left with.
11j. **The sets of Koha** come with the [switch](../migration/koha-cutover.md) (item 9g), with their `setSpec`, name and descriptions. A Koha set is a list of rules over MARC fields, and here a set is a search (item 11b), so a set comes only when a search finds **the same records**: its rules ask for the home branch (`952 $a`), the shelving location (`952 $c`) or the collection (`952 $8`) of an Item, and its "and" and "or" are what the filters of one search say (alternatives of one filter, all the filters together). A code that became a place in several branches is all of them.
11k. **The other sets** do not come, because the nearest search would hold other records without anybody noticing. The report of the switch names each one with its rules and the reason: a field read otherwise here (a heading, a language or a type of content comes to the catalog from more than one field), a rule that asks for what a record does not have, a code the catalog has no place for, a combination one search cannot say, no rule at all, or a `setSpec` the protocol does not take. The library makes them again on the screen of item 11i.

### Metadata

15. `marc21` and `marcxml` are the same **MARCXML** for one record (`<record xmlns="http://www.loc.gov/MARC21/slim">`), generated by [MARC writing](../marc/writing.md) for the Instance, **without item fields** (`952`), like Koha in simple mode (`include_items` disabled), unless the library chooses to send them (item 15a). The record carries `942 $n` for the hidden flag, as in export. Its fields are those of every public copy ([what the public does not see](../catalog/opac-visibility.md), item 11b), and so are the ones Dublin Core (item 16) is made from.
15a. **Sending the Items** is the library's choice, `catalog.portal.harvest_items` ([policy choices](../operations/policy-choices.md), item 28), off as in Koha. With it on, `marc21` and `marcxml` carry one `952` for each Item the public sees, and `bibframe` its `bf:Item`; `oai_dc` has nothing to say of an Item. An Item hidden by a [rule](../catalog/opac-visibility.md) never goes out. Neither does what is the staff's (Paulo, 2026-12-25): the note only the staff reads, the prices, and who sold or gave the Item. The subfields of MARC that go out are the closed list of [what the public does not see](../catalog/opac-visibility.md), item 11a.
15b. **The date follows the Items while they go out.** Adding, changing, moving or deleting an Item already moves its record's date (item 7). With the choice on, so does what the desk changes of an Item that goes out: a status, or the branch it is at. A loan by itself does not. Turning the choice on or off moves the date of every record with an Item, since all of them read otherwise, so harvesters receive those again. The form on the screen of item 11i says how many they are, the last change and its undo; the change is in the History of the catalog settings.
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
    - Beyond the crosswalk, for the works of the repository ([academic output](../repository/academic-output.md), items 3 and 11): `dc:rights` also gives `540` `$u`, the address of a licence, and `dc:date` gives `info:eu-repo/date/embargoEnd/` and the day from `506` `$g` when it is a whole date.
    Join subfields with one space. Fields repeat in record order within each tag. Omit elements that would be empty.

16a. `bibframe` is the record **as the catalog holds it** (`W4-17`), in RDF/XML: one `rdf:RDF` with the Work and the Instance the [export](../catalog/complete-bibframe.md) writes (item 28), never made from the MARC. It carries `xsi:schemaLocation`, so that a response with it validates. What the public does not see stays out:
    - the **Items**, unless the library sends them (item 15a), and always the subscriptions' summary holdings, which hold the staff's notes;
    - a link to a part or a host (`bf:hasPart`, `bf:partOf`) that is hidden from the OPAC or deleted.
    - what every public copy leaves out ([what the public does not see](../catalog/opac-visibility.md), item 11b).
    The covers are there, and so is the published deposit with its public files and its digital collections, as an open access `bf:Item` ([deposit](../repository/deposit.md), items 23 to 25).
    The IRIs start at `server.iri_base`, as in the staff's export, or else at `/bibframe` under `server.public_address`, or else under the host of the repository's `base_url`. They never follow the host of the request: a harvester keeps what it read.

### Limits, logging, and performance

17. A response has at most `max_count` records. A request never reads more than `max_count + 1` rows per page. Each record's date comes from the same page query. Its MARC is built one at a time, with no whole page kept in memory beyond the response.
18. Database failure gives **503** with short text, as in OPAC. A record that **cannot be written** in the format asked for (its stored MARC is damaged, or its text has a delimiter of ISO 2709) is in the catalog, so it is never told as deleted: a harvester would remove a record that exists (audit item I-3).
    - **ListRecords** passes over it and goes on. When a page has nothing else, the next one takes its place, since the protocol wants at least one record in a list; a list with nothing left gives `noRecordsMatch`. The cursor counts the records sent.
    - **GetRecord** gives `cannotDisseminateFormat`.
    - **ListIdentifiers** names it, since it reads no record.
    - The log names it (`oai.record_unwritable`), and [the system's health](../operations/system-health.md), item 8b, shows it to the staff until it can be written again.
    - `bibframe` does not go through MARC, so such a record still goes out in it. A long note is no reason to leave a record out: [MARC writing](../marc/writing.md), item 9.
19. Each request logs `oai.request` with verb, format, outcome (`answered`, an OAI error code, or `unavailable`), and records returned, without the client address.

## 2. Origin in Koha

- `opac/oai.pl` and `Koha::OAI::Server::Repository` (validation by `HTTP::OAI::Repository::validate_request`, formats `oai_dc`, `marc21`, `marcxml`, `OAI-PMH:archiveID`, `OAI-PMH:MaxCount`, `OAI-PMH:DeletedRecord`).
- `Koha::OAI::Server::Identify`, `ListMetadataFormats`, `ListSets`, `GetRecord`, `ListBase` (`ListIdentifiers`, `ListRecords`), `ResumptionToken`, and `DeletedRecord`.
- `Koha::OAI::Server::Repository::get_biblio_marcxml`: a record suppressed in OPAC or hidden by `OpacHiddenItems` is returned as deleted without metadata.
- `C4::OAI::Sets` and `misc/migration_tools/build_oai_sets.pl`.
- `koha-tmpl/intranet-tmpl/prog/en/xslt/MARC21slim2OAIDC.xsl` and `subfieldSelect` from `MARC21slimUtils.xsl`.
- Intentional differences:
  - typed configuration in `elzevir.toml` with explicit `base_url` instead of building the address from the request;
  - a set is an OPAC search, where Koha has rules on MARC fields (`oai_sets_mappings`), which can hold records the OPAC hides and are only read again by `build_oai_sets.pl` or `OAI-PMH:AutoUpdateSets`; here they are always as recent as the search. In Koha a record that leaves a set just stops being listed in it, and its date does not move (`Koha::OAI::Server::ListBase`), so a harvester that asks only for what changed keeps it; here it goes out as deleted from the set;
  - no extra formats file (`OAI-PMH:ConfFile`): whether the Items go out is one choice for every format that can carry them. The dump has the address of the file and not the file, so the switch asks the library to choose. Koha also sends the prices and the source of an Item, which stay in here (item 15a);
  - `ListMetadataFormats` gives one address in the `schema` and in the `metadataNamespace` of `marc21` and `marcxml`, where Koha writes two separated by a space, which is not the namespace of the records;
  - BIBFRAME, which Koha's repository does not offer without a stylesheet of the library's own;
  - Dublin Core joins subfields and parts of `dc:type` with a space (Koha's `xsl:value-of` joins the text without a separator, or with whitespace from indented MARCXML), does not repeat `520` and `521` in `dc:description`, omits empty elements, and omits `type="original"`, which the `oai_dc` schema does not have;
  - the date is the record version's date instead of `timestamp` from the `biblio_metadata` table;
  - the last page of a continued list carries an empty token.

## 3. Parity

`livre`: OAI-PMH is outside required parity. Koha is the reference for formats, identifier, and token, and the protocol for the rest.

Tests: `insta` snapshots of every verb and error, a full paged harvest with a hidden record in the middle (deleted header, no metadata), `from`/`until` at day and second boundaries, a modified token, and `bibframe` beside the staff's export of the same record, with a shown and a hidden part and with no Item, and Dublin Core for the MARC import test records compared with Koha XSL output recorded as a fixture.

Sets: `crates/elzevir/tests/oai_sets.rs` runs a **validator** of the protocol's rules (`oai_validator`), which asks only through HTTP, over the 200 records without sets and with them, with one hidden, one deleted and one merged, and proves items 11b to 11g; `crates/elzevir-store/tests/oai_sets.rs` has the changes, the refusals and what is written of who left; `crates/elzevir/tests/repository.rs` has the set of a digital collection.

Screen: `crates/elzevir/tests/harvest_sets_page.rs` proves item 11i through the running server (preview, saving, a pasted address, a change meanwhile, deletion, refusals on their field, permission and History), and `e2e/harvest-sets.mjs` the keyboard, the focus and the warning before what was typed is lost.

Switch: `koha_migration::oai_sets` has the rules that become a search and each reason for the others, and `crates/elzevir/tests/koha_switch_page.rs` the switch of a dump with both.

Items: `crates/elzevir/tests/oai.rs` proves items 15a and 15b in every format, with one Item hidden by a rule and one with a staff note and prices, and `harvest_sets_page.rs` the form, its undo and its History.

Records that cannot be written: `crates/elzevir/tests/long_notes.rs` proves item 18 over pages with damaged records, and `crates/elzevir/tests/health_page.rs` the warning in the running server.

## 4. Outside this task

- Extra formats by configuration.
- SRU and Z39.50 (4.6b and 4.6c).
- Response compression and a browser display XSLT (Koha's `OAI.xslt`).
