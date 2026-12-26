# Which branch supplies the rule

> Status: evolution roadmap item `R-03`, the six parts: the behavior recorded on Koha 26.05.06, the function that decides, and the loans, holds, returns, losses and renewals that follow it (items 2 to 11), by eleven choices under Administration ([policy choices](../operations/policy-choices.md), items 94, 96, 99, 102, 104 and 105). The same function says whose exception to a choice applies (item 14; policy choices, items 106 to 113). The switch from Koha is item 15.

## 1. Behavior

In a network the Item, its patron and the desk may be of three branches, each with its own [circulation rules](rules.md). The network chooses whose rules decide.

1. **One place.** `elzevir-domain::rule_branch` answers which branch supplies the rule. The desk, the OPAC, the API, SIP2 and the server's own jobs ask it, so none of them has an answer of its own. The rule found there goes on being resolved by `effective_rule`.
2. **The Item's branch** is the one it belongs to or the one it is at (Koha: `HomeOrHoldingBranch`). Koha's default, and Elzevir's, is where it is at.
3. **A loan** follows the Item's branch, the patron's or the desk's (Koha: `CircControl`; `ItemHomeLibrary` is the Item's branch of item 2, whatever its name says). The branch supplies the loan period, the limits, the renewals, the suspension and the calendar of each of them.
   - "The desk" is the branch of who is signed in. In the OPAC the session of a patron is at the patron's own branch, so a renewal there follows the patron's branch.
   - A job of the server has no desk: the Item's branch decides.
4. **The fine** of a loan follows the same choice, except that "the desk" is the branch that lent the Item, not the one that takes the return. The charge is recorded for the same branch.
5. **The limit of loans.** When the rule found is one of a branch, only the loans of that branch count: with the Item's branch, the loans whose Item is of it; with the patron's, all; with the desk's, the ones lent there. A rule for every branch counts every loan.
6. **A hold** follows the patron's branch or the one the Item belongs to, never the one it is at (Koha: `ReservesControlBranch`). The branch supplies who may hold, the limits, the fees, where it is picked up, whether the Item that comes back is caught, whether the patron may ask to cancel one that waits, and whether a loan of another Item of the title fills it. With the Item's branch, the limit counts the holds of Items that belong to it and those of any Item.
   - Whether the patron chooses the Item in the OPAC (`opacitemholds`) is always decided by the branch the Item belongs to, and whether an Item on the shelf may be held (`onshelfholds`) by the one it is at.
7. **Where a return is taken** (Koha: `AllowReturnToBranch`): at any branch, only at the one the Item belongs to, only at the one it is at, or at one of the two. A refusal names the branch to take the Item to; of the two, the one it belongs to. For an Item on loan, the one it is at is the one that lent it.
   - Nothing changes in a refused return: the loan goes on. The desk, the patron record and the page of transfers say the branch; a terminal gets it as the Item's destination, with alert `04` and "Checkin failed", as from Koha.
   - An Item somebody else has is not lent where its return is not taken, whatever is confirmed (Koha: `RETURN_IMPOSSIBLE`). Koha's transfer by hand sends such an Item and leaves the loan open; here the transfer is refused, as for a withdrawn Item ([transfers](transfers.md), item 3).
   - The operations of a desk without a connection already happened, so the rule stops none; the line says that it was gone past ([offline](offline.md), item 20).
8. **Where a returned Item goes** follows the rule `returnbranch` of the branch the Item belongs to, of the one it is at or of the desk (Koha: `CircControlReturnsBranch`). The transfer opens at once, or the desk is told where the Item goes and sends it with a button (Koha: `AutomaticItemReturn`). The button is for who may send Items by hand, and the transfer it opens is one sent by hand ([transfers](transfers.md), item 5).
9. **A lost Item.** The processing fee follows the Item's branch, the patron's or the desk's (Koha: `LostChargesControl`), and the charge is recorded for it. With "the desk" and no desk, only the rules for every branch apply and the charge has no branch. What is given back when it is found follows the desk, the branch it belongs to or the one it is at (Koha: `RefundLostOnReturnControl`). At a return the Item is already at the desk, so the last is the desk too.
   - The desk is the branch of the session that says the Item is lost or finds it, at every place where that is said: the desk, the page of the Item's status, a claim that it was returned, a change of many Items and both inventories. The daily run has none.
   - The credit that gives back a charge or forgives a fine is recorded for the desk, and for no branch when the daily run makes it.
