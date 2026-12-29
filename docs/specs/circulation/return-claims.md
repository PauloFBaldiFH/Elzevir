# Return claims: "I already returned it" (v0)

> Status: v0, evolution roadmap item `W3-19` ([doc 03](../../architecture/03-reconstruction-strategy.md)). Based on Koha 26.05.06. Base: [lost Items](lost-items.md), [account](account.md), [check-in](check-in.md), [checkout](checkout.md), [inventory](../catalog/inventory.md). Part 1: the recording on the oracle and the decisions, in the domain. Part 2: the record of a claim, and the commands. Part 3: the screens. Part 4: the term, the warning and the keeping of claims. Part 5: the books to look for. Part 6: the lost status of a loss paid ([lost items](lost-items.md), item 20). Part 7: an Item of the holds-to-pull list not on the shelf ([holds to pull](holds-to-pull.md), item 10). Part 8: the switch from Koha. Criterion: **the whole cycle in both outcomes, with the right account in each, against a recorded scenario; the inventory settles the claim when it sees the Item**.

A patron says a book on loan was already returned, and it is not on the shelf. Either the library made a mistake at the desk and the book is somewhere in the building, or the book is lost. Until that is known, going on charging the patron is unfair, and forgetting the book loses it. A **claim** keeps the question open, with who said it and when, until the book is found or given up.

## 1. Behavior

### Claiming (part 2)

1. A claim is about one **loan**: its patron and its Item. It keeps the moment, the account that recorded it, and a note of up to 1,000 characters. A loan has at most one claim: a second is refused, saying the day of the first (Koha: the unique key `item_issue`). One withdrawn as a mistake (item 14) does not count.
2. **The loan stays open**, on the patron's record, as in Koha, whose `MarkLostItemsAsReturned` does not hold `claim_returned` by default. This is kept fixed: Koha ends the loan there when a library asks, and then nobody can be charged if the book is never found (recorded case "claimed, loan ended, then lost").
3. **The Item gets the lost status of claims**, a number the library chooses (Koha: `ClaimReturnedLostValue`), unless it already has a lost status, which is kept. With none chosen it gets 1, so claims work in a new library; Koha offers no claims until a number is chosen. That takes it out of what looks for books on loan: the OPAC shows it unavailable, and overdue notices and daily fines pass over it. The run that declares long overdue Items lost passes over it too while the claim is open: the claim has a term of its own (item 12).
4. **The fine stops at the claim.** Nothing is added for the days after it: the daily run passes over a lost Item, and a check-in does not calculate the fine of one. What the last run had posted stays owed. A loan already late when it is claimed and never reached by the daily run owes no fine.
5. **The charge for the loss** follows the library's choice: never at the claim, always, or asked each time (Koha's default). When charged, the fine posted so far becomes `LOST`, and the patron is charged the processing fee and the replacement price, as in lost-items.md, item 4, never twice for the same loan. The library's choices about a lost Item (lost-items.md, item 4: whether it charges, and whether it forgives the fine) hold here too, as in Koha, whose `claim_returned` calls `LostItem`. The loan stays open here too.
6. **Paying the charge ends the loan** when nothing of the `LOST` debit is left to pay, whether by payment or write-off (Koha: `onpayment` in `MarkLostItemsAsReturned`). The claim stays open: the book is still looked for. A loan that ends so, or when the Item is found, may end the restriction of an overdue notice, as a return does (notices.md, item 17a).
7. **An earlier charge for the loss** on the same loan can be given back when claiming, by the rules and the terms of a finding (lost-items.md, items 10 to 16), without the Item being found.

### The two outcomes (part 2)

8. **Found.** The claim is settled by itself, in the patron's favor, when the Item is checked in at any desk, lent again, seen by an inventory, or has its lost status taken off at the Item's page or in a batch. An Item still on loan to the patron is checked in before it is lent to another, as always ([checkout](checkout.md), item 29). The loan ends, the lost status goes back to 0, and the charges of the loss are given back as lost-items.md, items 10 to 14 say. A fine posted before the claim stays owed. Koha settles by itself only when a preference names a resolution; without one, it asks the staff. Here there is nothing to ask: the book is in hand.
9. **An inventory that sees the Item** settles the claim even when it was told not to check in what is on loan: a claimed book standing on the shelf is the proof the patron was right.
10. **Brought by the patron.** The same check-in happens when the patron finds the book at home. The staff can then say so on the claim, which changes only its outcome, for the count of item 15; the account is the same (Koha ships two resolutions, "Returned by patron" and "Found in library").
11. **Lost.** The staff give the book up, on the claim, where they choose the lost status the Item gets, or at the Item's page or in a batch, by giving it another one. The claim becomes lost, the loan ends, and the patron is charged as in lost-items.md, item 4, unless the claim had already charged them, or the library chose not to charge for a claimed book. A fine posted before becomes `LOST`.
12. **The term.** The library may choose a number of days after which an open claim becomes lost by itself, in the hourly run, as in item 11. With none, a claim stays open until somebody settles it. Koha has no such term. The Item gets the lost status 1, and each claim is given up by its own command, so the History of the patron and of the Item tell it. A claim settled between the run's reading and the command is left as it is, and one about an Item deleted since waits for the staff.
13. A book found after its claim became lost is found as any lost Item, and the charges are given back. The claim keeps its outcome, and gets the day the Item was found.
14. **Withdrawn.** A claim recorded by mistake is withdrawn: the lost status the claim gave goes back to 0, a charge it made is given back whole, whatever the rules of a finding say, and only its own: an earlier loan's charge for the same Item stays as it is. A fine it forgave is owed again, and the loan goes on, with its fine counted from the due date as if there had been no claim (Koha: deleting the claim, which leaves the status and the charge behind).

