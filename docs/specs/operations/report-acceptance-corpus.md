# Report Studio acceptance corpus

> Status: phase R0 of the Report Studio roadmap ([ADR 0027](../../adr/0027-compiled-report-queries.md)). Basis: Koha 26.05.06 (`reports/guided_reports.pl`, `C4/Reports/Guided.pm`, `Koha/Report.pm`, `misc/cronjobs/runreport.pl`, and the wizards in `reports/`) and the 28 SQL reports saved in the Koha of the pilot library, read on the oracle on 2026-12-21. This file changes no behavior. It is the ruler each later phase is accepted against; the behavior itself stays specified in [reports](reports.md).

## 1. What the corpus is

1. The corpus has two parts: the reports a real library saved and runs in Koha (section 2), and the capabilities of Koha's own reporting module (section 3). A phase of the Report Studio closes when every entry assigned to it can be built in the block editor by a person with the right permissions, run on the whole collection, and exported, with a test that builds and runs it.
2. Only the text of each saved report was read, never its result, so no patron data was read. The texts are not in this repository: they carry the local codes of that library, and the core, the specifications, and the seed data stay free of them ([doc 04](../../architecture/04-decisions.md)). Each entry below says what the report needs, in Elzevir's own vocabulary.
3. An entry is a need, not a query to copy. Where the saved report works around Koha (a MARC subfield read with `ExtractValue`, an action log searched to guess where a hold came from), the entry asks for the fact the library wanted, read from Elzevir's own model.
4. The saved reports are numbered `C-01` to `C-28` in the order of their Koha report identifiers, which the second column keeps so the entry can be matched to the report in the Koha switch list (phase R7, card `W4-03`).
5. Reports with patron fields are tested with fictional patrons. Catalog counts are also reconciled with Koha on the oracle copy in the phase named, which needs the oracle on ([CLAUDE.md](../../../CLAUDE.md), "Koha parity").
6. As of 2026-12-21, on `main` at `be7fbe82`, the Studio builds none of the 28: its sources expose identifiers, flags, and counts, with no text, date, or money, no ordering by a measure, no row limit chosen by the author, and no patron source ([ADR 0027](../../adr/0027-compiled-report-queries.md), "Context").

## 2. The saved reports of the pilot library

"Personal" marks a report that shows patron fields; it runs only for an account with the patron permission and a granted branch, and opening it is written to History ([LGPD](../circulation/lgpd.md), items 31 to 33).

