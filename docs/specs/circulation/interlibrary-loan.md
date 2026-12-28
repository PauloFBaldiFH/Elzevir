# Interlibrary loan

> Status: v0, evolution roadmap item `W6-03` ([doc 03](../../architecture/03-reconstruction-strategy.md)), in sixteen pull requests. Decision: [ADR 0040](../../adr/0040-interlibrary-loan.md). Study: [Koha modules left out of the roadmap](../../architecture/koha-modules-study.md), section 3. Based on Koha 26.05.06 `Koha/ILL/*` and `C4/Circulation.pm`.

A patron needs a book the library does not have, and another library does. The library asks for it, receives it, lends it for no longer than the other one allows, and sends it back. The other direction is the same: a library asks for a book of ours.

It is **not** the transit of an Item between branches of one network, which is a [transfer](transfers.md) of a book that is ours. The two share no table, no state and no screen.

## 1. What Koha does

What follows was recorded on the oracle by `tools/koha-parity/interlibrary_loan.pl`, in `crates/elzevir-domain/tests/data/koha-interlibrary-loan-oracle.tsv`. The pull request that builds each rule compares it with these rows.

1. **The due date of the request replaces every other**: that of the policy, shorter or longer, and the one the person at the desk chose, at 23:59 of the day. A request that was completed, or of another patron, or with no due date, changes nothing. One whose cancellation was asked still does. With two open requests of the same patron on the record, the first one asked decides, whichever is due first.
2. **A renewal forgets it.** The loan due in 5 days by the request is renewed to 12, by the policy alone, past the day the partner wants the book back.
3. **The check-in marks as returned the first request of the record**, and no other: a completed one, that of another patron, and the one of another Item of the record too. With two requests, the one that was lent stays as lent.
4. **The limit** of requests counts, by "active", every state except "queued" and "completed", so one that was returned, or taken back, still counts; by "annual", every request placed in the calendar year, in any state. A limit of 0 refuses the first, and -1 is no limit.

## 2. Partner libraries (pull request 1)

5. **A partner** is a library outside this installation, with which books or copies are exchanged. It is an entity of its own: not a patron, as in Koha, where it is counted, enrolled and expires as one; not a branch; and not a vendor.
6. **What is said of it:**

   | Field | Rule |
   |---|---|
   | Name | 1 to 200 characters; required |
   | Code | the symbol other libraries know it by, such as its ISIL; at most 50 characters |
   | Contact | who answers there; at most 200 characters |
   | E-mail | one address, checked as a vendor's |
   | Telephone | at most 50 characters |
   | Address | where the book is sent back to; at most 1,000 characters |
   | Lends books | whether it lends us books |
   | Sends copies | whether it sends us copies of articles and chapters |
   | Days of loan | for how many days it usually lends, 1 to 365; it is proposed when its book arrives |
   | Days we lend | for how many days we usually lend to it, 1 to 365; it is proposed when a book of ours goes to it (item 41) |
   | Note | for the staff; at most 1,000 characters |
   | In use | off for one the library no longer works with |

7. **Neither the name nor the code is repeated**, whatever the case and the accents of the name and the case of the code, partners out of use included: two of the same name in the list to choose from send the book to the wrong place. The refusal names the one that has it.
8. A partner that supplies neither books nor copies is one that only asks from us, and the list says so. Without an e-mail it is asked by another way, and the page says that no request can be sent to it by e-mail.
9. **Out of use**, a partner is not offered for a new request, and stays in the ones it has. **Deleting** it is for one created by mistake: from pull request 2 on, a partner that has a request is not deleted, and the refusal says how many. The History stays.
10. **A change made over an older version** is refused, and what was typed stays on the form.
11. **The permission** `interlibrary_partners` keeps the partners. Koha has one permission for the whole module (`ill`); here keeping the registry is apart from handling requests, which comes with pull request 2. The migration gives it to who has the back office of circulation, and the switch from Koha to who has `ill`.
12. **Screens.** `/equipe/circulacao/parceiras` lists the partners, those in use first and then by name, 50 to a page, searched by name, code, contact, e-mail or address. `/equipe/circulacao/parceiras/nova` and `/equipe/circulacao/parceiras/{partner}` have the form. The hub is Circulation.
13. **History.** Each partner has its own, with what was added, changed, and deleted.
14. **The module** `interlibrary_loan` ([modules](../operations/modules.md)) starts off, and with it off none of these addresses answers. Its page says how many partners are kept.
15. **Personal data.** The contact is a person of another library, by the name and the address the library itself wrote. It appears on the page of the partner and in no export, protocol, or public page.

## 3. Requests (pull request 2)

16. **A request** is one book or one copy asked across the border of the library, in one of two **directions**: *we ask*, for a patron of ours, or *a partner asks us*. It is of a **kind**: the loan of a book, or a copy of an article or chapter. Neither changes afterwards; a request made in the wrong direction is cancelled.
17. **What is asked** is what somebody described, and not a record of the catalog: title (required, at most 500 characters), author, publisher, year, edition, and ISBN or ISSN; for a copy also the journal or book it is in, the volume, the number, and the pages. It enters neither the catalog nor its index. Koha keeps the same as free attributes of a name and a value.
18. **Who asks.** When we ask, a patron, by the card number, and the branch where they pick it up. When a partner asks, the partner, and the branch that answers; it names no person, and none of ours. Both may say until which day it is of use.
19. **States and steps.** Only these exist, and one that does not fit the state is refused with the state it is in:

    | Step | We ask | A partner asks us |
    |---|---|---|
    | Approve | asked → approved | asked → approved |
    | Refuse, with the reason | asked → refused | asked, approved → refused |
    | Ask a partner | approved → sent; sent stays there, with one more asked | not there |
    | The partner will send it | sent → promised | not there |
    | The partner cannot, with the reason | sent, promised → approved, to ask another; sent, while others were asked too (item 72) | not there |
    | Our book was sent (loans only) | not there | approved → at the partner |
    | It came back, by the check-in desk alone | not there | at the partner → came back |
    | The partner will not give it back, with the reason | not there | at the partner → cancelled |
    | The copy was delivered (copies only) | sent, promised → delivered | approved → delivered |
    | Cancel, with the reason | any open → cancelled | asked, approved → cancelled |
    | Take up again | refused, cancelled → approved | refused, cancelled → asked |

    The arrival of the book, its loan, and its way back are in section 4; a book of ours that goes to a partner, in section 5. Koha lets a request be marked as completed from almost any state, and deletes one; here nothing that was asked disappears, and a cancelled one says why.