10. **The branch a renewal is counted for**, when nobody at a desk makes it: none, the one the Item belongs to, the patron's or the one that lent it; and, by the API, the one of the account that asks (Koha: `OpacRenewalBranch`, `RESTAPIRenewalBranch`, which write `OPACRenew` and `APIRenew` where Elzevir records no branch). Koha comes with the branch that lent the Item for the OPAC and the one of the account for the API.
   - The session of the API is the patron's own, so the branch of its account is the patron's.
   - Only what counts by branch changes: the [reports](../operations/reports.md#circulation-movements-in-a-report). A renewal counted for no branch shows none there, and is read by who reads the reports of the branch that lent the Item. The rules of the renewal are those of item 3 either way, and who made it is always kept.
   - Koha's `none`, which leaves the branch empty, comes as no branch, since the channel is kept in any case.
   - The automatic run counts for the branch the Item is at.
11. **Branches kept apart** (Koha: `IndependentBranches`). The choice is the one that keeps the Items of each branch ([staff profiles](../operations/staff-profiles.md), item 42e). An Item is lent only at the branch of item 2, and a patron of a branch other than the desk's is confirmed first. A patron holds only Items that belong to the patron's branch, unless the network allows the others (Koha: `canreservefromotherbranches`, on, which decides nothing when branches are not kept apart).
   - An account that works at every branch lends every Item and confirms nothing, as Koha's superlibrarian. It does not pass the rule of holds, in Koha either.
   - Where such a hold is picked up: at the Item's branch, whatever the rules say, when the patron asks or the account works there; at any branch the rules allow, when the account works at every one; and nowhere, when it works elsewhere. Koha compares the branch of the session; Elzevir, the branches of the account, as for Items.
   - A terminal follows the account it signs in with. It asks nobody to confirm, so it does not lend to a patron of another branch, as Koha's does not.
   - An operation of a desk without a connection already happened: it is recorded, and the line says what it went past ([offline](offline.md), item 20).
   - A renewal is no new loan, so it is not stopped, and a hold that was there before the choice stays.
12. **One branch.** Every choice gives the same answer, so a library of one branch sees no difference.
13. **A change of choice** decides from then on. A loan already made keeps its due date.
14. **A choice with a value of the branch's own**, as the debt limit at the checkout and the closed days of fines and suspensions, takes the value of the branch that supplies the rules of the operation ([policy choices](../operations/policy-choices.md), item 109).
15. **The switch from Koha** saves the eleven preferences as the choices of items 2 to 11, their defaults included, and `IndependentBranches` as the one of item 11. The debt limit that Koha keeps in a patron category becomes an exception of that category (policy choices, item 113).

## 2. Origin in Koha

- `C4::Circulation::_GetCircControlBranch`, `AddIssue`, `AddRenewal`, `GetRenewCount`, `TooMany`, `CanBookBeIssued`, `CanBookBeReturned`, `AddReturn`, `_CalculateAndUpdateFine`, `_calculate_new_debar_dt`.
- `C4::Accounts::chargelostitem`; `Koha::CirculationRules::get_return_branch_policy` and `get_lostreturn_policy`; `Koha::Item::renewal_branchcode`.
- `C4::Reserves::CanItemBeReserved` and `CheckReserves`; `Koha::Policy::Holds::holds_control_library`; `Koha::Item::holds_fee`; `Koha::CirculationRules::get_opacitemholds_policy` and `get_onshelfholds_policy`.

## 3. Parity

`exigida`. `tools/koha-parity/which_branch_rules.pl` recorded 422 cases on the oracle (Koha 26.05.06, 2026-12-25) in `crates/elzevir-domain/tests/data/koha-which-branch-rules-oracle.tsv`: a fictional Item that belongs to one branch and is at a second, a patron of a third, a desk at a fourth, and a loan made at a fifth, with a value of its own for each rule in each branch, so the answer names the branch it came from. Every value of the eleven preferences is there. `crates/elzevir-domain/src/rule_branch_oracle.rs` replays them, except the 14 of `opacitemholds`, `onshelfholds` and branches kept apart, which the tests of the store replay or cover. `crates/elzevir-store/tests/checkout_policy_choices/rule_branches.rs` replays the ones of loans through the store, under the six values of the two choices: the limit, the due date, the renewal at the desk, in the OPAC and by a job, the renewals left, the fine of the daily run with its branch, and the suspension. `rule_branches_of_holds.rs`, beside it, replays the ones of holds under both values: who may hold, the limits, what counts in them, the return and the fee. The pickup and the request to cancel, which the recording does not have, are tested there by reading `Koha::Item::pickup_locations` and `Koha::Hold::cancellation_requestable_from_opac`. `rule_branches_of_returns.rs` replays the 42 of returns: where one is taken, under the four values, and where the Item goes, under the three branches that may decide, at once or by the desk. The checkout of an Item somebody else has, which the recording does not have, is tested there by reading `CanBookBeIssued`. `rule_branches_of_losses.rs` replays the 27 of losses: the fee and the branch of the two charges, at a desk and by the daily run, and what is given back when the Item is found. `rule_branches_of_renewals.rs` replays 9 of the 11 of renewals; the other two are Koha's `none`. `rule_branches_apart.rs` replays the 10 of branches kept apart: the loan at three desks under both values of `HomeOrHoldingBranch`, and the hold under the four pairs of values, asked by the patron, by an account of some branches and by one of every branch. The patron to confirm and the pickup, which the recording does not have, are tested there by reading `CanBookBeIssued` and `Koha::Item::pickup_locations`.

## 4. Edge cases

1. A rule that exists only at a branch that does not decide is ignored, and the one for every branch applies ([rules](rules.md), item 3).
2. The desk that takes a late return does not change the branch of the fine.
3. A renewal by a job of the server with "the desk" chosen follows the Item's branch, while the charge of a loss in the same case has no branch.

4. The recording of the suspension asked with the Item still away. In a return the Item is at the desk by then, so "where it is" is the desk's branch, in Koha as in Elzevir.
5. The due date shown before an Item is read is the one of an Item of the desk's branch.

## 5. Deviations

None recorded.