| Entry | Koha id | What the library gets | What it needs from the Studio | Personal | Phase |
|---|---|---|---|---|---|
| C-01 | 1 | Every Item, newest accession first, with title, author, ISBN, material type, call number (the classification when the Item has none), place and publisher, barcode, home branch, accession date, and whether it is on loan | Item rows with fields of the Instance and the Work; a fallback between two fields; existence of an open loan as a yes or no column; ordering by a date | no | R1, the loan column in R4 |
| C-02 | 2 | Works in a range of record numbers, with title and classification | Two number parameters asked at run time; a range filter | no | R1 |
| C-03 | 3 | Open loans, newest first, with patron name, card number, phone, one additional patron field, issue and due dates, title, barcode, material type, and the withdrawal status | Loan rows with fields of the patron, the Item, and the Work; one additional patron field chosen by name; the label of a coded value | yes | R4 |
| C-04 | 4 | Patrons by enrolment date, with name, category, e-mail, phone, and card number | Patron rows; ordering by a date | yes | R4 |
| C-05 | 5 | Overdue loans, longest overdue first, with patron name, card number, phone, e-mail, title, barcode, call number, dates, and days overdue | A relative date ("before today"); a computed column (days between two dates); ordering by the computed column, then by a field | yes | R4 |
| C-06 | 6 | Active holds placed by patrons in the OPAC, with patron, title, the barcode when the hold is on one Item, pickup branch, status, expiry, and priority | Hold rows with the channel the hold was placed through as a field (Koha guesses it from the action log); the label of a status | yes | R4 |
| C-07 | 7 | Withdrawn Items with title, author, barcode, call number, material type, home and current branch by name, shelving location, loan status, notes, last change, and accession date | A yes or no filter; two to-one relations to the same entity (home branch, current branch); text columns | no | R1 |
| C-08 | 8 | Titles ranked by the number of closed loans, all of them | Grouping by Work; a count of a to-many relation; ordering by the measure; no fixed limit on groups | no | R4 |
| C-09 | 9 | Returned loans, latest return first, with title, author, barcode, card number, and patron name | Closed-loan rows; ordering by a date and time | yes | R4 |
| C-10 | 10 | The 200 latest renewals, with title, barcode, card number, and patron name | Renewal events as rows; a row limit chosen by the author | yes | R4 |
| C-11 | 11 | Full loan history, open and closed together, with patron, title, author, barcode, the three dates, lending branch, home branch, days overdue, and status | One Loan entity that covers open and closed loans; a computed column over a date that may be missing; a status column | yes | R4 |
| C-12 | 12 | The 10 patrons with the most closed loans | Grouping by patron; ordering by the count; top N | yes | R4 |
| C-13 | 13 | Items with no barcode, by call number | "Is empty" on a text field (missing and empty text are the same answer); ordering by call number | no | R1 |
| C-14 | 14 | Items not seen since a date, or never seen | A date parameter (the saved report has the date written in it and is edited by hand); "before or missing" | no | R1 |
| C-15 | 15 | OPAC sign-ins of the last 30 days, with patron | Sign-in events as a source; a relative period | yes | R5, as a count (item 7) |
| C-16 | 16 | Authors with their number of titles, in author order | Grouping by a text field of a to-many relation (the Work's contributions); a count of distinct Works | no | R2 |
| C-17 | 17 | Every Item in full: about forty columns of the Item, the Instance, and the Work, with prices, counters, notes, and status flags | Money, counters (total loans and renewals of the Item), internal notes behind their permission, many columns without a silent cut | no | R1, the counters in R4 |
| C-18 | 18 | Records with no MARC control field 001 | Not applicable: Elzevir keeps no MARC record in the core. The switch list (R7) says so | no | not built |
| C-19 | 19 | Checkouts per day in a period, weekdays only | Two date parameters; a date part (day, weekday) as a group and as a filter | no | R4 |
| C-20 | 20 | The 20 titles with the most open loans | Grouping by Work; count; top N | no | R4 |
| C-21 | 23 | Items in a call number range, with title, author, and barcode | Two text parameters; a text range compared as the shelf compares it | no | R1 |
| C-22 | 24 | The 50 patrons who owe the most, with the amount | Account lines summed per patron; a filter on the measure (more than zero); money; top N | yes | R4 |
| C-23 | 27 | Works published between two years | Two parameters; a range on the publication date | no | R1 |
| C-24 | 28 | The 50 publishers with the most titles | Grouping by a text field; ignoring empty values; top N | no | R2 |
| C-25 | 29 | Loans due today, with patron and title | A relative date ("today", in the library's time zone) | yes | R4 |
| C-26 | 30 | The 50 titles with the most open loans, with author | As C-20, with a second column of the group | no | R4 |
| C-27 | 31 | Checkouts made today, with patron | As C-25, on the issue date | yes | R4 |
| C-28 | 32 | Checkouts made today of one material type, with patron | As C-27, with a filter on a coded value chosen from the library's own list | yes | R4 |

7. **C-15 is delivered as a count.** Elzevir counted refused sign-ins in memory, for security, and kept no accepted one. Paulo decided on 2026-12-23 that reports get them as a count only (sign-ins per day, per branch, per patron category), never as a list of who signed in: a list of names would be a new record of what each patron does, and the count answers whether the OPAC is being used. It is card `RS5-04` of [doc 03](../../architecture/03-reconstruction-strategy.md), "Report Studio: phases R5 to R8", and the switch list says so for the Koha report that listed names.
8. Thirteen entries are personal as Koha ran them (C-03, C-04, C-05, C-06, C-09, C-10, C-11, C-12, C-15, C-22, C-25, C-27, C-28). C-15 is delivered without its patron (item 7); the other twelve are assigned to R4: Paulo approved reports with patron fields on 2026-12-21, behind the permission, the granted branch, and History ([ADR 0027](../../adr/0027-compiled-report-queries.md), "Decisions on the open questions").
9. By phase: R1 delivers C-01, C-02, C-07, C-13, C-14, C-17, C-21, and C-23; R2 delivers C-16 and C-24; R4 delivers the sixteen entries with loans, holds, account lines, or patrons. C-18 is never built, and C-15 comes in R5 without its patron (item 7). That is 26 of 28 at the end of R4.
10. **Accepted in R1** (`RS1-08`): the eight entries of phase R1, as definitions run whole by the tests `corpus_tests`. What each leaves for later:
   - The loan columns of C-01, C-07, and C-17 came with `RS4-06` (item 12).
   - The day and hour of the last change (C-07) is not a field: an Item does not keep one. What changed, when, and by whom is in its History.
   - C-23 lists Instances, because the date belongs to the publication and not to the Work: a Work published twice between the two years is two lines.

11. **Accepted in R2** (`RS2-06`): C-16 and C-24, as [ready reports](reports.md#ready-reports) run whole by the same tests, with the fixed report of the collection rebuilt beside them. How they differ from the saved ones:
   - C-16 counts the Works that name an Agent in any role, as the entry asks. The saved report reads only the main entry; a filter on the main contribution gives that.
   - C-24 counts Instances, because the publisher belongs to the publication.
   - The catalog counts match Koha's on the oracle copy, and the names that group differently are all accounted for ([evidence](../../evidence/reports-studio/rs2-06-koha-counts.md)).

12. **Accepted in R4**: C-05 (`RS4-03`), C-06 (`RS4-04`), C-22 (`RS4-05`), and, with `RS4-06`, C-03, C-04, C-08, C-09, C-10, C-11, C-12, C-19, C-20, and C-25 to C-28, each as a definition run whole by the tests `corpus_loan_tests`, over fictional patrons. The tests also show that those with a patron are refused without the permission, that the others give the same to whoever works at the desk, and that each finds by an index whatever its loans lead to. How they differ from the saved ones:
   - Each reads the loans of the account's [report branches](reports.md#report-branches), and the saved ones read those of every branch. An account with every branch granted gets the same.
   - A returned loan has a patron only when that patron keeps a reading history ([patrons in a report](reports.md#patrons-in-a-report), item 4). C-09 and C-11 list it without one, and C-12 ranks only the patrons it knows.
   - C-03 shows the additional field chosen from the library's own list, and every value when the field repeats.
   - C-04 leaves out the anonymized records, which have no name to show.
   - C-08, C-20, and C-26 count by Work, as the entry asks, so two publications of one Work are one line.
   - C-28 asks which material when it runs. The material is the content of the Instance, from the official list, and not a type of Item the library made up.
   - C-01 and C-07 say whether the Item is on loan. C-17 says it too, with how many times the Item was lent, which counts every branch, and how many times those loans were renewed, which adds up the loans the account reads.
   - C-10 has the renewals Elzevir recorded from this version on, and of the earlier ones those that the audit log or the loan still tells ([renewal](../circulation/renewal.md), item 6c).

13. **In R7**, every accepted entry is a [ready report](reports.md#ready-reports) an operator takes a copy of (`RS7-04`), with no local code and with the permissions it needs said. The [switch list](../migration/koha-left-behind.md#where-each-saved-report-goes) gives one destination to each of the 28 (`RS7-05`): the ready report for the twenty-six that are built, and no source, with the reason, for C-15 and C-18. A library's own texts differ from these, so the list compares what each one reads and asks, not its name.

## 3. What Koha's reporting module offers

Checked in the reference source, not in a running Koha. "Today" is the Studio on `main` at `be7fbe82`.

| Koha capability | Today in the Studio | Phase |
|---|---|---|
| SQL over any table, with joins, ordering, and limit | SQL over a 1,000-row sample of one source of integers | R1 and R2 by blocks, R7 by SQL |
| Run-time parameters (`<<label|type>>`): text, date, a choice from a live list (branches, categories, item types, authorised values), multiple choice, a pasted list of values, "all" | One integer | R1 |
| Guided wizard by area: circulation, catalog, patrons, acquisitions, accounts, serials | Block editor and 41 templates over integer sources | R1 to R4 |
| Statistics wizards with a row and a column variable, and ready-made reports (most borrowed, never borrowed, lost, average loan time, cash register) | Three fixed reports | R2 and R4 |
| Reports of the institution in groups and subgroups; permission to run apart from permission to create | Private reports with private categories, shared account by account | R6 |
| Notes on a saved report, and duplicating one | A copy saved under a new name; revisions with history; favorites | done, kept |
| Export as CSV, TSV, and ODS | CSV, TSV, JSON, ODS, and XLSX | done, kept |
| A chart of the result (pie, bars, lines) | A simple chart of one count | R5 |
| Batch operations from a result: modify or delete records and Items, add to a list, send patrons to batch modification or patron cards, modify holds | No | R5 |
| Renaming result columns (`[[column|alias]]`) | No | R1 |
| Scheduling a report, sending it by e-mail or SFTP, keeping the stored result (`runreport.pl`) | No | R6 |
| A cache with an expiry time, and the result as JSON at an address, public or not | No | R6 |
| A time limit and a limit on concurrent runs | Stronger than Koha's (authorizer, row and time limits, cancellation) | done, kept |

10. Four things the Studio already does better than Koha are kept through every phase: revisions with history, scope by granted branch, personal data declared at the source ([LGPD](../circulation/lgpd.md), item 31), and counting at the right level (Work, Instance, Item) without duplicate rows from a join.

## 4. Out of scope

11. This file sets no interface text, no model names, and no query. Each phase specifies its own behavior in [reports](reports.md) before code.
12. The corpus is the minimum, not the ceiling. The standing directive is breadth close to Koha's with Elzevir's own improvements ([doc 03](../../architecture/03-reconstruction-strategy.md), "Evolution roadmap (v7.5 audit)"); a need a library brings later is added here as a new entry.
