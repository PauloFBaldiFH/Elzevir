-- SPDX-License-Identifier: GPL-3.0-or-later
-- 117: the serial frequencies and numbering patterns a library creates, with Koha's 13 and
-- 4 factory rows (docs/specs/serials/frequencies-and-patterns.md). A factory row keeps its
-- key, and its name, formula and labels stay empty while they are Fluent's.
CREATE TABLE serial_frequencies (
    id              INTEGER PRIMARY KEY,
    factory         TEXT UNIQUE CHECK (factory IS NULL OR length(factory) BETWEEN 1 AND 40),
    name            TEXT COLLATE NOCASE UNIQUE CHECK (name IS NULL OR length(name) BETWEEN 1 AND 100),
    position        INTEGER NOT NULL,
    state           TEXT NOT NULL DEFAULT 'in_use' CHECK (state IN ('in_use', 'retired')),
    unit            TEXT CHECK (unit IN ('day', 'week', 'month', 'year')),
    issues_per_unit INTEGER NOT NULL CHECK (issues_per_unit BETWEEN 1 AND 99),
    units_per_issue INTEGER NOT NULL CHECK (units_per_issue BETWEEN 1 AND 99),
    row_version     INTEGER NOT NULL DEFAULT 1,
    CHECK (name IS NOT NULL OR factory IS NOT NULL),
    CHECK (issues_per_unit = 1 OR units_per_issue = 1),
    CHECK (unit IS NOT NULL OR (issues_per_unit = 1 AND units_per_issue = 1))
) STRICT;
CREATE TABLE serial_patterns (
    id          INTEGER PRIMARY KEY,
    factory     TEXT UNIQUE CHECK (factory IS NULL OR length(factory) BETWEEN 1 AND 40),
    name        TEXT COLLATE NOCASE UNIQUE CHECK (name IS NULL OR length(name) BETWEEN 1 AND 100),
    description TEXT CHECK (description IS NULL OR length(description) BETWEEN 1 AND 500),
    position    INTEGER NOT NULL,
    state       TEXT NOT NULL DEFAULT 'in_use' CHECK (state IN ('in_use', 'retired')),
    formula     TEXT CHECK (formula IS NULL OR length(formula) BETWEEN 1 AND 255),
    row_version INTEGER NOT NULL DEFAULT 1,
    CHECK (name IS NOT NULL OR factory IS NOT NULL),
    CHECK (formula IS NOT NULL OR factory IS NOT NULL)
) STRICT;
CREATE TABLE serial_pattern_counters (
    pattern_id INTEGER NOT NULL REFERENCES serial_patterns (id) ON DELETE CASCADE,
    slot       TEXT NOT NULL CHECK (slot IN ('x', 'y', 'z')),
    label      TEXT CHECK (label IS NULL OR length(label) BETWEEN 1 AND 100),
    add_value  INTEGER NOT NULL CHECK (add_value BETWEEN -999999 AND 999999),
    every      INTEGER NOT NULL CHECK (every BETWEEN 1 AND 999999),
    ceiling    INTEGER NOT NULL CHECK (ceiling BETWEEN -999999 AND 999999),
    reset_to   INTEGER NOT NULL CHECK (reset_to BETWEEN -999999 AND 999999),
    display    TEXT NOT NULL CHECK (display IN ('', 'dayname', 'dayabrv', 'monthname',
                                                'monthabrv', 'season', 'seasonabrv')),
    PRIMARY KEY (pattern_id, slot)
) STRICT, WITHOUT ROWID;
INSERT INTO serial_frequencies (factory, position, unit, issues_per_unit, units_per_issue) VALUES
    ('twice-per-day', 1, 'day', 2, 1),
    ('daily', 2, 'day', 1, 1),
    ('thrice-per-week', 3, 'week', 3, 1),
    ('weekly', 4, 'week', 1, 1),
    ('every-two-weeks', 5, 'week', 1, 2),
    ('every-three-weeks', 6, 'week', 1, 3),
    ('monthly', 7, 'month', 1, 1),
    ('every-two-months', 8, 'month', 1, 2),
    ('every-three-months', 9, 'month', 1, 3),
    ('twice-per-year', 10, 'month', 1, 6),
    ('yearly', 11, 'year', 1, 1),
    ('every-two-years', 12, 'year', 1, 2),
    ('irregular', 13, NULL, 1, 1);
INSERT INTO serial_patterns (id, factory, position) VALUES
    (1, 'number', 1),
    (2, 'volume-number-issue', 2),
    (3, 'volume-number', 3),
    (4, 'seasonal', 4);
INSERT INTO serial_pattern_counters
    (pattern_id, slot, add_value, every, ceiling, reset_to, display) VALUES
    (1, 'x', 1, 1, 99999, 1, ''),
    (2, 'x', 1, 48, 99999, 1, ''),
    (2, 'y', 1, 4, 12, 1, ''),
    (2, 'z', 1, 1, 4, 1, ''),
    (3, 'x', 1, 12, 99999, 1, ''),
    (3, 'y', 1, 1, 12, 1, ''),
    (4, 'x', 1, 1, 3, 0, 'season'),
    (4, 'y', 1, 4, 99999, 1, '');
INSERT OR IGNORE INTO staff_permissions (staff_id, permission)
    SELECT staff_id, 'serial_settings' FROM staff_permissions
    WHERE permission = 'administration';
INSERT OR IGNORE INTO staff_profile_permissions (profile_id, permission)
    SELECT profile_id, 'serial_settings' FROM staff_profile_permissions
    WHERE permission = 'administration';
