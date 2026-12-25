# Draft sources: common port and SRU client (v0)

> Status: v0, task 4.1. Based on the [interaction spec](../../UI_BIBFRAME_INTERACTION_SPEC.md) §17.1, the [draft sources](../../architecture/04-decisions.md) decision in doc 04, [import](import.md), and [matching](record-matching.md). Task criterion: **search by ISBN, title, and author returns drafts from each configured server with their origin. An unavailable server appears as "no response."**

When cataloging a book the library does not have yet, the cataloger wants to start from another library's record (the National Library, Library of Congress, another network) instead of typing everything. This task adds the port through which those sources enter and the first client, SRU. The screen (capture station) and approval are task 4.2. Z39.50 is 4.3.

## 1. Behavior

### Port

1. The application layer defines the `DraftSource` port. It receives a query and a page and returns an outcome for each server:
   - **matches**: the total reported by the server, the drafts for the page, how many of its records were unreadable, and how many the server announced and did not send;
   - **no response**: the server did not respond within its timeout, or the connection failed;
   - **refused**: the server returned a diagnostic (unsupported query, unknown index), with the text from the server.
2. A draft is a MARC21 record, or the MARC21 projection of a UNIMARC one (items 14a and 14b), read by Elzevir's MARCXML reader (with its limits), along with its origin, `sru:<nome do servidor>`. This task does not save the draft anywhere. It exists only in the response.
3. For the results list, each draft includes a summary extracted from MARC using the same mapping as import, without the originating library's local `9XX` fields (an incomplete `952` would cause the mapping to reject the record): title, responsibility, edition, publication (place, publisher, date), and ISBNs.
4. The servers are queried **in parallel**, at most 6 at a time ([copy cataloging](copy-cataloging.md), items 13 to 14), each with its own timeout. A slow server does not hold up the others. The port returns when all have responded or timed out.
5. Results follow the order of the library's list of servers.

### Query

6. The query has the fields `isbn`, `issn`, `title`, `author`, `any` (any field), `year`, `subject`, `lc_call_number`, `dewey`, `control_number`, and `standard_identifier` ([copy cataloging](copy-cataloging.md), item 16c). At least one field must be filled in. An empty or whitespace-only field does not count. Each value is at most 256 characters.
7. ISBNs are normalized as in [barcode scanning](barcode-scan.md), with hyphens and spaces removed. An ISBN with an incorrect check digit is sent as typed because the source may have recorded it that way.
8. The CQL query follows Koha's rule (`C4::Breeding::_build_query` and `_translate_query`):
   1. filled-in fields, in alphabetical order by the name Koha gives them, become `<índice>="<valor>"`, joined by ` and `;
   2. each field's index comes from the server's `fields` map (for example, `isbn = "bath.isbn"`);
   3. a field with no index in the map uses the `any` index. With no `any` index, the field goes without an index (`"<valor>"`, a CQL search anywhere).
9. Intentional difference: within a value, `"` and `\` are escaped (`\"` and `\\`) so typed text never changes the query's form. Koha does not escape them.
10. Pages have 20 records, as in Koha (`hits_per_page`). Page `n` requests `startRecord = (n - 1) × 20 + 1`. Maximum page: 50.

### SRU request and response

11. The request is `GET <url>?operation=searchRetrieve&version=<versão>&query=<CQL>&startRecord=<n>&maximumRecords=20&recordSchema=<esquema>`, with URL-encoded values. Default version `1.2` (`2.0` is also accepted), default schema `marcxml`. The record arrives as XML rather than escaped text: `recordPacking=xml` in 1.2 and `recordXMLEscaping=xml` in 2.0.
12. Only `http` and `https`. The server URL comes from the library's list, never from what a search sends.
12a. A server may cap a response below the 20 records asked for. Elzevir then asks for the rest of the page (`startRecord` after the last record received, `maximumRecords` with what is missing) until the page is whole, all within the server's time limit. It stops when a response brings no record, fails, or repeats the page from its start. What already came is kept, and the rest is counted as not sent.
13. Response reads are bounded: a body of at most 8 MiB, no more than 20 accepted records per response, and each record goes through the MARCXML reader with its limits.
14. Extract `numberOfRecords`, the `recordData` elements containing the MARC record (`marc:record` or unprefixed `record`), and `diagnostics` from the response. A diagnostic becomes **refused** with the server message (up to 300 characters). Invalid MARC records are skipped and counted, and other records continue.
14a. **Layouts read.** The `record` element may be in the MARCXML namespace, in one of the two MarcXchange namespaces (ISO 25577, `info:lc/xmlns/marcxchange-v1` and `-v2`, which the French National Library uses for UNIMARC), or in no namespace when it is directly in `recordData` (as Sudoc documents). A `record` whose `type` is not `Bibliographic` is skipped and counted. The file import keeps reading only the MARCXML namespace.
14b. **UNIMARC.** A record with `200` and no `245` is UNIMARC, whatever the schema asked for. It becomes a draft through its MARC21 projection ([UNIMARC](unimarc.md)), and an authority record or one with unreadable characters is skipped and counted. Approving it stores the projection as the source record and the UNIMARC record beside it, as the import does, so that exporting it unchanged as UNIMARC gives back what the server sent. Both are kept in UTF-8 and without the `9XX` fields of the library they came from, and the declared character set is recorded. Fields the projection does not cover stay only in the UNIMARC record.
15. An HTTP status outside 2xx becomes **refused** with the status code. A network error or timeout becomes **no response**.

