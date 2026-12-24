# Koha modules left out of the roadmap: study

> **Status: approved by Paulo on 2026-12-24**, the day it was delivered: the order, with `W7-01`, `W6-02`, and `W7-02` before the stable version; the recommendation on recall; the recommendations on the evaluated fronts; and no plugins. He asked for one change: the library's own CSS and HTML may enter if done safely. Section 10, "Extensions", and ADR 0046 were rewritten for it, with card `W7-18`. The cards are in [doc 03](03-reconstruction-strategy.md#koha-modules-brought-back-2026-12-24), the decisions in ADRs [0038](../adr/0038-module-switch.md) to [0046](../adr/0046-controlled-extension-points.md).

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

**The oracle.** It answers, runs `koha-common` 26.05.06-1, and the connection lands inside its container. It was only looked at: preferences and row counts. Every module of this study is off there, and every table of theirs is empty (interlibrary requests, courses, recalls, bookings, cash registers, offline operations, EDIFACT messages, agreements, article requests, curbside pickups, clubs, home delivery, rotas, bundles, item groups, preservation trains, harvest servers, tags, comments, ratings, desks, plugins). Four preferences are on with no data behind them: `EnableBooking`, `TagsEnabled`, `OPACComments`, and `OpacStarRatings`.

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

Manual charges of kinds the library creates ([account](../specs/circulation/account.md), item 38); the minimal record for a book not yet catalogued ([desk record](../specs/circulation/desk-record.md)); the rule that hides an Item or a view from the public ([OPAC visibility](../specs/catalog/opac-visibility.md)); loans, due dates, and check-in; the notice engine; the vendor registry, whose shape a partner resembles; search in outside catalogs, to find who has the book; the audit trail; and `effect_outbox`.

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

`asked` → `approved` → `sent to partner` → `answered` → `received` → `lent` → `returned by the patron` → **`sent back`** → `closed`, plus `refused`, `cancelled`, and `overdue at the partner`. For a copy: `asked` → `approved` → `sent to partner` → `delivered`. The due date of the partner **caps** the loan and every renewal; Koha sets it at the checkout, and nothing in `AddRenewal` looks at the request again.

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

Sources: `offline_circ/{service,process,process_koc,enqueue_koc,list}.pl`, `C4/Circulation.pm` (`AddOfflineOperation` to `ProcessOfflinePayment`), `misc/cronjobs/create_koc_db.pl`; tests `t/db_dependent/Circulation/OfflineCirculation.t`, `t/db_dependent/Circulation/OfflineOperation.t`.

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

## 7. Cash register and point of sale (`W7-02` and `W7-03`)

This reverses decision F-12 of the v7.5 audit ("no cash register, only the payment type"), by Paulo's request of 2026-12-24. Item 53 of [account](../specs/circulation/account.md) changes with `W7-02`.

### What Koha does

Sources: `Koha/Cash/Register.pm`, `Koha/Cash/Register/{Action,Cashup}.pm`, `Koha/Charges/Sales.pm`, `Koha/Account.pm`, `Koha/Account/Line.pm`, `pos/*.pl`, `admin/cash_registers.pl`, `admin/debit_types.pl`; tests `t/db_dependent/Koha/Cash/Register.t`, `t/db_dependent/Koha/Cash/Register/{Action,Cashup,Cashups}.t`, `t/db_dependent/Koha/Charges/Sales.t`.

- **Registers** belong to a branch, one of them its default, with a starting float, and are archived, not deleted. Staff choose theirs at sign-in.
- **Every account line of money** says which register took it. With `UseCashRegisters`, a payment in cash without one is refused.
- **Cashing up** writes one action with a total: what was taken since the previous one, by the clock. **It does not ask how much is in the drawer**, so there is no difference to explain. There is no opening, no taking money out to the bank, no putting change in.
- **Point of sale.** Kinds of charge marked as sellable, with a default price. A sale to nobody in particular makes account lines **with no patron**. The quantity of each goes into the line's *note*, and price times quantity is computed in floating point.
- **Refunds** to a patron or, with a permission of its own, of an anonymous sale. Receipts print from notice texts.
- **Permissions:** take payment, cash up, anonymous refund, manage registers. **Preferences:** `UseCashRegisters`, `RequireCashRegister`, `EnablePointOfSale`. The last one is asked by the menu, not by the page.

### What Elzevir already has

Account lines in whole cents, kinds of charge and of credit, payment methods as a register, "require the method", manual charge, discount, refund and payout, voiding, the form name that makes one payment of two clicks, receipts, the active branch of the session, and the report of what was received by method.

### Where it fits

No BIBFRAME: money never enters the description.

**`W7-02`, the cash register.** Three entities: the **register** (branch, name, float, active), the **session** (who opened it, when, with how much; who closed it, when, what was counted, the difference and its reason), and the **movement** (money put in or taken out, with its reason). An account line that receives or gives back money gains the number of the session, and that is the only change to it.

- **What is expected** in the drawer is a sum of whole cents: float, plus what came in by methods **marked as cash**, minus refunds and payouts in cash, plus and minus movements. Card and PIX are shown by method and are not counted in the drawer.
- **Closing** asks for what was counted and shows the difference only **after** the number is given, so it is a count and not a copy.
- **A closed session does not change.** Voiding a payment from yesterday writes in today's session.
- **A line belongs to a session by its number, not by its time**, so a payment made in the second of the closing falls on one side only.

**`W7-03`, the point of sale.** An **article** is a kind of charge marked as sellable, with its price in cents and the branches that sell it, as in Koha. A sale to a known patron is an ordinary charge and payment. A sale to nobody writes account lines with no patron, tied to a **sale** that holds the number, the session, and the list of articles, quantities, and prices. For that, `account_lines.patron_id`, required today, becomes optional, with a check that a line without a patron has a sale. ADR 0043 compares this with a table apart; the shared lines win because the takings, the refund, and the payment method then have one source.

| Surface | What it gains |
|---|---|
| Hub | A hub of its own, "Cash", with today's session: open, sell, take out, count |
| Patron record | Nothing new to see. A payment says which register took it, in its details |
| Top bar | The register in use beside the branch, only for whoever takes payments |
| OPAC | Nothing |
| API | Staff side only, with `U-04` |
| SIP2 | A terminal that receives payments (message `37`) is a register of its own, with sessions that open and close by day |
| Reports | Takings by session, method, kind, and branch, in the accounts domain |
| History | Of the register, the session, and the sale. The line stays in the History of the patron |

