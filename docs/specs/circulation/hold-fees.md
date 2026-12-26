# Fees of holds

> Status: evolution item `W2-33`, PR 1 of the [evolution roadmap](../../architecture/03-reconstruction-strategy.md#evolution-roadmap-v75-audit): the fee of a hold and the fee of a hold not picked up. The fee of a loan (rental) and its discount are PR 2, and SIP2 is PR 3. Follows [ADR 0023](../../adr/0023-fees-as-circulation-policy.md). Based on Koha 26.05.06.

A library may charge for a hold, and may charge a patron who does not pick up the Item set aside. A library with no such rule charges nothing and sees nothing of this page.

## 1. How much

1. **The rule `hold_fee`** ([rules](rules.md)) gives the fee of a hold on one Item: the one of the branch whose rules decide the hold ([which branch supplies the rule](branch-rules.md), item 6), of the patron's category and of the Item's policy (Koha: `Koha::Item::holds_fee`). No rule, a blank one, zero or an amount below zero is no fee.
2. **A hold on one Item** has the fee of that Item. **A hold on the title** has one of the fees of the Items that may answer it, as the library chooses (item 4). An Item with no fee counts as zero.

## 2. When, and which one

3. **When it is charged** (Koha: `HoldFeeMode`; `Koha::Hold::should_charge`), choice `circulation.holds.hold_fee_mode`:

   | Value | Koha | The patron pays |
   | --- | --- | --- |
   | In the queue (default) | `not_always` | When the hold is placed, only if every Item of the title is on loan and another patron already has a hold on it |
   | Placed | `any_time_is_placed` | Whenever a hold is placed |
   | Collected | `any_time_is_collected` | When the Item is lent to the patron who held it |

   An Item that is not on loan counts as one on the shelf whatever its state, even lost, as in Koha.
4. **Which fee the title has** when its Items differ (Koha: `TitleHoldFeeStrategy`; `Koha::Hold::_calculate_title_hold_fee`), choice `circulation.holds.title_hold_fee`: the highest (default), the lowest, or the one most Items have, the highest of those that tie. With the lowest, one Item without a fee makes the hold free.
5. **At the hold**, the fee of item 2 becomes a debit `RESERVE` in the account of the patron, at the patron's branch (Koha: `C4::Reserves::AddReserve`). It names the Item only when the patron chose one; for the title, its note is the title. The answer to the hold carries the fee and when it is paid. The hold the library places for who suggested a purchase ([suggestions](../acquisitions/suggestions.md), item 24a) has the fee any other has, as in Koha.
6. **At the checkout**, under "collected", the fee is the one of the Item lent, whatever the title's would be, at the branch of the desk (Koha: `Koha::Hold::fill`). A loan that answers no hold has none. The answer to the checkout carries it. A checkout that charged it is not undone ([checkout](checkout.md), item 41): the way back is a check-in, and the debit is discounted, or refunded once paid ([account](account.md), items 45 and 46).
7. **Only the title's own Items count, and nothing else of the patron.** Koha works the title's fee out after the hold is placed and asks again which Items the patron could hold. The hold just placed then counts against the patron's own limits, so with `holds_per_record` 1, which is Koha's default, or at the last hold the category allows, no Item is left and nothing is charged, though Koha's OPAC had announced the fee. Koha also counts the Items that are lost. In Elzevir the fee is worked out before the hold is placed, from the Items that may answer it, so what the patron is told is what is charged (`DEV-0037`).
   A request for any edition of a Work has one fee, whatever its editions ([any edition](any-edition.md), item 5a).

## 3. A hold not picked up

8. **The rule `expire_reserves_charge`** of the same branch, of the patron's category and of the Item's policy is charged as a debit `RESERVE_EXPIRED`, at the pickup branch, when the hourly run ends a hold that waited past its last day (Koha: `C4::Reserves::CancelExpiredReserves`, `Koha::Hold::cancel` with `charge_cancel_fee`; [holds](holds.md), item 18). A hold that ends in the queue, or that the patron or the staff cancel, charges nothing. Koha's `ExpireReservesMaxPickUpDelayCharge` is the amount where there is no rule. It is not a choice here: the switch writes it as the rule of any branch, category and policy, when it is above zero and Koha has no rule of that scope. Zero in a narrower scope still means no charge, as in Koha. Neither system keeps a blank rule of this kind (Koha: `can_be_blank`).

## 4. Said before it is charged

9. **The patron reads the fee on the hold form** of the OPAC, with when it goes to the account; each Item with a fee of its own says it beside its name. On the form of several titles each title says its own.
10. **The staff read it on the page that holds titles**, for the patron being served, and in the answer to the hold: the amount, when it is charged, and the rule it comes from. The checkout that charges it says so too.
11. **The debit is one like any other** in the account ([account](account.md)): it is paid, written off, refunded and voided the same way, and cancelling the hold does not take it back, as in Koha.
12. **The API** ([api.md](../opac/api.md)) answers a hold with `fee`: the `amount` in cents and when it is `charged`, `now` or `at_pickup`; absent when there is none.

## 5. Proof

- 120 cases recorded on the oracle with `tools/koha-parity/hold_fees.pl` (108 holds placed and collected, 12 expired) in `crates/elzevir-store/tests/data/koha-hold-fees-oracle.tsv`, replayed by `checkout_policy_choices::hold_fees`, but for the three with a blank expiry rule, which only SQL can write. The only ones that differ are the six of item 7, five where the hold reaches a limit of the patron and one with a lost Item.
- The values of both choices, the title's fee and its bounds: unit and property tests in `elzevir-domain`, `hold_fee`.

## 6. Outside this part

- The fee of a loan, its discount, and what a terminal says of it: [fees of loans](rental-fees.md).