### Configuration

16. The list of servers is in the database ([copy cataloging](copy-cataloging.md), section 1). Servers under `[[draft_sources]]` in `elzevir.toml` enter it once, in their order (item 3 there), and are ignored afterwards:

    ```toml
    [[draft_sources]]
    name = "Biblioteca de exemplo"
    kind = "sru"
    url = "https://sru.example.org/catalogo"
    version = "1.2"            # opcional, 1.2 ou 2.0
    record_schema = "marcxml"  # opcional
    timeout_seconds = 10       # opcional, de 1 a 60
    enabled = true             # opcional
    [draft_sources.fields]
    isbn = "bath.isbn"
    title = "dc.title"
    author = "dc.creator"
    any = "cql.anywhere"
    ```

17. `name` is required, unique, and at most 80 characters. It is what appears in the origin (`sru:<name>`). `kind` accepts `sru` and `z3950` ([Z39.50 client](z3950-client.md), items 15 and 16). A key specific to one kind is an error on a server of the other kind. Invalid configuration prevents startup and gives a message about the invalid field, as for the rest of `elzevir.toml`.
18. With no bibliographic server in use, the screen does not offer the search, and it returns as soon as one is in use.
19. The configuration comes with no sample servers from any institution. Each library adds its own. [ADR 0032](../../adr/0032-copying-records-from-other-catalogs.md) changed this: a starting list of public servers comes as a separate data file, with every server unmarked ([copy cataloging](copy-cataloging.md), items 40 and 40a).

### Privacy and logging

20. The query goes only from the Elzevir server to the source. The browser never contacts the source.
21. The query carries only the bibliographic terms entered, never patron or session data.
22. When the screen queries sources, the log records the server's configuration position, result (matches, no response, refused), and elapsed time, without query terms or server name ([capture station](capture-station.md), item 15).

### Command-line diagnostics

23. `elzevir draft-search --data-dir <dir> [--isbn] [--issn] [--title] [--author] [--any] [--year] [--subject] [--lc-call-number] [--dewey] [--control-number] [--standard-identifier] [--page]` queries the servers in use in the library's list and prints, per server, the total and one line per draft (title, author, edition, publication, ISBNs), how many records were unreadable or not sent, "no response," or "refused" with the message. This lets the library check its servers before cataloging. It reads the list while the server runs, without changing it. Before the first start with the list, it reads the servers of `elzevir.toml`. If no server is in use, the command exits with an error and says so.
24. The HTTP transport uses system certificates and accepts `http` only because the library configured it. It follows up to 3 redirects and reads at most 8 MiB.

### Places that use the port

25. The capture station ([capture station](capture-station.md)) and the record search of a new order line ([orders](../acquisitions/orders.md), item 12a). Both ask one source at a time, keep the drafts in the same place on the server and make the record in the same way.

## 2. Origin in Koha

- Source search: `C4::Breeding::Z3950Search` (both Z39.50 and SRU through ZOOM), with `_bib_build_query`, `_build_query`, `_translate_query`, and `_create_connection`.
- Server registry: table `z3950servers` (`servername`, `host`, `port`, `db`, `servertype` `zed`/`sru`, `sru_fields`, `sru_options`, `syntax`, `encoding`, `timeout`, `rank`, `checked`) and `admin/z3950servers.pl`.
- Intentional differences: what the library does with a server is one state (in use, listed or hidden) where Koha has only `checked`, changes are audited, escaping CQL values (item 9), and no per-server XSLT transformation (`add_xslt`), since the draft goes through the same mapping as import.

## 3. Parity

This is outside the parity areas (the Z39.50 parity requirement in CLAUDE.md applies to the server, task 4.6). Query translation follows Koha for consistency. The tests use SRU responses recorded in fixtures and never use the network.

## 4. Outside this task

- Capture station, preview, and approval: task 4.2.
- Z39.50: task 4.3.
- Authority sources: task 4.4.
- Server registration through the screen: `CC2-02` ([copy cataloging](copy-cataloging.md), section 1).
