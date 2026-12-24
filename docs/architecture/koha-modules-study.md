# Koha modules left out of the roadmap: study

> **Status: proposed.** Stage 1 of the request Paulo made on 2026-12-24. Nothing here is approved, no product code goes with it, and merging this document is not the approval: stage 2 starts only when he answers "Aprovo". The cards are in [doc 03](03-reconstruction-strategy.md#proposed-koha-modules-brought-back-2026-12-24), the drafts of the decisions in ADRs [0038](../adr/0038-module-switch.md) to [0046](../adr/0046-controlled-extension-points.md).

Paulo decided that seven modules of Koha enter the roadmap, including those Block B had left out: interlibrary loan, course reserves, offline circulation, recall and item booking, the cash register and point of sale, EDIFACT, and electronic resources. He asked for a recommendation on five further fronts: networks, services to patrons, collection, OPAC, and extensions. The target is any library, from one room to a large consortium.

## Contents

1. [Method and limits](#1-method-and-limits)
2. [What "off" means](#2-what-off-means)
3. [Interlibrary loan](#3-interlibrary-loan-w6-03)
4. [Course reserves and reading lists](#4-course-reserves-and-reading-lists-w6-01)
5. [Offline circulation](#5-offline-circulation-w6-02-and-h-03)
6. [Recall and item booking](#6-recall-and-item-booking-h-01)
7. [Cash register and point of sale](#7-cash-register-and-point-of-sale-w7-02-and-w7-03)
8. [EDIFACT with vendors](#8-edifact-with-vendors-w7-07-and-w7-08)
9. [Electronic resources](#9-electronic-resources-w7-04-to-w7-06)
10. [The five fronts, one by one](#10-the-five-fronts-one-by-one)
11. [Order, size, and what fits the stable version](#11-order-size-and-what-fits-the-stable-version)
12. [Suggested destination of each preference](#12-suggested-destination-of-each-preference)
13. [What the oracle has to prove](#13-what-the-oracle-has-to-prove)

## 1. Method and limits

**Read.** `reference/koha` at the commit `koha-lock.json` pins (26.05.06): the Perl modules, scripts, REST controllers, table definitions, preferences, notices, and `.t` tests each section cites. In Elzevir, `main` at the start of the study and again before this pull request, the open pull requests, and the specifications each section links.

**The oracle.** It answers, runs `koha-common` 26.05.06-1, and the connection lands inside its container. It was only looked at: preferences and row counts. Every module of this study is off there, and every table of theirs is empty (interlibrary requests, courses, recalls, bookings, cash registers, offline operations, EDIFACT messages, agreements, article requests, curbside pickups, clubs, home delivery, rotas, bundles, item groups, preservation trains, harvest servers, tags, comments, ratings, desks, plugins). Three preferences are on with no data behind them: `EnableBooking`, `TagsEnabled`, and `OPACComments`.

**Not tested on the oracle.** No module was switched on, no case was created, and so no backup was needed. It could not be confirmed that the container cannot send mail or reach outside, so nothing that might send was run. What a section says Koha does comes from reading its code and tests, class **N1**. The scenarios of [section 13](#13-what-the-oracle-has-to-prove) turn it into proof in stage 2.

**Read in part.** The Vue screens of ERM, preservation, and interlibrary loan were read through their REST controllers and tests, not component by component. The interlibrary loan backends other than `Standard`, the EDIFACT and online payment plugins, and the Windows desk tool that writes `.koc` files are not in `reference/koha`; for the last one, only the file it produces is known, through the code that reads it. The text of ISO 18626, of the KBART recommendation, and of the EDItEUR message guides was not read: the study cites their public pages, and the card that implements each one starts by reading the text.

**Outside sources**, consulted on 2026-12-24:

- [ISO 18626:2021](https://www.iso.org/fr/standard/79013.html), third edition, the version Koha implements, has been at stage "to be revised" since May 2025, with a project for its successor open.
- [KBART Phase III, NISO RP-9-2026](https://www.niso.org/press-releases/niso-publishes-phase-iii-kbart), came out on 2026-08-26: more content types, a rewritten embargo section, translated titles, a file manifest. The [file stays tab-delimited text](https://www.niso.org/publications/rp-9-2026-kbart). Koha reads the Phase II columns.
- [COUNTER Release 5.1](https://www.countermetrics.org/code-of-practice/) has been required since January 2025 and stands at 5.1.1. Release 5 reports were due only until March 2025.
- [COMUT](https://www.gov.br/pt-br/servicos/comut), the Brazilian service for copies of articles, is listed as open, with accounts for libraries and prepaid credits.
- The Brazilian [evaluation of undergraduate courses](https://abmes.org.br/colunas/educacao-superior-comentada-a-nova-sistematica-de-avaliacao-dos-indicadores-relativos-as-bibliografias-basica-e-complementar-nos-instrumentos-de-avaliacao-de-cursos-de-graduacao-1738) asks for a report, signed by the course's teaching board, that the basic and the complementary reading lists fit the number of places, counting copies and subscribed access. This is a commentary on the instrument, not its text.
- [EDItEUR's guides reach libraries through BIC](https://bic.org.uk/resources/edi-implementation-for-library-supply/), whose book supply guidelines date from 2010 and were last reviewed in 2022.

## 2. What "off" means

Koha switches each module by a preference that its templates and some scripts consult. The consequence, read in the code: `pos/pay.pl` works by its address with `EnablePointOfSale` off, because only the menu asks; `EnableBooking` is on in every library, with or without use. A small library must not pay for what it does not use, neither in the screen nor in risk.

**Definition.** A module that is off is **absent to everyone who is not switching it on**. Each line below is a requirement with a test, decided on the server.

| Where | Off means | How it is proven |
|---|---|---|
| Routes | Every route of the module answers 404, the same answer as an address that never existed, to everyone, administrator included. Not 403, which would confirm it exists | A test takes the module's routes from the registry and requests each, signed in with every permission |
| Commands | The writer refuses each command of the module before reading its data, whoever sends it: screen, API, SIP2, command line, batch, assistant, scheduled task | A test sends one of each kind of command to a store with the module off and checks that `digest` did not change |
| Hubs, menus, top bar, shortcuts, system map, global search, "new" | No entry, no scope, no key taken. A hub that belongs to the module does not exist | The snapshot `screens-by-permission.txt`, recorded with every module off, equals the one of today |
| Patron record, record page, Item grid, OPAC | No tab, block, column, button, or count, and **no query**: the page is built without asking the module's tables | A query counter on the page, with the module off, equals the baseline |
| REST API | The paths answer the ordinary `not_found`. The OpenAPI contract served by that installation does not list them | The served contract is compared with the registry |
| SIP2 | No field, no message, no text of the module | The recorded sessions of today pass unchanged |
| OAI-PMH, SRU, Z39.50 | No set, no record that belongs only to the module | The recorded answers pass unchanged |
| Reports | The domain is not offered. A saved report that uses it opens, says which module it needs, and does not run | A test per domain |
| Notices | Its texts are not listed and nothing is queued | The list of notices with the module off |
| Scheduled tasks | Not registered, so the list of tasks and the health page do not mention them | The list of tasks |
| Preferences and choices | Its policy choices are not listed under Administration, except the switch itself | `policy-choices.json` gains the module of each choice, and a test compares |
| Permissions | Not offered in the profile form. A profile that already had them keeps them, without effect | The profile form, and a round trip |
| Assistant | Its tools are not in the closed list | The list of tools |
| Outside connections | None is opened, and no key is asked for | The module's client is not built |

**What stays when a module is switched off after use.** Nothing is deleted. Its data stays in the database, in the backup, in the export of one patron's data, and under the rules of retention and anonymization, because the law does not depend on a switch. What it wrote in the History of an entity stays readable. Switching on again finds everything where it was.

**What refuses switching off.** An obligation still open: an interlibrary Item in the library, a cash session not closed, an offline line waiting for a decision, a booking under way, an order sent and not answered. The refusal says how many and links to the list, following item (d) of the definition of done.

**One registry, one question.** `data/elzevir/modules.json` declares each module once: its key, its names, the modules it needs, and what belongs to it on each line of the table. One function answers "is it on?", from the settings the server already holds in memory, so the desk pays no query. `cargo xtask check-entries` grows to refuse a route, command, choice, task, or report domain of a module that is missing from the registry. The router wraps a whole module, as `repository.rs` already does by hand when `AppState.repository` is empty; the writer asks at the point where it already checks the permission of a command.

**Three levels of detail, not one switch per screen.** Some capabilities are too small to be a module (a second desk in a branch, a kit with counted pieces). Those appear when the first record of theirs exists, as branches already do, and have no switch. Protocols keep the switch they have, their section in `elzevir.toml`.

**Defaults.** Every module is off in a new library and in one that updates. The Koha switch does not turn one on by itself: the report says "your Koha used this, with 214 requests" and offers the button, because `EnableBooking` shows that a preference on does not mean use.

| Module | Key | Needs | Refuses switching off while |
|---|---|---|---|
| Interlibrary loan | `interlibrary` | none | an Item of a partner is here, or one of ours is there |
| Course reserves | `course_reserves` | none | an Item is under a course rule today |
| Offline circulation | `offline` | none | a line waits for a decision |
| Recall | `recall` | none | a recall is open |
| Item booking | `booking` | none | a booking is under way or ahead |
| Cash register | `cash` | none | a session is open |
| Point of sale | `sales` | `cash` | none of its own |
| Electronic resources | `electronic_resources` | none | nothing refuses; the page says how many links will leave the OPAC |
| EDIFACT | `edi` | none | an order was sent and not answered, or a message waits for review |

Decision draft: [ADR 0038](../adr/0038-module-switch.md). Card: `W7-01`, before any other.

## 3. Interlibrary loan (`W6-03`)

### What Koha does

Sources: `Koha/ILL/Request.pm`, `Koha/ILL/Request/Config.pm`, `Koha/ILL/Request/Workflow/*`, `Koha/ILL/Backend/Standard.pm`, `Koha/ILL/ISO18626/*`, `ill/ill-requests.pl`, `opac/opac-illrequests.pl`, `C4/Circulation.pm`; tests `t/db_dependent/Koha/ILL/*`, `t/db_dependent/api/v1/ill_*.t`, `t/db_dependent/api/v1/iso18626/*.t`.

- **Tables.** `illrequests`, `illrequestattributes` (the described work as free key and value), `illcomments`, `illbatches`, `illbatch_statuses`, and three `iso18626_*` tables. Cost and price paid are **text**.
- **States.** `NEW`, `REQ` (asked), `GENREQ` (asked to partners by e-mail), `REQREV` (taken back), `QUEUED` (over a limit), `CANCREQ`, `COMP`, `CHK` (lent to the patron), `RET` (returned by the patron), and `KILL`, which deletes the request. The library adds aliases of its own through authorized values. **There is no state for "sent back to the partner"**: the last thing Koha records is the patron's return.
- **Partners** are patron records of a category (`ILLPartnerCode`). The generic form sends each chosen partner the notice `ILL_PARTNER_REQ`.
- **The Item.** With `CirculateILL`, the checkout of a request creates an Item with barcode `ILL-<number>` and lends it with the due date of the request at 23:59, setting aside every refusal. The check-in marks as returned the first request of that record, finished or not.
- **Limits** by branch or category, by year or open requests, live in `koha-conf.xml`. Over the limit, a request is queued.
- **OPAC.** The patron asks, sees, and cancels; the category says who may (`can_place_ill_in_opac`), an expired patron may not, a visitor without an account may when the library allows it, and a disclaimer may be required.
- **Permission.** One: `ill`.
- **Notices.** Six, to the partner, the patron, and the staff.
- **ISO 18626.** Koha implements the **supplying** side only: it receives requests, answers status, and sends messages when a hold is set aside, lent, or cancelled. The requesting side is marked TODO in the source, with the agency codes written into the code and the partner's security code kept in clear.

### What Elzevir already has

Accounts and the `ILL` kind of charge ([account](../specs/circulation/account.md)); the minimal record for a book not yet catalogued ([desk record](../specs/circulation/desk-record.md)); the rule that hides an Item or a view from the public ([OPAC visibility](../specs/catalog/opac-visibility.md)); loans, due dates, and check-in; the notice engine; the vendor registry, whose shape a partner resembles; search in outside catalogs, to find who has the book; the audit trail; and `effect_outbox`.

### Where it fits

An interlibrary loan is a **transaction with an outside library**, so it is a set of entities of its own, outside BIBFRAME:

- **Partner**: name, codes, e-mail, address, loan period, notes, whether it lends, copies, or both. It is not a patron, not a branch, not a vendor.
- **Request**: direction (we ask, or we are asked), kind (loan or copy), what is asked (the described work, and the Instance when one is known), patron, pickup branch, partner, needed by, cost in cents, due date set by the partner, state, and messages.
- **Temporary Item**: an ordinary Item on a minimal record, tied to the request and hidden from the public. What lends it is the ordinary checkout, and this is why every rule of the desk applies.

| Surface | What it gains |
|---|---|
| Hub | Circulation: "Interlibrary loan", with the queue by next step |
| Patron record | A line in the situation list only when something waits on the patron, and a section with their requests |
| Top bar | The barcode of a temporary Item works as any other. The result says "return to partner X" at check-in |
| OPAC | "Ask another library" at the foot of an empty search and on a record with no Item, and the requests in the account |
| API | Requests of the patron on their own token; staff side with `U-04` |
| SIP2 | Nothing new. A loan is a loan |
| Reports | A domain "Interlibrary loan": by partner, direction, time to supply, share supplied, cost |
| History | Of the request, the partner, and the Item |

**Not transit between branches.** The two are easy to confuse. A transfer moves *our* Item inside our network, has no cost and no due date of its own, and belongs to [transfers](../specs/circulation/transfers.md). A request involves a library outside the installation. They share no table, no state, and no screen. When a partner's book has to reach another branch of ours, that leg is an ordinary transfer of the temporary Item.

**States**, the same for both directions, with the real end that Koha lacks:

`asked` → `approved` → `sent to partner` → `answered` → `received` → `lent` → `returned by the patron` → **`sent back`** → `closed`, plus `refused`, `cancelled`, and `overdue at the partner`. For a copy: `asked` → `approved` → `sent to partner` → `delivered`. The due date of the partner **caps** the loan and every renewal; Koha sets it once and lets a renewal pass it.

### Same, better, and left out

- **Same:** the patron's request in the OPAC, its disclaimer, the limit by category and by branch, the check of the history and of what the library already has, batches, the forced due date, the notices, the internal comments, statuses of the library's own as **labels** of a real state.
- **Better:** a real end; both directions in one place; cost in cents, charged only when somebody decides; partners as a registry; the limit as a rule on screen and not in a server file; a return that closes *that* request and no other.
- **Left out:** programs of third parties called backends, since they are Perl code; requests by a visitor with no account at first, because the form is open to abuse and gathers personal data with no relation yet (the preference stays recorded); the paid networks, until a library with a contract asks.
- **ISO 18626** comes after the journey by e-mail works, as slices of the same card: messages written and read by one module at the boundary, the **requesting** side first, because that is what a Brazilian library would use against a foreign supplier. The standard is under revision, so the message model stays in one module and out of the tables.
- **Copies.** A request of kind "copy" also serves an article from *our own* shelves. That is Koha's article request module, which so needs no second mechanism ([section 10](#10-the-five-fronts-one-by-one)).

### Options, permissions, and personal data

- **Options:** who may ask (by category), limit by category and branch, disclaimer text, whether an approval is needed, the default loan type of the temporary Item, what is charged, the period after which a finished request loses its patron.
- **Permissions:** see requests, handle requests, manage partners.
- **LGPD.** A request says what a person wants to read, so it follows the retention of loans: after the period it keeps partner, dates, and cost and loses the patron. The partner receives the work and **not** the patron's name. Koha's standard notice does not send it either.

### Migration, proof, and risk

- **Comes:** requests with their attributes, comments, batches, and partners (patrons of `ILLPartnerCode` become partners, and leave the patron list unless they have loans). Cost read as text: what is a number comes in cents, the rest stays as a note and is listed.
- **Does not come:** the security codes of ISO 18626, and the state `KILL`, which has no row.
- **Oracle:** the state after check-in, the forced due date, what the limits count, and which request a check-in changes when the record has two.
- **Risks:** a temporary record leaking into the public catalog or the exports (tested in every protocol); two libraries with different ideas of the due date.
- **Depends on:** `W7-01`; `W2-12` and `W3-16`, both on `main`; ADR [0040](../adr/0040-interlibrary-loan.md).
- **Size: large, 7 pull requests.** (1) partners and permissions; (2) request, states, and the staff queue; (3) the temporary Item, lending, and the return to the partner; (4) lending ours to a partner; (5) OPAC, notices, and cost; (6) the Koha switch, the report domain, and the recorded scenarios; (7) ISO 18626, requesting side. The supplying side is one more, when a library asks.

## 4. Course reserves and reading lists (`W6-01`)

### What Koha does

Sources: `C4/CourseReserves.pm`, `Koha/Course*.pm`, `course_reserves/*.pl`, `opac/opac-course-reserves.pl`, `opac/opac-course-details.pl`; tests `t/db_dependent/CourseReserves.t`, `t/db_dependent/CourseReserves/CourseItems.t`.

- **Tables.** `courses` (department and term as authorized values, number, section, name, notes, number of students, enabled or not), `course_instructors` (patrons), `course_items`, and `course_reserves`.
- **How the rule changes.** `course_items` holds, for item type, collection, location, home branch, and holding branch, whether the field changes, the course value, and the stored original. While at least one enabled course uses the Item, **the Item itself is rewritten** with the course values. When the last is disabled, the stored values are written back.
- **No end.** A course has no dates and no scheduled task. The rule goes back only when somebody disables the course.
- **What breaks.** An edit made to the Item meanwhile is overwritten when the values go back. An Item is in `course_items` once, so two courses share one set of values.
- **OPAC.** Lists by course, with the instructor's name.
- **Permissions.** `manage_courses`, `add_reserves`, `delete_reserves`. **Preference:** `UseCourseReserves`.

### What Elzevir already has

The single resolution of circulation rules (ADR 0021); lists; batches of Items by barcode; "Online access" on the record; the scheduler; public pages; the reports; suggestions of purchase, for what the list asks and the library lacks.

### Where it fits

- **Course**, **offering** (a course in a period, with first and last day, class, places), and **entry of the list** (basic or complementary, order, note) are entities of their own. The LC ontology has no class for them, and a reading list is not a property of a book.
- **An entry points at a Work or at an Instance.** "Any edition" is the common case in a syllabus, and Koha can only name records or Items.
- **A course rule on an Item** is an **overlay**: Item, offering, and the loan rule, location, or collection that applies from one day to another. The Item is never rewritten.

**How the rule goes back by itself.** The overlay carries its dates, and the function that resolves the rule asks which overlay is valid *today*. On the day after the last one, the answer is the Item's own value, with no task having run. The daily task only does what a date cannot: refresh the index, and list the Items that have to go back to their shelf. If the server was off that night, no loan is wrong. An edit to the Item during the period changes its own value and shows after it, with a note saying so.

| Surface | What it gains |
|---|---|
| Hub | Circulation: "Reading lists" |
| Item grid | The current location shows with the course and the end date, and the Item's own value beside it |
| Patron record | Nothing. The library does not record who studies what |
| Top bar | Check-in says "goes to the course shelf until 12 Jul" |
| OPAC | "Reading lists", by course and by instructor, each title with its availability and its online access; on the record, "in the list of…" |
| API | Public read of the open lists |
| SIP2 | Nothing new: the due date already comes from the resolved rule. The permanent location field shows the Item's own, the current location the course one |
| Reports | Copies and online access against places, by course and entry: the numbers a teaching board needs for its report. Loans under a course rule |
| History | Of the course, the offering, and the Item |

### Same, better, and left out

- **Same:** departments and terms as lists the library edits, several instructors, entries without an Item, staff and public notes, one Item serving several courses, changing loan rule, collection, and location, disabling by hand.
- **Better:** dates; nothing rewritten; any edition; basic and complementary; the count against places; copying an offering to the next period; what the list lacks becomes a purchase suggestion in one step.
- **Different on purpose:** two offerings that ask for different rules for one Item on the same day are refused, with both named. In Koha the second silently shares the first's values.
- **Left out:** changing the *home branch* for a course, which moves ownership in every count and report. Location and a real transfer give the same service. Integration with academic systems stays with `U-04`.

### Options, permissions, and personal data

- **Options:** whether the OPAC shows lists to anyone or only to who signs in, whether instructors show, days of notice before the end.
- **Permissions:** the three of Koha, with the same division.
- **LGPD.** An instructor's name on a public page is professional data the school publishes; it is a name on the offering, tied to a patron record only when staff ties it, and the page never links the two. No list of students enters.

### Migration, proof, and risk

- **Comes:** courses, instructors by name, and entries. The delicate part: for an Item under a course now, the Item row holds the *course* value and `course_items` the original, so the import reads the **stored** value as the Item's own and the current one as the overlay. Courses come with no end date, listed for the library to give one.
- **Oracle (N3 for the migration):** a course enabled and disabled; an Item in two courses; an Item edited meanwhile; what the exported values are in each case.
- **Risks:** the resolution of the rule is the hottest path at the desk, so the overlay must cost one indexed read and only when the module is on; a cached policy must notice midnight.
- **Depends on:** `W7-01`; `W2-28`, in its last groups; `W3-05`, on `main`; ADR [0039](../adr/0039-course-rules-as-an-overlay.md).
- **Size: medium, 5 pull requests.** (1) scenarios, and the overlay in the rule; (2) courses, offerings, and lists; (3) OPAC and API; (4) end of the period, copy to the next, and the count against places; (5) the switch and the report domain.

## 5. Offline circulation (`W6-02` and `H-03`)

### What Koha does

Sources: `offline_circ/{service,process,process_koc,enqueue_koc,list}.pl`, `C4/Circulation.pm` (`AddOfflineOperation` to `ProcessOfflinePayment`), `misc/cronjobs/create_koc_db.pl`; tests `t/db_dependent/Circulation/OfflineCirculation.t`, `t/db_dependent/Koha/OfflineOperation.t`.

- **The file.** `.koc`, version 1.0: a header line, then one operation a line, with time, command (`issue`, `return`, `payment`), and card, barcode, or amount. A file of another version gives a warning and is processed all the same.
- **Two ways in.** Straight away, or to a queue (`pending_offline_operations`) that somebody processes or deletes.
- **No identity.** Nothing marks an operation as already done. **The same file sent twice renews the loans and repeats the payments.**
- **Conflicts.** A checkout of a book lent to somebody else later than the file says changes nothing and says nothing. An unknown card stops the direct way halfway through the file. In the queue the operation leaves even when it failed. Every refusal of the checkout is passed over without being shown.
- **Returns** skip fines, holds, and transfers.
- **The database for the desk tool** exports **every patron**: name, address, telephone, date of birth, in clear.
- **Permission:** the general one of circulation. No preference.

### What Elzevir already has

Return with a past date and its rules ([check-in](../specs/circulation/check-in.md), items 15 to 27); a chosen due date; desk exceptions with who and why; the operation key that makes a repeated form one act; reading a spreadsheet by columns (the import); batches with a preview; and the rule that [SIP2 takes no offline transaction](../specs/circulation/sip2.md) (item 29), which stays.

### Where it fits

No BIBFRAME. One entity, the **offline line**: branch, time, act, barcode, card, amount, file, and what became of it.

**`W6-02`, the file.** Staff send a `.koc`, or the spreadsheet Elzevir hands out, with four columns that can be filled in by hand or by a reader into any spreadsheet program. The server shows a preview and applies the lines **in order of time**, each in its own transaction, by the same commands as the desk.

**Sending again duplicates nothing.** The identity belongs to the *line*, not to the file: branch, time, act, barcode, card, amount, and, for lines equal in all of that, which one of them it is in the file. A unique key in the database holds it. The same file, the same file under another name, and a second file that contains the first all give "already applied" on the lines they repeat. A file edited by hand is another matter: a line whose time was changed is a new line, and the ordinary rules then answer it (the book is already lent to that patron at that time), so it is shown and not applied.

**A fact beats a rule.** The person has already left with the book. So a rule that would refuse at the desk (debt, limit, expired card) does not refuse the line: the loan is recorded and the rule is written on it, as a desk exception, in a list for the staff. Only a contradiction waits for a person:

| Situation | What happens |
|---|---|
| Card or barcode unknown | Waits. Staff give the right one, or discard with a reason |
| Book lent to somebody else, whose loan is **older** than the line | The earlier loan is returned at the line's time, and the new one recorded, as in Koha; both are listed |
| Book lent to somebody else, whose loan is **newer** | Waits, showing both. Koha is silent here |
| Return of a book that is not on loan | Recorded as seen, and it goes on to holds and transfers |
| Return of a book somebody is waiting for | Applied, and the hold is set aside as usual, with "separate this book" in the result |
| Checkout of a book set aside for somebody else | Waits. Koha takes the other person's hold back |
| Payment | Applied once, to the oldest debts. More than what is owed waits |
| Time in the future, or older than the choice of the library | Waits |

The due date counts from the line's time, and a fine from the return's. Nothing leaves the list without an end: applied, already applied, or discarded with who and why.

**`H-03`, inside the desktop application.** The desktop application keeps an encrypted journal of what was read during an outage and sends it by the same road when the server answers. It needs almost nothing beforehand: with no data at all it can record barcode, card, and time. A library may choose to send ahead the list of **card numbers that are blocked**, with no name. The browser is out: nothing about a patron stays in it (`W1-17`), and a browser may erase its storage on its own.

| Surface | What it gains |
|---|---|
| Hub | Circulation: "Offline operations", with the count of what waits |
| Patron record | The loan says "made offline, sent on…" |
| Top bar | Nothing |
| OPAC, API, SIP2 | Nothing. SIP2 goes on refusing offline transactions |
| Reports | A column of origin in the loans domain |
| History | Of the Item, the patron, and the file |

### Same, better, and left out

- **Same:** `.koc` 1.0, the three acts, the queue by branch and person, processing or discarding.
- **Better:** no duplicate, no silence, no line lost, and a spreadsheet for who has no tool.
- **Left out:** the export of all patrons to a file, for privacy. A header of another version is refused instead of guessed at.

### Options, permissions, and personal data

- **Options:** how old a line may be, whether a payment may come in a file, whether the list of blocked cards goes ahead.
- **Permission:** a new one, "send and decide offline operations".
- **LGPD.** The file is read and not kept. An applied line loses its card number when the loan loses its patron. The journal of the desktop is encrypted with a key of the machine's own keychain and is deleted once the server confirms.

### Migration, proof, and risk

- **Comes:** nothing. The switch says how many lines wait in Koha's queue and asks for them to be processed there first.
- **Oracle:** the four cases Koha handles (new, same patron, other patron before, other patron after), the due date from a past time, and the same file twice, as the record of the defect we do not reproduce.
- **Risks:** a wrong clock on the machine that made the file, which the preview shows by the time of the first and last line; the time zone, which `.koc` does not state.
- **Depends on:** `W7-01`; `W2-14`, `W2-16`, and `W1-8c`, all on `main`; ADR [0041](../adr/0041-offline-circulation-by-file.md).
- **Size: `W6-02` small to medium, 3 pull requests:** (1) lines, their identity, and reading both files; (2) applying and the list of conflicts; (3) screens and scenarios. **`H-03` medium, 3:** journal and keychain; the reduced desk screen; sending and confirming.

## 6. Recall and item booking (`H-01`)

The card holds two things that Koha also keeps apart, with different risks. It stays one card, in two parts: **`H-01a` recall** and **`H-01b` booking**.

### What Koha does: recall

Sources: `Koha/Recall.pm`, `Koha/Recalls.pm`, `Koha/Item.pm`, `recalls/*.pl`, `opac/opac-recall*.pl`, `misc/cronjobs/recalls/*.pl`, `C4/Circulation.pm`, `C4/Overdues.pm`; tests `t/db_dependent/Koha/Recall.t`, `t/db_dependent/Koha/Recalls.t`, the "recalls" subtests of `t/db_dependent/Circulation.t`.

- A patron asks for a book that is **on loan to be returned sooner**. The loan's due date is shortened to `recall_due_date_interval` days from now, only when that is earlier, and the borrower is told (`RETURN_RECALLED_ITEM`).
- States: requested, overdue, waiting, in transit, fulfilled, cancelled, expired. Rules by category, item type, and branch: how many recalls, how many for each record, when allowed with copies on the shelf, days to return, days on the shelf, and a fine of its own for who keeps a recalled book (`recall_overdue_fine` replaces the ordinary amount for each period).
- **It is a second queue beside the holds, and it goes first.** At checkout and at check-in Koha looks for a recall *before* looking at holds, and when there is one the holds are passed over. Whoever recalls gets the book before whoever was first in the hold queue.

### What Koha does: booking

Sources: `Koha/Booking.pm`, `Koha/Bookings.pm`, `Koha/Item.pm` (`check_booking`, `find_booking`), `Koha/Biblio.pm`, `circ/pendingbookings.pl`; tests `t/db_dependent/Koha/Booking*.t`, `t/db_dependent/api/v1/bookings.t`, the booking subtests of `t/db_dependent/Circulation.t`.

- An Item is reserved **for a patron between two dates**. Bookable is a mark on the Item, or on its item type. "Any copy" is accepted and turned into one Item at once.
- Days before and after for preparation (`bookings_lead_period`, `bookings_trail_period`), three notices, a permission to manage. No booking by the patron.
- **What breaks:** a checkout that somebody confirms over another patron's booking **cancels that booking**; the lead period is read only from the rule for all branches; and a booking with more than one possible copy does not move when its copy is lost.

### What Elzevir already has

The hold queue, set aside, transit, pickup period, notices, and limits ([holds](../specs/circulation/holds.md)); the shorter loan when many wait ([high holds](../specs/circulation/high-holds.md)), which acts on *new* loans while a recall acts on one already made; fines by rule; moving a hold with a reason; desk exceptions; and the hourly loan in `W2-37` and `U-03`.

### Where it fits

**Recall is an act on a hold, not a second queue.** The hold queue is a parity area. So a recall is written as "this hold asks for this loan to be returned sooner":

1. The patron places a hold, or already has one, and asks for the return.
2. The loan's due date is shortened by the rule and the borrower is told.
3. The Item comes back and **the queue decides**, exactly as today. Set aside, transit, pickup period, notices, SIP2, and the patron's account need no second version.

**Who then gets the book?** By default the first in the queue, and so a recall is offered to the first in the queue. A library that wants Koha's effect sets the choice "a recall goes first", and the hold that recalls is put at the front by the move that already exists, written in the History. Both are honest; only the second lets one pass another, and the library says so in its rules.

**Booking is an entity of its own**: Item or "any copy of this Instance", patron, first and last day, pickup branch, state, and preparation days. It is not a hold: a hold has a place in a queue and no date, a booking has a date and no queue. They meet at one rule: **an Item whose booking starts before the loan or the hold would end does not serve it.** That test joins the ones that already decide which Items fill a hold, and nothing in the order of the queue changes. With no booking, or with the module off, the recorded scenarios see no difference.

- "Any copy" keeps a copy assigned and **changes it by itself** when that one is lost, withdrawn, or late, while another is free.
- A checkout over somebody else's booking is refused with the date and offered a shorter due date. With the desk exception it goes ahead, and the booking is not cancelled: it is reassigned or goes to a list of bookings with no copy.
- Whole days first. Hours enter with `U-03`, in the same table, whose bounds are moments and not dates.

| Surface | What it gains |
|---|---|
| Hub | Circulation: "Recalls" and "Bookings", with those of today first |
| Patron record | Both in the sections of holds and loans; the borrower's loan says "asked back, due on…" |
| Top bar | The result of a checkout and of a check-in names the booking or the recall, never the patron |
| OPAC | "Ask for it back" on the patron's hold, and a calendar of the free days for a title that may be booked |
| API | Both, on the patron's token |
| SIP2 | The new due date in the answers; renewal refused as for a hold. No new field |
| Reports | Columns in the holds domain, and a small domain of bookings |
| History | Of the loan (why its date changed), the hold, the Item, and the booking |

### Same, better, and left out

- **Same:** every rule of both, the shortening only when earlier, the fine of its own, the refusal to renew, the notices, expiry, early checkout of one's own booking with a confirmation.
- **Better:** one queue; no booking cancelled silently; the copy changes by itself; the rule of the preparation days read at the branch; booking in the OPAC, which Koha lacks.
- **Different, to be registered as a deviation:** the default place of a recall. It is the one point where the two systems give the book to different people.
- **Left out:** nothing of the rules. `RecallsLog` stays fixed: the History always records.

### Options, permissions, and personal data

- **Options:** recall and booking are two modules; whether a recall goes first; the rules by category, item type, and branch; who may do each in the OPAC.
- **Permissions:** recall for a patron; manage bookings, and see them, as in Koha.
- **LGPD.** The borrower learns that *somebody* asked for the book, never who. The calendar shows taken days without names. A finished booking follows the retention of loans.

### Migration, proof, and risk

- **Comes:** open recalls become a hold that asks for the return, placed in the queue by their date, and the report lists each with the place it got; bookings from today on; the rules. Finished ones come as history under the retention rule.
- **Oracle (N3):** the shortened date, the fine, renewal, checkout by the wrong patron, a book with a recall **and** a hold (the point of the deviation), expiry; for bookings, the overlap at both ends, the preparation days, and the early checkout.
- **Risks:** the highest of the seven for `H-01b`, because it touches the test "does this Item serve this hold", a hot and recorded path. Every scenario of holds must pass unchanged with the module off **and** with it on and empty.
- **Depends on:** `W7-01`; `W2-28` (rule kinds and choices). `H-01a` does **not** need `U-03`, and `H-01b` needs it only for hours. This changes the card, which today waits for `U-03`. ADR [0042](../adr/0042-recall-and-booking-beside-the-hold-queue.md).
- **Size: `H-01a` medium, 4 pull requests:** scenarios and rules; the act and the due date; fine, notices, and OPAC; the switch. **`H-01b` large, 5:** scenarios and the overlap function; the entity and its test in loans and holds; staff calendar; OPAC and notices; the switch and the report.