### Same, better, and left out

- **Same:** registers by branch, float, default, archiving, choosing at sign-in, requiring one, anonymous sales and refunds, receipts, the four permissions.
- **Better:** a session with a beginning and an end, a count, a difference with its reason, money in and out, integer arithmetic, a quantity that is a number, and access decided at the server.
- **Left out:** fiscal documents (NFC-e and its like), which need the certificate and the accreditation of each state, so the receipt says it is not a fiscal document; card machines and payment by the internet, which depend on a provider's contract; stock of articles, which Koha does not have either.

### Options, permissions, and personal data

- **Options:** whether a payment needs an open session, which methods are cash, the largest difference that closes without a second person.
- **Permissions:** operate a register, close somebody else's, manage registers and articles, refund an anonymous sale.
- **LGPD.** The takings show amounts and kinds, never the names of patrons. An anonymous sale asks for nothing about the buyer.

### Migration, proof, and risk

- **Comes:** registers, the link of each line with its register, sellable kinds, past cash-ups as closed sessions marked "not counted" (Koha never counted), and anonymous lines, each group as one sale. The quantity comes from the note when it is a number.
- **Oracle:** what a cash-up adds up, how a refund and a payout enter it, and the numbers of the anonymous sale. The parity is of the *sum*; the session is ours. Class N3 for the sum, N2 for the rest.
- **Risks:** making `patron_id` optional rebuilds the account table, in a single migration, and every reading that joins patrons has to be looked at once: a query that took "every line has a patron" for granted would lose or show anonymous lines. That is why the point of sale is a card apart from the register, which needs no such change.
- **Depends on:** `W7-01`; `W2-13`, on `main`; `W7-03` on `W7-02`. ADR [0043](../adr/0043-cash-sessions-and-anonymous-sales.md).
- **Size: `W7-02` medium, 4 pull requests:** registers and sessions; the line's session and what is expected; closing, movements, and the printed summary; report, scenarios, and the switch. **`W7-03` small to medium, 3:** articles and the optional patron; the sale and its refund; the switch.

## 8. EDIFACT with vendors (`W7-07` and `W7-08`)

### What Koha does

Sources: `Koha/EDI.pm`, `Koha/Edifact.pm`, `Koha/Edifact/*`, `misc/cronjobs/edi_cron.pl`, `admin/edi_accounts.pl`, `admin/edi_ean_accounts.pl`, `acqui/edifactmsgs.pl`, `misc/cronjobs/marc_ordering_process.pl`; tests `t/Edifact.t`, `t/Ediorder.t`, `t/Ediordrsp.t`, `t/EdiInvoice.t`, `t/db_dependent/Koha/EDI.t`, `t/db_dependent/Koha/Edifact/*.t`; sample files in `t/edi_testfiles/`.

- **Accounts** by vendor: the code of each side, the standard, which messages are exchanged, whether an order goes out by itself, the fund of shipping, and the transport (SFTP, FTP, or a folder). A code for each branch.
- **Four messages.** A **quote** comes in and makes a basket, records, Items, and lines. An **order** goes out. An **order response** comes in and cancels lines or leaves a note. An **invoice** comes in, makes the invoice, and **receives the lines without anybody looking**.
- **Transport:** files are fetched by their extension, renamed on the vendor's server, stored in `edifact_messages`, and read.
- **What breaks:** an invoice is not one transaction, so a failure midway leaves half received; the only guard against a repeated message is the *name of the file*; prices are divided in floating point; the record of a quoted title is found by a loose match of its ISBN; an operation that changes data answers to a plain link; with `auto_orders`, a quote becomes an order with no person in between.
- **Permission:** `edi_manage`. **Preferences:** `EDIFACT`, `EdifactInvoiceImport`, `EdifactLSQ`, `EdifactLSL`. `MarcOrderingAutomation` is a neighbour: a MARC file of orders fetched from the same transports.

### What Elzevir already has

Vendors with contacts and contracts, funds and budgets, baskets, order lines with their price in millionths, the order sent by e-mail, receiving in whole or in part, invoices with a warning for a repeated number, late orders, undoing a receipt, matching by standard number, import recipes with a review, and purchase suggestions. **Nothing of it is repeated.** EDIFACT is another way in and out of the same commands.

### Where it fits

- **At the boundary, like MARC.** One module reads and writes the text of EDIFACT and knows nothing of baskets; another turns a message into Acquisitions' commands. No segment or qualifier reaches a table of orders. A quoted title enters the catalog by the same matching and the same minimal record as an order made from a file.
- **Entities:** the vendor's **connection** (codes, standard, messages exchanged, transport, folder), the **code of each branch**, and the **message** (direction, kind, the numbers inside it, state, text, and what it made).

**The journey of a message in:** received → read → **ready for review** → applied, or refused with its reasons. Applying is **one transaction** for the message: all or nothing. A person confirms, until the library chooses, vendor by vendor and kind by kind, that a message with no warning applies by itself. Koha has that choice for invoices only.

**A repeated message** is known by what is inside it (sender, interchange number, message number, and kind), kept under a unique key, and by the hash of its text. The name of the file is only a name. The same invoice number from the same vendor under another message meets the warning that already exists.

**The journey of a message out:** closing the basket prepares the order; somebody with the permission sends it, by the outgoing queue, so a server that does not answer is tried again and the *same* message goes, never a second one. An order sent by EDIFACT cannot also be sent by e-mail without saying so.

| Surface | What it gains |
|---|---|
| Hub | Acquisitions: "Messages with vendors", with what waits first |
| Vendor | The connection, with a test that lists the folder and sends nothing |
| Basket and invoice | "Sent on… , answered on…", with the message one step away |
| Patron record, top bar, OPAC, SIP2 | Nothing |
| API | Nothing at first |
| Reports | Columns of message and answer in the acquisitions domain |
| History | Of the vendor, the basket, the line, and the invoice |

### Same, better, and left out

- **Same:** the four messages, codes by branch, the fund, the location and collection of each copy, the transports, and shipping to its fund.
- **Better:** review, one transaction, no duplicate by content, whole numbers for prices, accents kept when the vendor's character set takes them, passwords never in the database or on the screen again after typing.
- **Left out:** Perl plugins for each vendor. A vendor's variation is data of the connection (which field carries the fund, which the call number), as `EdifactLSQ` and `EdifactLSL` already are. FTP without encryption stays available with a warning, since some vendors offer nothing else.
- **`MarcOrderingAutomation`** enters in `W7-08` as one more kind of file from the same folder, handled by the order file import that exists.

