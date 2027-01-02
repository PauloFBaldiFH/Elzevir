# Loan due date

> Status: task 1.12 (formerly v0 of task 1.0). Based on Koha 26.05.05. Covers periods in days and hours, renewal, hard due date, and `ReturnBeforeExpiry`. The remainder is in "Out of scope."

## 1. Behavior

1. The period comes from the effective circulation rule for library × patron category × item type: `issuelength`, or `renewalperiod` on renewal if defined and nonempty (`0` is valid, due on the same day), and `lengthunit` (`days` or `hours`).
2. The counting mode comes from `daysmode` in the same context. If missing or empty, use `useDaysMode` (Koha default: `Calendar`). An unknown value (for example `noDays`) adds calendar days like `Days` but is treated as "non-`Days`" in the calendar checks in items 9 and 10.
3. Start from the checkout instant in the library time zone. Checkout stores the due date without seconds (`AddIssue`). Renewal from "now" retains seconds.
4. Period in **days**: the due time is **23:59** on the calculated day. Modes:
   - `Days`: add calendar days and ignore the calendar.
   - `Calendar`: advance one open day at a time, skipping closed days.
   - `Datedue`: add calendar days. If the resulting day is closed, advance one day at a time to an open day.
   - `Dayweek`: add calendar days. If the resulting day is closed, the first step is 7 days when the period is a multiple of 7 and the day is not a weekly closure, and 1 day otherwise. Later steps are 7 days whenever the current day is not a weekly closure, regardless of period.
5. Period in **hours**, `Days`: add hours. The library says what its opening hours ([calendar](calendar.md), items 15 to 19) do to it, as the choice `circulation.due_date.opening_hours` (Koha: `ConsiderLibraryHoursInCirculation`), saved in `circulation_settings` and `close` while the row is empty, as Koha installs it. With `close` or `open`, if the loan would go past today's closing time, it is due at today's closing time (`close`) or tomorrow's opening time (`open`).
6. Period in hours, other modes: same as item 5 for `close`. With `open`, start from today's opening time and add 24 hours. With no conflict, add the hours. If the result falls on a closed day, move to the next open day at **10:00** (retaining minutes).
7. Library hours apply only when rows exist for today and tomorrow, with closing today and opening tomorrow. Otherwise use `ignore`.
   **7a. The next opening.** A fourth value, `next_opening`, is of Elzevir. What would be due with the library open keeps its hour, the closing time included, however many days it takes. What would be due while it is closed, before it opens, after it closes or on a day the calendar closes, is due when it opens again, on whichever day that is. It is the same in every counting mode. A day whose hours are not written counts as open the whole day, since that does not mean closed, and opens at 10:00 for a loan that comes from a closed moment, the hour of item 6. Koha's `open` differs in two ways: it shortens a loan of 48 hours to the opening of the next day, and it looks at the next day alone, so a loan of a Friday evening is due on a closed Saturday or gets no limit.
8. **Hard due date** (`hardduedate`, at 23:59 that day): `hardduedatecompare` of `-1` caps it (only when earlier), `0` fixes it, and `1` sets a floor (only when later).
9. **`ReturnBeforeExpiry`**: if the due date exceeds 23:59 on the account expiry date (wall-clock comparison, without time zone), it is capped at that time. The library turns it on or off as the choice `circulation.due_date.return_before_expiry`, saved in `circulation_settings` (off, as Koha installs it, while the row is empty; [policy choices](../operations/policy-choices.md), items 12 to 16).
10. After item 9, in a mode other than `Days`, if the due date falls on a closed day, move back to the previous open day.
11. A day is closed according to the following precedence:
    1. one-off entry for the date: holiday (closed) or exception (open even if the weekly rule says closed);
    2. weekday closed every week;
    3. day and month are a fixed annual holiday.
