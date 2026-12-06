-- SPDX-License-Identifier: GPL-3.0-or-later
-- Fictional serial frequencies and numbering patterns for the switch proof of
-- docs/specs/serials/frequencies-and-patterns.md, items 21 to 25. `serials_switch.pl`
-- runs these lines on the oracle inside a transaction it undoes at the end, after
-- removing the copy's rows in the same transaction. The rows mix Koha's English
-- factory rows (installer/data/mysql/en/mandatory/sample_*.yml) with library rows:
-- ties and empty values of `displayorder`, a rule Elzevir refuses, two Koha rows that
-- are the same factory row, a counter that counts down, a step of 0, a word in braces
-- that is not Koha's, a counter the formula does not name, and empty counter numbers.
INSERT INTO subscription_frequencies (id, description, displayorder, unit, unitsperissue, issuesperunit) VALUES
    (1, '1/month', 2, 'month', 1, 1),
    (2, '1/week', 1, 'week', 1, 1),
    (3, 'Every ten days', 2, 'day', 10, 1),
    (4, 'Twice a month', NULL, 'month', 1, 2),
    (5, 'Irregular', 3, NULL, 1, 1),
    (6, 'Two every two weeks', 4, 'week', 2, 2),
    (7, 'Monthly', 5, 'month', 1, 1);
INSERT INTO subscription_numberpatterns (id, label, displayorder, description, numberingmethod,
        label1, add1, every1, whenmorethan1, setto1, numbering1,
        label2, add2, every2, whenmorethan2, setto2, numbering2,
        label3, add3, every3, whenmorethan3, setto3, numbering3) VALUES
    (10, 'Volume, Number, Issue', 2, 'Volume Number Issue 1', 'Vol. {X}, Number {Y}, Issue {Z}',
        'Volume', 1, 48, 99999, 1, NULL, 'Number', 1, 4, 12, 1, NULL, 'Issue', 1, 1, 4, 1, NULL),
    (11, 'Number', 1, 'Simple Numbering method', 'No. {X}',
        'Number', 1, 1, 99999, 1, NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL),
    (12, 'Year, volume and number', NULL, NULL, 'Year {Year}, vol. {X}, no. {Y}',
        'Volume', 1, 6, 99999, 1, NULL, 'Number', 1, 1, 6, 1, NULL, NULL, NULL, NULL, NULL, NULL, NULL),
    (13, 'Counting down', 2, 'Fewer each time', 'Issue {X}',
        'Left', -1, 1, 10, 10, NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL),
    (14, 'Odd numbers', 3, NULL, 'No. {X}',
        'Number', 2, 0, 9, 1, NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL),
    (15, 'Weekly word', 4, NULL, 'No. {X} {Week}',
        'Number', 1, 1, 99999, 1, NULL, NULL, NULL, NULL, NULL, NULL, NULL, 'Unused', 5, 1, 99999, 1, NULL),
    (16, 'Blank counter', 5, NULL, 'Issue {X} of {Month}/{Day}',
        NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL),
    (17, 'Seasonal', 4, 'Season Year', '{X} {Y}',
        'Season', 1, 1, 3, 0, 'season', 'Year', 1, 4, 99999, 1, NULL, NULL, NULL, NULL, NULL, NULL, NULL);
