# Copy cataloging: servers, search, panel and discovery

> Status: v0, approved by Paulo on 2026-12-22 with [ADR 0032](../../adr/0032-copying-records-from-other-catalogs.md). Each section names the card of [doc 03](../../architecture/03-reconstruction-strategy.md) that delivers it, and nothing in a section holds before its card is on `main`. The card refines its own section before code. Extends [draft sources](draft-sources.md), the [Z39.50 client](z3950-client.md), the [capture station](capture-station.md), and [record matching](record-matching.md).

A cataloger with a book the library lacks finds it in another catalog, compares it with what the library has, and brings only what is needed, without leaving the page.

## 1. The list of servers (`CC2-01`, `CC2-02`)

`CC2-01` brings the list, its commands and the entry of `elzevir.toml`. `CC2-02` is delivered in three parts: the screen, with the ceiling of item 6; the test of a server (items 5 to 5e); then the search that honours each operator's marks (item 4a), with where they are made.

1. A server has a name, a protocol (Z39.50 or SRU) with its address, what it holds (bibliographic or authority records), a time limit, a position, a country, and one state: **in use** (asked by a search), **listed** (kept, not asked) or **hidden** (kept out of the everyday list). One state and not two marks, so a hidden server is never asked. A Z39.50 server also has its databases, a record format and a character set; an SRU server has its version, record schema and search indexes.
2. The name is unique among servers of the same protocol, because it is the origin written in the record (`z3950:<name>`, `sru:<name>`). Renaming a server does not rewrite the origins of records already brought. The rules for each field are those of [draft sources](draft-sources.md), items 16 and 17, and the [Z39.50 client](z3950-client.md), item 16, wherever the server is written.
3. Servers of `elzevir.toml` enter the list once, at the first start that finds any, after those already listed, in their order: `enabled = false` enters as listed. A server whose protocol and name are already listed is skipped. From then on the file's sections are ignored, also when the library removes every server, and each start says so. An invalid section still prevents startup, as in any part of the file.
4. Creating, editing, changing the state, moving and removing need the permission `catalog_servers` ([staff profiles](../operations/staff-profiles.md), item 43h) and show in the server's History. The entry of the file shows there too, with no author. An edit made over an older version is refused with the current one. A move changes places with the nearest server shown with it: the same kind of records, and both hidden or neither.
4a. Marking which servers a search asks belongs to whoever catalogs and is kept per operator; the library's list is the starting point, and taking the mark away returns to it. A mark is a preference of a person: it needs cataloguing, not `catalog_servers`, and is not in the server's History.
4b. A change takes effect in the next search, without a restart. The number of a removed server is never given to another.
4c. The choice is made in the search itself, in the capture station and in the "+ Authority" form. "Servers asked: 3 of 8" opens into one box for each server in use or listed, in the order of the list. Each box is kept as soon as it is ticked or unticked, for that operator alone. A hidden server is not offered. A box brought back to what the library's list says keeps no mark, so the server follows the list again, and a button does that for all of them at once.
4d. The servers that go on being asked keep the answers already shown. A server ticked after a search is asked that same search at once, and only it.
4e. The ceiling of item 6 counts the servers of the operator's choice, and the boxes past it say that they are left out. With no box ticked, the page says that no server is asked and what to do.
4f. The search from a row of a form, the record search of a new order line ([orders](../acquisitions/orders.md), item 12a) and the check of an ISBN read from photos ask the servers of the operator's choice too, without showing the boxes. The command line asks the library's list.
5. **Test** runs one search and reads one record. It states the step that failed and how long each step took.
5a. It is on the page of a server, where it uses the fields as typed and saves nothing, and on each row of the list, where it uses what is kept and opens that page with the result. A server need not be in use, or be in the list yet. The operator may choose the word looked for. Left blank, the word is a common one of the language of the interface. A bibliographic server is searched by title and an authority one by name of person.
5b. The steps are the address of the name, the connection, the greeting (Z39.50 only), the search, and the record. An SRU server sends the record with the answer of the search, so the two share one time, and its certificate is a step only when it fails. All of them run within the time limit of the server, the first two in the times of item 14, and the first failure ends the test.
5c. A failure states the step, the reason and what to do: no address for the name, no answer in time, nothing on that port, connection closed, certificate not valid, a refusal in the words of the server, no record sent, or a record that a search could not use. Time running out while connecting mentions the network of the library, because a blocked port looks like that.
5d. A search that finds nothing is not a failure. The page says that the server answered, that no record was read, and that another word may tell more.
5e. When the computer reaches the web through a proxy, the proxy finds and reaches an SRU server. The name and the connection are then not tested apart, since the computer may be unable to do it.
6. The screen warns above 20 servers in use, because each one costs time and courtesy. A search asks at most 20: the first 20 in the order of the list, counted apart for bibliographic and for authority records. The warning says which ones are left out, by their number in the order.
6a. Each answer belongs to its server, never to a place in the order: the page, its address and the search all name a server by its number in the list. A server left out of the choice, or of the list, in the middle of a search has no more answers, and no other takes its place.