12. Searching forward or backward for an open day stops after 5,000 steps and fails with "no open day."
13. **The law of the time zone (EMP-1 of the audit of 2026-12).** A due date is kept with its local time, the offset the zone will have on that day by the law known at the checkout, and the zone. When the law changes in between, as when daylight saving time comes back, the local time is what holds: the loan is due at 23:59 of the day the patron was told, as in Koha, which keeps no offset. Every moment the store reads goes through one function (`elzevir_domain::moment::stored`). Before, one such loan made its patron's page, its return and its renewal fail, and stopped the fines and the notices of the whole library.
14. **A clock that changes twice a year** changes nothing of what a patron is told. A loan in days is due at 23:59 of its day, and the days late, the fine, the suspension and the day of each notice count the days of the calendar, also when one of them has 23 or 25 hours, or begins at 01:00 because the clock changed at midnight. A loan by the hour lasts its hours of time gone by: three hours made at 23:30, on the night the clock goes back, are due when three hours went by, whatever the clock says then. Its fee ([rental fees](rental-fees.md), item 4) counts the same hours. Its fine counts the hours the clock shows, as Koha does (`Koha::Calendar::hours_between`, on local times): a loan due at 23:45 and back at 04:00 is four hours late on any night of the year. The recordings of Koha were made in a zone whose clock does not change, so that one night is not compared with it.

## 2. Origin in Koha

- `C4::Circulation::CalcDateDue` and `AddIssue` (`reference/koha/C4/Circulation.pm`).
- `Koha::Calendar::addDuration`, `addDays`, `addHours`, `is_holiday`, `next_open_days`, `prev_open_days`, `get_push_amt` (`reference/koha/Koha/Calendar.pm`).
- `Koha::CirculationRules::get_effective_daysmode`.
- Tests: `reference/koha/t/db_dependent/Circulation/CalcDateDue.t`, `t/db_dependent/Koha/Calendar.t`.
- Screens: Tools > Calendar (`tools/holidays.pl`); Administration > Libraries (hours).

## 3. Parity

`exigida`. Scenarios:

- `scenarios/circulacao/vencimento-emprestimo-padrao.yaml`: checkout with the library's actual rule and calendar (14 days, `Datedue`), recorded in the oracle.
- `scenarios/circulacao/calcdatedue.t.yaml`: the 22 assertions from `CalcDateDue.t` (format in doc 05, §4).
- `crates/elzevir-domain/tests/data/koha-hourly-loans-oracle.tsv`: 150 loans and renewals by the hour, recorded on Koha 26.05.06 by `tools/koha-parity/hourly_loans.pl` for the three values of `ConsiderLibraryHoursInCirculation` and four of `useDaysMode`. The 12 of half an hour are not compared: a rule of Elzevir takes whole hours. The calendar has 264 more ([calendar](calendar.md), section 3).
- Of Elzevir, items 13 and 14: `checkout_policy_choices::changed_zone` and `checkout_policy_choices::daylight_saving` in `crates/elzevir-store/tests`, the second with the same days lived around six changes of the clock in four zones and in one where it does not change.

## 4. Edge cases

1. Period of 0 days: due the same day at 23:59.
2. `Datedue` falling on a Saturday with the library closed Saturdays and Sundays: move to Monday.
3. `Datedue` falling on a fixed holiday (20/11): advance to the next open day.
4. Exception on a date closed under the weekly rule: the day counts as open.
5. `Calendar` with a weekend partway through the period: the due date moves forward two days.
6. `Dayweek`, 14 days, due on a one-off Thursday holiday: move to the next Thursday.
7. `Dayweek`, 14 days, due on a Saturday closed weekly: advance 1 day instead of 7.
8. `Dayweek`, 10 days, due on a Sunday closed weekly with a one-off holiday on Monday: move 1 day to Monday and then 7 to the following Monday.
9. Library closed every day: fail with "no open day."
10. Empty `renewalperiod` at renewal: use `issuelength`.
11. `ReturnBeforeExpiry` when the expiry date and the preceding day are closed, mode `noDays`: move back two days.
12. 3-hour loan at 14:00, library closes at 16:00: `close` gives 16:00. `open` gives 10:00 the following day, or the next open day in `Calendar` mode.
13. Hard due date before, equal to, and after the calculated due date, for each `hardduedatecompare`.
14. A stored loan or renewal period in days or hours that exceeds the supported date range returns the same out-of-range error in the preview and at the desk. This leaves the stored rule unchanged.

## 5. Deviations

The value `next_opening` of item 7a, which Koha does not have; no library starts with it. The 7-day step in item 4 for periods that are not multiples of 7 is Koha behavior (`get_push_amt` ignores the period) and is reproduced.

## 6. Out of scope

- Due date chosen manually at the desk, which skips this calculation: [checkout](checkout.md), items 33 to 37.
- ILL loans (`ill_request->due_date`). The shorter loan of `decreaseLoanHighHolds` has its own page: [shorter loan when holds wait](high-holds.md).
