# Serial prediction

> Status: task 10.2b ([doc 03](../../architecture/03-reconstruction-strategy.md), Phase 10), approved by Paulo on 2026-12-06 (PR #536). Koha 26.05.05: `C4::Serials::GetNextDate` (with `_get_next_date_day`, `_week`, `_month` and `_year`), `GetFictiveIssueNumber`, `_delta_units`, `GetNextSeq` (the skipped numbers), `GetExpirationDate`, `HasSubscriptionExpired`, `HasSubscriptionStrictlyExpired`, `abouttoexpire` and `ModSerialStatus` (the next expected issue), with the tests `t/db_dependent/Serials/GetNextDate.t`, `GetFictiveIssueNumber.t`, `GetNextSeq.t` and `ReNewSubscription.t`. Koha's date arithmetic is `Date::Calc`'s `Delta_Days`, `N_Delta_YMD`, `Add_Delta_Days` and `Add_Delta_YM`.

Prediction says when a subscription's next issue comes out and what number it carries. It is pure: it reads the subscription's frequency ([frequencies and patterns](frequencies-and-patterns.md), items 1 and 2), its first issue's date, its irregular issues, its numbering pattern and where its counters stand, and never the clock or the database. The subscription that holds these values, its screen and its switch are task 10.2c.

## 1. Inputs

1. The **frequency's rule**: irregular, N issues per unit, or one issue every N units.
2. The **first issue's date** (Koha: `firstacquidate`), from which issues are counted.
3. The **irregular issues**: positions (item 4) at which no issue comes out (Koha: `irregularity`, a list such as `3;5;6`), and whether their numbers are skipped too (Koha: `skip_serialseq`).
4. For each issue, its **date** and, for a rule of several issues per unit, **which issue of its unit** it is (Koha: `countissuesperunit`, 1 for the first).

## 2. Positions

5. An issue's **position** counts issues from the first issue, which is 1, as if every issue came out (Koha: the "fictive issue number"). It is what the irregular issues name. An irregular frequency has no positions.
6. The position of an issue dated D is found from the **units between** the first issue's date and D:
   1. in days, the days between them;
   2. in weeks, the days divided by 7, dropping the remainder;
   3. in months, the whole months between them, counted as `N_Delta_YMD` counts years, months and days, plus one month when the days left are more than 27 and adding that month to the first date does not pass D (so 22 February to 22 March 1972 is one month, though `N_Delta_YMD` gives 29 days);
   4. in years, the whole years of item 6.3.
   Earlier dates give negative units, rounded toward zero.
7. With one issue every N units, the position is 1 plus the units between divided by N, dropping the remainder. With N issues per unit, it is the units between times N, plus which issue of its unit it is.
   1. **Deviation, on purpose (audit of rules, ACQ-7).** That count is used only for a date the library changed. An issue on a date prediction itself gives (items 8 and 9, one step at a time from the first issue) has the position of its step, the one the form's preview shows. Koha always counts from the dates. When a month step falls on a shorter month (item 8.1), its count is one short from then on, so it skips the issue after the one staff marked as not published: a monthly from 31 January 2027 with position 7 marked skips 28 August in Koha, while its own preview marks 28 July. The issue that does not exist becomes late and is claimed, and the one that exists is not expected.

## 3. The next date

8. The next date steps from the issue's date by the rule's unit:
   1. **one issue every N units**: N days, N weeks of 7 days, N months or N years, a month or year step landing on the last day of a shorter month (31 January plus one month is 28 February). The next step starts from that day, so a monthly subscription that starts on 31 January comes out on the 28th from February on, as in Koha;
   2. **N issues per unit**: while the issue is not the last of its unit, the next one is a fixed number of days later, the unit's length divided by N and rounded down, with a day of 1, a week of 7, a month of 30 and a year of 365 days (so two issues a day come out on the same day). The last issue of a unit goes back to the unit's first issue and steps one whole unit, as item 8.1, and the next issue is the first of its unit again.
9. The next date skips irregular issues: while the next position (the issue's position plus 1) is irregular, the date steps once more, as item 8, and the position goes on. The issue of its unit moves at each step, the skipped ones included.
10. An irregular frequency predicts no date.

## 4. The next number

11. Each issue moves the pattern's counters one step (as `GetNextSeq` moves them, [frequencies and patterns](frequencies-and-patterns.md), item 18). When the subscription skips the numbers of irregular issues, the counters move one more step for each irregular position that follows, one after the other, the position after the arriving issue's.
12. When an issue arrives, Koha makes the next expected issue in this order: the next date (items 8 to 10) from the arrived issue's date, then the next number, whose skipped positions start from the arrived issue's date and the issue of its unit *after* the date step. With one issue per unit this is the arrived issue's position. With several issues per unit Koha mixes the two issues, so its skipped numbers can land one issue away from the skipped dates (two issues a day, irregular positions 2 and 3: the fourth position is numbered 3). Elzevir reproduces it, so that a subscription the switch brings keeps numbering its issues as Koha would, and recorded scenarios show it.

## 5. End and expiry

13. A subscription's **length** is a number of issues, weeks or months. Its **end date** is:
    1. for N issues, the date reached after N next dates (items 8 to 10) from the subscription's start, so 12 monthly issues from 15 January end on 15 January next year, the date of the thirteenth;
    2. for N weeks, the start plus 7 times N days;
    3. for N months, the start plus N months, on the month's last day when shorter;
    4. for an irregular frequency, no date: the library types the end date.
14. A subscription **has expired** when its latest expected issue is dated on or after its end date, and **has strictly expired** when today is after its end date. It is **about to expire** when the next date after its latest expected issue (items 8 to 10) is on or after its end date.

## 6. Proof

15. Every case of Koha's tests above is a unit test, except the ones with more than 99 issues per unit, which the rule cannot hold ([frequencies and patterns](frequencies-and-patterns.md), item 1). The oracle recording `crates/elzevir-domain/tests/data/koha-prediction-oracle.tsv` (from `tools/koha-parity/serials_prediction.pl`, 2026-12-06) holds, for each of Koha's 12 regular factory frequencies and six more with several issues per unit or several units per issue, from 15 January, 29 February and 31 January, without irregular issues, with irregular positions 2, 3 and 7, and with those numbers skipped too, the 24 issues Koha makes as each expected issue arrives (item 12), numbered by Koha's four factory patterns in turn; and the units between 123 pairs of dates. Elzevir predicts the same dates, issues of their unit and numbers, except in the six scenarios with irregular issues whose first month step falls on a shorter month (item 7.1), which the test names.

## 7. Out of scope

- The subscription, its screen, its preview and the switch (task 10.2c). The preview of a subscription ([subscriptions](subscriptions.md), items 8 to 12) lists every position without skipping, as Koha's preview page (`serials/showpredictionpattern.pl`) does, so the order of item 12 does not change it.
- Expiry of a subscription with an irregular frequency, which Koha counts by the issues received since the start: it needs the issues themselves (task 10.3).
- Dates before year 1 or after year 9999, which predict nothing.
