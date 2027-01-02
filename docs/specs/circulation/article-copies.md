# Copies of articles

> Status: v0, evolution roadmap item `W7-11` ([doc 03](../../architecture/03-reconstruction-strategy.md)). Study: [Koha modules left out of the roadmap](../../architecture/koha-modules-study.md), section 10. Decision: [ADR 0040](../../adr/0040-interlibrary-loan.md), item 2. Based on: [interlibrary loan](interlibrary-loan.md), [circulation rules](rules.md), [account](account.md), [notices](notices.md) and [module switch](../operations/modules.md). Based on Koha 26.05.06.

A patron asks for the copy of an article, a chapter or a table of contents of something the library has on its own shelves. The library makes it, on paper or as a file, and hands it over. It is a request like those to other libraries, whose supplier is the library itself, so it is kept with them, with the same numbers, comments, terms and privacy. Its pages, its permission and its report are its own, for nothing in them is about a partner.

## 1. Who may ask, and for what

1. **The module `article_copies`** is off in every library. With it off, no address below exists and nothing leads to one. It does not need the [interlibrary loan](interlibrary-loan.md), nor is it needed by it: the requests of one are not in the queue, on the page, or in the limits of the other.
2. **What may be copied** is the circulation rule `article_requests`, by patron category, circulation policy, and the home or the holding branch of the Item, as the library chose for its other rules: "no", "yes", "the title alone", or "the Item alone". With no rule, no.
3. **For a title**, the answers of its Items are joined: one Item with "the title alone" decides; then one with "the Item alone"; then one with "yes"; then "no". With no Item that has an answer, the rule of every policy answers (Koha: the item type written in the record). "The Item alone" of a title with no Item is no.
4. **With "the title alone"** the patron says no Item, and the library chooses; **with "the Item alone"** one has to be chosen; with "yes", it may be. Only Items whose own rule lets them be asked for are offered, and not one that is lost or withdrawn, which Koha offers too.
5. **How many**: the rule `open_article_requests_limit` of the category and branch. The open requests of the patron count, and so do those delivered today, as in Koha, so a limit of three is three a day. A refused or cancelled one does not count. No rule is no limit; 0 refuses.
6. **What it costs**: the rule `article_request_fee` of the category and branch, charged when it is asked and not when it is ready, as an `ARTICLE_REQUEST` on the account of the patron, said before on the form. With no rule or zero, nothing is charged.
7. **Of which branch** the two rules are: at the desk, that of the desk; on the OPAC, the patron's own. The branch where it is picked up changes neither, as in Koha.
8. Debts, restrictions and an enrolment that ended stop nobody from asking here, as in Koha, unless the library closes the requests to who is no longer enrolled, with the choice of the requests to other libraries ([interlibrary loan](interlibrary-loan.md), item 48).

## 2. What is asked

9. **The form** says of which title, at most which Item, where it is picked up, and: title and author of the article, volume, number, date, pages, chapters, whether the table of contents is enough, a note to the library, and on paper or as a file. The title of the record is the journal or book it is in. With no title of its own, the request has that of the record.
10. **What has to be filled in** is a choice of the library, one for what may be asked both ways, one for the title alone, one for the Item alone (`opac.copies.copies_wanted`, `..._of_title`, `..._of_item`), nothing at first (Koha: `ArticleRequestsMandatoryFields` and its two sisters). The refusal names the field.
11. **On paper or as a file**: `opac.copies.copies_formats` has what the library makes, paper before file when it is both, and paper alone at first (Koha: `ArticleRequestsSupportedFormats`).
12. **The terms** are those the library wrote for copies ([interlibrary loan](interlibrary-loan.md), items 75 to 78), asked and kept the same way. What may be copied depends on the law and on the library: Elzevir keeps what was accepted and judges nothing.
13. **A part of something else**: a record with no Item of its own, such as an article in the catalog, leads to the journal or book it is in, with its title, author, volume and pages already written, when `opac.copies.copies_follow_host` is on (Koha: `ArticleRequestsOpacHostRedirection`, off).
14. **Where the link is**: on the page of the record, on the OPAC when the category of the patron may ask for it, and for the staff on the card of the title. Before signing in there is no category yet, so it is there when any category may. In the results of a search on the OPAC it is for who may ask, or always, by the choice `opac.copies.copies_link` (Koha: `ArticleRequestsLinkControl`). Without a session it leads to signing in and back.

## 3. What becomes of it

15. **States and steps**:

    | Step | From → to | Koha |
    |---|---|---|
    | Asked, on the OPAC or at the desk | asked | `REQUESTED` |
    | Approve: it will be made | asked → approved | `PENDING` |
    | Being made | asked, approved → being made | `PROCESSING` |
    | Delivered | asked, approved, being made → delivered | `COMPLETED` |
    | Refuse, with the reason | asked → refused | `CANCELED` |
    | Cancel, with the reason | any open one → cancelled | `CANCELED` |

    Koha lets a request that ended go back to being made and be cancelled again; here it has ended, and another one is asked.
