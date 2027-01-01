# Subscribed electronic resources

> Status: v0, cards `W7-04`, `W7-05`, and `W7-06` of the [evolution roadmap](../../architecture/03-reconstruction-strategy.md#evolution-roadmap-v75-audit) (Wave 7). Decision: [ADR 0044](../../adr/0044-subscribed-electronic-resources.md). Study: [section 9](../../architecture/koha-modules-study.md). Base: [vendors](vendors.md), [purchase documents](purchase-documents.md), [modules](../operations/modules.md), [search and record](../opac/search-and-record.md).

What the library subscribes to and does not keep: databases, packages of journals and of e-books. The staff keep the agreements, the platforms, and the packages with their lists of titles. Patrons see one "Online access" on the page of the record.

## 1. Parts

- **Part 1** (`W7-04`): the module, the agreements with what warns of them, the platforms, and the packages (sections 2 to 5).
- **Part 2** (`W7-04`): the list of titles of a package, the KBART file, next month's file, and the ties to the catalog (section 7); then the documents of item 12.
- **Part 3** (`W7-05`): the online access of the OPAC: sources, windows, audiences, proxy, and embargo (section 8); then the titles without a record in the public search (section 12).
- **Part 4** (`W7-06`): usage and cost per use (COUNTER), sections 9 and 10.
- **The switch from Koha** (section 11), after the parts it fills.

Each part writes its own sections here before its code.

## 2. The module

1. **A module that starts off.** `electronic_resources`, in the [registry of modules](../operations/modules.md). While it is off its addresses answer 404, and it shows in no menu, permission, choice, or answer of the API. What was written stays. The switch from Koha turns it on when it brings an agreement or a package.
2. **The home.** `/equipe/acervo-online`, in the hub of the acquisitions: what warns today (item 13), and the ways to the agreements, the platforms, and the packages, each with how many there are.
3. **Permissions.** Three, given apart, because the terms of a contract may be confidential:
   - `online_collection_view`: sees the platforms and the packages.
   - `online_agreements`: sees and changes the agreements, their terms, and their documents.
   - `online_packages`: changes the platforms and the packages; includes seeing them.

   Koha has one, `erm`, which gives the three with the switch. The migration gives them to who has `vendors` and to who has the administration of the system, so that a library that turns the module on finds who may use it.

## 3. Agreements

4. **What it is.** What the library agreed with a vendor about access (Koha: `erm_agreements`): a name (1 to 255 characters), a vendor or none, a description (up to 4,000), a state, whether the access is perpetual, how much the library wants to renew it, and a note (up to 4,000).
5. **State.** In negotiation, active, or closed. A closed one says why: expired, cancelled, or another reason in the library's words (up to 200). The reason is refused in any other state. (Koha: `ERM_AGREEMENT_STATUS` and `ERM_AGREEMENT_CLOSURE_REASON`, whose lists each library may lengthen: the switch keeps an added word in the note and counts it.)
6. **Will to renew.** For review, renew, cancel, or not said (Koha: `ERM_AGREEMENT_RENEWAL_PRIORITY`).
7. **Periods** (Koha: `erm_agreement_periods`). Up to 50, each with a first day, a last day or none, the **last day to give notice** or none, and a note (up to 1,000). The last day is not before the first, and the day of notice is not after the last. Two periods do not share a day: with one that never ends, no other starts after it. Koha takes periods over each other; the switch brings them so, and the page asks for the correction at the next change.
8. **The contract of the vendor.** A period may name a [contract](vendors.md) of the same vendor, which is what a basket names (ADR 0044, decision 8). The money of the agreement is that of those baskets. A contract named by a period is not deleted. An agreement whose vendor changes loses no contract silently: the change is refused while a period names a contract of another vendor.
9. **Terms** (Koha: `erm_licenses` and `erm_agreement_licenses`). Up to 20 texts of conditions, each with a name (1 to 255), a kind (local, consortium, national, alliance), a role (controlling, future, past), first and last day or none, the address of the text, where the paper is, and a note. In plain terms, each "yes", "no", or "not said": interlibrary loan, access from outside the library, printing and saving, and use by visitors; and how many people at once. No two are controlling at the same time. In Koha a license is a record of its own that several agreements may share: here it is written in each.
10. **People** (Koha: `erm_user_roles`). Staff accounts with a role: responsible, or somebody who takes part; up to 20, each once.
11. **Related agreements** (Koha: `erm_agreement_relationships`). Up to 20: this one replaces, gives access after the cancellation of, follows the purchases on demand of, has the backfiles of, or is related to another. It is said once and shows on both pages, with the opposite words on the other. An agreement is not related to itself.
12. **Documents.** The licence, the proposal and the letters of an agreement, as those of a [purchase](purchase-documents.md), with the same types, limits, delivery, and storage, under `online_agreements`, linked from the agreement's page with how many there are. An agreement with documents is not deleted, and one that is closed takes them too. Attaching and deleting show in the History of the agreement.
13. **What warns.** While an agreement is active, and its will to renew is not "cancel":
    - **notice**: from the days before the last day to give notice that the library chose (`technical.online.online_notice_days`, 60 from the factory, 0 to 365) until that day;
    - **ending**: from the same number of days before the last day of its last period until that day, when no period follows;
    - **ended**: the last period is over and the agreement is still active.

    The warnings show at the home and on the agreement, soonest first, with the day and how many days are left. A day of notice that passed says so until the period ends. Koha keeps the date and reads it nowhere. An agreement to be cancelled warns of the notice too, since that is when it has to be sent, and not of the end.
14. **Changing.** The agreement is saved whole, with its periods, terms, people, and relations, in one command and against the version that was read. Deleting asks behind a second button, and is refused while a package or a document is of it. `online.add_agreement`, `online.change_agreement`, `online.delete_agreement`; the history of the agreement shows them, and that of the vendor shows those that name it. A vendor that an agreement, a platform, or a package names is not deleted, as one with baskets is not.
15. **The list.** Search by name, vendor, and description, whatever the case and the accents; filter by state; 50 on a page, with the total; by the name.

## 4. Platforms

16. **What it is.** Where the titles are read: a name (1 to 200, unique whatever the case and the accents), the name for the patrons (up to 200; empty means the name), the address (`http` or `https`), the vendor or none, whether the links go through the proxy of the institution (part 3 builds them), a note, and whether it is in use. One out of use is not offered for a new package.
17. **Changing.** `online.add_platform`, `online.change_platform`, `online.delete_platform`; one with packages is not deleted. History as the others.

## 5. Packages

18. **What it is** (Koha: `erm_eholdings_packages`). A name (1 to 255), a platform or none, a vendor or none, the agreements it is under (up to 20; Koha: `erm_eholdings_packages_agreements`), what is in it (journals, books, both, a database, or another), whether it is chosen title by title or whole, a note, and a state: in use or not. The name is unique on the platform.
19. **Changing.** `online.add_package`, `online.change_package`, `online.delete_package`. The page of an agreement names its packages. Who may not see the agreements reads only that there are some, without their names.
20. **The list.** As that of item 15, with a filter by platform and by what is in it.

## 6. Personal data

21. Only the staff appear, as people of an agreement. A staff account that is deleted leaves the agreement. No use by a patron is ever recorded (ADR 0044, decision 9).


## 7. The list of titles of a package (part 2)

22. **A list between the file and the catalog** (ADR 0044, decision 2; Koha: `erm_eholdings_titles` and `erm_eholdings_resources`). A title of a package has: its name; the ISSN or ISBN of the printed one and of the online one; the first and the last issue there, each with its day, month, or year, its volume, and its number; the address; the moving wall; how much of it is there; what the vendor writes about the coverage; the publisher; whether it is a book, with its first author and edition; whether it is free to everybody; and the number the vendor gives it. It is not a record: it has no page in the OPAC, and is not exported, counted, or lent.
23. **The file** (KBART, [NISO RP-9](https://www.niso.org/publications/rp-9-2026-kbart); Koha: `Koha::BackgroundJob::ImportKBARTFile`). Text with a title in each line and the columns apart by tabs. The columns are read by the names of the recommendation, in any order, in capitals or not; one nobody knows is passed over. UTF-8, UTF-16 with its mark, or Windows-1252 when it is not UTF-8. Up to 32 MB and 200,000 lines.
24. **What is wrong in a row** is told with its line, and the rest of the row enters: a day that is not a day, a month, or a year; a last day before the first; a moving wall in another form; an address that is not of the web; a text over 2,000 characters, which is cut. A row without a title does not enter. A file without the column of the title, or without a title, is refused.
25. **The same title** in this month's file and in the last is found, inside the package, by the number the vendor gives; without one, by the online ISSN or ISBN; then by the printed one; then by its name, whatever the case and the accents. Rows with the same key, which are the pieces of a coverage with gaps, are compared in the order of their first day. Koha adds again whatever is not equal in the numbers and in the first day.
26. **Nothing changes before somebody sees it.** The page shows how many titles are new, how many changed, how many are the same, and how many left, with the first 30 of each, and what was not read. "Use this list" applies it and "Discard" forgets it. Koha adds what is new, and neither corrects nor withdraws.
27. **A file that takes away more than a tenth** of the titles asks for one more confirmation, with the number, since it is more often the wrong file than a real cut.
28. **In slices of 50** (ADR 0044, consequences), each one a transaction, so that the desk waits for a slice and not for the file. A list that stopped midway says so on the page of the package and goes on from where it was. A package has one list being read at a time: a new file takes the place of one that nobody used, and waits for one that is being applied.
29. **One that left** stays in the list with the day it left, for what perpetual access may need, and out of what patrons see. When it comes back, the day goes away.
30. **The tie to the catalog.** Each title is tied to the Instance that has its online ISSN or ISBN; when none has it, to the one that has the printed one. When more than one has it, the title waits as a doubt, and somebody chooses. No Instance is ever created (ADR 0044, decision 3): Koha can create one with only the title in it. "Look again" tries those without a tie once more, for records that came in later; so does every list.
31. **By hand.** On the page of a title somebody ties it to the Instance with a number, or says that it has none. What was said by hand is not changed by a later list. When the Instance is merged, its titles follow it to the one that stays. When it is deleted they lose the tie, and have it again if it comes back from the bin.
32. **The page of the list**: search by name, ISSN, or ISBN; filter by those that wait for a choice, without a tie, tied, or that left; 50 on a page, with the total; by the name.
33. **Commands and history.** `online.begin_titles`, `online.read_titles`, `online.apply_titles`, `online.discard_titles`, `online.tie_title`, `online.look_again`. All ask for `online_packages`. The audit log keeps how many rows each slice of the file had, and not the rows. The history of the package shows each file sent, with its name and its number of titles, the end of its use, one discarded, each tie made by hand, and each search in the catalog.
34. A package with titles is not deleted.

## 8. The online access of the OPAC (part 3, `W7-05`)

35. **One block.** "Online access" of the record ([search and record](../opac/search-and-record.md), item 22) keeps its place and gains sources, in this order: the library's own files ([deposit](../repository/deposit.md)), which depend on nobody; the addresses of the record itself; and one line for each platform with a package that gives access today. It never becomes two blocks. The address of a subscribed title is read when the page is shown: it is not in the record, in MARC, in RDF, in a citation, or in what the protocols send (ADR 0044, decision 4).
36. **When a package gives access.** On the day of the visit, by the clock of the library:
    - the package is in use, and the title is in its list;
    - it is under no agreement; or one of its agreements is active and has a period that holds the day, or no period at all.

    A package under an agreement that ended, or that is still in negotiation, gives none, but for item 37. Nothing has to be cleaned: the day after the end, the line is gone.
37. **Perpetual access.** When no agreement of the package holds the day, and one of them is perpetual and has a period that ended, what came out until the last day of that period stays, also for a title that left the package after it.
38. **Which issues.** The line says from when to when, with the days of the list and what the moving wall leaves of them today: "all but the last year" ends the coverage a year before today, and "only the last year" begins it there. When nothing is left, there is no line. A day known only by its month or year is worth its first day at the beginning and its last at the end. A title without days says none.
39. **For whom** (ADR 0044, decision 6). A package is for everybody, or for a list: patron categories, branches where the patron is enrolled, and the computers of the library (those of [restricted pages](../opac/restricted-pages.md), item 7). Who fits one of them reads the link. Anybody else reads for whom it is and, when signing in may help, the way to sign in; **the address is not in the page**, in the API, or anywhere in that answer. The question is asked on the server at each request, no cache keeps the answer, and none is recorded.
40. **The proxy** (ADR 0044, decision 7). On a platform that passes by the institution's proxy, the link is made with the proxy of [full text](../opac/full-text.md), items 2 and 3, whatever its list of sites. Without a proxy set, the link is the address itself.
41. **Available now.** A title that somebody can read today counts as available online: "Available now" finds it, and the record without copies says "Available online", in its page and in a list of results, where "Open online" leads to the block of the record and never to the address. The search hears only of the records that turned: right after a change of an agreement, a platform, a package, or a list, and in the hourly task "Access to electronic resources", which also finds the days that began or ended. The task runs while the module is on. Turning the module off or on tells the search of all of them.
42. **The staff** read on the page of a title tied to a record whether it can be read today, which issues, and for whom; or why it cannot: the package is out of use, the title left, no agreement holds the day, or the moving wall leaves no issue.
43. **Whom a package is for** is said on its form: for everybody, or only for those ticked. One that is for some and has nobody ticked is refused. When a category or a branch is deleted, it leaves the list, and the package does not open to everybody by itself. A branch the public does not see ([branches](../opac/branches.md), item 11) is not named on the OPAC.

## 9. Usage (part 4, `W7-06`)

44. **What it is.** How much each title of a platform was used, by month, as its vendor counts it (ADR 0044, decision 9; Koha: `erm_usage_*`). The numbers arrive already summed. No click of a patron is counted here, and a report with anything about a person is none of the format.
45. **The file** (COUNTER, releases 5 and 5.1; Koha: `Koha::ERM::EUsage::CounterFile`). Text with tabs, commas, or semicolons, in the encodings of item 23, up to 32 MB and 500,000 rows. The lines before the heading say the report and its release. Reports by title (`TR` and those that begin with `TR_`) and by database (`DR`, `DR_...`) are read. One by platform or by article is refused with its name, and so are release 4, a file without months, and one that is cut. Columns are found by their names and months in the ways spreadsheets write them. Unlike Koha, which counts lines to find the heading and reads each row by its place, a file with one more line at the top is read as well.
46. **A row** is of a title and of one kind of use: opened, each once in a session or every time; seen; searched; refused for want of a right or of a place. Rows that part one title further (by year of publication, by open access) are summed. A row without a title, of a kind that the format does not have, or with something under a month that is no number, is told with its line, and the others enter.
47. **Nothing is replaced before somebody sees it.** The page of the file says the report, the months, how many titles, how many rows were not read, and which of the months were already there. Only its button puts it to use.
48. **A month loaded again replaces the one that was there**, of the same report and platform, whole and in one transaction. The same file twice gives the same numbers. Two reports are never summed: a journal is in `TR_J1` and in `TR_J3`, which count the same openings.
49. **In slices**, as in item 28, both to read and to clean what was replaced, so that the desk waits for a slice and not for the file. What is not yet in use is in no page and in no sum. A file that nobody used is forgotten when another of the platform is sent.
50. **The page** of the usage of a platform: one report, one year, and one kind of use at a time, beginning with the last year there is; search by name, ISSN, or ISBN; the most used first; 50 on a page, with the total of titles and of uses. A year is the sum of its months, and the page says which months it has when they are not twelve. The page of a title has its months and every kind of use, by year.
51. **Commands and history.** `online.begin_usage`, `online.read_usage`, `online.use_usage`, `online.discard_usage`, `online.clean_usage`. The History of the platform says who loaded which report and which months. Rows stay out of the log, only their number. Permission: `online_packages`; the pages are for who sees the packages.
52. A platform with usage in use is not deleted: it is put out of use.

### Edge cases

- A file whose months are in part there already: only its own months are replaced.
- The same title twice in a file, with its name written in two ways: it is one, by the vendor's number, else by the online ISSN, the ISBN, the printed ISSN, and the name.
- A month with no use at all in the report is still a month of it: it replaces what was there with nothing.
- Two people send a file to the same platform at once: the later one takes the place of the other, whose sender reads that it was put aside.

## 10. Cost per use (part 4, `W7-06`)

53. **What it is.** What the invoices say was paid for a package, divided by its uses (ADR 0044, decision 8). Koha has nothing like it: its usage module keeps the numbers and not the money.
54. **An invoice pays for a package**, whole or in part, for some months, from one to another. The person chooses among the invoices of the vendor of the package. An order line is not asked for, because it needs a record of the catalog, and a package is no record. The invoice itself does not change.
55. **How much.** An amount, or nothing typed for all that no package has of the invoice yet. The total of an invoice is the one on its page: lines with tax, shipping cost, and adjustments. All the packages together never have more than that total when the amount is typed; the refusal says how much is left.
56. **Every month of a payment is worth the same.** An invoice of 1,200 for a year is worth 600 for the six months that a report has. So a year whose reports are not all here is not made dearer by the months that are missing.
57. **The page** has a line for each year, report, and kind of use, with how many months the report has of the year, what was paid for those months, the uses, and the cost of each. The uses are those opened once in a session, of texts and of books. Reports are not summed (item 48). The titles counted are those of the platform with an ISSN or ISBN of the list of the package, those that left it too. A package without a list counts the whole platform when it is the only package there, and the page says so; else the page asks for the list. With no use there is no cost of each.
58. **Commands and history.** `online.add_payment` and `online.remove_payment`, in the History of the package; the first one also in that of the invoice. Permission: `online_packages` and `invoices`, checked again by the writer. The page is for who sees the packages and has `invoices`; others do not see the way to it.
59. **The invoice** that pays for a package is not deleted. Merged into another, it takes its payments along, each with its own months.

### Edge cases

- A line, an adjustment, or a cost of an invoice that changes later does not change what was already said to be of the package. The page of the invoice has the new total.
- An invoice that is all credit, or has nothing left, is refused with zero left.
- Two packages of one platform with a title in common both count its uses: each paid for it.
- The cost of one title is not shown. The package was bought whole, and such a number would only be the cost per use again.

## 11. The switch from Koha

60. **When.** After the vendors, the staff, and the catalog, which it names (`koha.bring_online`; [cutover](../migration/koha-cutover.md), item 9a3). Everything comes whether the module is on in Koha or not; the module is on here when `ERMModule` is. The rows of the test are those Koha itself wrote, recorded on the oracle (`tools/koha-parity/electronic_resources.pl`). Agreements and packages keep the numbers of Koha.
61. **An agreement** comes with its vendor, state, reason, will to renew, periods, and note. A state, a will, or a kind that the library added to Koha's lists has no counterpart: the word goes to the note and is counted, and the agreement is active, so that its dates still warn. Periods that share a day come so (item 7), and the report counts the agreements.
62. **A license** is written as terms in each agreement that is under it (item 9), with its text in the note; when it is not in force, the note says its state. What it allows is "not said", for Koha has it only as text. One of no agreement stays in Koha, and the report says its name.
63. **People.** Those of the agreement, then those of its licenses. `librarian` answers for it; any other role takes part. Whoever has no account here is counted and left out.
64. **Relations.** Koha writes each one from both sides; here it is said once (item 11). The note of a relation goes to the note of the agreement it is said of.
65. **Documents** come to the agreement, those of its licenses too, with where the paper is, the address, and the note in the description. One that has no file is a line of the note of the agreement.
66. **A package** comes in use and without a platform, which Koha does not have, for everybody. One made by the library (`local`) is chosen title by title. The number it has outside goes to the note.
67. **Titles.** Each title enters each package it is in, read as the row of the file it came from (item 23), so that next month's file finds it by the same key (item 25). A day that is only a year stays a year: Koha turns it into 1 January. A title that Koha ties to a record is tied as if by hand (item 31); the others are looked for by their number (item 30). Titles in no package are counted and left out.
68. **Usage** comes from the reports that Koha keeps as they were sent, in the order they were sent, read as in section 9. What Koha made of them is not read. (deviation, on purpose: a month that came again with another number stays in Koha beside the first one, and its reports sum both. Here the later report takes the place of the earlier one, item 48.) A report that section 9 does not read is counted, with why.
69. **The service that gives the usage** (`erm_usage_data_providers`) becomes a platform out of use, for its address is that of the service and not of where one reads. Its keys and who asks stay in Koha and are said by no report. One without an address on the web is left out with its reports, and the report says its name.
70. **What stays in Koha**: the saved reports of usage, which the pages of sections 9 and 10 take the place of, and the tables with the sums of each month and year.

### Edge cases

- Two packages or two services with the same name: the second one has its number of Koha beside the name.
- A document or a report past what the switch reads of one dump is counted, and stays in Koha.
- A package that Koha only names, with its titles at an outside provider: it comes without titles, and its note says the provider and the number there.

## 12. The titles without a record in the public search (part 5, `W7-05`)

71. **By choice of the library, package by package.** The form of a package has one more box: "Show in the public search the titles of this package that have no record". It starts empty. With it, a title in the list and tied to no record, whatever the reason (missing, in doubt, or said to have none), can be found by who searches the OPAC (ADR 0044, decision 3).
72. **A search of its own.** They have their own index beside the catalog's, by name, by ISSN or ISBN with hyphens or without, and by author, with accents and case ignored. A change of a package, the end of a file, a tie made by hand, and the deletion of a record that a title was tied to have it built again. The page of the system's health counts it with the others.
73. **Apart from the results.** A search with words alone, on its first page, shows up to five of them in a block of their own below the results, also when the catalog has none: the name, the author of a book, and one line for each platform, with the issues, the way or for whom it is, and the proxy, exactly as items 36 to 40 say. Those that nobody can read today are left out. The same title in many packages shows once. When there are more, the block says so and asks for more words.
74. **They are not records.** They have no page, are not counted among the results, have no filter, and are not in the API, in the feeds, in SRU, in Z39.50, in OAI-PMH, or in an export. The address follows item 39: who may not open it does not receive it, and the answer that depends on who asks is kept by no cache.

### Edge cases

- The package goes out of use, or the module is turned off: its titles leave the search at once, because what is shown is read at the moment.
- A title gets a record: it leaves the block at once and is found by the record.
- A search with a filter, in an advanced form, or in the repository shows no block: the vendors' lists do not have what the filters ask.

### Out of scope

- A page of the title, a hold, or a list with one of them.
