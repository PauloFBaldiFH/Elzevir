# Draft-source Z39.50 client (v0)

> Status: v0, task 4.3. Based on [draft sources](draft-sources.md) (port, result per server, 20 records per page), the [capture station](capture-station.md), Z39.50-2003 (ANSI/NISO Z39.50, ASN.1 in the ASN1 annex), and the Bib-1 attribute set. Task criterion: **the same drafts as in 4.1 come from Z39.50 servers and are recorded as fixtures. The decoder has a fuzzing target**.

Many libraries (National Library, Pergamum networks, other Koha installations) offer only Z39.50. This task puts a Z39.50 client behind the same `DraftSource` port as 4.1. The capture station (4.2) and `elzevir draft-search` list Z39.50 and SRU servers together in the order of the list.

The task has two parts, each in its own PR:

- **4.3a, protocol:** BER and the Init, Search, Present, and Close messages, with no network (items 1 to 14).
- **4.3b, client:** exchange with the server, configuration, character sets, and connection to the port (items 15 to 27).

## 1. Behavior

### BER (4.3a)

1. Messages are encoded and read in BER (X.690) by our own code, with no new dependency.
2. Reading rejects the following without panicking and without allocating beyond what it received:
   - length exceeding the remainder of the message or 8 MiB (the same limit as SRU);
   - nesting deeper than 32 levels;
   - a tag number over 4 bytes or an integer over 8 bytes.
2a. An element with an indefinite length (X.690, 8.1.3.6) is read like one with a definite length, within the same limits. Its end is found as the bytes arrive, without starting over at each read and without reading past it. On a primitive element it is an error. Messages Elzevir writes always have definite lengths.
3. An unknown element inside a known message is skipped, so server extensions do not break reading.

### Messages (4.3a)

4. **Init**: versions 2 and 3, `search` and `present` options, preferred message size and exceptional record size of 8 MiB, implementation name `Elzevir`, and the program version. No authentication in this task.
5. **Init response**: the outcome (accepted or refused). The server message is not read because it comes in free-form fields (`userInformationField`, `otherInfo`) that each server fills differently.
6. **Search**: database(s) from configuration, result set `default`, `smallSetUpperBound = 0`, `largeSetLowerBound = 1`, `mediumSetPresentNumber = 0` (search returns no records, which come in Present), and the Type-1 (RPN) query with the Bib-1 attribute set.
7. **Type-1 query**, following Koha's rule (`C4::Breeding::_bib_build_query` and `_build_query`):
   1. filled-in fields in alphabetical order by their Koha names (`author`, `isbn`, `issn`, `srchany`, `title`; Elzevir's `any` is Koha's `srchany`);
   2. each with Koha's attributes: ISBN `1=7 5=1`, ISSN `1=8 5=1`, title `1=4`, author `1=1003`, any field `1=1016`, and the rest of Koha's form ([copy cataloging](copy-cataloging.md), items 16c and 16d): year `1=31`, subject `1=21`, LC call number `1=16 2=3 3=1 4=1 5=1 6=1`, Dewey `1=16`, control number `1=12`, standard number `1=1007`. A server may have its own ([copy cataloging](copy-cataloging.md), item 12);
   3. terms joined by left-associative `and`, as in Koha's PQF `@and @and t1 t2 t3`: `(t1 and t2) and t3`;
   4. the term is sent as `general` (byte string) in UTF-8, with ISBN already normalized ([draft sources](draft-sources.md), item 7).
8. **Search response**: total records, search status, and the diagnostic if present (Bib-1 condition number and additional text).
9. **Present**: set `default`, first record `(página - 1) × 20 + 1`, up to 20 records, preferred syntax USMARC/MARC21 (`1.2.840.10003.5.10`) or, when the server is configured so, UNIMARC (`1.2.840.10003.5.1`), and element set `F` (full, as in Koha).
10. **Present response**: records, each as the ISO 2709 bytes received in `EXTERNAL` (`octet-aligned`) with the syntax OID. A diagnostic in place of one record (`surrogateDiagnostic`) or a record in a syntax other than those two counts as unreadable. Each record is read by the syntax it came in, not by the one asked for. A diagnostic in place of all records becomes a refusal.
11. **Close**: reason `finished`, sent at the end without waiting for a response.
12. A message different from the one expected at that step (for example, `Close` from the server instead of a Search response) is a refusal, with the close reason where available.
13. A diagnostic's text is `<condição>: <texto adicional>` (or only the condition), truncated at 300 characters, as in 4.1.
14. The message reader has a fuzzing target (`z3950_pdu`). Tests use messages assembled byte by byte from the standard's ASN.1, never the network.

### Client (4.3b)

15. A Z39.50 server is in the same list as the SRU ones, in the database. `elzevir.toml` gives its first entries, in the same `[[draft_sources]]` list ([draft sources](draft-sources.md), item 16):

    ```toml
    [[draft_sources]]
    name = "Biblioteca de exemplo"
    kind = "z3950"
    host = "z3950.example.org"
    port = 210                 # opcional
    database = "catalogo"      # uma ou mais, separadas por vírgula
    syntax = "usmarc"          # opcional: usmarc ou unimarc
    encoding = "auto"          # opcional: auto, utf-8, marc-8 (usmarc) ou iso-5426 (unimarc)
    attributes = "4=1"         # opcional: atributos de toda busca
    group = "grupo"            # opcional, com login
    login = "biblioteca"       # opcional
    needs_password = true      # opcional: a senha é digitada na tela
    own_network = false        # opcional: true se fica na rede da própria biblioteca
    timeout_seconds = 10       # opcional, de 1 a 60
    enabled = true             # opcional

    [draft_sources.fields]     # opcional: atributos de um campo
    title = "1=4 5=100"
    ```

