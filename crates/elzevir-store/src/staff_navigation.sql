-- SPDX-License-Identifier: GPL-3.0-or-later
-- What each staff account puts first in its navigation
-- (docs/specs/interface/personal-navigation.md). Screens and hubs are names of the registry
-- of staff screens, so nothing here points at another table but the account.
CREATE TABLE IF NOT EXISTS staff_navigation (
    staff_id INTEGER PRIMARY KEY REFERENCES staff_accounts (id) ON DELETE CASCADE,
    revision INTEGER NOT NULL CHECK (revision > 0)
) STRICT;
CREATE TABLE IF NOT EXISTS staff_pins (
    staff_id INTEGER NOT NULL REFERENCES staff_navigation (staff_id) ON DELETE CASCADE,
    position INTEGER NOT NULL,
    screen   TEXT NOT NULL,
    letter   TEXT CHECK (length(letter) = 1),
    PRIMARY KEY (staff_id, position),
    UNIQUE (staff_id, screen),
    UNIQUE (staff_id, letter)
) STRICT, WITHOUT ROWID;
CREATE TABLE IF NOT EXISTS staff_hub_order (
    staff_id INTEGER NOT NULL REFERENCES staff_navigation (staff_id) ON DELETE CASCADE,
    position INTEGER NOT NULL,
    hub      TEXT NOT NULL,
    PRIMARY KEY (staff_id, position),
    UNIQUE (staff_id, hub)
) STRICT, WITHOUT ROWID;