**The screen**, `/equipe/admin/servidores`, under Administration, for whoever has `catalog_servers`:

6b. Two tabs, bibliographic and authority records, each with the number of servers it holds, because each kind has its own order and its own ceiling. The list shows, for each server, its number in the order of the search when it is in use, name, state, address, format, country and time limit. It keeps the order of the search, or goes by name, 50 to a page.
6c. Filters by state, by country and by words of the name or address. They live in the address of the page and each one can be removed. Without a filter of state the list holds the servers in use and the listed ones, and says how many are hidden, with a link to them. An empty list says the next step.
6d. Each row changes the state (ask it, stop asking, hide, show again) and moves the server one place. Moving is offered only in the order of the search and without a filter, since otherwise the neighbour it changes places with may be out of sight. After a change the list returns with the same filters and the focus on the same row, or on the message when the row left the view.
6e. The form of a new server asks for its protocol and shows the fields of that protocol, and the search indexes of the kind of records chosen. It works without scripts. A new server is asked from the start unless the operator unticks it. The form of a listed server does not hold its state, which the list changes.
6f. A refusal keeps what was typed, marks the field, and says the value refused, the rule and what to do. The refusal of a name already taken names the protocol, since the same name may exist in the other one.
6g. When somebody changed the server meanwhile, nothing is saved. The page says who saved, when, and what differs, field by field, between what is kept and what was typed. Saving again keeps what was typed; a link takes the version kept. Joining the two is left out: the difference is on the page and each field can be retyped.
6h. Removing asks for a confirmation, which says that hiding keeps the server's settings and that records already brought keep their origin.

Tests: `crates/elzevir/tests/source_servers_page.rs` (the screen through the running server), `crates/elzevir-sources/tests/server_test.rs` (each step of the test and each way it fails, against recorded answers), `crates/elzevir-app/src/source_servers/mod.rs` (rules of each field), `crates/elzevir-store/tests/source_servers.rs` (commands, refusals, permissions, History, the single entry of the file, the migration), `crates/elzevir/src/source_directory.rs` (a search asks the list as it is now, with the marks of who searches) and `crates/elzevir/tests/draft_search.rs` (the command line asks the list).

## 2. Import, export, and Koha (`CC2-03`)