20. **A request the staff writes for a patron starts approved**, for whoever writes it is who decides. One a partner makes starts as asked. The request of a patron in the portal, in pull request 5, starts as asked too.
21. **Asking a partner** takes one in use that supplies that kind, and may say the number the partner gave the request. **Each time is kept**, with its day, its answer and the reason, so the page says who was already asked and how long each took. The same partner may be asked again, once it answered.
22. **Changing** what was described, the branch, the day and the note is possible while the request is open. The patron, the partner that asks, the direction and the kind stay.
23. **Comments** are lines the staff adds, each with its day and who wrote it, in any state (Koha: `illcomments`). They are not changed or deleted by hand.
24. **A partner that has a request, or was asked for one, is not deleted**; the refusal says how many requests, and to put it out of use instead (item 9).
25. **The queue**, `/equipe/circulacao/emprestimo-entre-bibliotecas`, is ordered by what the staff has to do next, each step with its count: decide; ask a partner; wait for the partner; wait for the book or copy; answer a partner; wait for our book to come back; finished. It starts at all that are open: first those with a day until which they are of use, the nearest first, then the oldest; for a book of ours at a partner, the day is the one it is due back. One whose day has passed says so. It is searched by the words of the title, author, journal and number, by the number of the request, and by the card of the patron, narrowed by branch, and paged by 50. `/nova` has the form, `/{request}` the page with only the steps that fit, and `/{request}/alterar` the change.
26. **Permissions.** `interlibrary_view` sees the queue and the requests; `interlibrary_requests` handles them, and so sees them too. The migration gives both to who has the back office of circulation, and the switch from Koha to who has `ill`.
27. **Branches kept apart** ([staff profiles](../operations/staff-profiles.md), items 42b and 42e): an account that works at some branches only sees, and changes, the requests of those, and a patron out of its sight is named by nothing but "a patron of another branch".
28. **Personal data.** A request says what a person wants to read, so it follows the reading history ([lgpd.md](lgpd.md)):
    - it is in the export of the patron's data, and moves with the patron in a merge; a record with requests is not deleted as made by mistake;
    - anonymizing the patron takes them off every request, and takes off its note and comments. An open request stays, without a patron, for somebody to cancel. Koha does the same (`ON DELETE SET NULL`);
    - after the period the library chose for the reading history, a finished request loses its patron, note and comments, and so does the audit log;
    - the partner never receives who asked. No page of a request a partner sees exists.
29. **History.** Each request has its own: who wrote it, each step with its partner and reason, each change, and each comment. It names no patron.
30. **Switching the module off** with open requests is refused, and says how many, for nobody would see them.

**Not in Koha, or not the same.** Koha has one graph for both kinds, a cost in text, and one permission. The cost is in section 9, the names a library gives to where a request is in section 12, and batches come with pull request 12.

## 4. The book that arrives (pull request 3)

31. **Receiving** is the step of a loan we asked for that was sent or promised. The desk says the barcode, proposed as `ILL-` and the number of the request, as in Koha, or the partner's own label; the circulation policy; the day the partner wants it back, proposed from the partner's days of loan; and the partner's number. A barcode another Item has is refused with the title that has it. A copy is never received: it is delivered.
32. **What is created**, in the same command: an ordinary Work, Instance and Item from what was described, at the branch of the request, which is also its home. The record is hidden from the public from the first moment and is not on the list of the cataloger. Nobody shows it to the public, not even from the record's form. A number that is no ISBN stays on the request alone.
33. **It is not ours**, so the record is in no export of the catalog, protocol, or list of what is missing in a record; the inventory does not expect the Item on a shelf; and a report of Items, Instances or Works does not count it, while one of loans counts its loans. A report that lists the Items under something else, such as those of a branch, still counts it. No import, order or copied record is taken for it by its numbers or its title. The staff find it by its barcode and by its title, and its fields in the catalog, the return page and the request say whose it is. **It is not mixed with ours**: the record is not merged, neither the Item nor the record moves to another, nothing of ours moves to it, and the catalog does not delete them, each time with the reason. It leaves by its request alone.
34. **Where the book is** follows from its loans, and is never written twice: at the library, waiting for the patron; with the patron, until a day; or back, to be sent. So a return can only change the request of the Item returned, a checkout that is undone undoes itself here too, and the queue has three more steps, "to hand to the patron", "with the patron" and "to send back". A book whose patron is no longer there is one to send back. Koha marks the first request of the record (item 3).
35. **Lending** is the ordinary checkout, with every rule of the desk, and only to the patron who asked: another one is refused, with nothing said of who asked. **The loan is due on the day the partner wants it back**, at 23:59, whatever the policy says and whatever date the desk chose, as in Koha (item 1). A day that has passed asks to be confirmed, which Koha does not do. With no day, the policy decides.
36. **Renewing never goes past that day.** A renewal that would is cut to it, and one that would gain nothing is refused with the day, at the desk, in the portal, by SIP2, and in the automatic renewal. It is a deviation from Koha (item 2, DEV-0049), where the book would be late at the partner with nobody told.
37. **The partner gives more time**, or asks for it sooner: the day is changed on the request, with the History saying from which to which. A loan under way keeps its due date until it is renewed, and the page says so.
38. **At the return**, the desk is told to send the book back, and to whom. A hold does not keep it, and none is placed on it: the desk is told why, and to ask a partner for another one (DEV-0052). Read before the patron took it, the page says for which request it came.
39. **Sending back** ends the request. It is refused while the book is lent or on the way between branches, and while a hold or another record names it. The Item and its record go to the bin, as any other deleted one, and the request keeps its description, its days, and its partner.
40. **A book that will not go back**, because it was lost here, ends by cancelling the request with the reason, which is possible only while the book is not lent. What the patron owes for it is of the loan. An open request with a book here is not cancelled in any other way.

## 5. A book of ours at a partner (pull request 4)

What follows was recorded on the oracle by `tools/koha-parity/interlibrary_lending.pl`, in `crates/elzevir-domain/tests/data/koha-interlibrary-lending-oracle.tsv`: the ten situations of an Item, asked for by a partner and by a patron; the Item while it is away; and its return. **Koha treats a partner as any other patron of the same category**, and the Item answers both alike.