16. **As a file**: the step "Delivered" takes one address or more where the file is, at most 1,000 characters, which the patron reads in their account and in the message (Koha: `urls`). Elzevir keeps no file of a copy.
17. **The patron gives it up** on the OPAC while it is open, which ends it at once, as in Koha.
18. **What was charged is undone** when the request is refused or cancelled: what was not paid is taken off, and what was paid becomes a credit of the patron, never more than was paid. What was forgiven gives nothing back. In Koha the same amounts remain, but the page ends in an error when nothing was left to pay, and cancelling twice gives a credit nobody paid: none of this is here, for the steps and the charge are written together, or not at all.
19. **Messages to the patron**, each a text of the [notices](notices.md): it was received, it will be made, it is being made, it is ready, and it will not be made, with the reason (Koha: `AR_REQUESTED`, `AR_PENDING`, `AR_PROCESSING`, `AR_COMPLETED`, `AR_CANCELED`). Who wants them is the same preference as for the other requests. Koha sends each to everyone by e-mail alone.
20. **The slip** of a request, to go with who looks for the volume and with the copy: what was asked, of which title, its call number, where it is picked up, and the name and card of the patron (Koha: `AR_SLIP`).
21. **The queue**, `/equipe/circulacao/copias`, has those asked, approved and being made, and the last that ended, each with how many, and starts at the branch of the desk, as Koha's. It finds by the words of the article and of the record, by number and by card. One is asked for at the desk at `/equipe/circulacao/copias/nova`, from the card of the title. The page of each one, `/equipe/circulacao/copias/{number}`, has its steps, its comments and its charge, and leads to its correction (`alterar`), its slip (`comprovante`) and its History (`historico`). When somebody else took the step first, the page says so and keeps in sight what was typed for it. On the OPAC the patron sees their own at `/conta/copias`.

## 4. The rest

22. **Permission:** `article_copies` opens the queue, the steps and the report. In Koha it is the desk, `circulate_remaining_permissions`: who has the back office of circulation here has this one from the start, and the switch gives it to who has that one.
23. **Privacy and History** are those of a request ([interlibrary loan](interlibrary-loan.md), items 28 and 29). The charge stays on the account when the patron is forgotten, and the addresses of the files, which may name them, are emptied here and in the audit log. The export of what the library keeps of a patron has the copies in a part of its own.
24. **When the Item goes**, the request stays with its title. **When the record goes**, an open request keeps it from going, and says how many; an ended one keeps what it described. When the record is merged into another, its requests are of the one that stays, and undoing the merge gives them back. In Koha the request goes with the record, and the patron still owes its fee.
25. **Reports** have them as an entity of their own, `article_copy` ([reports](../operations/reports.md), "Copies of articles in a report"), and the reports of the requests between libraries have none of them.

## 5. From Koha

26. Every `article_requests` comes, after the accounts, with its state, its dates, its charge and its addresses, and a number of its own, for Koha counts these apart from the others. The report counts those whose patron, branch or title did not come, or with no day or state Koha knows. An address that is no web address is left out, and counted with the texts that were cut. The line of the account is known by the patron, the moment and the amount, for the accounts keep none of Koha's numbers. A second run brings none twice.
27. The three rules come as they are. An empty limit stays empty, as any rule brought from Koha keeps its text ([rules](rules.md)), and allows no request, as in Koha (item 5). The seven preferences are the module and the choices above.

## 6. Proof

`koha-article-copies-oracle.tsv`, recorded on Koha 26.05.06 by `tools/koha-parity/article_copies.pl`: 29 joins of rules, 14 counts against a limit, 5 rules by branch, and 19 steps with the account after each.

`koha-copies-and-desks-switch-oracle.tsv`, by `tools/koha-parity/copies_and_desks_switch.pl`: how Koha keeps a request in each state, with the line of its charge, for the switch.

## 7. Edge cases

1. Two people take a step at once: the second is refused, with the page as it is now.
2. The fee changed between the form and sending it: the form comes back with the new one, for nobody is charged what they did not read.
3. The same article asked for twice by one patron: said once, and sending again confirms.
4. The module goes off with open requests: refused, with how many.
5. A patron over the limit: the staff may go past it, by confirming; on the OPAC it is refused.

## 8. Out of scope

- Keeping or sending the file itself, and paying on the OPAC.
- Copies of what another library has, which are requests to it.

## 9. Origin in Koha

`Koha/ArticleRequest.pm`, `Koha/ArticleRequests.pm`, `Koha/Patron.pm` (`can_request_article`, `add_article_request_fee_if_needed`), `Koha/Biblio.pm` and `Koha/Item.pm` (`article_request_type`, `can_article_request`), `circ/article-requests.pl`, `circ/request-article.pl`, `circ/article-request-slip.pl`, `opac/opac-request-article.pl`, `t/db_dependent/ArticleRequests.t`, `t/db_dependent/Koha/ArticleRequest.t`.