**A question of use.** EDIFACT serves libraries that buy from vendors with library services, mostly outside Brazil. The study found no evidence of a Brazilian vendor that receives EDIFACT orders from libraries; it found national hubs for the book trade between shops and publishers ([Metabooks announcing Pubnet](https://publishingperspectives.com/2019/09/metabooks-brasil-reaches-100000-active-titles-in-its-database-announces-pubnet/), [BookInfo's order hub](https://www.publishnews.com.br/materias/2025/07/30/bookinfo-lanca-hub-de-pedidos-de-integracao-automatica/)). For who does not have such a vendor, the spreadsheet out and back of `W4-14` gives most of the benefit. So this module enters, as Paulo decided, and it goes last of the seven.

### Options, permissions, and personal data

- **Options:** by vendor, as above; how long the text of a message is kept.
- **Permissions:** see and apply messages; manage connections. Sending is the permission that already sends an order.
- **LGPD.** No patron. A quote ordered from a suggestion does not carry who suggested.
- **Secrets** of the transport go in the secret file of the server, as the assistant's key does.

### Migration, proof, and risk

- **Comes:** connections without their passwords, codes of branches, and the messages with their text, as history. A message waiting in Koha is listed, not applied.
- **Oracle:** the sample files of Koha's own tests go through both and give the same lines, prices, funds, and quantities: N3 for the reading. **No message is sent out**: the order is written and compared as text.
- **Risks:** vendors depart from the guides, and the only sure proof is a real vendor in its test mode; the SFTP client is a new dependency, to be chosen for its license and its lack of `unsafe`, so the first slices use a folder; a hostile file, against which the reader has limits of size and segments and a fuzzing target.
- **Depends on:** `W7-01`; `W4-14`, so that two lanes do not change baskets at once. ADR [0045](../adr/0045-edifact-at-the-boundary.md).
- **Size: large. `W7-07` orders, 4 pull requests:** the reader and writer with fuzzing; connections and messages; the order out; the response in. **`W7-08` quotes and invoices, 4:** the quote; the invoice; transports and automatic application; the switch and MARC files.

## 9. Electronic resources (`W7-04` to `W7-06`)

### What Koha does

Sources: `Koha/ERM/**`, `Koha/REST/V1/ERM/**`, `Koha/BackgroundJob/{ImportKBARTFile,ErmSushiHarvester}.pm`, `misc/cronjobs/erm_run_harvester.pl`, the `erm_*` tables; tests `t/db_dependent/Koha/ERM/**`, `t/db_dependent/api/v1/erm_*.t`, `t/cypress/integration/ERM/*`.

- **Agreements**, with vendor, status, reason for closing, perpetual or not, periods with a start, an end, and a **cancellation deadline**, people with roles, documents, and relations between agreements. **Nothing reads the deadline**: no notice, no list.
- **Licenses**, tied to agreements, one of them controlling.
- **Titles held**, local or from the EBSCO service: packages, titles with the columns of KBART as text, and the pair title and package with its dates and a proxy text **that nothing uses**.
- **KBART import.** A title is recognized only inside the same package, so the same journal in two packages is two titles. An option creates a catalog record for each title, **with only the title in it**. Importing the new month's file does not update what changed nor withdraw what left. The coverage dates of the journal are written as if they were the dates of access.
- **Usage.** Providers with a SUSHI address and key, COUNTER 5 and 5.1 files, monthly and yearly sums, saved reports. The key is kept in clear and travels in the address, which the script writes to its log on an error.
- **It is an island.** The OPAC never reads any of it: no link, no search. It has no tie to orders, invoices, funds, or subscriptions, and so no cost.
- **Permission:** one, `erm`. **Preferences:** `ERMModule`, `ERMProviders`, and two keys of EBSCO.

### The hypothesis: confirmed, with one addition

Paulo's hypothesis was: the repository keeps the file the library owns or publishes; the new module keeps what it only subscribes to; both hang on the same Instance, and the patron sees one "Online access"; vendor, fund, and order are those of Acquisitions; a subscribed journal talks to Serials.

**It holds, and the reading of Koha is the best argument for it.** Koha built the opposite, a system apart, and the result is that the reader sees nothing of what the library pays for.

| Statement | Verdict | Why |
|---|---|---|
| The repository keeps what the library owns or publishes | Holds | Its rules are about *bytes*: hash, versions, preservation, withdrawal ([deposit](../specs/repository/deposit.md)). A subscribed title has no bytes here |
| The module keeps what is only subscribed to | Holds | Its rules are about *time and right*: from when to when, who, and under which contract |
| Both hang on the same Instance | Holds, **with one addition** | A package of 30,000 titles arrives before 30,000 good Instances exist. A list of titles of the package is needed between the two, and the tie to the Instance is made as it can be |
| One "Online access", one search, one record | Holds | The block of [items 22 to 25](../specs/opac/search-and-record.md) gains sources; it does not gain a neighbour |
| Vendor, fund, and order are those of Acquisitions | Holds | An agreement is a *contract* the vendor registry already has, with more to it. A second registry of vendors would be the very island of Koha |
| A subscribed journal talks to Serials | Holds, by a link | The paper and the online of one journal are two Instances of one Work. The subscription follows issues that arrive; the online has a coverage and no issues to receive. One order line may pay for both |

### Where it fits

**BIBFRAME.** The electronic edition is an **Instance** (`bf:Electronic`), its address is `bf:electronicLocator`, its access conditions have `bf:usageAndAccessPolicy` (`bf:AccessPolicy`, `bf:UsePolicy`). The agreement, the package, and the window of access are contracts and commerce, for which the ontology has nothing, so they are entities of their own (doc 05, section 6, rule 2: description carries no transaction). The address of a subscribed title is **not written into the Instance**. It is read from the package at the moment of showing. When the contract ends nothing has to be cleaned out of the catalog.

- **Agreement**: extends the vendor's contract with renewal, **date to give notice**, perpetual access, conditions of use in plain terms (simultaneous users, interlibrary loan allowed, remote access, printing, who may use it), documents, and staff responsible.
- **Platform**: address, whether it goes through the proxy, name for the reader.
- **Package**: agreement, platform, state, last file received.
- **Title of a package**: identifiers, title, coverage from and to, embargo, address, access window, and **the Instance it was tied to, or none**.
- **Audience**: who may use: everyone, some patron categories, some branches, only inside the library.

| Surface | What it gains |
|---|---|
| Hub | "Online collection", beside Acquisitions and Serials |
| Record page of staff | In the Instance's block, which packages give access, until when |
| Patron record | Nothing. **Who opened what is not recorded** |
| Top bar | A scope for packages and agreements |
| OPAC | The one block of online access; "online" in the results and facets, as today |
| API | Availability online in the public answer of the record, without the address for who has no right to it |
| SIP2 | Nothing |
| Protocols | An Instance goes out by SRU, Z39.50, and OAI-PMH as today. The subscribed address does not, since it serves only this library's readers |
| Reports | A domain: titles by package, cost, use, cost per use, overlap between packages, ending soon |
| History | Of the agreement, the package, and the Instance |

### The cases Paulo asked to see

**The same title in the repository and in a package.** One Instance, one page, one block, two lines: first the library's own file ("Read here, PDF, 4 MB"), then "On platform X, 1998 to today, for university members". The own file comes first because it depends on nobody. A title in two packages shows one line per platform, and staff see the overlap in a report, which is how a library finds what it pays for twice.

**A contract that ends.** Access is a window with dates, read at the moment of showing: on the day after the end, the line is gone and "Available now" stops counting it, with an effect that refreshes the index of those titles. A title with perpetual access keeps its line for the years paid. Before that, the agreement warns: at the date to give notice less the days the library chose, and again at the end. That is the notice Koha has the data for and never sends. Renewing moves one date.

**Access restricted to a group.** The block says who may use it *before* the click: "For the Law School. Sign in." The address goes only in the answer to somebody entitled, never hidden in the page. The question is asked on the server from the category and branch of who signed in, or from the network address for use inside the library, and these answers are not kept by a cache, as [OPAC visibility](../specs/catalog/opac-visibility.md) (items 26 to 28) already does. What it does *not* promise: the platform has its own lock, and this rule informs and guides, it does not protect the publisher's file.

**Embargo.** There are two, and both become dates. The publisher's moving wall ("all but the last 12 months") is a column of KBART and shifts the end of the coverage each day: the line says "from 1998 to December 2025". The author's embargo on a thesis belongs to the repository, which left it out of its first stage; the slice that builds the function "available from this date" gives it to the deposit too, so a thesis opens by itself on its day. One function, two users.

**The institution's proxy.** Outside the campus the platform only recognizes the institution's address, so the link passes through the institution's proxy. The platform says whether it needs it, and the address is built on the server: prefix plus the encoded address, the form EZproxy uses. Elzevir does not become a proxy: it builds the link. Access by institutional sign-in at the publisher goes with `U-01`.

**A package with thousands of titles, without filling the catalog with bad records.** The heart of the design:

1. The file goes into the **package's list**, not into the catalog. Thirty thousand rows cost nothing to the description.
2. Each row is matched to the Instances by ISSN and ISBN, by the rules that exist ([record matching](../specs/catalog/record-matching.md)). A sure match ties; a doubtful one waits in a list; the rest stays untied. **No Instance is created by an import.** Koha's option of one record per title, holding only a title, does not come.
3. The reader still finds what is not tied. The library may let the search show rows without an Instance as **light results**: title, publisher, coverage, platform, and the link, marked "online title". They live in the index, come from the list, have no record page, are never exported, and are not counted as records of the collection. A row that gets tied disappears as light and lights up on the record.
4. A good record comes by the roads that exist: the publisher's MARC file, copy cataloging by ISSN, or harvesting. The row ties itself at that moment.
5. **Next month's file** is compared with the last: new, changed, gone. The person sees the count of each before confirming; what is gone closes its window and is not deleted. A file that would withdraw more than a tenth of a package asks again.

### Usage and cost (`W7-06`)

- **COUNTER by file first**, Release 5.1 and the 5.0 files a library already has, read as tables with a preview. It needs no key and no connection.
- **Collection by itself later** (the COUNTER API, formerly SUSHI), scheduled, off until a provider is registered, with the key in the server's secret file and never in a log.
- **Kept by title and month.** Loading the same month again **replaces** it, so nothing counts twice, and a year is always the sum of its months, never stored beside them.
- **Cost per use** divides what the invoices of Acquisitions say was paid, in the period, by the unique requests. A package costs as a whole, so the cost of a title is shown as an estimate and named so.
- **Nobody is followed.** The numbers come from the platform, already in aggregate. Elzevir does not count which reader clicked.

### Same, better, and left out

- **Same:** agreements with periods, status, people, documents and relations; licenses; packages and titles; KBART import; COUNTER reports, saved like every report.
- **Better:** the reader sees it; the dates act; the vendor, the money, and the journal are the ones that exist; next month's file updates; no poor records.
- **Merged:** license and agreement are one screen with one or more texts of conditions. Koha's data has room for several licenses for each agreement, and so does ours: nothing is lost, only a trip between two screens.
- **Left out, for now:** the live service of EBSCO, and others like it, which need a paid key, and where choosing a title *writes to the vendor's account*. The list exported from that service in KBART gives the same titles. It resumes when a library with the contract asks. Also a link resolver (OpenURL) of its own; the block of online access answers the need inside the catalog, and a row's address may be one of the resolver the library has.

### Options, permissions, and personal data

- **Options:** light results or not, days of warning, proxy prefix, order of the sources, audiences.
- **Permissions:** see the online collection; manage agreements; manage packages and titles; load usage. The conditions of a contract may be confidential, so seeing them is apart from seeing titles.
- **LGPD.** Only staff appear, as responsible. No reading data.

### Migration, proof, and risk

- **Comes:** agreements, periods, relations, licenses, documents (as attachments of `W4-14`), packages, titles, windows, usage by month. The vendor by the link Koha has. Two titles of Koha that are the same journal in two packages become two rows tied to one Instance. **Records created by the import with nothing but a title are listed** for the library to delete or complete, since telling them apart from real ones is a person's call.
- **Does not come:** the keys. The staff type them again.
- **Oracle:** little, because there is no rule of parity: what the import of one KBART file makes, and what a COUNTER file adds up to. Class N2, with N3 for the migration.
- **Risks:** size (30,000 rows in one transaction would hold the only writer, so it goes in slices of 50 as the record batches do, measured); KBART files that depart from the recommendation; the light result, which must never look like a record; two standards that moved this year and last, so the columns are read by a table of names and not by position.
- **Depends on:** `W7-01`; `W3-22` and `W4-14` (acquisitions), `W4-17` (its lane has the protocols open); `U-01` only for institutional sign-in. ADR [0044](../adr/0044-subscribed-electronic-resources.md).
- **Size: the largest, 11 pull requests.** `W7-04`, 4: agreement over the contract, with its warnings; platform, package, and list; KBART in and next month's file; matching and the list of doubts. `W7-05`, 4: the block with several sources and windows; audiences; proxy and embargo, with the deposit's; light results. `W7-06`, 3: COUNTER files; cost per use and the report domain; collection by itself, and the switch.

## 10. The five fronts, one by one

"Enters" means a card of its own; "waits" means a stated condition; "does not enter" means the need is served otherwise. Where nothing says so, Koha's behavior was read in the files named and is N1.

### Networks

| Front | Recommendation | Reason, against `R-02` to `R-05` |
|---|---|---|
| **Stock rotation** (`Koha/StockRotation*.pm`, `misc/cronjobs/stockrotation.pl`) | **Enters**, `W7-09` | It is what a network of small branches uses to renew its shelves without buying. `R-04` gives the shipment and the receipt, so a rota is only the plan: stages with a branch and a time. Better than Koha: it keeps to the transfer limits (Koha passes over them), and moves the *current place*, leaving the owner branch alone (Koha changes the home branch at every stage) unless the library says otherwise |
| **Floating collection, with limits** (`Koha/Library/FloatLimits.pm`) | **Enters**, `W7-09`, same card | Floating itself exists: the return policy `noreturn`. What is missing is the limit that stops one branch from filling up. It belongs with rotation, since both answer "where should this book stand", and must not both move the same Item. Koha breaks a tie by chance; here the order of the network decides, so the same case gives the same answer |
| **Transport cost** (`C4/HoldsQueue.pm`) | **Waits** | ADR 0033 already decided this and left the door open: one order of branches for the whole network, with a matrix as another source of the same step. It is a square table that somebody has to fill and keep: 40 branches are 1,560 numbers. Resumes when a network in use shows that the one order sends books the long way. The first step then is an order *by pickup branch*, and only after it a cost |
| **Several desks in a branch** (`Koha/Desk.pm`) | **Enters**, `W7-10` | A building with a desk on each floor has to tell the reader which one holds the book. It is small: a desk in the session beside the branch, a desk on the hold set aside, and its name on the slip, in the notice, and in the account. No switch: the second desk makes it appear. After `R-04`, which has the same files open |

### Services

| Front | Recommendation | Reason |
|---|---|---|
| **Copies of articles** (`Koha/ArticleRequest.pm`) | **Enters**, `W7-11`, over `W6-03` | University and health libraries live on this. It is a request of kind "copy" supplied by *us*, so it shares the queue, the states, and the account of interlibrary loan. Koha has two modules for it. What a library may copy depends on law and on its own policy: the module asks for a declaration, whose text the library writes with its legal adviser, and does not judge |
| **Pickup at the door** (`Koha/CurbsidePickup*.pm`) | **Waits** | It makes appointments for holds already set aside. It was born in the pandemic. The hold, the notice, and the slip already serve who collects at the door; what is missing is only the hour. In Koha, delivering lends the holds *confirming every warning by itself*, which we would not copy. Resumes when a library in use works by appointment |
| **Home delivery** (`Koha/Patron/HouseboundProfile.pm`, `HouseboundVisit.pm`) | **Enters**, `W7-12` | A public library that takes books to who cannot leave home needs the list of the week, who takes it, and what the person has read. It is a service of access, and it is not replaced by anything we have. It gathers the most sensitive data of this study: a health condition can be read between the lines. So: no field for the reason, a permission of its own, notes with a term, and consent recorded |
| **Reading clubs** (`Koha/Club*.pm`) | **Waits** | In Koha a club is mostly a way to place the same hold for many people at once. Meetings, dates, and discussion are not in it, and those are what a club needs. The batches of patrons and a list serve the hold. Resumes with a library that runs clubs, starting from what it does |
| **Self-service in the browser** (`H-02`; `opac/sco/`, `opac/sci/`) | **Enters**, completing `H-02` | A small library cannot buy a SIP2 terminal, and an old computer with a scanner serves. The card exists, and `W2-01`, which it waited for, is on `main`. In Koha the card number alone opens the account, a staff account stays signed in at the kiosk, and confirmations are given by the program. Here: the station is authorized as a device, with a permission that only lends and returns; the library chooses card alone or card and password; nothing that asks for a person is confirmed by itself; and the screen clears after each reader |

### Collection

| Front | Recommendation | Reason |
|---|---|---|
| **Preservation queue** (`Koha/Preservation/*.pm`) | **Waits** | A list of Items to treat, sent in "trains" to a workshop with a form for each treatment. The statuses, notes, and batches of Items cover the simple case. The form depends on each workshop, and the module in Koha still marks unfinished error handling in its code. Resumes with a library or archive that shows its forms |
| **Kits with several pieces** (`item_bundles`, `Koha/Item.pm`) | **Enters**, `W7-13` | Games, robotics sets, and puppets are common in school and public libraries. Koha asks for a barcode on every piece. Most kits have none, so two ways: a list of pieces to check ("24 cards, 1 board"), shown at check-in, and pieces with barcodes of their own, as Koha. In BIBFRAME a kit is an Item with parts. What is missing is recorded, and charged only if someone decides |
| **Groups of volumes** (`Koha/Biblio/ItemGroup.pm`) | **Enters**, `W7-14`, small | In a work of several volumes, a hold on "any copy" may bring volume 1 to who wants volume 3, and a hold on one Item waits for that copy alone. The volume is already described: `bf:enumerationAndChronology` of the Item, or an Instance of its own ([parts and host](../specs/catalog/parts-and-host.md)). So no third entity: a hold may ask for a volume, and the Items of that volume serve it. It touches the queue, so it has recorded scenarios |
| **Harvesting by OAI-PMH** (`Koha/OAI/Client/*.pm`) | **Enters**, `W7-15` | A consortium feeds its catalog from the repositories and catalogs of its members, and an open journal portal is a source of good records for the online collection. We already serve OAI-PMH. Koha's harvester adds without matching, overwrites what was edited here, and deletes on a remote word. Here the records enter by the import that exists, with matching, review, and undoing, and a remote deletion is a line in a list. After `W4-17` |

### OPAC

| Front | Recommendation | Reason |
|---|---|---|
| **Comments and ratings** | **Waits** | Paulo decided this on 2026-12-22, and the study found nothing against it: they resume when a library asks and says who moderates. A comment is the reader's personal data, published |
| **Readers' tags** | **Does not enter** | Free words of readers compete with the subjects the library controls, need the same moderation, and in Koha feed neither the catalog's search nor its subjects. What they give is served by lists for who wants to group titles, and by the library's local subjects and free terms for the words people use. The switch exports the tags of a Koha as a file, so a librarian can promote the good ones |
| **Audio and video on the record** | **Enters**, `W7-16`, small | For files of the repository and of the library's own address: an oral history collection should play on the page. The browser's own player, a closed list of formats, nothing loaded before the click, and a transcript or caption field for who cannot hear. Not in it: frames of YouTube and the like, which tell a third party what the reader is seeing; those stay links. Koha also puts a user name and password from the record into the address, which we would not |
| **Musical notation on the record** | **Waits**, as today | Until a library with a music collection asks |
| **E-book platforms** (OverDrive and similar) | **Waits**, in part served | Finding the title and going to it is served by `W7-04` and `W7-05`, with the platform as a package. Borrowing *inside* our OPAC needs the contract and the keys of each company, and none could be tested. Resumes with a library that has the contract |

### Extensions: plugins, and the library's own CSS, HTML, and JavaScript

**Koha's plugins do not enter, and neither does the library's own JavaScript. The library's own CSS and HTML enter, checked by the server** (Paulo, 2026-12-24). What was read (`Koha/Plugins.pm`, `Koha/Plugins/Handler.pm`, `plugins/plugins-upload.pl`): a plugin is an archive of Perl unpacked into the server and run with **every right of the program and of the database**. No signature is checked; the restriction by repository compares a piece of the address. About forty points call it, among them the password check, the calculation of a fine, and the text of each notice. `OPACUserJS` and `IntranetUserJS` go raw into every page, so whoever may edit a preference may read what every patron types.

In Elzevir that would undo, in one step, the patron boundary, the audit trail, the single writer, and the page security policy of `security.rs`. It is also not necessary, because the reasons people write plugins are few:

| What the plugin is for | What answers it |
|---|---|
| Changing how the OPAC looks | Appearance: accents, logo, background, blocks, and pages ([appearance](../specs/interface/appearance.md)), and the style and HTML of `W7-18` |
| Reports | The Report Studio and its SQL mode |
| A vendor's EDIFACT variation, an interlibrary service | Data of the connection (`W7-07`, `W6-03`) |
| Taking data in and out | The API (`U-04`), spreadsheets, OAI-PMH, SRU, SIP2 |
| Acting when something happens (a new patron, a hold ready) | **Missing**: `W7-17` |

**One controlled extension point for programs**, `W7-17`. Elzevir tells an address the library registered that something happened: a signed message with the kind of event and the *identifiers*, sent from the queue of effects, tried again, and listed. The outside program asks for the details through the API, with an account whose reach the library set. Outside code never runs inside; it can be late, wrong, or offline, and the desk does not notice. A patron's data never travels in the message. An address on the internal network is refused unless the person who operates the server allows it in `elzevir.toml`. It depends on `U-04`. A sandbox for code inside the server (WebAssembly) was considered and is not recommended now: it is a large surface to keep safe forever for a need nobody has shown.

**The library's own CSS and HTML**, `W7-18`. As Koha takes them, raw, a style can hide a warning, imitate a button, and send data out through an address, and a piece of HTML can bring a form that asks for a password. Neither needs to be so. What a library wants is its own look and its own content on public pages, and that can be given:

- **Style:** only for the public pages of the OPAC. The server reads it, keeps the properties of a closed list, and lets it name only a **published list of parts** of the page, which stays the same between versions. In Koha a library's style breaks at an update, because it names whatever the page happens to have. No address from outside.
- **HTML:** a block of the page builder, cleaned by the server, with no script, form, or frame.
- **For both:** a preview, what was left out and why, a history with a way back, a warning about contrast, and an address that opens the OPAC without the library's style, so no mistake locks anyone out.
- **Never on** the staff pages, the sign-in, or the patron's account.

The details are in ADR [0046](../adr/0046-controlled-extension-points.md), items 7 to 9.

## 11. Order, size, and what fits the stable version

The stable version (`1.0`) closes with evolution wave 4 and its session with people. It depends on none of the seven, and that is worth keeping: each module added to it moves its date.

**What fits `1.0` without moving it:** `W7-01`, `W6-02`, and `W7-02`, ten pull requests. What they wait for is on `main`, they serve the smallest library as much as the largest, and they stay clear of the hold queue and the catalog. `W7-01` belongs there in any case, since building the switch after the modules would mean going back through each one. If wave 4 ends first, `1.0` does not wait for them.

**What comes after:** the rest, in `1.x`, in this order.

| Order | Card | Pull requests | Size | Why here |
|---|---|---|---|---|
| 1 | `W7-01` Modules that can be off | 3 | S | Everything stands on it |
| 2 | `W6-02` Offline circulation by file | 3 | S/M | Protects the desk on the day the server or the network stops. Touches little |
| 3 | `W7-02` Cash register | 4 | M | A public library that takes money accounts for it daily |
| | *Stable version, `1.0`* | | | |
| 4 | `W6-01` Course reserves and reading lists | 5 | M | The first thing a university asks for. The overlay is the smallest change in the rule engine, and it opens the path |
| 5 | `W6-03` Interlibrary loan | 7 | L | Serves every segment, and copies of articles stand on it |
| 6 | `H-01a` Recall | 4 | M | Over the queue as it is |
| 7 | `W7-04`, `W7-05`, `W7-06` Electronic resources | 11 | XL | The largest, with the most value for universities. Useful from the first card |
| 8 | `H-01b` Item booking | 5 | L | The riskiest: it enters the test of which Item fills a hold. After `U-03`, or in whole days before it |
| 9 | `W7-03` Point of sale | 3 | S/M | Alone with the account table |
| 10 | `W7-07`, `W7-08` EDIFACT | 8 | L | Depends on a vendor that few libraries have |
| 11 | `H-03` Offline in the desktop application | 3 | M | When `W6-02` shows use |

**Fifty-six pull requests** for the seven modules and the switch. The ten evaluated fronts that enter are thirty more, and the style and HTML of `W7-18` four, and fit between the others as their dependencies close: `W7-09` and `W7-10` after enabler R; `W7-11` after `W6-03`; `W7-15` after `W4-17`; `H-02`, `W7-12`, `W7-13`, `W7-14`, `W7-16`, and `W7-18` when a lane is free; `W7-17` with enabler U. These counts are an estimate from the size of cards of the same kind, not a measure.

**One lane.** The modules go in one lane, "M", one card at a time, one pull request at a time. Its hot files are `schema.rs`, the `Permission` enumeration, `staff-screens.json`, `policy-choices.json`, and the two `main.ftl`. The turn to create a migration is asked for in the shared queue, like every lane, and work of the approved roadmap goes first when both want it.

**No coupling that hinders Turso.** SQLite stays the official engine. Every card keeps to what the store already uses: ordinary tables and unique keys, whole numbers for money, text for moments, one writer. None asks for an extension, a trigger with business rules, a virtual table, or a second file of data.

### Points of coherence Paulo set

| Point | Where it is answered |
|---|---|
| Cash uses the account lines and payment type that exist, in cents | [Section 7](#7-cash-register-and-point-of-sale-w7-02-and-w7-03): the line gains only the number of its session |
| Recall does not break the hold queue | [Section 6](#6-recall-and-item-booking-h-01): a recall is an act on a hold, with no second queue |
| Sending the same offline file again duplicates nothing, and every conflict shows | [Section 5](#5-offline-circulation-w6-02-and-h-03): identity of the line under a unique key, and a list nothing leaves without an end |
| Interlibrary loan apart from transit, and ISO 18626 studied | [Section 3](#3-interlibrary-loan-w6-03) |
| EDIFACT uses the orders, receiving, and invoices of Acquisitions | [Section 8](#8-edifact-with-vendors-w7-07-and-w7-08): another way into the same commands |
| The temporary rule goes back by itself | [Section 4](#4-course-reserves-and-reading-lists-w6-01): the date decides at the moment of the loan, and no task has to run |
| One "Online access" | [Section 9](#9-electronic-resources-w7-04-to-w7-06) |

## 12. Suggested destination of each preference

The table below was the proposal; `tools/sysprefs-triage.json` holds what is in force. It changed with the approval, on 2026-12-24. A preference marked `planejada` becomes `escolha` in the pull request that delivers it.

| Koha preference | Today | Suggested | Note |
|---|---|---|---|
| **Interlibrary loan** | | | |
| `ILLModule`, `CirculateILL`, `ILLCheckAvailability`, `ILLDefaultStaffEmail`, `ILLHiddenRequestStatuses`, `ILLHistoryCheck`, `ILLModuleDisclaimerByType`, `ILLModuleUnmediated`, `ILLSendStaffNotices` | `planejada`, `W6-03` | `planejada`, `W6-03` (unchanged) | Choices of the module |
| `ILLPartnerCode` | `planejada`, `W6-03` | `regra`, `W6-03` | Partners are a registry, not a patron category |
| `ILLRequestsTabs` | `planejada`, `W6-03` | `planejada`, `W6-03` (unchanged) | The queue groups by next step |
| `AutoILLBackendPriority`, `ILLOpacbackends` | `planejada`, `W6-03` | `plataforma` | They choose among Perl backends |
| `ILLOpacUnauthenticatedRequest` | `planejada`, `W6-03` | `fora-v1` | Resumes when a library in use receives requests from people it has not registered |
| **Course reserves** | | | |
| `UseCourseReserves` | `planejada`, `W6-01` | `planejada`, `W6-01` (unchanged) | The switch of the module |
| **Recall and booking** | | | |
| `UseRecalls`, `RecallsMaxPickUpDelay`, `EnableBooking` | `fora-v1` | `planejada`, `H-01` | Two switches and the pickup period |
| `RecallsLog` | `fixo` | `fixo` (unchanged) | The History always records |
| **Cash register and point of sale** | | | |
| `UseCashRegisters`, `RequireCashRegister` | `fora-v1` | `planejada`, `W7-02` | The switch, and "a payment needs an open session" |
| `EnablePointOfSale` | `fora-v1` | `planejada`, `W7-03` | The switch of the module |
| `RequirePaymentType`, `AccountAutoReconcile`, `RoundFinesAtPayment` | `escolha`; `fixo` | unchanged | `W2-13` and `W2-28` settled them |
| `AutoCreditNumber`, `FinePaymentAutoPopup` | `planejada`, `W2-13` | `planejada`, `W7-02` | They name `W2-13`, which is on `main` without them. The number of a receipt and the receipt that opens by itself belong with the register |
| **EDIFACT** | | | |
| `EDIFACT` | `fora-v1` | `planejada`, `W7-07` | The switch of the module |
| `EdifactLSL`, `EdifactLSQ` | `fora-v1` | `regra`, `W7-07` | Data of each vendor's connection |
| `EdifactInvoiceImport` | `fora-v1` | `regra`, `W7-08` | By vendor and kind of message, review by default |
| `MarcOrderingAutomation` | `fora-v1` | `planejada`, `W7-08` | One more kind of file from the same folder |
| **Electronic resources** | | | |
| `ERMModule` | `fora-v1` | `planejada`, `W7-04` | The switch of the module |
| `ERMProviders`, `ERMProviderEbscoApiKey`, `ERMProviderEbscoCustomerID` | `fora-v1` | `fora-v1` | Resumes when a library in use has the contract with the service. Its list comes by KBART meanwhile |
| **Networks** | | | |
| `StockRotation`, `UseLibraryFloatLimits` | `fora-v1` | `planejada`, `W7-09` |  |
| `UseCirculationDesks` | `fora-v1` | `regra`, `W7-10` | Desks are data of the branch: the second one makes the choice appear |
| `UseTransportCostMatrix`, `LocalHoldsPriority`, `LocalHoldsPriorityItemControl`, `LocalHoldsPriorityPatronControl` | `fora-v1` | `fora-v1` (unchanged) | ADR 0033 |
| **Services** | | | |
| `ArticleRequests`, `ArticleRequestsMandatoryFields`, `ArticleRequestsMandatoryFieldsItemOnly`, `ArticleRequestsMandatoryFieldsRecordOnly`, `ArticleRequestsSupportedFormats` | `fora-v1` | `planejada`, `W7-11` |  |
| `ArticleRequestsLinkControl`, `ArticleRequestsOpacHostRedirection` | `fora-v1` | `planejada`, `W7-11` | The link shows where a copy can be asked for, and a part leads to its host |
| `HouseboundModule` | `fora-v1` | `planejada`, `W7-12` |  |
| `CurbsidePickup` | `fora-v1` | `fora-v1` | Resumes when a library in use works by appointment |
| `WebBasedSelfCheck`, `SelfCheckInModule`, `SelfCheckoutByLogin`, `SelfCheckTimeout`, `SelfCheckInTimeout`, `SelfCheckReceiptPrompt`, `SelfCheckAllowByIPRanges`, `SCOAllowCheckin`, `SCOBatchCheckoutsValidCategories`, `SCOLoadCheckoutsByDefault`, `SCOLoadHoldsByDefault`, `AllowItemsOnHoldCheckoutSCO`, `FineNoRenewalsBlockSelfCheckRenew`, `OpacTrustedCheckout` | `fora-v1` | `planejada`, `H-02` | Choices of the station |
| `AutoSelfCheckAllowed`, `AutoSelfCheckID`, `AutoSelfCheckPass` | `fora-v1` | `planejada`, `H-02` | The station is authorized as a device; no staff password stays in it |
| `ShowPatronImageInWebBasedSelfCheck` | `fora-v1` | `fora-v1` | Resumes with the photo of patrons (card `X-02`) |
| `SCOUserCSS`, `SCOUserJS`, `SelfCheckInUserCSS`, `SelfCheckInUserJS` | `plataforma` | unchanged | No code of the library in a page |
| **Collection** | | | |
| `BundleLostValue`, `BundleNotLoanValue` | `fora-v1` | `regra`, `W7-13` | A piece of a kit has a state of its own, not a not-for-loan number |
| `EnableItemGroups`, `EnableItemGroupHolds` | `fora-v1` | `planejada`, `W7-14` | Hold by volume |
| `OAI-PMH:HarvestEmailReport` | `fora-v1` | `planejada`, `W7-15` |  |
| `PreservationModule`, `PreservationNotForLoanDefaultTrainIn`, `PreservationNotForLoanWaitingListIn` | `fora-v1` | `fora-v1` (unchanged) |  |
| **OPAC** | | | |
| `HTML5MediaEnabled`, `HTML5MediaExtensions` | `fora-v1` | `planejada`, `W7-16` |  |
| `HTML5MediaYouTube` | `fora-v1` | `fixo` | Always a link, never a frame of a third party |
| `OPACComments`, `OpacShowRecentComments`, `OpacStarRatings`, `ShowReviewer`, `ShowReviewerPhoto` | `fora-v1` | `fora-v1` (unchanged) | Paulo, 2026-12-22 |
| `TagsEnabled`, `TagsExternalDictionary`, `TagsInputOnDetail`, `TagsInputOnList`, `TagsModeration`, `TagsShowOnDetail`, `TagsShowOnList` | `fora-v1` | `fixo` | No readers' tags: lists, local subjects and free terms serve. The switch exports what a Koha has |
| `OPACPlayMusicalInscripts`, `OPACShowMusicalInscripts` | `fora-v1` | `fora-v1` (unchanged) |  |
| `OPACOverDrive`, `OverDriveAuthName`, `OverDriveCirculation`, `OverDriveClientKey`, `OverDriveClientSecret`, `OverDriveLibraryID`, `OverDrivePasswordRequired`, `OverDriveUsername`, `OverDriveWebsiteID` | `fora-v1` | `fora-v1` | The condition says what is missing: borrowing inside our OPAC. Finding the title is served by `W7-04` |
| **Extensions** | | | |
| `OPACUserCSS`, `OpacAdditionalStylesheet` | `interface` | `planejada`, `W7-18` | A checked style for the public pages (ADR 0046) |
| `IntranetUserCSS`, `IntranetUserJS`, `OPACUserJS` | `interface` | `interface` (unchanged) | Appearance. ADR 0046 |
That is 113 preferences looked at. The remaining Block B entries of the triage, those of paid services (Syndetics, NoveList, LibraryThing, Babeltheque) and of telephone notices, are not part of the request and stay as they are.

## 13. What the oracle has to prove

For stage 2, card by card, before the rule is written. Everything with fictional rows, inside a transaction undone at the end, as the recordings in `tools/koha-parity/` do, or after a backup of the oracle's database that is restored and compared.

| Card | Scenarios |
|---|---|
| `W6-01` | Course on and off; the Item in two courses; the Item edited meanwhile; stored and current values as the migration reads them |
| `W6-02` | The four checkouts, the return, and the payment of the queue; the due date from a past time; the same file twice, as the record of the defect not reproduced |
| `W6-03` | Forced due date; the state after check-in, with one and with two requests on the record; what the limits count |
| `H-01a` | The shortened date and when it is not shortened; the fine; renewal; checkout by another; **one Item with a recall and a hold**; expiry |
| `H-01b` | Overlap at the start, at the end, inside and around; days before and after; early checkout; a confirmed checkout over somebody else's booking |
| `W7-02`, `W7-03` | What a cash-up adds, with payments, refunds, payouts, and voids; an anonymous sale and its refund |
| `W7-04` | What one KBART file creates, and the same file again; COUNTER sums by month |
| `W7-07`, `W7-08` | The sample files of Koha's tests: lines, prices, funds, quantities; the text of an order, **without sending it** |
| `W7-09` | The next stage of a rota; the branch chosen by the limits, with and without a tie |
| `W7-11`, `W7-13`, `W7-14` | Limit and fee of a copy; check-in of a kit with a piece missing; a hold on a group of volumes in a queue with ordinary holds |

**A condition to settle first.** Nothing that could send mail, an order, or a request leaves the oracle until its isolation is confirmed. Recording never needs to send: the notice waiting in the queue, the text of the order, and the state of the request are read in the database. If a card ever needed a real connection, it stops and asks.