### Counting (parts 3 and 4)

15. The patron record says how many claims the patron has made, and warns above a number the library chooses (Koha: `ClaimReturnedWarningThreshold`, every claim counted whatever its outcome; blank warns at the first). Claims withdrawn do not count. The warning stops nothing. It stands with the patron's situation, at the top of the record, and leads to the claims.
16. Settled claims may be erased after a number of days the library chooses, by the hourly run (Koha: `CleanUpDatabaseReturnClaims`, which waits for `cleanup_database.pl --return-claims`; blank keeps them). An erased claim no longer counts for the warning, as in Koha.

### Koha's account in both outcomes (part 1)

17. `tools/koha-parity/return_claims.pl` runs Koha's own `Koha::Checkout::claim_returned`, `LostItem`, `AddReturn` and `AddIssue` over cases with a fictional patron and Item, in a transaction rolled back, and prints after each step the lost status, the loan, the claim, the suspension and the lines of the account. The recording is `crates/elzevir-domain/tests/data/koha-return-claims-oracle.tsv`.
18. It shows, besides the items above, that a **suspension** for lateness (`finedays`) does not stop at the claim: a loan due 8 days ago, claimed at 5 and found at 8, stops its fine at 5 days and suspends for 8. Here it suspends for 5: **the days late stop counting at the claim**, for the suspension as for the fine (Paulo, 2026-12-23; DEV-0025). The suspension still starts on the day of the check-in, and a loan claimed before it was due suspends nobody. A claim withdrawn does not count (item 14). The reason of the suspension says the day of the claim ([suspension](suspension.md), items 25, 28 and 29).

### Choices, privacy and permission (part 2)

19. Five choices of the library, in the group "Returns the patron claims" of the [policy choices](../operations/policy-choices.md): `circulation.return_claims.claim_returned_charge_fee` (Koha: `ClaimReturnedChargeFee`; `ask`, `charge` or `no_charge`, item 5) and `claim_returned_lost_value` (Koha: `ClaimReturnedLostValue`, item 3), and, since part 4, `claim_returned_term_days` (no Koha origin, item 12), `claim_returned_warning_threshold` (Koha: `ClaimReturnedWarningThreshold`, item 15) and `clean_up_return_claims_days` (Koha: `CleanUpDatabaseReturnClaims`, item 16). The term and the days kept say, before they are saved, how many claims the next run gives up or erases.
20. Making and settling a claim need the permission to operate the desk (Koha: `circulate_remaining_permissions`). Both show in the History of the patron and of the Item, without the note.
21. A claim is personal data of the patron: it is in the copy of their data, it moves with the record kept by a merge, and a record with claims is not deleted as one made by mistake. Anonymizing the patron erases the notes, here and in the audit log, and leaves the claims without a name ([lgpd](lgpd.md)).

### At the desk (part 3)

22. The page **Returns the patron claims**, `/equipe/leitores/{id}/alegacoes`, is reached from each loan on the patron record, with the book of that loan already chosen. It lists the claims, newest first, with the day, the note, the outcome and its day, and records new ones. Opening it is logged as opening the record is.
23. **Recording a claim** takes the loan and a note. The form asks whether to charge for the loss only when the library's choice is to ask, and says so when it always charges, or when the library does not charge for lost Items at all. It offers to give back an earlier charge only when a loan on the list has one. A refusal keeps what was typed.
24. **Settling one** offers only what still applies: an open claim may be given up, choosing the lost status the Item gets, or withdrawn while the loan is open; one found may be said to have been brought by the patron. The lost statuses offered are the ones the library named, without the one that means "claimed", unless there is no other. To say the book was found there is no button: checking it in does it.
25. **On the record**, a loan with an open claim says so where the others offer the link, and a line says how many claims the patron made and how many are open. Withdrawn ones do not count (item 15).
26. After a change the browser goes back to the page's address, which says once what was done and what was charged, forgiven or given back, so a reload repeats nothing ([barcode-scan](../catalog/barcode-scan.md), item 31).

### Looking for the book (part 5)

