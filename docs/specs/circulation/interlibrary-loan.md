# Interlibrary loan

> Status: v0, evolution roadmap item `W6-03` ([doc 03](../../architecture/03-reconstruction-strategy.md)), in seven pull requests. Decision: [ADR 0040](../../adr/0040-interlibrary-loan.md). Study: [Koha modules left out of the roadmap](../../architecture/koha-modules-study.md), section 3. Based on Koha 26.05.06 `Koha/ILL/*` and `C4/Circulation.pm`.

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
    | Ask a partner | approved → sent | not there |
    | The partner will send it | sent → promised | not there |
    | The partner cannot, with the reason | sent, promised → approved, to ask another | not there |
    | Our book was sent (loans only) | not there | approved → at the partner |
    | It came back, by the check-in desk alone | not there | at the partner → came back |
    | The partner will not give it back, with the reason | not there | at the partner → cancelled |
    | The copy was delivered (copies only) | sent, promised → delivered | approved → delivered |
    | Cancel, with the reason | any open → cancelled | asked, approved → cancelled |
    | Take up again | refused, cancelled → approved | refused, cancelled → asked |

    The arrival of the book, its loan, and its way back are in section 4; a book of ours that goes to a partner, in section 5. Koha lets a request be marked as completed from almost any state, and deletes one; here nothing that was asked disappears, and a cancelled one says why.
20. **A request the staff writes for a patron starts approved**, for whoever writes it is who decides. One a partner makes starts as asked. The request of a patron in the portal, in pull request 5, starts as asked too.
21. **Asking a partner** takes one in use that supplies that kind, and may say the number the partner gave the request. **Each time is kept**, with its day, its answer and the reason, so the page says who was already asked and how long each took. The same partner may be asked again.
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

**Not in Koha, or not the same.** Koha has one graph for both kinds, a cost in text, and one permission. Statuses named by the library, batches, and the cost come with pull requests 5 and 6.

## 4. The book that arrives (pull request 3)

31. **Receiving** is the step of a loan we asked for that was sent or promised. The desk says the barcode, proposed as `ILL-` and the number of the request, as in Koha, or the partner's own label; the circulation policy; the day the partner wants it back, proposed from the partner's days of loan; and the partner's number. A barcode another Item has is refused with the title that has it. A copy is never received: it is delivered.
32. **What is created**, in the same command: an ordinary Work, Instance and Item from what was described, at the branch of the request, which is also its home. The record is hidden from the public from the first moment and is not on the list of the cataloger. Nobody shows it to the public, not even from the record's form. A number that is no ISBN stays on the request alone.
33. **It is not ours**, so the record is in no export of the catalog, protocol, or list of what is missing in a record; the inventory does not expect the Item on a shelf; and a report of Items, Instances or Works does not count it, while one of loans counts its loans. A report that lists the Items under something else, such as those of a branch, still counts it. No import, order or copied record is taken for it by its numbers or its title. The staff find it by its barcode and by its title, and its fields in the catalog, the return page and the request say whose it is. **It is not mixed with ours**: the record is not merged, neither the Item nor the record moves to another, nothing of ours moves to it, and the catalog does not delete them, each time with the reason. It leaves by its request alone.
34. **Where the book is** follows from its loans, and is never written twice: at the library, waiting for the patron; with the patron, until a day; or back, to be sent. So a return can only change the request of the Item returned, a checkout that is undone undoes itself here too, and the queue has three more steps, "to hand to the patron", "with the patron" and "to send back". A book whose patron is no longer there is one to send back. Koha marks the first request of the record (item 3).
35. **Lending** is the ordinary checkout, with every rule of the desk, and only to the patron who asked: another one is refused, with nothing said of who asked. **The loan is due on the day the partner wants it back**, at 23:59, whatever the policy says and whatever date the desk chose, as in Koha (item 1). A day that has passed asks to be confirmed, which Koha does not do. With no day, the policy decides.
36. **Renewing never goes past that day.** A renewal that would is cut to it, and one that would gain nothing is refused with the day, at the desk, in the portal, by SIP2, and in the automatic renewal. It is a deviation from Koha (item 2, DEV-0049), where the book would be late at the partner with nobody told.
37. **The partner gives more time**, or asks for it sooner: the day is changed on the request, with the History saying from which to which. A loan under way keeps its due date until it is renewed, and the page says so.
38. **At the return**, the desk is told to send the book back, and to whom. A hold does not keep it. Read before the patron took it, the page says for which request it came.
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

**Not in Koha, or not the same.** Koha lends to a partner as to a patron, so the book counts in the loans of a card nobody holds, receives the notices of a reader, and can be blocked by their limits. Here none of this exists, and the day is of each request, not of a policy. What a partner had is not yet in the reports of loans, and no cost is charged: these come with pull requests 5 and 6.

## 6. What comes next

| Pull request | What it brings |
|---|---|
| 5 | The request in the portal with who may ask and how many, what the library already has, the notices, and the cost |
| 6 | Batches, statuses named by the library, the switch from Koha, the reports, and what Koha does with the Item compared rule by rule |
| 7 | ISO 18626, the side that asks |