7. Import reads JSON, YAML, CSV, and the SQL of Koha's `z3950servers` table. The format is told by what the file holds, not by its name. A preview separates new servers, servers already listed (item 9c), and lines with an error and its reason. Nothing enters before confirmation, and what enters is not in use.
7a. **Preview and confirmation.** The preview writes nothing. Each new server has a box, ticked at first, and only the ticked ones enter, after those listed, in the order of the file. One command writes them, and the History of each says it came from a file. The confirmation checks every server again, and one that was listed meanwhile stays out. A name another server of the protocol has gets a number, "Example (2)" (item 9b), and the preview shows it. The same server twice in the file enters once, and the preview names the first one.
7b. **Keys.** Each server has the keys of `[[draft_sources]]` in `elzevir.toml`, and `state`: `name`, `kind`, `records`, `state`, `country`, `timeout_seconds`; `url`, `version`, `record_schema` and `fields` for SRU; `host`, `port`, `database`, `syntax`, `encoding`, `group`, `attributes` and `fields` for Z39.50, the last two as in item 12a; and, for both, `login` and `needs_password` (item 10e). A key that is absent or empty takes the default of the form, except `name`, `kind` and the address. A value outside its rule keeps that server out, with the words the form uses. So does a key of the other protocol. `state` is written and not used when read, because nothing enters in use. A key no server has, such as `password`, is named in the preview without its value.
7c. **Formats.** JSON and YAML hold a list of servers, alone or under `servers`. CSV is UTF-8, with a comma, a semicolon or a tab, and its first line names the columns; what a server uses for each search field is a column, `fields.isbn` for example, and several databases go in one cell, separated by commas. Koha's servers come from the SQL, where other tables may be present and are not read, and from the sample file Koha installs (`sample_z3950_servers.yml`), by the rules of items 9a to 9h. The preview says what each one loses.
7d. **Limits.** A file has at most 1 MiB and 1,000 servers. A file that is not UTF-8, breaks its format, or holds no list is refused whole, with the line when there is one, and nothing is read.
8. Export writes JSON or CSV, never a password, with every server of both kinds of records, the hidden ones too, in their order. A list exported and imported in an empty library comes back equal, except that nothing is in use. In the CSV, a cell that a spreadsheet would read as a formula starts with an apostrophe, which the import takes away. A server with a password, or that needs one, has `needs_password` in the file.
9. The switch from Koha brings the table with its order (`rank`) and its marks (`checked`), and the report lists what needs attention. The import (item 7) reads the SQL of the table by the same rules.

9a. **Order and state.** The servers come in the order of Koha's search page: by `rank`, those without one first, then by name. They go after the servers already in the list. A server marked in Koha comes in use and the others come listed. A server that needs a password comes listed even when marked, because it would refuse every search until somebody types it again. One with a login and no password comes whole.
9b. **Name.** `servername` on one line, cut at 80 characters, or the host when it is empty. Koha accepts two servers with the same name and Elzevir does not (item 2), so a repeated name gains a number: "Example (2)". The report names each server whose name changed.
9c. **The same server.** A server whose protocol, kind of records, address, port and databases are already in the list does not enter again, whatever its name. Running the switch again therefore adds nothing. The report names the ones that did not enter.
9d. **Z39.50.** `host`, `port` (210 when empty), `db` (several names separated by `+`, and `Default` when empty, as the library Koha uses reads them), and the record format: `USMARC` and `MARC21` are MARC21, `UNIMARC` is UNIMARC. `encoding` is UTF-8, MARC-8 with MARC21, or ISO 5426 with UNIMARC. Any other one becomes "what the record says", and the report names the server. `attributes` becomes the attributes of every term (item 12). When it holds something item 12a refuses, none comes, and the report names the server.
9e. **SRU.** The address is written as Koha asks it: `http://` when the host names no scheme, then the port and `db` as the path. Of `sru_options`, the version and `schema` come. Version 1.1 becomes 1.2, whose request differs only in its number. A way of asking other than GET, and any other option, is named in the report. Each index of `sru_fields` comes for the fields Elzevir searches; the others (subject, Dewey, control number, call number, standard number and year) are named. `encoding` is not read, by Koha either: the answer is XML. Koha sends no login or password to an SRU server, except one written in `sru_options`, which comes like that of Z39.50 (item 9g).
9f. **Time limit.** `timeout` in seconds. 0, which in Koha is no limit of the library's, becomes 10 seconds, the limit of a server that sets none. Above 60 it becomes 60, and the report names the server.
9g. **Not brought, and named in the report by server:** the password, never written anywhere and read only to know that it exists, so the server comes with its login and needing a password (item 10c); the transformation of the records by an XSLT of the Koha server (`add_xslt`), which has no equivalent, since the records go through the same mapping as an import; and the libraries a server was limited to (`z3950servers_branches`). A server limited to some libraries comes for all of them, because which servers a search asks is a choice of each operator (item 4a).
9h. **Left out, and named with the reason:** a record format other than the two Elzevir reads, UNIMARC authority records, an address or a database that is not one, and a row without host and name.
9i. The report says how many came, how many are in use, and gives the lines above by the names of the servers, which are the library's settings. It never holds a login, a password or the value of an option.