41. **Sending** is the step of a loan a partner asked for and the library approved. The desk says the barcode of the Item and the day we want it back, which is required, is not before today, and is proposed from the days we usually lend to that partner. The Item leaves by the branch of the request. It is **not a loan**: a partner is no patron (item 5), so there is no card, category, enrolment or account behind it.
42. **The Item goes by the rules of the [checkout](checkout.md)**, each with its fact, source and next step, as recorded:
    - restricted or withdrawn, it is refused;
    - not for loan, it is refused, or goes with a [desk exception](desk-exceptions.md), as the library chose;
    - lost, it asks to confirm, warns, or says nothing, as the library chose, and is found;
    - set aside for a hold, or asked for by one, it asks to confirm;
    - with a patron or with another partner, it asks to confirm, and is returned from them first;
    - where branches are kept apart, an Item of another branch is refused;
    - on the way between branches, it goes, and that transfer ends.

    What the rules ask of a person has nobody to ask it of: debts, limits, age, enrolment, and fees. A book another partner lent us is refused, for it is not ours to lend.
43. What was confirmed is that barcode: one typed over it asks again.
44. **While it is away, every place answers as for an Item on loan**, with the day we want it back: the catalog, the portal, the API, SIP2, the inventory, and the lists of what to pull. It is not deleted, and it is not at hand for a hold, while a patron may place one. A checkout to a patron asks to confirm, and returns it from the partner first. Whatever asks whether an Item is on its shelf reads the view `items_out`, which has the loans and the books at partners; who has it is asked elsewhere.
45. **It comes back only by the check-in desk**, read as any other book. The request ends, and the desk is told from which partner it came, for which request, and whether it was late; then everything of a return follows: the hold it answers, the way home, the rules of the desk. It does not count as a use inside the library. No step of the request says that a book came back, for a book marked as returned without being read is one nobody has.
46. **Another day.** The day we want it back is changed on the request while the book is away, as often as needed (Koha: a renewal), with the History saying to which.
47. **The partner will not give it back**: a step with the reason marks the Item as lost, unless it already is, and ends the request as cancelled. A book found later and read at the desk is one that was lost, and changes no request. While the book is away, the request is cancelled in no other way.

**Not in Koha, or not the same.** Koha lends to a partner as to a patron, so the book counts in the loans of a card nobody holds, receives the notices of a reader, and can be blocked by their limits. Here none of this exists, and the day is of each request, not of a policy. What a partner had is in the reports of requests (section 14), and what it costs is on the request (section 9).

## 6. What the patron asks for on the OPAC (pull request 5)

48. **Who may ask.** The rule `interlibrary_requests` of the patron's category says no with 0, and with no rule the patron asks (Koha: `categories.can_place_ill_in_opac`, yes). Who is no longer enrolled asks too, unless the library closes it with "Ask other libraries" in the choice `circulation.enrolment.expired_patron_may_not` (Koha: `ill_request` of `BlockExpiredPatronOpacActions`). Debts and restrictions stop nobody, as in Koha. Who may not ask reads why and what to do, and has no form. The staff ask for any patron at the desk.
49. **The form** `/conta/pedidos-a-outras-bibliotecas/nova` has the fields of item 17, the branch where the patron picks it up, proposed as their own, until when it is of use, and a message to the library. It is reached from the account; from a search that found nothing, with the words as the title; and from a record with neither an Item nor online access, with what the record says. Without a session, the sign-in page leads back to it.
50. **What makes it needless is said once**, and sending it again confirms: a record the library has, looked for as for a [purchase suggestion](../acquisitions/suggestions.md) (item 9, check 5), and for a copy the journal or book it is in; and an open request of the same patron with the same number, or the same title and author when either has none. For a copy the title has to be the same too, for two articles of a journal share its number. Koha has a preference for each (`ILLCheckAvailability`, `ILLHistoryCheck`, both off) and compares numbers alone. Here it is always on: it refuses nothing, costs one press, and sends a patron to a book that is on the shelf.
51. **Four limits**, each a [circulation rule](rules.md), compared with the oracle (item 4):

    | Rule | Counts |
    |---|---|
    | `interlibrary_patron_open`, of the category | the open requests of the patron |
    | `interlibrary_patron_year`, of the category | those the patron made in the calendar year |
    | `interlibrary_branch_open`, of the branch | the open requests picked up there |
    | `interlibrary_branch_year`, of the branch | those of the year picked up there |

    One more is over the limit when as many as it allows are there; 0 refuses the first, and no rule is no limit. An open request that waits because it was over a limit does not count among the open ones, as in Koha ("queued"). A refused or cancelled one does not count in the year: Koha deletes the cancelled one, which has the same effect. Only what we ask for a patron counts. **Differences:** Koha has one method for each scope, and here a library may use both; and Koha is told the pickup branch and ignores it, so the limit of a branch counts by it while the rule read is that of the patron's own. Here both are of the pickup branch, which is the one that receives the book.
52. **Two choices** ([policy choices](../operations/policy-choices.md), item 128), off and on by default: `opac.interlibrary.approved_at_once` approves what a patron asks for at once (Koha: `ILLModuleUnmediated`), but never one over a limit; `opac.interlibrary.over_limit_waits` lets one over a limit wait for the library to decide, as Koha always does, or refuses it.
53. **The list** `/conta/pedidos-a-outras-bibliotecas` has every request made for the patron, on the OPAC or at the desk, the open ones first: what was asked, when, where it is picked up, and where it is, in the patron's words. A refused or cancelled one says the reason the staff wrote; the form where the staff write it says that the patron reads it. The note of the staff, the comments, the partner and its answers are not shown.
54. **Giving it up.** Before any partner was asked, the request ends at once as cancelled. Once one was asked, the request stays where it is, marked, and the staff see it on the queue and the page, for somebody has to tell the partner (Koha: `CANCREQ`, always). Once the book is here, it is not given up on the OPAC. Taken up again by the staff, the mark is gone.
55. **The message to the library** is the patron's, is changed while the request is open, and is apart from the note of the staff.
56. **What the staff see.** The queue and the page say which requests were made on the OPAC, which are over a limit, which the patron no longer wants, and since when; the page has the message. Approving one over a limit is the exception. One the staff write at the desk over a limit asks to be confirmed, with the limit and the rule it comes from; Koha queues it too. For the staff the patron's category and enrolment stop nothing.
57. **Privacy.** The message is personal and goes with the rest of item 28: it is in the patron's own data, and forgetting the patron takes it from the request and from the audit log. A patron is told that a request of another does not exist. The History names nobody. With the module off, or with no patron accounts, none of these addresses answers and nothing leads to them.

## 7. The notices of a request (pull request 6)

