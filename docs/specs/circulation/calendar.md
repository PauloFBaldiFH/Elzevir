# Branch calendars

> Status: task 3.3, parts a (writes and reads) and b (screen and copying); opening hours from item `W2-37` of the [evolution roadmap](../../architecture/03-reconstruction-strategy.md#evolution-roadmap-v75-audit). Based on Koha 26.05.06. Calculations using the calendar (closed days, finding open days) are in [due dates](due-date.md), items 11 and 12.

## 1. Behavior

1. Each branch has its own calendar. A branch without any entries is open every day.
2. There are three types of entry, each with a title (1 to 50 characters, without surrounding spaces) and optional description (up to 2,000 characters):
   - **weekly**: closed every week on a given weekday (0 = Sunday, as in Koha);
   - **annual**: closed every year on a given day and month (February 29 is accepted and April 31 is rejected);
   - **one-off**: one closed date or a date open as an exception to a weekly or annual entry.
3. The `circ.change_calendar` command requires the circulation policy permission ([staff profiles](../operations/staff-profiles.md), item 43d) (Koha: `tools.edit_calendar`) and performs one of the following for a branch:
   - closes a weekday;
   - closes a day of the year;
   - marks a date range from first through last day as closed or open by exception (a single day is a one-day range, with a maximum of 366 days);
   - reopens a weekday, removes a day of the year, or removes one-off dates in a range;
   - copies the calendar to another branch (Koha: `C4::Calendar::copy_to_branch`). The destination receives each weekly and annual entry and each future one-off date it does not already have. Its existing entries stay as they are.
4. Saving an existing entry replaces its title and, for one-off entries, can switch it from closed to open or vice versa. Each day has at most one entry of each type.
5. Rejections with no writes: unknown branch, weekday after Saturday, empty or overly long title, nonexistent day of the year, reversed range, or range longer than 366 days.
6. Reads return the domain calendar (`Calendar`) for due dates and fines and the titled entry list for the screen: weekly, annual, and one-off, each group in order.
7. Deleting a branch also deletes its calendar, as in Koha.
8. The calendar is excluded from the import summary.

### Opening hours

15. Each branch may say when it opens and closes on each weekday, one opening and one closing a day, to the minute (Koha: `library_hours`). A weekday without hours has none on file: it does not mean closed. A branch that closes at midnight gives 23:59.
16. The whole week is saved at once, by the same `circ.change_calendar` command and permission. A weekday sent without times loses its hours, and one of the two may be left empty. A closing that is not after the opening is refused, naming the weekday, and nothing is written. The command reports how many weekdays changed.
17. **Closed days win.** Hours never open a day: a weekday closed every week, a day of the year or a date closed stays closed whatever hours the weekday has. They tell when an open day opens, so a Saturday open as an exception opens at Saturday's hours.
18. Copying the calendar to another branch also copies the hours of each weekday for which the other branch has none.
19. **Only a loan by the hour reads the hours** ([due dates](due-date.md), items 5 to 7a), as the choice `circulation.due_date.opening_hours` says (Koha: `ConsiderLibraryHoursInCirculation`). A loan by the day and the fines are the same with or without them.

### Loans due on a day closed later

21. Closing a day does not move the due dates already given, in Koha as here. When loans whose calendar is this branch's are due, from now on, on a day it is closed, the page says how many and the first of these days, right under its title, and offers to postpone them (EMP-15 of the audit of 2026-12). It says so whenever there are any, not only after a closing is saved.
22. `circ.postpone_dues` gives each of them the same time of the next open day. It is no renewal: it spends none, charges nothing and changes nothing else of the loan. It needs the permission of the calendar. The reminders and the notices that have not gone out go by the new due date.
23. Left out: a loan that was already late, a loan on-site, a loan whose rule counts every day (`daysmode` = `Days`), for which a closed day is a due date like any other, and a book that a partner library wants back before the next open day.
24. The History of the branch and of each Item says that the due dates were postponed. The patrons are not named there.

### Screen (`/equipe/admin/calendario`)

9. Requires the circulation policy permission, as does the command. Without it, return 403.
9a. The page says what the closed days do **now** (audit of rules, ACQ-12): that each loan rule says whether a due date skips them (`daysmode`), and whether an overdue fine counts them, by the library's choice `circulation.closed_days.fines_calendar`, with a link to it. It promised before that fines skip closed days, whatever the choice.
10. Select the branch and month (the current month in the library time zone by default), with arrows for the previous and next months.
11. The monthly grid starts on the day the account chose, or else the library ([account preferences](../interface/account-preferences.md), item 31), Sunday at first. Each day shows whether it is closed or open by exception, with the title of the determining entry: one-off, otherwise weekly, otherwise annual. Status comes from `Calendar::is_closed`, the same function used for due dates.
12. Three forms add dates (from, to, open by exception), weekday, and day of the year, each with title and description. A blank "To" means the same date as "From."
13. Entries appear in three lists (weekly, annual, and one-off from the displayed month onward), each with a remove button.
14. When there is more than one branch, a form copies the calendar to another. A rejection shows the Fluent message and redisplays the screen without writing anything.
20. A form with the seven weekdays, in the order of the grid, holds the opening hours. A weekday closed every week says so beside its times. A refusal keeps what was typed.

## 2. Origin in Koha

- Tables `repeatable_holidays` (weekly with `weekday`, annual with `day` and `month`) and `special_holidays` (date with `isexception`).
- `C4::Calendar::insert_week_day_holiday`, `insert_day_month_holiday`, `insert_single_holiday`, `insert_exception_holiday`, `delete_holiday`, `delete_holiday_range`.
- `tools/newHolidays.pl` (ranges `holidayrange` and `holidayrangerepeat`) and `tools/exceptionHolidays.pl`.
- Table `library_hours` (`library_id`, `day` from 0 = Sunday, `open_time`, `close_time`), edited with the library in `admin/branches.pl`; read by `C4::Circulation::CalcDateDue`.
- `Koha::Calendar::is_holiday` reads all three: one-off takes precedence, then weekly, then annual.

## 3. Parity

`exigida` for the effect of the calendar on due dates and fines. Evidence:

- `crates/elzevir/tests/calendar.rs`: each case in `scenarios/circulacao/calcdatedue.t.yaml` and `calcfine.t.yaml` runs with a branch calendar written by the command and read back from the database. The reread calendar equals the original.
- `crates/elzevir-store/tests/calendar.rs`: save, replace title, exception, remove range, reopen weekday, remove day of year, deleted branch, rejection without writes, and copying while preserving existing entries at the other branch.
- `crates/elzevir/tests/calendar.rs`, with `crates/elzevir/tests/data/koha-library-hours-oracle.tsv` (264 cases recorded on Koha 26.05.06 by `tools/koha-parity/library_hours_due.pl`): with the hours and closed days written by the command and read back, the domain's due date of an hourly loan equals Koha's `CalcDateDue` for every value of `ConsiderLibraryHoursInCirculation` and every `daysmode`: loans that end before the closing, past it and after it, weekdays without hours or without a closing time, and closed days.
- `crates/elzevir-store/tests/calendar.rs`, `closing_days_offers_to_postpone_what_is_due_on_them`: items 21 to 24.
- `crates/elzevir/tests/calendar_screen.rs` against the actual server: permission, add and remove through the screen, month grid, and copy.

## 4. Edge cases

1. An open exception on a Saturday closed every week: Saturday counts as open.
2. A range already containing a one-off date: the date takes the new title.
3. Removing a range with no one-off dates: nothing changes, and the command reports removing zero.
4. Annual February 29: closed only in leap years.
5. Only one of the two times of a weekday: kept, as in Koha, which uses the opening alone as the next opening of the day before.

## 5. Deviations

Editing deviations, with calculation unaffected, approved by Paulo on 2026-11-19 (DEV-0001 and DEV-0002 in [known deviations](../../known-deviations.md)):

1. Koha does not add an entry on a day already marked as a holiday (`isHoliday`). Elzevir replaces the title of the entry of that type. The effect on calculation is the same.
2. On deleting a weekly entry, Koha turns branch exceptions into closed dates and selects dates using MySQL `WEEKDAY()`, which counts from Monday while the stored day counts from Sunday. On deleting an annual entry, it does the same with exceptions for that day and month. This closes dates the library had opened. Elzevir keeps the exceptions as they are.

Postponing: Koha has a tool of its own (`tools/batch_extend_due_dates.pl`), where the staff choose the loans by category, item type, branch and due date, and a date or a number of days. Elzevir offers only what a closing asks for, where the closing is made.

Opening hours: Koha shows them with the library's address; Elzevir keeps them with the days the branch closes, so both are seen together. More than one period a day (closing for lunch) and hours for one date are not in Koha and are not here: a loan by the hour may still be due during lunch.