Origin in Koha: `admin/z3950servers.pl`, `cataloguing/z3950_search.pl` and `cataloguing/z3950_auth_search.pl` (which servers are offered, their order and their marks), `C4::Breeding::_create_connection` and `_translate_query` (how each one is asked), and the ZOOM library for the port, the database and the options left empty.

Tests: `crates/elzevir-app/src/koha_migration/source_servers.rs` (each column), `crates/elzevir-store/tests/source_servers.rs` (names, the same server, the second run), and `crates/elzevir-sources/tests/koha_source_servers_oracle.rs`, which compares the switch with what Koha 26.05 answered about the same fictional servers: which ones each search page offers, in which order, which are marked, and the address and the query sent to each SRU server (`tools/koha-parity/record_servers_switch.pl`). For the file: `crates/elzevir-app/src/source_servers/list_file.rs` (each format, the round trip, each problem and each limit), `crates/elzevir/tests/source_servers_page.rs` (from one running library to another, and the preview) and `e2e/source-servers.mjs` (by keyboard).

## 3. Passwords and settings per server (`CC2-04`)

10. A server may have a login, a password and, in Z39.50, a group, each with up to 200 characters. The library that runs the server gives them.
10a. **Where the password is.** In a file of its own, in the `server-passwords` folder of the library's data folder, which only the account that runs Elzevir reads, by the rules of the assistant's keys ([assistant](../interface/assistant.md), items 2.3 and 2.10). The database has the group, the login and the name of the file, drawn at random. No backup, export, History, log, page or error has the password. An SRU address with a login before an `@` is refused, because the address does go to those places. The file is read for each search and stays nowhere else in memory. It goes away with the server, or when another password or none takes its place.
10b. **How it is sent.** Z39.50: in the greeting (`idAuthentication`), as the library Koha asks with sends it: a login alone as one text, and anything else as group, login and password, with only the parts there are. SRU: in the `Authorization` header (Basic, RFC 7617), where a login has no colon. A redirect gets the header only on the same host and over `https`. When a server sends the password back in a refusal, it is hidden.
10c. **The password is needed** when the server came from Koha or from a file with one, and when its file is missing, cannot be read or is for another address, as after a backup is restored. The list says so, and no search asks the server or offers it to an operator until somebody types the password. Its state (item 1) does not change, so a server in use is asked again as soon as it has the password.
10d. **One address.** The password is kept for one protocol, host and port, or, in SRU, one scheme, host and port. Changing the address with the field blank is refused, and the refusal asks for the password of the new address. Nobody who edits the list can therefore send the password kept to a computer of their own.
10e. In a file (item 7b) and in `[[draft_sources]]`, `needs_password` says only that there is one. The command line asks the servers with their passwords, and leaves out those that need one.
11. Z39.50 without TLS, and an address that starts with `http://`, send the password in the clear. The form says so beside the field.
11a. The field of the password is always blank. Blank keeps the one kept, and the form says that there is one, or that it is needed. A box says that the server takes none, which erases it. After a refusal or a test the field is blank again, and the page asks to type the password once more before saving.
11b. **Test** (item 5) uses the password typed or, with the field blank, the one kept.
11c. The History shows the group and the login, and says only that the password changed.

Origin in Koha: `z3950servers.userid` and `password`, and `C4::Breeding::_create_connection`, which gives them to the ZOOM library. Koha has no group, and keeps the password as text in the database.

Tests: `crates/elzevir/src/source_directory.rs` (the file, its address, the restored backup, the server deleted), `crates/elzevir/src/ai_key.rs` (what a file takes), `crates/elzevir-sources/src/credentials.rs` and `crates/elzevir-sources/tests/sru.rs` (what is sent, and the refusal that repeats it), `crates/elzevir-sources/tests/z3950_settings_oracle.rs` (the greeting, against the ones Koha 26.05 sent), `crates/elzevir-store/tests/source_servers.rs` (the database and the History) and `crates/elzevir/tests/source_servers_page.rs` (the form, the list and the export).

