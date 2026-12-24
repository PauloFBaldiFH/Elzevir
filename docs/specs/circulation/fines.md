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
10. With `cap_fine_to_replacement_price`, cap the amount at the replacement price of the Item, or at the default price of its policy when the Item has none or has zero ([lost items](lost-items.md), item 4a). An Item with a price of exactly zero and a policy without one stops the fine at zero, as Koha does: it reads `0.000000` from the database, which Perl takes as true (`tools/koha-parity/default_replacement_cost.pl`).
11. Money is in integer cents, with no floating-point rounding.
12. **Closed days are institution choices** (evolution roadmap item `W1-8d`). The three preferences that decide how closed days and the grace period count are choices of the group "Closed days" under Administration ([policy choices](../operations/policy-choices.md), item 25), each with Koha's default: `circulation.closed_days.fines_calendar` (Koha: `finesCalendar`, `noFinesWhenClosed` or `ignoreCalendar`, item 3), `circulation.closed_days.fines_include_grace_period` (Koha: `FinesIncludeGracePeriod`, default yes, item 5) and `circulation.closed_days.charge_fines_on_closed_days` (Koha: `ChargeFinesOnClosedDays`, default no). They change what patrons pay, so a change needs its reason. The same resolved values decide the fine at check-in, in the daily run and over SIP2.
13. **The daily run on a closed day.** The daily run (Koha: `misc/cronjobs/fines.pl`) leaves a loan uncharged on a day the library of the run is closed, unless `ChargeFinesOnClosedDays` is on. The fine charged at check-in is not gated by this choice: Koha charges on return whatever the day.
14. **A return date the desk gives** (evolution roadmap item `W2-14`). A check-in with a return date counts the fine up to that date, and brings a fine the daily run had grown to it, down to nothing when the date is not late ([check-in](check-in.md), items 15 to 20). `CalculateFinesOnBackdate` (Koha default on) only matters in Koha when `CalculateFinesOnReturn` is off, which Elzevir does not offer (decision F-01): it has no setting, and the oracle recording shows the same fine under both of its values.

## 2. Origin in Koha

- `C4::Overdues::CalcFine` and `get_chargeable_units` (`reference/koha/C4/Overdues.pm`).
- `Koha::Calendar::days_between` and `hours_between`.
- Test: `reference/koha/t/db_dependent/Circulation/CalcFine.t`.

## 3. Parity

`exigida`. Scenarios:

- `scenarios/circulacao/calcfine.t.yaml`: the 10 assertions in `CalcFine.t` (format in doc 05, §4), through check-in with `CalculateFinesOnReturn`.
- `crates/elzevir-domain/tests/data/koha-fines-closed-days-oracle.tsv`: the oracle's `CalcFine` and the daily run's gate for the 8 combinations of the three closed-days choices (items 12 and 13), over 8 pairs of due date and end on a fictional branch closed on Sundays and four dated days around the turn of the year (due on a closed day, two closed days in a row, a period that starts or ends closed, grace). Recorded by `tools/koha-parity/fines_closed_days.pl` in a transaction rolled back, with `OVERRIDE_SYSPREF_*`; the replay (`policy_fines_oracle.rs`) agrees on all 64 lines.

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
