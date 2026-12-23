# Return claims: "I already returned it" (v0)

> Status: v0, evolution roadmap item `W3-19` ([doc 03](../../architecture/03-reconstruction-strategy.md)). Based on Koha 26.05.06. Base: [lost Items](lost-items.md), [account](account.md), [check-in](check-in.md), [checkout](checkout.md), [inventory](../catalog/inventory.md). Part 1: the recording on the oracle and the decisions, in the domain. Part 2: the record of a claim, and the commands. Part 3: the screens. Part 4: the switch from Koha. Criterion: **the whole cycle in both outcomes, with the right account in each, against a recorded scenario; the inventory settles the claim when it sees the Item**.

A patron says a book on loan was already returned, and it is not on the shelf. Either the library made a mistake at the desk and the book is somewhere in the building, or the book is lost. Until that is known, going on charging the patron is unfair, and forgetting the book loses it. A **claim** keeps the question open, with who said it and when, until the book is found or given up.

## 1. Behavior

### Claiming (part 2)

1. A claim is about one **loan**: its patron and its Item. It keeps the moment, the account that recorded it, and a note of up to 1,000 characters. A loan has at most one claim, whatever became of it: a second is refused, saying the day of the first (Koha: the unique key `item_issue`).
2. **The loan stays open**, on the patron's record, as in Koha, whose `MarkLostItemsAsReturned` does not hold `claim_returned` by default. This is kept fixed: Koha ends the loan there when a library asks, and then nobody can be charged if the book is never found (recorded case "claimed, loan ended, then lost").
3. **The Item gets the lost status of claims**, a number the library chooses, unless it already has a lost status, which is kept. That takes it out of what looks for books on loan: the OPAC shows it unavailable, and overdue notices and daily fines pass over it.
4. **The fine stops at the claim.** Nothing is added for the days after it: the daily run passes over a lost Item, and a check-in does not calculate the fine of one. What the last run had posted stays owed. A loan already late when it is claimed and never reached by the daily run owes no fine.
5. **The charge for the loss** follows the library's choice: never at the claim, always, or asked each time (Koha's default). When charged, the fine posted so far becomes `LOST`, and the patron is charged the processing fee and the replacement price, as in lost-items.md, item 4, never twice for the same loan. The loan stays open here too.
6. **Paying the charge ends the loan** when nothing of the `LOST` debit is left to pay, whether by payment or write-off (Koha: `onpayment` in `MarkLostItemsAsReturned`). The claim stays open: the book is still looked for.
7. **An earlier charge for the loss** on the same loan can be given back when claiming, by the rules of a finding (lost-items.md, items 10 to 14), without the Item being found.

### The two outcomes (part 2)

8. **Found.** The claim is settled by itself, in the patron's favor, when the Item is checked in at any desk, lent to somebody else, or seen by an inventory. The loan ends, the lost status goes back to 0, and the charges of the loss are given back as lost-items.md, items 10 to 14 say. A fine posted before the claim stays owed. Koha settles by itself only when a preference names a resolution; without one, it asks the staff. Here there is nothing to ask: the book is in hand.
9. **An inventory that sees the Item** settles the claim even when it was told not to check in what is on loan: a claimed book standing on the shelf is the proof the patron was right.
10. **Brought by the patron.** The same check-in happens when the patron finds the book at home. The staff can then say so on the claim, which changes only its outcome, for the count of item 15; the account is the same (Koha ships two resolutions, "Returned by patron" and "Found in library").
11. **Lost.** The staff give the book up, and the claim becomes lost. The Item gets the library's lost status, the loan ends, and the patron is charged as in lost-items.md, item 4, unless the claim had already charged them, or the library chose not to charge for a claimed book. A fine posted before becomes `LOST`.
12. **The term.** The library may choose a number of days after which an open claim becomes lost by itself, in the hourly run, as in item 11. With none, a claim stays open until somebody settles it. Koha has no such term.
13. A book found after its claim became lost is found as any lost Item, and the charges are given back. The claim keeps its outcome, and gets the day the Item was found.
14. **Withdrawn.** A claim recorded by mistake is withdrawn: the lost status the claim gave goes back to 0, a charge it made is given back, and the loan goes on, with its fine counted from the due date as if there had been no claim (Koha: deleting the claim, which leaves the status and the charge behind).

### Counting (parts 2 and 3)

15. The patron record says how many claims the patron has made, and warns above a number the library chooses (Koha: `ClaimReturnedWarningThreshold`, every claim counted whatever its outcome; blank warns at the first). Claims withdrawn do not count. The warning stops nothing.
16. Settled claims may be erased after a number of days the library chooses (Koha: `CleanUpDatabaseReturnClaims`; blank keeps them).

### Koha's account in both outcomes (part 1)

17. `tools/koha-parity/return_claims.pl` runs Koha's own `Koha::Checkout::claim_returned`, `LostItem`, `AddReturn` and `AddIssue` over cases with a fictional patron and Item, in a transaction rolled back, and prints after each step the lost status, the loan, the claim, the suspension and the lines of the account. The recording is `crates/elzevir-domain/tests/data/koha-return-claims-oracle.tsv`.
18. It shows, besides the items above, that a **suspension** for lateness (`finedays`) does not stop at the claim: a loan due 8 days ago, claimed at 5 and found at 8, stops its fine at 5 days and suspends for 8. See section 5.

## 2. Edge cases

1. The same loan claimed twice: refused, and nothing is charged (item 1).
2. An Item already lost, by the long overdue run, when it is claimed: the status is kept, and the claim opened.
3. A claim that charges a loan already charged for the loss: nothing is charged again.
4. An Item claimed on two loans, one after the other: two claims, each settled by its own finding.
5. A charge paid, and the book found: the patron is in credit for what was paid, or not, as the rule `lostreturn` says. A charge written off gives nothing back.
6. The rule `lostreturn` as `charge`: the fine is calculated up to the day the book was found, in a new line beside the one stopped by the claim, as Koha does.

## 3. Origin in Koha

- `Koha::Checkout::claim_returned`, `Koha::Checkouts::ReturnClaim` (`resolve`) and the `return_claims` table; `Koha::REST::V1::ReturnClaims`.
- `C4::Circulation::AddReturn` (`ReturnClaims`, `ClaimAutoResolved`), `LostItem` with `claim_returned`; `circ/circulation.pl` (the claim settled at a checkout); `Koha::Account::Line::apply` (`onpayment`); `misc/cronjobs/fines.pl`; `misc/cronjobs/cleanup_database.pl` (`--return-claims`).
- Preferences: `ClaimReturnedLostValue`, `ClaimReturnedChargeFee`, `ClaimReturnedWarningThreshold`, `AutoClaimReturnStatusOnCheckin`, `AutoClaimReturnStatusOnCheckout`, `CleanUpDatabaseReturnClaims`.

## 4. Parity

`required` for the account and the suspension (items 4 to 8, 11, 13 and 18). Evidence so far, in the domain: `crates/elzevir-domain/src/return_claim_oracle.rs` reads the recording and compares what a claim does to the Item and what it charges, what never changes while a claim is open, and what a finding gives back. The account itself, through the store's commands, is compared in part 2.

`free` for the outcomes, the term, the counting and the screens.

## 5. Deviations

None in part 1. Paulo decided on 2026-12-23 that the suspension stops at the claim too, as the fine does; until that part is delivered, Koha's answer holds.

## 6. Out of this version

- Claims made by the patron on the OPAC: Koha has none.
- Ending the loan at the claim (item 2).
