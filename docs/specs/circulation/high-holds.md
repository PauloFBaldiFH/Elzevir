# Shorter loan when holds wait

> Status: evolution item `W2-20`, PR 3 of the [evolution roadmap](../../architecture/03-reconstruction-strategy.md#evolution-roadmap-v75-audit). Part a (this page's items 1 to 6): the rule, as a pure function proven against the Koha oracle. Part b (items 7 to 11): the five library choices in the choice registry. Part c: the checkout, the desk confirmation, SIP2 and the patron card. Until part c, `decreaseloanholds` stays "Stored, no effect yet" ([rules](rules.md), item 16). Based on Koha 26.05.06.

When many patrons wait for a record, the library may lend its Items for a shorter period, so they come back sooner. Koha calls the shortened checkout `HIGHHOLDS`.

## 1. Behaviour

1. **Off by default** (Koha: `decreaseLoanHighHolds`, 0). While it is off, no loan is shortened.
2. **The holds that count.** Every hold on the record of a patron other than the borrower, whether it waits in the queue, is suspended, or is set aside (Koha: `Koha::Holds->search` on the record, without `found`). The borrower's own hold is left out, as the checkout would fill it. With no such hold, nothing is shortened.
3. **The threshold** (Koha: `decreaseLoanHighHoldsControl` and `decreaseLoanHighHoldsValue`, an empty value is 0):
   1. "static": the loan is shortened when the holds of item 2 are more than the value;
   2. "dynamic": when they are more than the value plus the record's Items that the borrower could hold, hold counts aside (Koha: `CanItemBeReserved` with `ignore_hold_counts`), leaving out Items with any status named in `decreaseLoanHighHoldsIgnoreStatuses` (damaged, lost, withdrawn, not for loan; a status counts as set when it is not zero, so an ordered Item, with a negative "not for loan" value, is not for loan);
   3. any other control value: Koha checks no threshold, so the loan is shortened whenever item 2 finds a hold.
4. **The shorter loan.** The circulation rule `decreaseloanholds` at the loan's scope (the branch whose rules the loan follows, the patron's category and the Item's policy), when it applies and is not empty, even 0; otherwise `decreaseLoanHighHoldsDuration` (empty is 0). The value is read as a whole number of days.
5. **The shorter due date.** The checkout moment plus the shorter loan, counted in the `daysmode` that applies with the calendar of the branch whose rules apply (Koha: `Koha::Calendar::addDuration` in days, which is `addDays`), at the hour and minute of the loan's own due date, with no seconds (Koha: `truncate( to => 'minute' )`).
6. **Only when shorter.** The loan is shortened only when the date of item 5 is before the loan's own due date. The loan's own due date keeps the seconds of the checkout moment (Koha: `CalcDateDue` sets only the hour and minute), so a shorter loan of the same length as the loan still counts as shorter, and the due date then loses its seconds. This is Koha's behaviour and is reproduced.

## 2. The library's choices (part b)

7. **Five choices** in the group "Holds and loan period" of the choice registry ([policy choices](../operations/policy-choices.md), item 26), one per Koha preference, each changed under Administration with the Administration permission and kept in its own column of the institution row (migration 231):

   | Choice | Koha | Type | Koha's default |
   | --- | --- | --- | --- |
   | `circulation.high_holds.decrease_loan_high_holds` | `decreaseLoanHighHolds` | yes or no | no |
   | `circulation.high_holds.decrease_loan_high_holds_control` | `decreaseLoanHighHoldsControl` | one of `static`, `dynamic` | `static` |
   | `circulation.high_holds.decrease_loan_high_holds_value` | `decreaseLoanHighHoldsValue` | whole number | empty, read as 0 |
   | `circulation.high_holds.decrease_loan_high_holds_duration` | `decreaseLoanHighHoldsDuration` | whole number | empty, read as 0 |
   | `circulation.high_holds.decrease_loan_high_holds_ignore_statuses` | `decreaseLoanHighHoldsIgnoreStatuses` | any of `damaged`, `itemlost`, `withdrawn`, `notforloan` | none |

8. **One resolution.** `CirculationPolicy::high_holds` gives the settings of items 1 to 4 from the saved values, else Koha's defaults; no other code builds them. A control other than the two names cannot be saved, so item 3.3 is reached only through Koha's own data, which the oracle replay keeps covering.
9. **The switch from Koha** saves each preference the export holds: a whole number when Koha's text is empty (0) or digits; the statuses when every name is one of the four, in any order. Any other text is not brought, and the switch report names it.
10. **Their effect starts with part c.** Until then the registry declares the five choices `stored_without_effect` (`W2-20`): saved and shown, read by no checkout.
11. **Not sensitive.** A shorter loan neither charges money nor blocks a patron, so a change needs no reason (policy-choices.md, item 23); it is in the History of the choices like any other.

## 3. Edge cases

1. A threshold equal to the holds does not shorten; one more does.
2. A rule of 0 shortens the loan to the end of the checkout day; an empty rule falls back to the preference.
3. A shorter loan longer than the loan changes nothing.
4. In the `Calendar` mode, closed days do not count towards the shorter loan.
5. Renewals are not shortened (Koha reads `checkHighHolds` only in `CanBookBeIssued`).

## 4. Proof

`crates/elzevir-domain/src/high_holds/tests.rs` covers items 1 to 6 and the edge cases. It replays `crates/elzevir-domain/src/high_holds/koha-high-holds-oracle.tsv`, recorded on the oracle (Koha 26.05.06, 2026-12-21) by `tools/koha-parity/high_holds.pl` inside a transaction it undoes: `checkHighHolds` for a record with one Item on the shelf, one lost, one ordered and one damaged, under 18 combinations of the five preferences, the rule and the holds of other patrons. Each case comes to Koha's answer: whether the loan is shortened, the shorter loan and the shorter due date.

Part b: `crates/elzevir-store/tests/checkout_policy_choices/high_holds.rs` (saving, reading back with the source, resolving into the settings, refusals and column checks), `crates/elzevir-app/src/koha_prefs.rs` (`the_high_holds_choices_read_kohas_numbers_and_sets`) and `crates/elzevir/tests/policy_choices_page.rs` (`the_high_holds_group_takes_a_number_and_a_set_of_statuses`).

## 5. Out of scope

- Shortening renewals (Koha does not).
- Recalls, which Elzevir does not have.
