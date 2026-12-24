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