58. **Three messages to the patron** and two to the library, as kinds of the [notices](notices.md): the same queue, languages, texts of a branch, preview, and notice center.

    | Message | Koha | When |
    |---|---|---|
    | the book arrived | `ILL_PICKUP_READY` | the book of the partner is received (item 31) |
    | it cannot be had | `ILL_REQUEST_UNAVAIL` | the library refuses or cancels the request; it says the reason |
    | news of the request | `ILL_REQUEST_UPDATE` | the staff write to the patron on the page of the request |
    | the patron gives up, to the library | `ILL_REQUEST_CANCEL` | item 54 |
    | the patron changes the message, to the library | `ILL_REQUEST_MODIFIED` | item 55 |

    Each may use the number of the request, the title and the author.
59. **The step tells the patron**, with the box "Tell the patron" ticked on the form of the arrival, the refusal, and the cancellation. Unticked, nobody is told, for a patron who is at the desk. Koha has a button for each letter and tells nobody by itself, so a book waits while nobody remembers. The delivery of a copy has no message of its own, as in Koha: the staff write it as news (item 63). A patron who gave the request up is not told that it ended, unless the box is ticked by hand.
60. **What the patron wants.** One message of the [preferences](message-preferences.md), "requests to other libraries", decides for the three, by e-mail, phone, or both. Koha has one for each (`Ill_ready`, `Ill_unavailable`, `Ill_update`); the three are steps of one thing the patron asked for, and who wants to know that the book came wants to know that it will not. It starts on, by e-mail, for every category and patron, as that of a purchase suggestion. The box is on the forms only while the module is on.
61. **Who is not reached.** The page of the request says so in place of the box, when the patron does not want the message or has neither the address nor the number for it, so that somebody calls. Koha says it only after the button fails.
62. **From where.** The branch of the request, where the book is picked up, and not the patron's own, as in Koha.
63. **News** is what the staff write, up to 1,000 characters, while the request has its patron. It is kept as a comment too, marked as told to the patron, so the page has everything that was said. When the patron is not reached it is refused, and says why.
64. **To the library**, two choices under Administration ([policy choices](../operations/policy-choices.md), item 131): which of the two messages go (Koha: `ILLSendStaffNotices`, none), and the address they go to (Koha: `ILLDefaultStaffEmail`, empty). A branch with an address only for requests (item 99) gets them there first. Without an address they go to the e-mail of the branch of the request; with none of the three, to nobody, and the page of the choice says how many branches have none. Koha asks in the same order. While a message waits to go, a second change of the note replaces its text.
65. **Privacy.** The notice keeps the title, author, and what was said only until it goes, as that of a hold; one that failed keeps them to go again. Forgetting the patron forgets them too, and they are in the patron's own data. The message to the library has the patron's card and not their name.
66. **What Koha queues** was recorded on the oracle (`tools/koha-parity/interlibrary_notices.pl`, 88 cases, replayed by `crates/elzevir-store/tests/interlibrary_requests/notices.rs`): by which ways each letter goes to the patron, from which branch, and to which address each goes in the library. One case differs: a patron who wants the letter by e-mail and has no address gets a letter in Koha's queue that then fails to go; here none is queued, and the page says beforehand that the patron is not reached (item 61).

## 8. Asking partners by e-mail (pull request 7)

67. **The page** `/{request}/pedir-por-email`, reached from the step "Ask a partner", is there while a partner can be asked and the library has a mail server. It lists the partners in use that supply the kind, each with a box, and the text that goes, to be read and changed before (Koha: `generic_confirm`, stage `draft`). A partner without an e-mail, or one that has not answered yet, is named apart with why it has no box. The step by hand, for a partner asked by telephone or on its own site, stays beside it.
68. **One or several**, as in Koha, each with a message of its own, so none reads who else was asked. A partner chosen that cannot be asked stops all of them, before anything goes.
69. **It goes at once**, and not by the queue of the notices, as the [order to a vendor](../acquisitions/orders.md) (item 8). Each partner whose message went is kept as asked, with the address it went to; one whose message did not go is not, and the page names it and says to try again. With none gone, the request stays as it was. A message that went and could not be kept, for the request was changed meanwhile, is said too, so nobody sends it twice.
70. **From and to.** It comes from the sender of the library's notices, and its answers go to the address the library chose for messages about requests (item 64), or else to the e-mail of the branch of the request; with neither, to the reply address of the notices. Koha sends it from the e-mail of the branch, which another server than the branch's own would be refused for, and asks for the answer in the same order; the address of a branch only for requests comes with pull request 11.
71. **The text** is a kind of the [notices](notices.md), "request to a partner library" (Koha: `ILL_PARTNER_REQ`), with a text of each branch when it has one, in the language of the library. It may use the letterhead of the branch, `{number}`, `{kind}`, `{work}`, with one line for each thing that was described, and `{date}`, until when it is of use. A line whose placeholders all have nothing to say, as the telephone of a branch without one, is left out. **It never has who asked**, nor the notes: there is no placeholder for them, and the page reminds whoever changes the text. Koha's has none of these either, but not the number, nor whether the book is wanted or a copy.
72. **Several asked at once.** While one was asked, another may be too, by hand or by e-mail, but not one that has not answered. Each answer says which partner gave it, and with one waiting that is the one:
    - one that will send it is the partner of the request, whatever the others say later; the page names those that still wait, for somebody to tell them it is no longer needed;
    - one that cannot is crossed off, and the request goes back to be asked only when no other was asked or promised;
    - the book or the copy arrives from the one that promised it. With several waiting and none that promised, who sent it is said first;
    - when the request ends, no answer is awaited any more, and the page says of whom none came. Taken up again, every partner may be asked anew.
73. **History.** Each partner asked by e-mail is a line, with its name. The text that went is not kept.
74. **What Koha does** was recorded on the oracle (`tools/koha-parity/interlibrary_partner_mail.pl`, 80 situations and 11 things the text may say, replayed by `crates/elzevir-store/tests/interlibrary_requests/partner_mail.rs`). Two things differ, besides the sender. A partner without an e-mail is marked as asked in Koha, with a message to nobody; here it cannot be chosen. And Koha asks nobody when neither the branch nor the administrator has an e-mail; here the library's sender is always there when it has a mail server.

**Not in Koha, or not the same.** Koha keeps the partners asked as one text, with no answer of each; here each has its day, its address and its answer.

## 9. The terms to accept, and what it costs (pull request 8)

