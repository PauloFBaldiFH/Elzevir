# Academic output (v0)

> Status: v0, card `U-05` of the [evolution roadmap](../../architecture/03-reconstruction-strategy.md#evolution-roadmap-v75-audit) (Enabler U, university libraries). Base: [digital deposit](deposit.md), [OAI-PMH](../opac/oai-pmh.md), [OPAC visibility](../catalog/opac-visibility.md), [institution's login](../operations/institutional-login.md), [modules](../operations/modules.md). Koha has no repository, so nothing here has a parity scenario; what comes from Koha's uploaded files is in [digital deposit](deposit.md), item 28.

The theses, dissertations, final papers and articles of an institution. Their authors send them, the library checks and publishes them, and each opens to the public on its day, under the licence the author chose.

## 1. Parts

- **Part 1:** the embargo and the licence of a deposit (sections 2 and 3). They serve any deposit, also one the staff made.
- **Part 2:** what the author sends, the module and its choices (sections 4 and 5).
- **Part 3:** what the library decides: the worklist, approving, asking for a correction and refusing (section 6).
- **Part 4:** the degree and the institution that granted it, in the form, on the record and in the exports (section 7), once the catalog has the place of these data.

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
14. **Who sends.** A patron with their account open in the OPAC, by the institution's login or by card and password, whose category the library ticked (`academic_deposits.categories`, none from the factory, which means nobody). A restricted patron or one whose enrolment ended does not begin a new one, and still sees what they sent.
15. **On behalf of.** Nobody sends for another patron in the OPAC. The staff catalog a work and make its deposit as before.

## 5. What is sent

16. **What it asks.** The kind of work, from the library's list (from the factory: doctoral thesis, master's dissertation, final paper, article, report); the title; the authors, up to 20, by name, the first one filled in with the patron's; the advisors, up to 5; the abstract, up to 10,000 characters; keywords, up to 20; the language; the year; the licence; and, when the library lets authors ask for it, an embargo with its last day, up to the number of months the library allows (24 from the factory), and the reason.
17. **The files.** One main file, in PDF unless the library accepts others, and up to 10 supplements, each up to the limit the library sets (100 MB from the factory, at most that of the repository). They go to the same store as every deposit, checked by SHA-256, as files that only the staff read.
18. **Saving to go on later.** What is written is kept as a draft of the patron, which nobody else sees, for 90 days since the last change. A patron keeps up to 5 at once.
19. **The declaration.** Before sending, the author ticks the library's text (up to 4,000 characters) about being the author and letting the library publish the work. The text and the day of the acceptance are kept with what was sent, as they were at that moment.
20. **After sending** nothing changes in it, unless the library sends it back. The author sees where it stands, "waiting", "to correct", "approved" with the day it opens, or "refused", with the words of the library, and withdraws it while it waits.
21. **Notices.** Sent, to correct, approved, refused and opened to the public go by the notices of the library, each with a template the library changes, by the ways the patron prefers.
22. **Privacy.** What was sent is personal data of the author: it is in the copy of their data, and is deleted with their record while it was not approved. What was approved is a published work, and stays, with the authors as the catalog names them and no tie to the patron who sent it.

## 6. What the library decides

23. **The worklist.** `/equipe/repositorio/recebidos`, for who has `repository_review`: what waits, the oldest first, with the kind, the title, the author, the day and the embargo asked for; and what waits for something from the staff (item 5).
24. **Reading it.** The page of one shows everything as it was sent, opens the files as the deposit's screen does, and says what the catalog has alike, by title and author. Opening it is in the History of the patron, as opening their record is.
25. **Approving** makes, in one command, the Work and the Instance with what was sent (or uses one the reviewer chose from the catalog), the authors and the advisors as contributions with their roles, the subjects as written, and the deposit with its files, its licence and its embargo. Before it the reviewer may change any field, the embargo and the licence, and what they changed shows to the author. Without an embargo the deposit is published by the same command.
26. **To correct** needs words, which go to the author, who changes it and sends it again to the same place in the worklist.
27. **Refusing** needs a reason. The files of what was refused go 30 days later.
28. **Two reviewers.** The second one to decide is told what the first one did, and changes nothing.
29. **Nobody decides about their own.** An account linked to the patron who sent it does not approve it.

## 7. The degree

30. The degree, the program and the institution that granted it are `bf:dissertation` of the Work, a `bf:Dissertation` with `bf:degree`, `bf:grantingInstitution` and `bf:date`, and MARC 21 `502`. They come with part 4, in the place the catalog gives them, so that no datum has two homes.

## 8. Refusals

31. Each has the fact, the value, the rule or the choice it comes from, and the next step: an embargo whose last day is past, or beyond what the library allows; a deposit published during its embargo; a file of another type, too large, empty, or that does not match what was sent; too many drafts; a category that does not send; a declaration that was not ticked, or that changed meanwhile; what another reviewer already decided.

## 9. Tests

- **Domain:** when an embargo is over, at the turn of the day and across the time zone.
- **Store:** each refusal of section 2; the task that ends embargoes, repeated and interrupted; the hidden view with and without the choice of item 3; the approval, whole or nothing.
- **The running server:** a work under embargo is asked for by **every** public address the server has, before its day and after: search, count, suggestions, record, deposit page, file, RDF, MARC, citation, feed, site map, cover, API, SRU, Z39.50, and the six verbs of OAI-PMH with and without a set. None gives its title, its identifier other than as a deleted header, nor a byte.

## 10. Out of scope

- Registering a DOI or another identifier outside the library, ORCID sign-in, and counting downloads.
- Searching inside the files.
