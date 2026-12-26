# Which branch supplies the rule

> Status: evolution roadmap item `R-03`, parts 1 to 3 of 6: the behavior recorded on Koha 26.05.06, the function that decides, and the loans and holds that follow it (items 2 to 6), by three choices under Administration ([policy choices](../operations/policy-choices.md), items 94 and 96). Returns, losses and the exceptions by level come in the next parts.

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
7. **Where a return is taken** (Koha: `AllowReturnToBranch`): at any branch, only at the one the Item belongs to, only at the one it is at, or at one of the two. A refusal names the branch to take the Item to; of the two, the one it belongs to.
8. **Where a returned Item goes** follows the rule `returnbranch` of the branch the Item belongs to, of the one it is at or of the desk (Koha: `CircControlReturnsBranch`). The transfer opens at once, or the desk is asked first (Koha: `AutomaticItemReturn`).
9. **A lost Item.** The processing fee follows the Item's branch, the patron's or the desk's (Koha: `LostChargesControl`), and the charge is recorded for it. With "the desk" and no desk, only the rules for every branch apply and the charge has no branch. What is given back when it is found follows the desk, the branch it belongs to or the one it is at (Koha: `RefundLostOnReturnControl`).
10. **The branch a renewal is counted for**, when nobody at a desk makes it: none, the one the Item belongs to, the patron's or the one that lent it; and, by the API, the one of the account that asks (Koha: `OpacRenewalBranch`, `RESTAPIRenewalBranch`, which write `OPACRenew` and `APIRenew` where Elzevir records no branch).
11. **Branches kept apart** (Koha: `IndependentBranches`). An Item is lent only at the branch of item 2. A patron holds only Items that belong to the patron's branch, unless the network allows the others (Koha: `canreservefromotherbranches`, which decides nothing when branches are not kept apart).
12. **One branch.** Every choice gives the same answer, so a library of one branch sees no difference.
13. **A change of choice** decides from then on. A loan already made keeps its due date.

Until the later parts, the store follows Koha's defaults in items 7 to 11: the branch the Item is at for losses, the one the Item belongs to for where a return goes, the desk's for what is given back, and any branch takes a return.

## 2. Origin in Koha

- `C4::Circulation::_GetCircControlBranch`, `AddIssue`, `AddRenewal`, `GetRenewCount`, `TooMany`, `CanBookBeIssued`, `CanBookBeReturned`, `AddReturn`, `_CalculateAndUpdateFine`, `_calculate_new_debar_dt`.
- `C4::Accounts::chargelostitem`; `Koha::CirculationRules::get_return_branch_policy` and `get_lostreturn_policy`; `Koha::Item::renewal_branchcode`.
- `C4::Reserves::CanItemBeReserved` and `CheckReserves`; `Koha::Policy::Holds::holds_control_library`; `Koha::Item::holds_fee`; `Koha::CirculationRules::get_opacitemholds_policy` and `get_onshelfholds_policy`.

## 3. Parity

`exigida`. `tools/koha-parity/which_branch_rules.pl` recorded 422 cases on the oracle (Koha 26.05.06, 2026-12-25) in `crates/elzevir-domain/tests/data/koha-which-branch-rules-oracle.tsv`: a fictional Item that belongs to one branch and is at a second, a patron of a third, a desk at a fourth, and a loan made at a fifth, with a value of its own for each rule in each branch, so the answer names the branch it came from. Every value of the eleven preferences is there. `crates/elzevir-domain/src/rule_branch_oracle.rs` replays them, except the 14 of `opacitemholds`, `onshelfholds` and branches kept apart, which wait for the part that gives them effect. `crates/elzevir-store/tests/checkout_policy_choices/rule_branches.rs` replays the ones of loans through the store, under the six values of the two choices: the limit, the due date, the renewal at the desk, in the OPAC and by a job, the renewals left, the fine of the daily run with its branch, and the suspension. `rule_branches_of_holds.rs`, beside it, replays the ones of holds under both values: who may hold, the limits, what counts in them, the return and the fee. The pickup and the request to cancel, which the recording does not have, are tested there by reading `Koha::Item::pickup_locations` and `Koha::Hold::cancellation_requestable_from_opac`.

## 4. Edge cases

1. A rule that exists only at a branch that does not decide is ignored, and the one for every branch applies ([rules](rules.md), item 3).
2. The desk that takes a late return does not change the branch of the fine.
3. A renewal by a job of the server with "the desk" chosen follows the Item's branch, while the charge of a loss in the same case has no branch.

4. The recording of the suspension asked with the Item still away. In a return the Item is at the desk by then, so "where it is" is the desk's branch, in Koha as in Elzevir.
5. The due date shown before an Item is read is the one of an Item of the desk's branch.

## 5. Deviations

None recorded.