75. **The terms.** The library may write what whoever asks accepts, such as what the law says of copies or who pays the postage, one text for the loan of a book and another for a copy: the choices `opac.interlibrary.loan_terms` and `opac.interlibrary.copy_terms` ([policy choices](../operations/policy-choices.md), item 133), empty at first, which asks nothing. Koha has one preference (`ILLModuleDisclaimerByType`), written as YAML, with a text for `all`, which the one of a kind replaces, and a mark that leaves a kind out.
76. **The answers.** With the text alone, one box says that they are accepted. The library may instead write the answers one of which is chosen, one in each line (`loan_terms_answers`, `copy_terms_answers`), at most 20 of 200 characters, such as "I pay up to 20" and "Ask me first". Koha takes them from a list of authorised values, and keeps what was chosen, or nothing. Answers without terms ask nothing.
77. **When they are asked.** When the form of a new request is sent, after everything else about it was found right: the page comes back with what was typed and the terms of that kind, and is sent again with the answer. A text the library changed meanwhile is shown anew, for nobody accepts what they did not read. On the OPAC the patron answers. At the desk, whoever writes a request for a patron reads them to the patron, and marks that they were accepted. A partner that asks accepts none, and neither does a request that was made before the library wrote them.
78. **What is kept** is the day, the answer, and the text as it was, once for all the requests that accepted the same. The page of the request and the patron's own list show them, and so does the export of the patron's data. Koha keeps the moment and the answer, and not the text.
79. **What Koha does** was recorded on the oracle (`tools/koha-parity/interlibrary_terms.pl`, 40 situations and 4 things it keeps), replayed by `crates/elzevir-domain/tests/interlibrary_terms.rs`. One thing differs. With a kind that has answers and no text, Koha shows an empty page with the list; here nothing is asked.
80. **What it costs.** Two amounts, each empty until somebody writes it, in any state, for the invoice of a partner often comes after the book went back:

    | | We ask | A partner asks us |
    |---|---|---|
    | The cost | what the partner charges us | what we charge the partner |
    | What was paid | what we paid it | what it paid us |

    Koha has the same two (`cost`, which only a backend writes, and `price_paid`, a free text). They are of the request alone: neither enters a fund, a cash register, or an account.
81. **What the patron pays** is a [manual charge](account.md) (items 38 to 42) on the patron's account, and no second kind of debt. The page of the request leads whoever posts manual charges to that form, with the cost as the amount and a reason that names no title. The charge is tied to the request: its page lists each one with what is still owed, and the form warns when there is one already. The patron's own list says how much was charged for the request, and what is left to pay. A credit that is voided, a payment and a discount change what is owed, as with any charge.
82. **When a charge is refused.** One tied to a request of another patron, of a partner, or that is not there, is not posted, and the form says to charge it without the request.
83. **Privacy.** A charge says who asked, so forgetting the patron of a request (item 28) unties its charges, here and in the audit log. The charge stays on the account, with its reason, for as long as accounts are kept; that is why the reason proposed names neither the title nor the number. The page names nobody: an account that does not see the patron sees no charge.
84. **History.** The change of the amounts, and each charge, are lines of the history of the request; the charge is in that of the patron and of the line of the account too.

**Not in Koha, or not the same.** Koha charges nobody for a request: the staff post a manual invoice that nothing ties to it.

## 10. The switch from Koha: partners and requests (pull request 9)