16. `name`, `timeout_seconds`, and `enabled` work as in SRU. `host` is required (name or address, with no scheme or port, colons only in an IPv6 address). `port` goes from 1 to 65535. `database` is required, with each name at most 64 characters. `syntax` is Koha's setting of the same name; `unimarc` is refused on a server of authority records, because UNIMARC authorities are not read from servers yet. `encoding` accepts `marc-8` only with `usmarc` and `iso-5426` only with `unimarc`. `attributes` and `fields` are the attributes of [copy cataloging](copy-cataloging.md), item 12, and `group`, `login` and `needs_password` are its items 10 to 10e; no key holds a password. `own_network` is its item 22a, for both protocols. SRU keys (`url`, `version`, `record_schema`) are errors on a Z39.50 server, and Z39.50 keys are errors on an SRU server.
17. A draft's origin is `z3950:<name>`.
18. The exchange is connect, Init, Search, and Present if the total reaches the requested page, then Close. The server timeout applies to the whole exchange, rather than each step.
18a. **A page sent in parts.** A server sends only the records that fit its message size (`presentStatus` `partial-2`, for example) and may send fewer than asked for other reasons. Elzevir counts what came, without relying on the status, and asks again for the rest of the page, on the same connection and within the same deadline, until the page is whole. It stops when the server sends nothing, sends a diagnostic, closes, runs out of time, or repeats the page from its start. What already came is kept, and the number of records the server did not send goes to the result (**missing**), which the screen and the command show.
19. Connection refused, DNS failure, or timeout: **no response**. Init refused: **refused**, "init refused." Incomplete message (server closes the connection midway): **no response**. Unreadable message: **refused**, "unreadable Z39.50 message." A diagnostic in Search or Present: **refused**, with the text from item 13.
20. Page beyond the total: **matches**, with the total and no drafts, without Present.
21. Character set for each record, following Koha's conversion (`C4::Charset::MarcToUTF8Record` for MARC21). With `encoding = "auto"`, leader position 09 of `a` means UTF-8 and all other values mean MARC-8, unless the record has letters beyond ASCII and all of them are UTF-8: some servers send UTF-8 and leave position 09 blank, and MARC-8, which writes an accent as one byte before an ASCII letter, is not UTF-8. `utf-8` and `marc-8` force decoding. The record is converted to UTF-8 (leader 09 = `a`) before summary and mapping. Diacritics stay decomposed in the record received, as `MARC::Charset` leaves them, and the model joins them ([character conversion](../marc/character-conversion.md), item 16). Intentional difference: Koha only reads the character set from server configuration (`iso-5426` when omitted) and ignores conversion errors. Here `auto` goes by the leader and the bytes, and an unconvertible record is skipped (item 22).
21a. **UNIMARC records.** With `encoding = "auto"`, `100 $a/26-29` says the character set (ISO 5426 or UTF-8), as in the [import](unimarc.md). `utf-8` and `iso-5426` force it, for servers whose records declare one set and use another. A record with `200` and no `245` is UNIMARC even when the server calls it USMARC. It becomes a draft as in [draft sources](draft-sources.md), item 14b.
22. Records that are not valid ISO 2709 or cannot be converted are skipped and counted, as with SRU.
23. Networking stays outside the `elzevir-sources` crate. It receives a connection port (open a byte stream with a deadline), and the binary supplies the TCP connection.
24. The TCP connection uses the remaining time for the exchange on the name lookup, the connection, and each read and write, and does not use TLS (library Z39.50 uses plain TCP).
25. `elzevir draft-search` and the capture station list Z39.50 and SRU servers together in the order of the list.
26. End-to-end command test with a fake Z39.50 server on a local port, answering with recorded messages.
27. The station log ([capture station](capture-station.md), item 15) works the same for Z39.50.

## 2. Origin in Koha

- Search: `C4::Breeding::Z3950Search`, `_bib_build_query`, `_build_query`, and `_create_connection` (ZOOM with `elementSetName = F`, `preferredRecordSyntax`, `databaseName`, `user`, `password`).
- Character set: `C4::Breeding::_handle_one_result` and `C4::Charset::MarcToUTF8Record`.
- Registry: table `z3950servers` (`host`, `port`, `db`, `syntax`, `encoding`, `timeout`, `userid`, `password`, `attributes`).
- Intentional differences: no extra attributes per server (`attributes`), and no per-server XSLT in this task. The attributes, the login and the password came with `CC2-04` ([copy cataloging](copy-cataloging.md), section 3).

## 3. Parity

CLAUDE.md puts Z39.50 on the parity list. Parity applies to the **server** (task 4.6), which responds to clients in other libraries. This client follows Koha in query and character set, and the tests do not use the network.

## 4. Outside this task

- Other syntaxes (XML), UNIMARC authorities, UNIMARC in character sets other than ISO 5426 and UTF-8, and `Scan`.
- Named result sets and multiple searches on one connection.
