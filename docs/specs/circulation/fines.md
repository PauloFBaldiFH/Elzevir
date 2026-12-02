# Overdue fines

> Status: task 1.12. Based on Koha 26.05.05. Covers calculating the fine for a loan. Posting debt to the patron account, daily fines by cron, and suspension (`finedays`) come in Phase 3.

## 1. Behavior

1. With no overdue time (return on or before the due date), there is no fine: zero amount, zero units.
2. Overdue units follow the rule's `lengthunit` (default `days`):
   - **days**: calendar date difference between due date and check-in, disregarding the time;
   - **hours**: whole clock hours between the two instants. If less than an hour overdue, count 1 if there are seconds left over after whole minutes, and 0 if the overdue time is an exact number of minutes.
3. With `finesCalendar = noFinesWhenClosed`, each closed day between due date and check-in, inclusive, subtracts one day or 24 hours from the units. With `ignoreCalendar` all days count.
4. The grace period is `firstremind` (in units). Charge only when `chargeperiod` is greater than zero and units exceed the grace period.
5. Charge the units beyond the grace period. With `FinesIncludeGracePeriod`, charge all units.
6. Periods are units ÷ `chargeperiod`, rounded down, or rounded up with `chargeperiod_charge_at = 1` (charge at the start of each period).
7. The amount is periods × `fine`. If the record has an overdue *recall* hold, the amount is periods × `recall_overdue_fine`, or zero if the rule does not define that value (Koha does not fall back to `fine`).
8. `overduefinescap` caps the amount when above zero (`0` and `0.00` impose no cap).
9. With `useDefaultReplacementCost`, an item with a missing or zero replacement price uses the item type's default cost.
10. With `cap_fine_to_replacement_price`, cap the amount at the replacement price if it is nonzero.
11. Money is in integer cents, with no floating-point rounding.

## 2. Origin in Koha

- `C4::Overdues::CalcFine` and `get_chargeable_units` (`reference/koha/C4/Overdues.pm`).
- `Koha::Calendar::days_between` and `hours_between`.
- Test: `reference/koha/t/db_dependent/Circulation/CalcFine.t`.

## 3. Parity

`exigida`. Scenarios:

- `scenarios/circulacao/calcfine.t.yaml`: the 10 assertions in `CalcFine.t` (format in doc 05, §4), through check-in with `CalculateFinesOnReturn`.

## 4. Edge cases

1. Check-in at the due date itself: zero.
2. 29 days overdue at 1.00 per day: 29.00. Same with `overduefinescap` of `0` or `0.00`.
3. Empty `fine`: zero.
4. Grace period of 2 days and 5 days overdue: 3 units charged, or 5 with `FinesIncludeGracePeriod`.
5. `chargeperiod` of 7 and 10 days overdue: 1 period, or 2 when charging at the start.
6. Cap of 3.00 and replacement price of 5.00: 3.00. Cap of 6.00: 5.00.
7. Zero replacement price and default cost of 6.00: the cap is 6.00.
8. Overdue *recall* with `recall_overdue_fine` of 5.00 and 5 days: 25.00. Without a *recall*: 5.00.
9. Hourly loan checked in 30 minutes late: 0 hours. 2h30 late: 2 hours.

## 5. Deviations

None. The zero for a *recall* without `recall_overdue_fine` and the rule for seconds in item 2 come from Koha and are reproduced.

## 6. Out of scope

- `overwrite_calc_fine` plugins.
- Posting the fine to the account: [patron account](account.md). Fines accrued by cron (`fines.pl`): [patron account](account.md), item 14. Overdue suspension: [suspension](suspension.md).
- Distinguishing item-level from record-level *recalls*: for now, "the record has an overdue *recall*" suffices and gives the same amount in both cases.