85. **When.** After the circulation, for the requests name patrons and Items (`koha.bring_interlibrary`; [cutover](../migration/koha-cutover.md), item 9a2). All of Koha's requests come, whether the module is on there or not. The report counts, and names nobody.
86. **Partners.** In Koha a partner is a patron of the category in `ILLPartnerCode` (`IL` when it says none). Each comes as a [partner library](#2-partner-libraries-pull-request-1): its name, its card as the code, e-mail, telephone, address and staff note. Two of the same name are told apart by the card. Koha says neither what a partner lends nor for how many days, so each lends books and sends copies, with no days, until somebody says otherwise. A partner is no longer a patron, but for one with loans, holds, an account or a staff login, which comes as both, and the report counts them.
87. **Requests.** Each keeps its number, so a book labeled `ILL-` and the number still says which it is. The type is the one the form of Koha asks (its own column for it is never filled). An article, a chapter or a conference paper is a copy, and anything else a loan. Koha writes its own number as the number of the order when a request is sent by hand, and that one does not come, for it is no partner's. One asked by a partner is theirs. One whose patron is no longer there names nobody, and one of a branch that did not come is left out, both counted.
88. **Where each stands.**

    | Koha | We ask | A partner asks us |
    |---|---|---|
    | `NEW`, `UNAUTH`, `QUEUED` | asked; the last, over the limit | asked |
    | `REQREV`, `CANCREQ` | approved; the second, with the patron asking to give it up | approved |
    | `REQ`, `GENREQ` | sent | approved |
    | `CHK`, `RET` | received; a copy, delivered | approved |
    | `COMP` | sent back; a copy, delivered | came back; a copy, delivered |
    | a status of another program | approved, or as `COMP` when Koha says the day it ended or hides the status (`ILLHiddenRequestStatuses`) | the same |

    A book of ours that a partner has is not known in Koha, so none of theirs is sent by the switch: whoever has it in hand says which Item went.
89. **Whom it was asked of.** Koha keeps one text with the e-mails. Each is looked for among the partners. For one that is of nobody, and for a request that was sent and says no partner, a partner named "Koha" stands, made only when needed and not in use. Koha keeps no answer: with the book here or gone back, the last one said yes; while it waits, all do.
90. **The book that is here.** The Item with the label `ILL-` and the number, alone in its record, is of the partner: it is told from ours as one received here (items 32 and 33), its record leaves the OPAC, and its day back is the one Koha had. An Item with another label is not guessed, because sending back deletes it: it stays in the catalog as ours, and the request is ended without it. Koha makes a hidden record for every request of a book, and leaves it in the catalog, with its Item, when the request ends. They come as they are there, hidden from the public, and the report counts them for the library to decide.
91. **Nothing is lost.** What has no field here is the first comment of the request, one thing in each line with the name Koha gives it: the status, its own name when the list no longer has it (`ILL_STATUS_ALIAS`), the program, the type, the note of the staff, an amount that is not one, and any other thing that was asked. The comments of the staff follow, each with its day and, when the person has a login that came, who said it. All of them leave with the patron (item 28).
92. **The module** is turned on when `ILLModule` is on in Koha.
93. **What Koha keeps** was recorded on the oracle (`tools/koha-parity/interlibrary_switch.pl`: the eight types of its form and six steps of a book), replayed by the tests of `crates/elzevir-app/src/koha_migration/interlibrary/`, which also check that no value it kept is lost.

## 11. The switch from Koha: terms and texts (pull request 10)

94. **The terms** ([section 9](#9-the-terms-to-accept-and-what-it-costs-pull-request-8)) come from `ILLModuleDisclaimerByType`, with the answers of the list of authorised values each names, as the OPAC of Koha shows them. The HTML becomes text, a line for each paragraph, with the address of each link beside it.
    - Koha has a text for each type, and here there is one for a book and one for a copy: those of `book` and of `article`, or of `all` when Koha has none for them. The report names each other type whose terms are different, for the library to join them in the text if it wants.
    - What Koha would show for each case is what comes. It was recorded on the oracle for item 79, and `crates/elzevir-app/src/koha_migration/interlibrary/terms.rs` replays it from the preference as Koha has it. With nothing for `all`, or with what is not YAML, Koha asks nothing, and nothing comes.
    - A text over 2,000 characters, or a list with over 20 answers, does not come cut: the report says which choice is to be written.
    - What a request of Koha accepted (its date and its answer) is in its first comment (item 91), for Koha did not keep the text.
95. **The texts** of the six letters of the module `ill` become the library's texts of the messages of items 58 and 71, by the rule of every letter ([cutover](../migration/koha-cutover.md), item 9d): only when all they say has a placeholder here. The number, the title, the author, the card, the note, the news and the whole description have one. So do the branch's name, phone, e-mail, page and address, as in every letter, and the letter of one branch becomes that branch's text. The branch's address for requests (`branchillemail`) has none, and neither has the whole description in a message to the library, so none of Koha's samples comes and a library that never wrote its own keeps those of Elzevir. The report names each letter left out and why. No letter brings the name of the patron to a message that goes to a partner or to the library.

## 12. Names of the library's own, and the address of a branch (pull request 11)

96. **A name of the library's own** says more of where a request is than its state does: "at the binder", "the partner asked for the postage first". The library writes the list under Administration ([policy choices](../operations/policy-choices.md), item 139), one on each line, up to 20. After a vertical bar comes what the patron reads. With no list, nothing about names shows anywhere. In Koha the list is the authorised values of `ILL_STATUS_ALIAS`.
97. **On the request**, whoever handles requests gives it one of the names, or takes it off, in any state. The queue and the page show it beside the state, never in its place, for a name is not a state (ADR 0040): no step, count or limit looks at it. Typing it in the search of the queue finds the requests that have it. **The next step takes it off**, and so does the patron giving the request up, for it was said of where the request was. A change, a comment, a cost or a day leaves it. The History says each. A name that leaves the list stays on the requests that have it until their next step, and is given to no other; Koha hides it from them at once.
98. **The patron** reads, on the OPAC, what comes after the bar. A name without it is of the staff alone. Koha shows the patron the code of the authorised value then, which was written for nobody to read. What Koha shows and when the name leaves was recorded on the oracle (`tools/koha-parity/interlibrary_labels.pl`), and `crates/elzevir-store/tests/interlibrary_requests/labels.rs` replays it with the two differences above and a third: when a request is marked as completed, Koha changes the name in memory and does not save it, so the old one is still read; here every step takes it off.
99. **The address of a branch** only for requests (Koha: `branchillemail`) is on the page of the registries, while the module is on. The messages of item 64 and the answers of the partners (item 70) go to it first, then to the address of the policy choice, and then to the e-mail of the branch, as in Koha. The recording of item 66 is now replayed whole.
100. **From Koha** come the list, the name of each request, and the address of each branch. The code of a name that left the list, which Koha does not show, is in the first comment (item 91). When the list does not fit the 20 lines, or one is over 200 characters, the report says which choice is to be written, and the requests keep their names. Koha may keep a name to some branches; here every branch has the whole list, for a name decides nothing and a request may change branch.

## 13. Batches of requests (pull request 12)

101. **A batch** joins requests that are followed together: the articles of one course, the books of one researcher, what one partner asked for in a letter. It has a name, a branch and a note. A request is in one batch or in none, and may enter and leave one in any state. A batch decides nothing: no step, limit or message looks at it.
102. **The name** has up to 100 characters, and no two batches have the same one, whatever the case, the accents and the spaces around it, as in Koha (`illbatches.name`), or the full stop at its end. Koha also takes an empty name, and cuts a longer one without saying so; here both are refused.
103. **Where it stands** is counted from its requests: how many wait for each thing, and how many ended. In Koha somebody writes it by hand (`illbatch_statuses`: new, in progress, completed, unknown, and those of the library), and the recording shows that it stays "new" when every request of the batch is completed. A status that says something else goes in the note.
104. **It names no person.** Koha keeps the patron of the batch, who is also the patron of each request of it. Here each request says who asked for it, and the batch does not, so that a person who is forgotten (item 28) leaves it when they leave the requests, and a batch may join requests of several.
105. **Filling it.** From the page of the batch, whoever handles requests pastes the works, one on each line, up to 100, for one patron or for one partner. The columns are those of a spreadsheet, or have a vertical bar between them. For a book: title, author, publisher, year, edition, ISBN. For a copy: title, author, journal or book, year, volume, issue, pages, ISSN. Only the title is needed. The requests are of the branch of the batch. The terms (item 77) are accepted once for all of them, and a limit (item 51) counts each line. It is all or nothing: a line that is not taken is named with its reason, and nothing is written.
    - In Koha the lines are identifiers, and each is looked up in a service that only a plugin brings. Koha itself has none, and then offers no batch at all. Here the works are described, as in the form of one request. Bringing the description from an identifier is of the catalog sources, and is left out of this card.
106. **On the pages.** The batches have a list of their own, from the queue, with the search by name. The page of a batch leads to the queue with its requests alone, by what they wait for. The queue and the page of a request say its batch, and there a request changes batch.
107. **Who.** Those who see and handle requests (item 26) see and handle batches, of the branches where the account works (item 27). A request of another branch that is in the batch is neither shown nor counted for who does not work there. A branch with batches is not deleted. In Koha the batch is then of no branch.
108. **Deleting a batch** leaves its requests, of no batch, as in Koha. The History of a batch has what was done to it, the requests that entered with it, and those put in or taken off.
109. **From Koha** come the batches (`illbatches`), with their numbers and their requests. A status other than the one of a new batch is in the note, by its name. The patron of the batch is on its requests, and does not come with it: the report counts the batches that had a patron and no request. One of no branch, or of a branch that did not come, takes the branch of its first request that came; with none, it is left out and counted. A name that is empty, or is another's here, gets the number of the batch.
110. What Koha does with the names, with the requests of a batch that goes, and with its status was recorded on the oracle (`tools/koha-parity/interlibrary_batches.pl`). `crates/elzevir-store/tests/interlibrary_requests/batches.rs` replays it with the differences above.

## 14. The reports, and what Koha does with the Item (pull request 13)

111. **The reports** are those of the [report studio](../operations/reports.md), section "Requests between libraries in a report": three ready ones, on the requests of a period, their totals, and what each partner answered, and three subjects from which the library makes its own.
112. **What Koha does with the Item** was recorded on the oracle, from the lending to the return (`tools/koha-parity/interlibrary_item.pl`, `crates/elzevir-domain/tests/data/koha-interlibrary-item-oracle.tsv`), and `crates/elzevir-store/tests/interlibrary_requests/koha_item.rs` compares every row:

    | | Koha | Here |
    |---|---|---|
    | When the Item is made | at the lending, from the page of the request | at the arrival, so the book is on the shelf of those that wait before anybody comes for it (item 31) |
    | Its barcode | `ILL-` and the number of the request, always | the same, proposed; or the label of the partner |
    | Its branches | the one the desk chose | that of the request, where it is picked up |
    | Its place on the shelves | the code of the branch, which names no place | none |
    | Its record | hidden from the public | the same, and nobody shows it (item 32) |
    | Too many loans, a debt over the limit, an ended enrolment, an Item not for loan, a day of return that has passed | the lending stops on the page of the request, and is made again at the desk | the desk's own checkout stops it, for the same reasons, with its confirmations and exceptions |
    | Used only in the library | the form offers a patron that stands for the use, and the checkout then refuses that patron | an on-site loan to who asked |
    | A record with two Items | refused | there is none: each arrival has a record of its own |
    | Returned, and lent again | yes | yes, to who asked |
    | Lent at the desk to another patron | yes, with nothing said | refused (item 35, DEV-0052) |
    | A hold of another patron | taken, and the book is kept for it at the return | refused, with the reason (item 38, DEV-0052) |
    | Returned at another branch | it stays there, and has to go home | the same |
    | Lost while lent | the request stays as lent | the same, until it is ended with the reason (item 40) |
    | Deleted from the catalog | refused while it is lent, possible after | refused: it leaves by its request (item 33) |
    | The request is finished | the Item and its record stay in the catalog | both go to the bin (item 39) |

113. **Why the book serves only who asked, with no choice for the library.** A partner lends a book for one request and until one day. Lent or held for somebody else, it stays past what was agreed, and the partner is not told. This is not a policy that a library may want for its own books; it is somebody else's book. Whoever else wants the title asks for it, and the partner decides.

## 15. Asking through the partner's own system: ISO 18626 (pull request 14)

ISO 18626 is the standard by which two library systems exchange requests, one message at a time over the web. Koha has the side that supplies. The side that asks is "to be done" there, and it is the one brought here first (ADR 0040, item 8). What the partner answers by its system arrives with pull request 15; until then its answer is kept by hand, as that of a partner asked by telephone.

114. **The system of a partner** has a page of its own, `/equipe/circulacao/parceiras/{partner}/sistema`, for who keeps the partners. It is all given or all blank:

     | Field | Rule |
     |---|---|
     | Address | where its system takes requests; `https` alone, with no login in it; at most 2,000 characters |
     | Our symbol, and its symbol | how each library is known, with the list it is from: `ISIL`, `ICOLC` or `DNUCNI`; at most 50 characters each. The symbol proposed for the partner is its code |
     | Account | the one the partner gave to this library; at most 80 characters |
     | Security code | the one the partner gave with it; at most 80 characters |
     | On the library's own network | off unless ticked, by the rule of the [servers records are copied from](../catalog/copy-cataloging.md) (items 22 and 22a) |

115. **Where the security code is.** In a file of its own in the folder `partner-codes` of the data folder, by the rules of the passwords of servers ([copy cataloging](../catalog/copy-cataloging.md), items 10a to 11c): the database has only the name of the file, drawn at random, and no backup, export, History, log, page or error has the code. The field is always blank, and blank keeps the one kept. It goes only to the address it was typed for, so another address asks for it again, as does a library restored from a backup.
116. **Taking the system off** erases the code. What was asked by it stays. A partner that is deleted loses it too.
117. **The page** `/{request}/pedir-pelo-sistema`, reached from the step "Ask a partner", is there while a partner can be asked and one of those that supply the kind has a system. It shows what goes, lists those partners each with a box, and has a note to them, of at most 1,000 characters. One that has not answered yet, or whose code is missing, is named apart with why it has no box. Asking by e-mail and by hand stay beside it. One chosen that cannot be asked stops all of them, before anything goes.
118. **What goes**, and nothing else:

     | In the message | From |
     |---|---|
     | `requestingAgencyRequestId` | the number of the request, a hyphen, and twelve characters drawn at random, one for each partner and each time it is asked |
     | `serviceType` | `Loan` or `Copy` |
     | `title`, `author`, `edition`, `publisher`, `publicationDate` | what was described |
     | `titleOfComponent`, `authorOfComponent`, `volume`, `issue`, `pagesRequested` | of a copy of a part: then `title` is what the part is in |
     | `bibliographicItemId` | the ISBN or the ISSN, when it is one |
     | `needBeforeDate` | the end of the day until when it is of use, in the time of the library |
     | `requestingAgencyInfo` | the name of the branch of the request |
     | `note` | what was typed |

     **It never has who asked**, nor the notes of the request: `patronInfo` is not written, and the page says so beside the note.
119. **What comes back** is read whatever the order of its elements, up to 64 KiB, in at most 20 seconds, with no address followed to another place:
     - **confirmed**: the partner is kept as asked by its system, on the day, with the number that went;
     - **refused**: nothing is kept, and the page gives the reason of the partner in words, with what it said. An answer that is not one of the standard, with a status from 300 to 499, is a refusal too: there is no system for requests at the address, and the page gives the status;
     - **not reached**: nothing went, and nothing is kept;
     - **no confirmation**: the message may have arrived, for the line fell after it went or any other answer came that is not one of the standard. Nothing is kept, and the page says to look with the partner before asking again.
     With several, each has its line. One confirmed that could not be kept, for the request was changed meanwhile, is said too, and the ones after it are not tried (item 69).
120. **History.** The page of the partner says that its system was given, changed or taken off, and whether the code changed, never the code. Asking by a system is a line of the request, with the partner.
121. **What Koha does** was recorded on the oracle (`tools/koha-parity/interlibrary_iso18626.pl`, `crates/elzevir-sources/tests/data/koha-iso18626-oracle.tsv`: 37 messages to it with its answers, and what it sends back), and `crates/elzevir-sources/tests/iso18626.rs` compares: what we write for the same request is the message Koha took, and each answer is read. What it showed:
     - Koha confirms with no number of its own, which comes only with its first message. Until then it refuses every action on the request, for it knows a request by its own number alone.
     - Koha takes the same number twice, as two requests. That is why each asking has a number of its own.
     - Koha refuses a request with the e-mail of the library in it, which the standard has. So it is not sent.
     - Koha takes any security code with an account it knows, right or wrong. This is a fault of Koha as supplier, and nothing here depends on it: we send the code, and what arrives here with pull request 15 is checked whole.
     - Koha installed from the packages of 26.05.06 answers no request at all: it looks for the description of the messages in a folder the packages do not make. The recording gives it that file. A library that asks such a partner reads that its system answered with an error.
122. **Not here, and why.** Costs offered, levels of service, formats, and copyright declarations of the standard are agreed between the libraries, and no field of a request has them; the note says what is special. A receiving side, by which partners would ask us through our system, is not planned: nobody asked for it, and a request of a partner is registered by hand (section 5).

## 16. What the partner answers by its system (pull request 15)

A partner asked by its system says there what it will do, and its system sends each change to an address of the library that asked. Kept by hand until here, these answers now arrive by themselves.

123. **The address** is `/iso18626` on the site of the OPAC, by `POST` alone. The page of the partner's system (item 114) shows it, for the library to give to the partner, and says that the library has to be reached from outside for an answer to arrive. With the module off, or with no partner that has a system, the address does not exist.
124. **Who may speak.** The message has no code of the partner in it: the standard has none for this direction. What proves where it comes from is the number the request went by (item 118), whose twelve characters drawn at random only that partner was given. A number we never gave is answered like any other we do not know, and nothing is kept. **The symbol in the message is not compared**, because Koha writes the fixed text `sup_agency_value` in its place, whatever the library. A message has at most 64 KiB, and an address that sent 30 wrong numbers waits, by the rule of the sign-in.
125. **What each message does.**

     | The partner says | Here |
     |---|---|
     | it will send it, or when it expects to; it was lent; the copy was sent | the step "the partner will send it", when that partner still waits to answer |
     | it cannot, or it could if asked in another way; it agrees to a cancellation | the step "the partner cannot", with the reason in words, when it had not refused yet |
     | it received the request; it does not agree to a cancellation; it wants the book back sooner; it is late; it was completed; or anything else | nothing moves |

     The step is the same that the staff would take, with the same rules, and **the system never does more than write down an answer**. It receives no book, ends no request, and changes no day: a day in the message is shown for a person to use. When the step does not fit any more, for the staff wrote the answer first or another partner had promised it, the message is only kept.
126. **What is kept** of each: which request and partner, when it arrived, what it says in the library's own words, the note of the partner (its first 1,000 characters), the day the book is due back, the day it is expected, and the label it has there. The table has none of the codes of the standard (ADR 0040, item 8): what the standard says and we have no word for is kept as "other news". The same message sent again, with the same moment and the same news, is confirmed and not repeated, and a request keeps at most 200.
127. **What the staff see.** The page of the request lists what each partner said, the last one first. The queue marks a request with news nobody saw, and a filter, there while a partner has a system, shows those alone; opening the page and pressing "Seen" takes the mark off, for a page may be opened by who does not handle requests. When the book arrives, the form proposes the day and the label the partner gave, to be read against the book.
128. **What goes back** is a confirmation of the standard: that it was received, or that it was not and why. A message that cannot be read, or of a kind we do not take, is refused as such.
129. **History and privacy.** The step has "the partner's system" as who did it. The note may name somebody, so forgetting the patron of a request empties the notes of its messages too.
130. **What Koha sends** is in the recording of item 121. Three things of it matter here, besides the fixed symbol: its elements come in any order; its moments have no time zone and a space in place of the `T`, and are read in the time of the library; and a retry with a day to try again never leaves Koha, because its own check refuses it.

## 17. What is told to the partner by its system (pull request 16)

A partner that was asked by its system waits to hear from here too: that its book came, that it is on its way back, or that it is no longer needed. Without that it sends what nobody wants, or counts as lost what is in the mail.

131. **What can be told**, each to a partner that was asked by its system and still has one, about the time it was asked:

     | What is told | When |
     |---|---|
     | it arrived | the book is here, or the copy was delivered, and it came from this partner |
     | it was sent back | the book went back to this partner, or the request was given up with the book here |
     | it is no longer needed | the request was given up, or it is with another partner, and this one did not refuse it |
     | where is it? | this partner still has to answer, or promised it and nothing arrived |

     Nothing is told to one that refused, or that said that the request ended there. Each is told once for each time it was asked, but the question may be asked again.
132. **With the step.** The forms of the arrival, of the way back, of the delivery of a copy and of giving up have a box, ticked, that names the partners that will be told. The step is written first, and what is told comes after it: a system that does not answer never holds back what the desk did. A request given up while the book is here has no box, for only a person knows where the book is; the page then offers it.
133. **By itself.** The page of the request has a button for each thing that can still be told, for who handles requests. What did not go with the step waits there. When the security code has to be typed again, the page says so in place of the button.
134. **What goes**: the two symbols, the account and the code (item 118), the number the request went by, the number the partner gave it, when there is one, and what is told. No text goes, and nothing about who asked.
135. **What comes back** is read as in item 119. Only what the partner confirmed is kept, on the day, and appears with what the partner said, in the order in which it happened. When it refuses, was not reached or did not confirm, the page says which, and the button stays: telling the same thing twice does no harm.
136. **Its answers** to a question or to "no longer needed" arrive by the address of section 16. One that agrees, and one that does not, are in the table of item 125.
137. **What Koha does** with each was recorded (item 121): it takes the four, and refuses every one before it gave its own number to the request, which comes with its first message, and once the request ended there. The page says so when it happens. It does not take the other actions of the standard: renewal, a notice in words, a loss, and forwarding to a third library. They are not here: each would be refused by the only system this was proved against, and a renewal is agreed with the partner and written with the day it wants the book back (item 37).

The ninth pull request was planned with what is in the eight that end here. Each is a subject of its own, and together they pass what can be reviewed at once. Nothing of this module is left to bring.
