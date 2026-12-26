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

## 3. What comes next

| Pull request | What it brings |
|---|---|
| 2 | The request, its states in both directions, and the queue of the staff |
| 3 | The temporary Item: received, lent up to the partner's date, returned, and sent back |
| 4 | Lending ours to a partner |
| 5 | The request in the portal, the notices, and the cost |
| 6 | The switch from Koha, the reports, and what Koha does with the Item compared rule by rule |
| 7 | ISO 18626, the side that asks |