27. `GET /equipe/circulacao/alegacoes` lists the Items of the open claims, so that somebody walks the shelves with it. It is of the session's active branch, by the branch each Item should be at, and an institution without branches lists everything. A claim on a loan that ended by payment is on it while it is open (item 5): the book is still looked for. One settled leaves the list, and so does one whose Item was deleted.
28. The order is that of the shelves: shelving location by name, then call number by the contract of [shelf order](../catalog/shelf-order.md), read as Dewey as in the inventory (Koha has no such list). What the scheme does not place comes after what it does, and an Item with no location or no call number comes last. Fifty rows a page, with the total.
29. It shows the location, the call number, the title, the barcode, which opens the Item's status page for staff who may use it, and the day of the claim. **No patron**, neither name nor link, and not the note, which may name somebody. It needs the permission to operate the desk. The Circulation hub counts it at the active branch and leads to it.

### The switch from Koha (part 8)

30. `elzevir migrate-koha` brings the **open claims** (`return_claims` without `resolution`), after the loans, each on the loan its `issue_id` names, with its moment (`created_on`, a `TIMESTAMP`, read as UTC) and its note, cut at 1,000 characters. The account that recorded it stays behind. Settled claims are history that stays in Koha, counted by the [list of what does not come](../migration/koha-left-behind.md), so the warning of item 15 counts the ones brought and those made since.
31. A claim whose **loan is not open** is left out, by its number and with that reason: in Koha it is one whose Item was checked in without anybody settling it, or whose loan ended at the claim (item 2). The lost status and the account come with the Item and the patron. The report counts the claims brought, those a former run had brought, those left out and the notes cut; it names no patron.
32. What the claim did in Koha is read from the account, because `return_claims` does not say it. A `LOST` line on the loan at the moment of the claim or after it means the claim charged for the loss. One before it means the Item was lost already, so its status was not given by the claim. Otherwise the lost status the Item brings is the one the claim gave. Withdrawing the claim (item 14) undoes what it did.

## 2. Edge cases

1. The same loan claimed twice: refused, and nothing is charged (item 1).
2. An Item already lost, by the long overdue run, when it is claimed: the status is kept, and the claim opened.
3. A claim that charges a loan already charged for the loss: nothing is charged again.
4. An Item claimed on two loans, one after the other: two claims, each settled by its own finding.
5. A charge paid, and the book found: the patron is in credit for what was paid, or not, as the rule `lostreturn` says. A charge written off gives nothing back.
6. The rule `lostreturn` as `charge`: the fine stopped by the claim goes on up to the day the book was found, in the same line (Koha opens a new one beside it: DEV-0062).
7. An Item deleted while its claim is open, after the charge was paid: the claim is still given up, and touches nothing else.
8. Two desks settle the same claim: the second is refused, saying it was settled meanwhile.

## 3. Origin in Koha

- `Koha::Checkout::claim_returned`, `Koha::Checkouts::ReturnClaim` (`resolve`) and the `return_claims` table; `Koha::REST::V1::ReturnClaims`.
- `C4::Circulation::AddReturn` (`ReturnClaims`, `ClaimAutoResolved`), `LostItem` with `claim_returned`; `circ/circulation.pl` (the claim settled at a checkout); `Koha::Account::Line::apply` (`onpayment`); `misc/cronjobs/fines.pl`; `misc/cronjobs/cleanup_database.pl` (`--return-claims`).
- Preferences: `ClaimReturnedLostValue`, `ClaimReturnedChargeFee`, `ClaimReturnedWarningThreshold`, `AutoClaimReturnStatusOnCheckin`, `AutoClaimReturnStatusOnCheckout`, `CleanUpDatabaseReturnClaims`.

## 4. Parity

`required` for the account and the suspension (items 4 to 8, 11, 13 and 18). Evidence so far, in the domain: `crates/elzevir-domain/src/return_claim_oracle.rs` reads the recording and compares what a claim does to the Item and what it charges, what never changes while a claim is open, and what a finding gives back. `crates/elzevir-store/tests/return_claims.rs` replays the recording through the store's commands, twice, giving the book up on the claim and at the Item's page: after each of 89 steps of 27 cases, the lost status, the loan, the suspension, what is owed, the credit waiting and every line of the account are the ones Koha left, but for the check-in of two cases, DEV-0062 and DEV-0063. The 9 cases left out end the loan at the claim (5, item 2), give a new lost status once paid (2), or settle the claim without the Item (2), which has no counterpart here.

`free` for the outcomes, the term, the counting and the screens.

## 5. Deviations

In the account, the ones of a lost Item: the processing fee is charged once ([DEV-0061](../../known-deviations.md)) and the rule `charge` keeps one fine (DEV-0062), and what a finding gives back is in [lost items](lost-items.md), items 11 to 16. The suspension stops at the claim (item 18): [DEV-0025](../../known-deviations.md).

## 6. Out of this version

- Claims made by the patron on the OPAC: Koha has none.
- Ending the loan at the claim (item 2).