12. A Z39.50 server may have its own Bib-1 attributes, as Koha's `z3950servers.attributes`: some that join every term, and some for each search field, in place of the usual ones ([client](z3950-client.md), item 7.2). An SRU server already has an index for each field (item 9e). A server without any is asked with the usual ones.
12a. They are written as pairs of numbers, type and value, separated by spaces or commas: `1=4 5=100`. Koha's own way, `@attr 1=4 @attr 5=100`, is read too, also with the name of the Bib-1 set after `@attr`. The type goes from 1 to 99 and the value from 0 to 65535, and a list has at most 10. Of a type written twice the last one stays. Another set of attributes, a value in letters and any other query text are refused.
12b. A term gets the attributes of its field, and those of every term whose type the field does not have. It is the rule of the library Koha asks with, proven by the recording. Koha has no attributes by field; replacing the usual ones of a field is new here, and leaves the order and the joining of the terms as they are.
12c. A field with attributes of its own needs one of type 1, which says where to search, there or among those of every term. Without it the server would choose the index, so it is refused.
12d. The form shows them folded, open when there are some or when one is refused, and each blank field shows its usual ones. The History says that they changed, without the values.

Origin in Koha: `admin/z3950servers.pl` and `C4::Breeding::Z3950Search` and `Z3950SearchAuth`, which write `attributes` before the query.

Tests: `crates/elzevir-app/src/source_servers/query.rs` (reading and which one wins), `crates/elzevir-sources/tests/z3950_settings_oracle.rs`, which compares the query with the messages Koha 26.05 sent for the same servers (`tools/koha-parity/record_server_settings.pl`), and `crates/elzevir/tests/source_servers_page.rs` (the form).

## 4. The search (`CC3-01`, `CC3-02`, `CC3-03`)

13. One search is one job. Its servers are the ones the operator asks when it starts, and stay the same to the end. It asks at most 6 at a time, one of each host, in the order of the list. A server that has to wait lets the ones after it pass, and its time starts when its turn comes.
13a. Servers of the same provider are asked at most 2 at a time. The provider is the name the host was registered under: `z3950.example.edu` and `sru.example.edu` are one, and so are two names under `example.edu.br`. A numeric address is a provider of its own.
14. Time limits by step: 2 s for the address of the name and 3 s for the connection, or 6 s with its certificate over `https`. The answer has what is left of the server's own limit (item 1), which none of the steps may pass. The page, the command line and **Test** (item 5b) use the same limits, so a server that passes the test answers a search. The refusal names the step and the time it had: no address for the name, no connection, nothing on that port, certificate not valid, connection closed, no answer.
14a. The plan had 10 s for the answer and 15 s for the whole server. The library already chooses the limit of each server, up to 60 s (item 9f), and since no server delays another, a slow one costs only its own line. A second ceiling would silently undo that choice.
15. The page receives each answer as it arrives, over one server-sent stream that ends with the search. Until the second part of `CC3-01`, the page asks each server in a request of its own.
15a. **Stop** cancels what has not started and closes the connections that are open. A name being looked up or a connection being opened ends by itself, in the time of its step, and then asks nothing. What was already answered stays. A stopped server is not said to have failed.

Tests: `crates/elzevir-sources/tests/job.rs` (twenty servers, a slow one, the most at a time, the stop), `crates/elzevir-sources/src/job.rs` (whose turn it is, and the provider), `crates/elzevir-app/src/source_search.rs` (the stop and the limits) and `crates/elzevir/src/draft_search.rs` (a stop closes a Z39.50 and an SRU connection).

