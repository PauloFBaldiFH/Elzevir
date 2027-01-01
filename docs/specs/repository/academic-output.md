# Academic output (v0)

> Status: v0, card `U-05` of the [evolution roadmap](../../architecture/03-reconstruction-strategy.md#evolution-roadmap-v75-audit) (Enabler U, university libraries). Base: [digital deposit](deposit.md), [OAI-PMH](../opac/oai-pmh.md), [OPAC visibility](../catalog/opac-visibility.md), [institution's login](../operations/institutional-login.md), [modules](../operations/modules.md). Koha has no repository, so nothing here has a parity scenario; what comes from Koha's uploaded files is in [digital deposit](deposit.md), item 28.

The theses, dissertations, final papers and articles of an institution. Their authors send them, the library checks and publishes them, and each opens to the public on its day, under the licence the author chose.

## 1. Parts

- **Part 1:** the embargo and the licence of a deposit (sections 2 and 3). They serve any deposit, also one the staff made.
- **Part 2:** what the author sends, the module and its choices (sections 4 and 5).
- **Part 3:** what the library decides: the worklist, approving, asking for a correction and refusing (section 6).
- **Part 4:** the notices to the author (item 21).
- **Part 5:** the degree and the institution that granted it, in the form, on the record and in the exports (section 7).

## 2. Embargo

1. **What it is.** A last day until which a work does not reach the public, and why: a patent, a publisher, the author's wish, or another reason in up to 200 characters. A deposit has at most one.
2. **Nothing goes out before its day.** While an embargo runs:
   - the deposit is not published. It stays a draft, and publishing it by hand is refused with the day. So its files, its page, its `856`, its RDF and its badge do not exist for the public ([digital deposit](deposit.md), item 29);
   - its Instance is hidden from the public by the same mark as one hidden by hand, which every public reading already obeys, also for the patrons who see what the rules of the OPAC hide, and which nobody and no import can take off meanwhile ([OPAC visibility](../catalog/opac-visibility.md)): from the search, the record page, the lists, the feeds, the site map, the covers, the API, SRU, Z39.50 and OAI-PMH, where one that was known before is a deleted header.
3. **Showing the record without the work.** Each embargo says whether the record shows meanwhile, which starts unticked. Ticked, only the second line of item 2 stops applying: the record is public and says "Full text from" and the day, and the files still go nowhere. OAI-PMH gives that record with `dc:rights` `info:eu-repo/semantics/embargoedAccess` and `dc:date` `info:eu-repo/date/embargoEnd/` and the day, as OpenAIRE's guidelines for literature repositories ask.
4. **The day comes.** The embargo is over when the day after its last one starts, in the time zone of the library. A task of the server, every hour and when the server starts, ends the embargoes that are over: one command for each, which publishes the deposit when it can be published and shows the Instance again, with the datestamp of that moment for whoever harvests. Until that command nothing shows. So a server that was off, or a clock that is late, never opens a work early, and only delays it.
5. **A deposit that cannot be published** on its day, because its main file is missing or damaged, ends its embargo and stays a draft. It waits in the worklist of the staff with the reason.
6. **Changing.** Who has cataloging permission, which manages the deposits, sets, moves and lifts an embargo, always with a reason, which stays in the History of the record with the day. A longer embargo needs no more than a shorter one. Setting one on a published deposit withdraws nothing by itself: it is refused, with the way to withdraw the deposit first. Two people at once: what the second one sends about an embargo, or about a licence, that somebody changed after the page opened is refused, and the page comes back with what there is now and what was typed.
7. **A copy already taken.** Hiding a record that was public does not call back what somebody copied. The page says so before an embargo is set on a record that was public.
8. **A backup** has the files under embargo, as it has the restricted ones, and is encrypted.
9. **Moving, merging and deleting.** The embargo is of the deposit, and goes with it. A record with a deposit is not deleted ([digital deposit](deposit.md)), and one that takes the deposit of another by a merge is hidden with it.

## 3. Licence

10. **What it is.** What the author lets others do with the work: one of the six Creative Commons 4.0 licences, CC0 1.0, or "All rights reserved", which lets people read the work here and nothing more. A deposit made before this has none, which the public page does not mention.
11. **Where it shows.** On the record page and the page of the deposit, by its name in the language of the page with a link to its text; in RDF, as `bf:usageAndAccessPolicy` of the deposit's `bf:Item` with a `bf:UsePolicy`, whose IRI is the licence's; in MARC 21 as `540` with `$a`, `$f`, `$2` and `$u`; and in the Dublin Core of OAI-PMH as `dc:rights`. The `540` and the `506` of item 3 are written at the export and never kept in the record, so a record that comes back does not get them twice. UNIMARC takes neither, as it goes through a projection with no place for them, and the API has no deposits to say it of.
12. **Changing.** Who has cataloging permission changes the licence of a draft. For a published one a second button asks first, and says that a Creative Commons licence cannot be taken from who already has a copy.

## 4. The module and who sends

13. **A module that starts off.** `academic_deposits`, in the [registry of modules](../operations/modules.md). It needs the repository, and says so when that is off. While it is off its addresses answer 404 and nobody sees a way to it. What was sent stays.
14. **Who sends.** A patron with their account open in the OPAC, by the institution's login or by card and password, whose category the library ticked, on the page of the patron categories (none from the factory, which means nobody). A restricted patron or one whose enrolment ended does not begin a new one, and still sees what they sent.
15. **On behalf of.** Nobody sends for another patron in the OPAC. The staff catalog a work and make its deposit as before.

## 5. What is sent

16. **What it asks.** The kind of work, from the library's list (from the factory: doctoral thesis, master's dissertation, final paper, article, report); the title; the authors, up to 20, by name, the first one filled in with the patron's; the advisors, up to 5; the degree and the institution that grants it, when there is one (section 7); the abstract, up to 10,000 characters; keywords, up to 20; the language; the year; the licence; and, when the library lets authors ask for it, an embargo with its last day, up to the number of months the library allows (24 from the factory), and the reason.
17. **The files.** One main file, in PDF unless the library accepts others, and up to 10 supplements, each up to the limit the library sets (100 MB from the factory, at most that of the repository). A supplement is a PDF, a picture, a spreadsheet, a text, an XML or a ZIP: none is a type that a browser runs, and the first bytes have to be of the type the name says. Each file waits in a temporary file while it arrives, so that a slow sender holds nobody else, and then goes to the same store as every deposit, named by its SHA-256. Only the author and the staff read it, and always as a file to save.
18. **Saving to go on later.** What is written is kept as a draft of the patron, which nobody else sees, for 90 days since the last change. A patron keeps up to 5 at once.
19. **The declaration.** Before sending, the author ticks the library's text (up to 2,000 characters, as every text of the choices) about being the author and letting the library publish the work. The text and the day of the acceptance are kept with what was sent, as they were at that moment.
20. **After sending** nothing changes in it, unless the library sends it back. It leaves nothing in the catalog, the search or any public address before the library approves it. The author sees where it stands, "waiting", "to correct", "approved" with the day it opens, or "refused", with the words of the library, and withdraws it while it waits.
21. **Notices** (part 4). Sent, to correct, approved, refused and opened to the public go by e-mail to the address of the author's record, each with a template the library changes under "Notices", in both languages. They answer something the author did, so they do not follow the choices of messages of the patron. Who has no address reads it all in the account. There is no text message, because the words of the library do not fit in one. Until it goes, a message keeps the title, the words of the library and the day the work opens. A message of approval says that day when an embargo holds the work, and another goes when it ends; nothing is sent about a deposit the library made by itself.
22. **Privacy.** What was sent is personal data of the author: it is in the copy of their data, and is deleted with their record while it was not approved. What was approved is a published work, and stays, with the authors as the catalog names them and no tie to the patron who sent it.

