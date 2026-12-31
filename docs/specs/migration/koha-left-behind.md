# What stays in Koha (v0)

> Status: v0, item `W3-01` of the [evolution roadmap](../../architecture/03-reconstruction-strategy.md#evolution-roadmap-v75-audit), in two pull requests. This page reads the dump and prints the list at the end of [`switch-from-koha`](koha-cutover.md). [Before the switch](before-the-switch.md) is the report for the library's management made from it, read and accepted before the switch. Exit class: N2.

The switch brings a library's records, patrons, circulation, serials and acquisitions, and each step reports the rows it left out. None of those reports says anything about what no step reads. A library had no way to know, before leaving Koha, that its SQL reports, its overdue notice rules or a plugin's tables would not come. This list says it.

## 1. Behavior

### Where the list comes from

1. **One more reading of the dump.** `switch-from-koha` reads the dump a fourth time ([cutover](koha-cutover.md), item 4) with a reader that covers every table, before the first write. It changes nothing in what the switch brings.
2. **No value leaves the dump.** The list has counts and the names of settings: the name of a report, its number, the day it last ran, and where it goes (items 17 to 21), the module and code of a notice, a category of authorized values, an additional field, a framework with the MARC fields it requires, a plugin's class, a table's name. It never has a patron's value, the SQL of a report, the text of a notice, a value of an additional field, a file's name, a password or a key.

### Every table has a place

3. Each table a fresh Koha 26.05 creates is in exactly one place (`crates/elzevir-app/src/koha_left_behind/tables.rs`):
   - **read by the switch**: a step reads the table, and that step's own report says what it left out;
   - **Koha's own workings**: queues, caches, sessions, lists Koha ships and what it computes from other tables, nothing the library made;
   - **details** of a subject counted by another table, so that the subject is not counted twice;
   - **counted**: every row counts to a subject of the list;
   - **read here**: only some rows count, or the names are read (item 7).
4. The names come from `data/koha-26.05/tables.json`, which `tools/koha-extractor/extract.pl` takes from `installer/data/mysql/kohastructure.sql`. A test fails when a table of that list has no place, so a table added by a later Koha cannot be left out in silence. Another test reads a dump that declares every table of that list, because a whole database must be read to its end.
5. A table that Koha 26.05 does not create is a plugin's, one made by hand, or one of another version. With rows, it goes to the group "tables Koha 26.05 does not create", by name and number of rows. Without rows it is not listed.

### Every column has a place

5a. **A table that comes may still lose a column** (KOH-8). The columns of the tables a step reads are in one of four places: a step keeps it, another reading of the dump takes it (the catalog, the preferences), it is Koha's own workings, or it stays in Koha (`crates/elzevir-app/src/koha_left_behind/columns.rs`). The names come from `data/koha-26.05/columns.json`, made by the same extractor. A test fails when a column of such a table has no place, so that one added to Koha, or one a step stops reading, cannot be lost in silence.
5b. **What is counted.** Of a column that stays, the list says how many rows say something in it: not `NULL`, empty or zero, and not the value Koha writes by itself (`inherit` in `checkprevcheckout`, for instance). No value is kept. A column no row fills is not listed, nor one that item 6a already tells of.

### The groups

6. The list has thirteen groups, in this order. A group without lines says "none", so that nothing is left to guess.

   | Group | What is in it | What the library does |
   |---|---|---|
   | To finish in Koha before the switch | offline operations not processed, patron changes waiting for approval, notices not sent, notes patrons wrote about loans still open | finish them in Koha |
   | To set up again in Elzevir | mail servers, SIP2 accounts | make them again |
   | What will work differently | item 6a | see who will notice, and tell the staff |
   | Not in this version of Elzevir | requests other systems sent by ISO 18626, recalls, bookings, clubs, tags, desks and the other subjects of modules and settings Elzevir does not have | consult them in the Koha copy kept |
   | Saved SQL reports | each report of `saved_sql` with where it goes, and how many definitions the guided reports have | go on with the ones in use in Elzevir, and keep the results it needs |
   | Notice texts | the `letter` rows of modules the switch does not read (item 11) | write again the ones it changed |
   | Lists of authorized values | the categories no step reads (item 12) | keep them in Koha |
   | Additional fields | each field of `additional_fields`, but for those of baskets and invoices, which [come](../acquisitions/purchase-fields.md), with how many records fill it | keep them in Koha |
   | Files kept inside the database | files attached to patrons, to invoices and other records, patron photographs | save the ones it needs |
   | Cataloging frameworks and rules over MARC fields | each framework with the fields it requires, modification templates, macros, matching rules, overlay rules of one person, one category or another way in, import and export profiles | nothing, or note what it wants again; the required fields come back as suggested rules ([quality rules](../catalog/quality-rules.md), section 6) |
   | Plugins | each plugin with data or methods | look for the same function in Elzevir |
   | Tables Koha 26.05 does not create | item 5 | ask who made them |
   | Columns that stay in Koha | items 5a and 5b: each table and column, with how many rows say something in it | export from Koha the ones that matter to it |
   | History that stays in Koha | deleted records, Items, authorities and patrons, the staff log, statistics other than local use, notices sent, each renewal, ended transfers, resolved return claims, import batches, searches made | consult it in the Koha copy kept |

6a. **What will work differently.** Some options are columns of a table that a step does read, so neither that step nor the lists of preferences said that they do not come. The group counts, each with what holds in Elzevir:
    - holds the staff pinned to the end of the queue (`reserves.lowestPriority`): in Elzevir a new hold goes after them;
    - patron categories with their own answer about what a patron whose enrolment ended may do (`BlockExpiredPatronOpacActions`, other than the one that follows the preference), about a title borrowed before (`checkprevcheckout`), that start new patrons with their history kept (`default_privacy` as `forever`; the other two values start without one, as Elzevir does), and with their own password rules (`reset_password`, `change_password`, `min_password_length`, `require_strong_password`, `force_password_reset_when_set_by_staff`, when filled);
    - item types with their own answer about a title borrowed before (`checkprevcheckout`), a message at check-in (`checkinmsg`), or returned by themselves at the end of the loan (`automatic_checkin`);
    - branches with their own address for replies to e-mail (`branchreplyto`): in Elzevir they go to the branch's e-mail;
    - that "claims returned" was off, when `ClaimReturnedLostValue` is empty or 0: in Elzevir the desk always offers it ([return claims](../circulation/return-claims.md), item 3).

    `branches.issuing` is not there: Koha 26.05 does not use it.

### How the reader counts

7. **Columns.** Only the columns the list needs are read. Of the texts a person wrote, that of a saved report is among them, to say where it goes, and those of a loan's note, a check-in message and a preference, to say whether there is one; none is kept. The columns of each table are in one place (`columns` in `reader.rs`). The rows of every other table are counted without keeping a value.
8. **An older Koha.** A table or a column that the dump does not have counts as empty. The list never stops the switch because of it. Without `saved_sql.last_run`, for instance, a report shows as never run.
9. **Rows told apart.** `message_queue` rows count as waiting only with status `pending`. `return_claims` rows without `resolution` come with the switch ([return claims](../circulation/return-claims.md), item 30), so only the resolved ones are counted. `statistics` rows of type `localuse` come with the switch ([circulation](koha-circulation.md), item 22), so they are not counted; nor are open transfers ([transfers](../circulation/transfers.md), item 17), nor the types of restriction ([patrons](koha-patrons.md), item 14a). Kinds of charge, credit and record source count only when the library made them (`is_system` off). `patron_consent` rows of the type `GDPR_PROCESSING` come with their patrons ([privacy policy](../opac/privacy-policy-consent.md), item 13), so only the kinds a plugin added count.
10. **Reports.** The last to run come first, then those that never ran, each group by name, and by number when two have the same name. Koha writes `last_run` each time a saved report runs (`C4::Reports::Guided::execute_query`).
11. **Notices.** One line per module and code, with how many texts it has (by branch, transport and language) and what Elzevir has in its place: a notice the library writes under Administration > Notices, a text Elzevir writes itself, or no such notice. The letters the switch reads (cutover, item 9d) are not here. The list cannot tell a text the library changed from the one Koha shipped, so it names them all.
12. **Lists of values.** A category is left out of the list when a step reads it by name (`LOC`, `CCODE`, `LOST`, `DAMAGED`, `NOT_LOAN`, `WITHDRAWN`, `SUGGEST`, `OPAC_SUG`, `HOLD_CANCELLATION`, `ADJ_REASON`, `VENDOR_TYPE`, `VENDOR_PAYMENT_METHOD`, `REPORT_GROUP`, `REPORT_SUBGROUP`) or when a patron attribute takes its values from it.
13. **Limits.** A name is cut at 255 characters. A dump with more than 100,000 names of one kind is refused before the first write, like any other limit of the dump's grammar.
14. **Order.** Inside a group, counted subjects come first, in a fixed order, then the lines with names. Two readings of the same dump give the same list.

### On the terminal

15. The list is the last section of the switch's report, "what stays in Koha", with one header for each group: its name, how many lines it has and what to do. All the names are printed, because the printed report is the one that keeps the detail.
16. Its text is in English, like the rest of the command's output. The same messages, in both languages, are in the report [before the switch](before-the-switch.md).

### Where each saved report goes

A library that leaves Koha asks of each report it saved: what do I use now? The list answers with one destination for each (task `RS7-05`).

17. **One of three destinations.**
    - **A ready report** of Elzevir ([reports](../operations/reports.md#ready-reports)) answers the same question. The library takes a copy, changes it if it wants, and compares the two before it leaves Koha.
    - **A report to assemble**, by blocks or in SQL, with the entities of the report model named: a saved report over `issues` and `borrowers` is assembled with loans and patrons. When it also reads a table that no entity stands for, the table is named, so that nobody looks for it in vain.
    - **No source**, with the reason: it reads only the MARC record, which Elzevir does not keep; it lists who signed in to the OPAC, which Elzevir gives only as a count (Paulo, 2026-12-23); it reads only tables that no entity stands for; or no table could be read in its text.
18. **The text is read, not converted.** The destination comes from the tables the text names, the columns of its conditions, and the first column it groups by. Comments and texts between quotes do not name a table. Nothing of the text is run, translated, or kept, and the values it compares with are not in the list.
19. **In doubt, to assemble.** A ready report is named only when the tables and the conditions are those of the ready report and no other. One condition more, another grouping, or one table more makes it a report to assemble. What the comparison does not see, such as a condition inside a join, is why the library compares the two answers.
20. **Codes have no table.** The tables that only give a code its name (`itemtypes`, `authorised_values`, and the like) are not named: a field of the report model has the name already.
21. **Limits.** Of a text, the first 64 KiB are read. A longer one is never said to have a ready report. A list recorded before this section existed shows no destination: making the report again shows them.
22. **The SQL text stays with whoever has the dump.** The page and the audit log do not have it, because a saved report may have a name, a card number, or a local code written in it. `elzevir report-koha-switch --saved-sql` prints, after the report, each saved report with its line and its text, on the terminal of the machine that has the dump, and records nothing of it. Control characters are replaced, so that a text cannot act on the terminal.
23. On the page, the whole list of the group says where the texts are, and, to an account with the Report Studio, leads to the ready reports.

## 2. Koha sources

- `installer/data/mysql/kohastructure.sql` (every table and the meaning of its columns).
- `C4::Reports::Guided` (`saved_sql`, `last_run`; the questions `<<label|type>>` of a text).
- `C4::Letters` (`letter`, `message_queue`), `Koha::Checkouts::ReturnClaim`, `Koha::AdditionalField`, `Koha::Plugins`.

## 3. Parity

`livre` (migration). Unit tests in `crates/elzevir-app/src/koha_left_behind/tests.rs` cover the place of every table, each kind of line, a table and a column missing and a plugin's table. `crates/elzevir/tests/koha_switch_page.rs` runs the binary on a fictional dump and checks the printed list and that no private value is in it.

`crates/elzevir-app/src/koha_left_behind/saved_sql_tests.rs` has one fictional statement for each of the 28 entries of the [acceptance corpus](../operations/report-acceptance-corpus.md), in the shape of what the entry asks, and checks the destination of each. The texts of a real library are never in the repository.

## 4. Out of this version

- Converting a saved report. A machine conversion that is right most of the times is worse than none, because nobody would know which ones it got wrong.
- The schedules of the reports. They live in the task scheduler of Koha's server and not in its database, so the dump does not have them.
- Bringing any of what is listed. Each subject belongs to its own item of the roadmap, when it has one.