16. The same search within 24 hours uses the kept answer, 1 hour when it found nothing. The page says when it was obtained and offers to ask again.
17. **Pause.** Three failures in a row, or five in ten minutes, pause a server for 5 minutes, doubling up to 24 hours. After a pause one request tries it. A block (HTTP 403, a challenge page, a connection closed at once and repeatedly) pauses it for 24 hours at once.
18. A server that asks for less (HTTP 429 or 503, a limit diagnostic) is given the time it asks for, or a growing interval with a random part, and then half the pace.
19. An address refused, moved or with an invalid certificate is **misconfigured**. It is not asked again until somebody changes it. A new address that the server itself announces is suggested, never adopted.
20. When most of the servers of a search fail to connect, the library's network is the suspect. The page says so and no server is paused.
21. Health is kept as sums by day: answers, failures by step, time. It never holds what was searched or who searched.
22. A resolved address must be public. A server on the library's own network needs an exception on its own record, given by whoever administers servers.

## 5. The panel (`CC4-01`, `CC4-02`, `CC4-03`)

23. Records of the same edition from several servers become one line, which says how many sources have it. Same edition means the same ISBN, ISSN or control number of the same agency and no contradiction in title or year. The most complete record represents the line, and the others can be opened.
24. Completeness is a sum with its reasons in view: contributors, subjects, edition, language, extent, classification, description rules.
25. The chosen line shows its Work and its Instance, each beside what the library has: equal, only here, only there, or different.
26. **Suggested Work.** The same identifier of Work is strong. The same main contributor, title and language is likely. The title alone is weak and is never preselected. Another language is another expression of the family, not the same Work. The reason is always shown, and no link happens without the cataloger.
27. The cataloger brings **both**, **only the Instance** under the chosen Work, or **only the Work**. With an Instance, one box also opens an Item draft with an empty barcode.
28. An Instance the library already has is never created again. The panel offers to complete it.
29. Completing adds only the marked fields, erases nothing, goes through the block's own command with its `row_version`, and shows in the History.
30. A Work brought alone keeps its source record and origin.
31. The panel follows the [interaction patterns](../interface/interaction-patterns.md). `Esc` returns without discarding marks in silence.

## 6. BIBFRAME and last resorts (`CC5-01`, `CC5-02`)

32. An SRU server may be asked for a BIBFRAME schema (`bibframe2` at the Library of Congress, `lc_bf_instance` in Alma), confirmed by its `explain`. The answer is RDF/XML, read without a DTD, without fetching anything it cites, and within limits of size, depth and number of statements.
33. Work and Instance arrive separate. Statements with no place in the model go to the gap list and stay in the kept record.
34. The cataloger may paste the address of a record. Elzevir asks for RDF there under the rules of items 14, 18 and 22.
35. When no server has the ISBN, Open Library and Crossref may be asked, only while cataloging and never in the OPAC. Their limits are respected, and the draft says it is a basic record.

## 7. Discovery (`CC6-01`, `CC6-02`)

36. Addresses come from published directories, library pages, imported lists and `explain`. Address ranges and ports are never swept. `robots.txt` is respected.
37. The same host, port and database are one server, whatever the names it was listed under.
38. A test makes at most four requests: a search that must find, a search that must find nothing, one record, and its character set. A server that finds everything or nothing is not accepted.
39. The result is ready, ready with a reservation, needs a password, moved, or gone, with the reason and the date.
40. The development command writes the starting list, one line per server, with where it was published and when it was tested. The same input gives the same file. The button in the screen uses the same code, runs in the background, survives a restart, and lets a person choose what enters.

## 8. Parity

- **Client query:** the same search in Koha and in Elzevir gives the same Z39.50 and SRU request, recorded by a simulated server. Differences already written in [draft sources](draft-sources.md) and in the [client](z3950-client.md) stay.
- **`z3950servers`:** every column is brought, or the report says why not.
- **Servers of Elzevir:** not changed by this lane. Their 21 compared searches keep passing.
- Without equivalent in Koha, proven by our own tests: separate Work and Instance, joined results, pauses, and BIBFRAME.

## 9. Outside this lane

- Harvesting whole collections by OAI-PMH, SPARQL, ActivityPub, and Linked Data Notifications.
- Sending records of the library to any outside catalog.
- Items and local fields (`9XX`) of the other library, always discarded.
- Scan, sorting and authorities in Elzevir's own servers (`X-03`).
