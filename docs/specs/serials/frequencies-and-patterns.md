# Serial frequencies and numbering patterns

> Status: task 10.1 ([doc 03](../../architecture/03-reconstruction-strategy.md), Phase 10), approved by Paulo on 2026-12-06 (PR #536). Koha 26.05.05: `C4::Serials::Frequency`, `C4::Serials::Numberpattern`, `serials/subscription-frequencies.pl`, `serials/subscription-numberpatterns.pl`, `C4::Serials::_numeration` and `GetNextSeq` (the placeholders), the factory rows in `installer/data/mysql/en/mandatory/sample_frequencies.yml` and `sample_numberpatterns.yml`, and the tests `t/db_dependent/Serials/Frequency.t` and `Numberpattern.t`.
>
> Delivered in parts: 10.1a1 the rules (items 1 to 12, in `elzevir-domain`), 10.1a2 storage, retiring, refusals and the permission, 10.1b1 the frequencies page, 10.1b2 the patterns page (reworked in 10.1b3 and 10.1b4), 10.1c1 reading Koha's rows for the switch, and 10.1c2 writing them, with the oracle proof.

A frequency says when a serial's issues come out. A numbering pattern says how each issue is numbered. Both are records the library creates, and a subscription (task 10.2) picks one of each. Prediction itself, the next number and the next date, belongs to task 10.2; this page covers the records, their rules, their screens and how the switch brings them.

The BIBFRAME ontology has no class for either. They are administrative records of the library, like circulation policies, and never enter the description. The descriptive frequency of a serial stays `bf:frequency` on the Instance (from `310`), which these records neither read nor write.

## 1. Frequencies

1. A frequency has a name, a place in the list, a state (in use or retired, item 13) and a rule. The rule is one of:
   1. **irregular**: no date can be predicted (Koha: `unit` empty);
   2. **N issues per unit**, with N from 2 to 99 and a unit of day, week, month or year (Koha: `issuesperunit` N, `unitsperissue` 1);
   3. **one issue every N units**, with N from 1 to 99 (Koha: `issuesperunit` 1, `unitsperissue` N). "One issue per month" is this rule with N 1.
2. A rule with more than one issue per unit and more than one unit per issue cannot be written. Koha refuses it in the form's script (`check_form` in `subscription-frequencies.tt`), and the Elzevir type has no such value.
3. The name has 1 to 100 characters and is unique among frequencies, ignoring case. The rule is not unique: two frequencies may share one under different names, as in Koha.
4. Koha's 13 frequencies are the factory rows of a new database, in Koha's order: 2 per day, 1 per day, 3 per week, 1 per week, 1 every 2 weeks, 1 every 3 weeks, 1 per month, 1 every 2 months, 1 every 3 months, 2 per year (stored, as in Koha, as one every 6 months), 1 per year, 1 every 2 years, and irregular.
5. A factory row's name comes from Fluent in the reader's language, so pt-BR reads "1 a cada 3 meses" where Koha's pt-BR installer wrote "4 meses". Renaming a factory row stores the library's name in place of the Fluent one. A factory row's rule can be changed like any other row; it then stays a library row with the factory name until renamed.

## 2. Numbering patterns

6. A pattern has a name, an optional description, a place in the list, a state (item 13), a formula and up to three counters, X, Y and Z.
7. The **formula** is the text of an issue's number, 1 to 255 characters, with placeholders in braces: `{X}`, `{Y}` and `{Z}` for the counters, and `{Day}`, `{DayName}`, `{Month}`, `{MonthName}` and `{Year}` for the issue's publication date. Everything else is printed as written. For example, `Vol. {X}, No. {Y}` numbers issues "Vol. 3, No. 7".
8. A **counter** has an optional label (as Koha's `label1`, shown in the receiving form), an increment ("add"), a step ("every"), a ceiling ("when more than") and a reset value ("set back to"), all whole numbers, and a display:
   1. a number, printed as is;
   2. a day name or its abbreviation, where the counter's value modulo 7 picks the day, 0 being Sunday;
   3. a month name or its abbreviation, where the value modulo 12 picks the month, 0 being January;
   4. a season name or its abbreviation, where the value modulo 4 picks the season, 0 being spring.
9. Day, month and season names come from Fluent in the subscription's language (Koha's `locale`), and so do the `{DayName}` and `{MonthName}` placeholders. Koha takes day and month names from the locale but prints seasons in English whatever the locale, and prints `{DayName}` and `{MonthName}` in English. For a subscription in English the numbers are the same as Koha's; in another language they differ only in those names. This is an intentional difference, approved by Paulo on 2026-12-06 and recorded here; serials are not a parity area of [known deviations](../../known-deviations.md), whose checker accepts only those areas.
10. A pattern is refused when:
    1. the name is empty, longer than 100 characters, or another pattern's name, ignoring case;
    2. the formula is empty or longer than 255 characters;
    3. the formula has a word in braces that is not a placeholder of item 7 (`{x}`, `{Vol}`), since that is almost always a typing slip; Koha prints it as written;
    4. the formula names a counter that has no increment, step, ceiling and reset value;
    5. a step is below 1. Koha treats an empty or zero step as 1 (`GetNextSeq` increments when the inner count reaches the step); the switch brings such a step as 1;
    6. a number is outside −999,999 to 999,999, which holds Koha's factory ceiling of 99999.
11. A counter the formula does not name may stay filled; it is kept and ignored, as in Koha, so a library can try a formula without losing the counter.
12. Koha's 4 patterns are the factory rows of a new database, with names and formulas from Fluent: Number (`No. {X}`, pt-BR `Nº {X}`), Volume, number, issue (`Vol. {X}, Number {Y}, Issue {Z}`), Volume, number (`Vol. {X}, No. {Y}`) and Seasonal (`{X} {Y}`, X a season, Y the year). Their counters are Koha's. As with frequencies, renaming or editing the formula stores the library's text.

## 3. In use and retired

13. A frequency or pattern is **retired** or **in use**. A retired row keeps working for every subscription that already uses it, is shown with a "retired" mark, and is not offered when a subscription is created or changed. Retiring and bringing back are always allowed.
14. **Deleting** a row is refused while a subscription uses it, with the number of subscriptions that do, and a hint to retire it. Koha warns, then deletes, and its foreign key leaves those subscriptions without a frequency or pattern, so it no longer predicts their issues. Elzevir refuses, since prediction is the reason for the subscription; this is an intentional difference, approved by Paulo on 2026-12-06. Subscriptions arrive with task 10.2, so until then no row is in use and the refusal is tested from 10.2 on.
15. Every change goes through the writer thread and the audit log, with the staff member and the row's state before and after.

## 4. Screens and permission

16. Two staff pages under Serials, "Frequencies" and "Numbering patterns", list the rows in order with their rule (for example "1 issue every 3 months") or, for a pattern, its sample (the formula itself is never shown, since staff should not need to read braces), state, and the number of subscriptions that use each. Each row can be edited, moved up or down, retired, brought back or deleted (item 14). "New" opens an empty form. Each page has its own address (`/equipe/periodicos/frequencias` and `/equipe/periodicos/padroes`, each row's form under the row's id, and `nova` for a new row), works by keyboard, and is checked on desktop and phone, in light and dark. Deleting asks for a second click in the row's form. The column of subscriptions comes with them, in task 10.2.
17. The frequency form shows the rule as a choice of three (irregular, N issues per unit, one issue every N units), so the forbidden combination of item 2 cannot be typed. Only the count of the chosen rule is shown and read. A factory row's name field is empty while it keeps its factory name, which the field shows as a placeholder; typing a name stores the library's own, and clearing it brings back the factory name.
18. The pattern form never shows the formula. It shows the issue's number as an ordered list of parts, each one of three kinds: a text, printed as typed with its spaces; a number that moves (one of Koha's counters X, Y and Z, at most three); or a part of the publication date (day, weekday, month number, month name or year). Buttons add a part of each kind at the end, and move each part up or down or remove it; a new number takes the first free counter, and removing the last part that prints a number empties that counter. A number's settings sit in its part, in plain words: name (Koha's label), "starts at" (the reset value), "adds" and "every N issues" (the step), "starts again after" (the ceiling; empty means never, stored as Koha's 99999) and how it is shown. A counter printed twice shows its settings once and "repeats the number" the second time; a counter no part prints is kept as it is. Under the parts, the first four issues show each number from its first value, one issue a month from today, moving as Koha's `GetNextSeq` moves them, so the library sees how the numbers advance; the real prediction comes with the subscription and its frequency (task 10.2). With the browser's script, every change and every part button refreshes the parts and the issues in place; without it the buttons post the form and the page shows it again, and "Show the sample" checks the form without saving. Refusals of item 10 show on the refused number's part, or above the parts. A factory row that keeps its factory formula shows its parts in the reader's language; saving them unchanged, in that language or in Koha's words, keeps the factory formula, and anything else is the library's own.
19. A new staff permission, "Manage serial frequencies and patterns", gives access to both pages ([staff profiles](../operations/staff-profiles.md)). Koha requires the whole serials module for frequencies (`serials => 1`) and any serials sub-permission for patterns (`serials => '*'`); the switch gives the new permission to staff who have the whole module.
20. The rows are not in the catalog search. Staff find them in the two short lists, which hold Koha's 13 and 4 rows plus the library's own.

## 5. Koha switch

21. The switch reads `subscription_frequencies` and `subscription_numberpatterns` and keeps each row's Koha number in `koha_keys`, so subscriptions (task 10.2) find their frequency and pattern.
22. A Koha **frequency** whose rule equals a factory row's rule becomes that factory row, which takes the Koha row's place in the list; when the names differ, the report lists both. Any other Koha frequency becomes a library row with its own name. A rule with both counts above 1, which Koha's form refuses but the table can hold, is refused with its Koha number in the report.
23. A Koha **pattern** whose counters, displays and formula equal a factory row's (in English) becomes that factory row. A pattern with the same counters and displays but another formula, as the copy's translated `Não. {X}`, stays a library row with its own formula, so that its subscriptions keep numbering their issues as Koha did; the report names the factory row it resembles, so the library can retire one of them. Any other Koha pattern becomes a library row.
24. A Koha pattern that item 10 would refuse still arrives, so no subscription loses it: an unknown word in braces is kept as text, an empty or zero step becomes 1, and the report lists it to be fixed. An empty formula becomes one space, which prints as nothing, as Koha does. A library row's name that is empty, longer than 100 characters or already taken by an earlier row of the switch (ignoring case) comes as "Koha frequency N" or "Koha pattern N", cut, or followed by " (2)"; descriptions and counter labels are cut to the length Elzevir keeps (500 and 100 characters). The report lists each change. The switch keeps Koha's list order: `displayorder`, empty first as MySQL sorts it, then `id`.
25. Run twice, the switch neither duplicates nor changes rows it already brought: it finds them by their Koha number, leaves a row already as Koha has it untouched (its version stays), updates in place a row Koha changed since, and writes again a row the library deleted. A library row's name already used by a row of the library in Elzevir is followed by " (2)" too, ignoring case, and a factory row the library deleted before the switch comes back. Koha's rows come first in the list, in Koha's order, and the other rows follow in theirs.

The switch is proved on the oracle with fictional rows (`tools/koha-parity/serials_switch.pl` and `serials-switch-setup.sql`), inside a transaction undone at the end; the answers are in `crates/elzevir-store/tests/data/koha-serials-oracle.sql` (2026-12-06). Koha's subscription form lists rows with the same `displayorder` by `id` and an empty one first, and the switched lists keep that order. For each pattern, the first 50 issue numbers Koha predicts (`GetSeq`, then `GetNextSeq`, every counter starting at its reset value) are the ones Elzevir prints for the switched row, including a counter that counts down, a step of 0, an unknown word in braces, a counter the formula does not name, a counter with no numbers and Koha's seasonal factory row (with Koha's English season names in the test; Elzevir prints Fluent's, item 9).

## 6. Out of scope

- Prediction, the preview of the next issues and the subscription itself (task 10.2).
- Koha's `displayorder` gaps and ties: Elzevir keeps a strict order, filled by Koha's order and then by Koha number.
- Sharing patterns through Mana KB.