The choices of the library, in the group "Works sent to the repository" of the choices of the OPAC, are the kinds of work, the months of embargo an author may ask for (0 does not let them ask), the megabytes of a file, whether the main file is a PDF, and the declaration.

## 6. What the library decides

23. **The worklist.** `/equipe/repositorio/recebidos`, for who has the permission `repository_review`, which nobody gets by itself and does not need the one of cataloging: what waits, the oldest first, with the kind, the title, the author, the day and the embargo asked for; and what waits for something from the staff (item 5).
24. **Reading it.** The page of one shows everything as it was sent, opens the files as the deposit's screen does, and says what the catalog has alike, by title and author. Opening it is in the History of the patron, as opening their record is.
25. **Approving** makes, in one command, the Work and the Instance with what was sent (or uses one the reviewer chose from the catalog), the authors and the advisors as contributions with their roles, the subjects as written, and the deposit with its files, its licence and its embargo. Before it the reviewer may change any field, the embargo and the licence, and what they changed shows to the author. A limit of what an author may ask for does not hold for the library, and only a day that is past is refused. The keywords go as uncontrolled subjects and the kind of work as its genre or form. The files leave the work that was sent and stay in the deposit. Without an embargo the deposit is published by the same command.
26. **To correct** needs words, which go to the author, who changes it and sends it again to the same place in the worklist.
27. **Refusing** needs a reason. The files of what was refused, or taken back by its author, go 30 days later.
28. **Two reviewers.** The second one to decide is told what the first one did, and changes nothing.
29. **Nobody decides about their own.** An account and a patron are known to be the same person when both sign in by the same person of the [institution's sign-in](../operations/institutional-login.md). Then the account reads the work and does not decide about it. Without that sign-in nothing ties an account to a patron, and the library is who divides the work.

## 7. The degree

30. The author writes the degree, with its program, such as "Doctorate in Ecology", and the institution that grants it, as they go in the reference. Neither is asked for before sending, because an article or a report has none, and the form says so. Who decides may change them, and what they changed shows to the author.
30a. They are `bf:dissertation` of the Work, a `bf:Dissertation` with `bf:degree`, `bf:grantingInstitution` and `bf:date`, which is the year of the work: the same place as in any record of the catalog ([thesis note](../catalog/thesis.md)), so that no datum has two homes. From there they go to the staff record, to "More details" on the OPAC, to the ABNT reference, to the search, to RDF and to MARC 21 `502`. A work with neither has no thesis note. A work approved into a record the catalog already has changes nothing in it.

## 8. Refusals

31. Each has the fact, the value, the rule or the choice it comes from, and the next step: an embargo whose last day is past, or beyond what the library allows; a deposit published during its embargo; a file of another type, too large, empty, or that does not match what was sent; too many drafts; a category that does not send; a declaration that was not ticked, or that changed meanwhile; what another reviewer already decided.

## 9. Tests

- **Domain:** when an embargo is over, at the turn of the day and across the time zone.
- **Store:** each refusal of section 2; the task that ends embargoes, repeated and interrupted; the hidden view with and without the choice of item 3; the approval, whole or nothing.
- **The running server:** a work under embargo is asked for by **every** public address the server has, before its day and after: search, count, suggestions, record, deposit page, file, RDF, MARC, citation, feed, site map, cover, API, SRU, Z39.50, and the six verbs of OAI-PMH with and without a set. None gives its title, its identifier other than as a deleted header, nor a byte.

## 10. Out of scope

- Registering a DOI or another identifier outside the library, ORCID sign-in, and counting downloads.
- Searching inside the files.
