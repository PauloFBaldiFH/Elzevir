# Copy cataloging: servers, search, panel and discovery

> Status: v0, approved by Paulo on 2026-12-22 with [ADR 0032](../../adr/0032-copying-records-from-other-catalogs.md). Each section names the card of [doc 03](../../architecture/03-reconstruction-strategy.md) that delivers it, and nothing in a section holds before its card is on `main`. The card refines its own section before code. Extends [draft sources](draft-sources.md), the [Z39.50 client](z3950-client.md), the [capture station](capture-station.md), and [record matching](record-matching.md).

A cataloger with a book the library lacks finds it in another catalog, compares it with what the library has, and brings only what is needed, without leaving the page.

## 1. The list of servers (`CC2-01`, `CC2-02`)

`CC2-01` brings the list, its commands and the entry of `elzevir.toml`. The screen, the test of a server, the ceiling of item 6 and the search that honours each operator's marks come with `CC2-02`.

1. A server has a name, a protocol (Z39.50 or SRU) with its address, what it holds (bibliographic or authority records), a time limit, a position, a country, and one state: **in use** (asked by a search), **listed** (kept, not asked) or **hidden** (kept out of the everyday list). One state and not two marks, so a hidden server is never asked. A Z39.50 server also has its databases, a record format and a character set; an SRU server has its version, record schema and search indexes.
2. The name is unique among servers of the same protocol, because it is the origin written in the record (`z3950:<name>`, `sru:<name>`). Renaming a server does not rewrite the origins of records already brought. The rules for each field are those of [draft sources](draft-sources.md), items 16 and 17, and the [Z39.50 client](z3950-client.md), item 16, wherever the server is written.
3. Servers of `elzevir.toml` enter the list once, at the first start that finds any, after those already listed, in their order: `enabled = false` enters as listed. A server whose protocol and name are already listed is skipped. From then on the file's sections are ignored, also when the library removes every server, and each start says so. An invalid section still prevents startup, as in any part of the file.
4. Creating, editing, changing the state, moving and removing need the permission `catalog_servers` ([staff profiles](../operations/staff-profiles.md), item 43h) and show in the server's History. The entry of the file shows there too, with no author. An edit made over an older version is refused with the current one. A move changes places with the nearest server shown with it: the same kind of records, and both hidden or neither.
4a. Marking which servers a search asks belongs to whoever catalogs and is kept per operator; the library's list is the starting point, and taking the mark away returns to it. A mark is a preference of a person: it needs cataloguing, not `catalog_servers`, and is not in the server's History.
4b. A change takes effect in the next search, without a restart. The number of a removed server is never given to another.
5. **Test** runs one search and reads one record. It states the step that failed and how long each step took.
6. The screen warns above 20 servers in use, because each one costs time and courtesy, and a search asks at most 20.
6a. Until `CC3-01`, the page names the servers of one search by their position in the list. A search under way while somebody changes the list may therefore show the wrong name, or ask the wrong server, for the answers still to come; the origin written in a draft is always right, because it comes from the server that answered.

Tests: `crates/elzevir-app/src/source_servers.rs` (rules of each field), `crates/elzevir-store/tests/source_servers.rs` (commands, refusals, permissions, History, the single entry of the file, the migration), `crates/elzevir/src/source_directory.rs` (a search asks the list as it is now) and `crates/elzevir/tests/draft_search.rs` (the command line asks the list).

## 2. Import, export, and Koha (`CC2-03`)

7. Import reads JSON, YAML, CSV, and the SQL of Koha's `z3950servers` table. A preview separates new servers, servers already listed (same protocol, host, port and database), and lines with an error and its reason. Nothing enters before confirmation, and what enters is not in use.
8. Export writes JSON or CSV, never a password. A server that needs one says so.
9. The switch from Koha brings the table with its order (`rank`) and its marks (`checked`), and the report lists what needs attention: a password to type again, and a per-server XSLT (`add_xslt`), which has no equivalent.

## 3. Passwords and settings per server (`CC2-04`)

10. A server may have a group, a user and a password. The password goes to the secret file of the server, as in [ADR 0028](../../adr/0028-one-assistant-with-typed-tools.md). The screen says only that one is kept.
11. Z39.50 without TLS sends the password in the clear. The screen says so before saving.
12. A server may replace the Bib-1 attributes of each search field, as Koha's `attributes` and `sru_fields` do.

## 4. The search (`CC3-01`, `CC3-02`, `CC3-03`)

13. One search is one job. It asks at most 6 servers at a time, with one connection per host. Servers of the same provider share a limit.
14. Time limits by step: name 2 s, connection 3 s, TLS 3 s, answer 10 s, and 15 s for the whole server, never more than the server's own limit. The refusal names the step.
15. The page receives each answer as it arrives, over one server-sent stream that ends with the search. **Stop** cancels what has not started and closes what is open.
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
