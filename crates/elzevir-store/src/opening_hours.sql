-- SPDX-License-Identifier: GPL-3.0-or-later
-- 239: the opening hours of each branch by weekday (docs/specs/circulation/calendar.md, items
-- 15 to 19). Weekdays count from Sunday = 0, as in the calendar; times are `HH:MM`, so text
-- compares as time, and one of the two may be unknown, as in Koha. A branch takes its hours with it.
CREATE TABLE IF NOT EXISTS opening_hours (
    branch_id INTEGER NOT NULL REFERENCES branches (id) ON DELETE CASCADE,
    weekday   INTEGER NOT NULL CHECK (weekday BETWEEN 0 AND 6),
    opens     TEXT CHECK (opens GLOB '[0-2][0-9]:[0-5][0-9]'),
    closes    TEXT CHECK (closes GLOB '[0-2][0-9]:[0-5][0-9]'),
    PRIMARY KEY (branch_id, weekday),
    CHECK (closes > opens),
    CHECK (coalesce(opens, closes) IS NOT NULL)
);
