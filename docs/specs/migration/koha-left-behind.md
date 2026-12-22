# What stays in Koha (v0)

> Status: v0, item `W3-01` of the [evolution roadmap](../../architecture/03-reconstruction-strategy.md#evolution-roadmap-v75-audit), in two pull requests. The first (this version) reads the dump and prints the list at the end of [`switch-from-koha`](koha-cutover.md). The second adds the report for the library's management, read and accepted before the switch. Exit class: N2.

The switch brings a library's records, patrons, circulation, serials and acquisitions, and each step reports the rows it left out. None of those reports says anything about what no step reads. A library had no way to know, before leaving Koha, that its SQL reports, its overdue notice rules or a plugin's tables would not come. This list says it.

## 1. Behavior

### Where the list comes from

1. **One more reading of the dump.** `switch-from-koha` reads the dump a fourth time ([cutover](koha-cutover.md), item 4) with a reader that covers every table, before the first write. It changes nothing in what the switch brings.
2. **No value leaves the dump.** The list has counts and the names of settings: the name of a report and the day it last ran, the module and code of a notice, a category of authorized values, an additional field, a framework with the MARC fields it requires, a plugin's class, a table's name. It never has a patron's value, the SQL of a report, the text of a notice, a value of an additional field, a file's name, a password or a key.

### Every table has a place

3. Each table a fresh Koha 26.05 creates is in exactly one place (`crates/elzevir-app/src/koha_left_behind/tables.rs`):
   - **read by the switch**: a step reads the table, and that step's own report says what it left out;
   - **Koha's own workings**: queues, caches, sessions, lists Koha ships and what it computes from other tables, nothing the library made;
   - **details** of a subject counted by another table, so that the subject is not counted twice;
   - **counted**: every row counts to a subject of the list;
   - **read here**: only some rows count, or the names are read (item 7).
4. The names come from `data/koha-26.05/tables.json`, which `tools/koha-extractor/extract.pl` takes from `installer/data/mysql/kohastructure.sql`. A test fails when a table of that list has no place, so a table added by a later Koha cannot be left out in silence. Another test reads a dump that declares every table of that list, because a whole database must be read to its end.
5. A table that Koha 26.05 does not create is a plugin's, one made by hand, or one of another version. With rows, it goes to the group "tables Koha 26.05 does not create", by name and number of rows. Without rows it is not listed.

### The groups

6. The list has twelve groups, in this order. A group without lines says "none", so that nothing is left to guess.

   | Group | What is in it | What the library does |
   |---|---|---|
   | To finish in Koha before the switch | offline operations not processed, patron changes waiting for approval, notices not sent, open return claims | finish them in Koha |
   | To set up again in Elzevir | overdue notice rules, Z39.50 and SRU servers, mail servers, SIP2 accounts | make them again |
   | Not in this version of Elzevir | interlibrary loans, course reserves, recalls, bookings, clubs, tags, desks, OAI-PMH sets and the other subjects of modules and settings Elzevir does not have | consult them in the Koha copy kept |
   | Saved SQL reports | each report of `saved_sql`, and how many definitions the guided reports have | keep the ones in use |
   | Notice texts | the `letter` rows of modules the switch does not read (item 11) | write again the ones it changed |
   | Lists of authorized values | the categories no step reads (item 12) | keep them in Koha |
   | Additional fields | each field of `additional_fields`, none of them of patrons, with how many records fill it | keep them in Koha |
   | Files kept inside the database | files attached to patrons, to invoices and other records, patron photographs | save the ones it needs |
   | Cataloging frameworks and rules over MARC fields | each framework with the fields it requires, modification templates, macros, matching and overlay rules, import and export profiles | nothing, or note what it wants again |
   | Plugins | each plugin with data or methods | look for the same function in Elzevir |
   | Tables Koha 26.05 does not create | item 5 | ask who made them |
   | History that stays in Koha | deleted records, Items, authorities and patrons, the staff log, statistics other than local use, notices sent, each renewal, ended transfers, resolved return claims, import batches, searches made | consult it in the Koha copy kept |

   Overdue notice rules (`overduerules`) come second because of what their absence does: until the library writes its rules under Administration > Notices, no overdue notice goes out ([notices](../circulation/notices.md), item 10). The list says so on that line.

### How the reader counts

7. **Columns.** Only the columns the list needs are read, each table's in one place (`columns` in `reader.rs`). The rows of every other table are counted without keeping a value.
8. **An older Koha.** A table or a column that the dump does not have counts as empty. The list never stops the switch because of it. Without `saved_sql.last_run`, for instance, a report shows as never run.
9. **Rows told apart.** `message_queue` rows count as waiting only with status `pending`. `return_claims` rows without `resolution` are open. `statistics` rows of type `localuse` come with the switch ([circulation](koha-circulation.md), item 22), so they are not counted; nor are open transfers ([transfers](../circulation/transfers.md), item 17), nor the types of restriction ([patrons](koha-patrons.md), item 14a). Kinds of charge, credit and record source count only when the library made them (`is_system` off).
10. **Reports.** The last to run come first, then those that never ran, each group by name. Koha writes `last_run` each time a saved report runs (`C4::Reports::Guided::execute_query`).
11. **Notices.** One line per module and code, with how many texts it has (by branch, transport and language) and what Elzevir has in its place: a notice the library writes under Administration > Notices, a text Elzevir writes itself, or no such notice. The letters the switch reads (cutover, item 9d) are not here. The list cannot tell a text the library changed from the one Koha shipped, so it names them all.
12. **Lists of values.** A category is left out of the list when a step reads it by name (`LOST`, `DAMAGED`, `NOT_LOAN`, `WITHDRAWN`, `SUGGEST`, `OPAC_SUG`, `HOLD_CANCELLATION`, `ADJ_REASON`, `VENDOR_TYPE`, `VENDOR_PAYMENT_METHOD`) or when a patron attribute takes its values from it. `LOC` and `CCODE` are in the list: the switch brings the codes on the Items, not the names of locations and collections, which `elzevir koha-codes` or the library writes.
13. **Limits.** A name is cut at 255 characters. A dump with more than 100,000 names of one kind is refused before the first write, like any other limit of the dump's grammar.
14. **Order.** Inside a group, counted subjects come first, in a fixed order, then the lines with names. Two readings of the same dump give the same list.

### On the terminal

15. The list is the last section of the switch's report, "what stays in Koha", with one header for each group: its name, how many lines it has and what to do. All the names are printed, because the printed report is the one that keeps the detail.
16. Its text is in English, like the rest of the command's output.

## 2. Koha sources

- `installer/data/mysql/kohastructure.sql` (every table and the meaning of its columns).
- `C4::Reports::Guided` (`saved_sql`, `last_run`).
- `C4::Letters` (`letter`, `message_queue`), `Koha::Checkouts::ReturnClaim`, `Koha::AdditionalField`, `Koha::Plugins`.

## 3. Parity

`livre` (migration). Unit tests in `crates/elzevir-app/src/koha_left_behind/tests.rs` cover the place of every table, each kind of line, a table and a column missing and a plugin's table. `crates/elzevir/tests/koha_switch_page.rs` runs the binary on a fictional dump and checks the printed list and that no private value is in it.

## 4. Out of this version

- The report for the library's management, its page and its acceptance before the switch (the second pull request of `W3-01`).
- Bringing any of what is listed. Each subject belongs to its own item of the roadmap, when it has one.
