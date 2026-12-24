-- SPDX-License-Identifier: GPL-3.0-or-later
-- How each staff account likes its interface (docs/specs/interface/account-preferences.md).
-- What is NULL was not chosen and follows the standard. The screen is a name of the registry
-- of staff screens, so it points at no table.
CREATE TABLE IF NOT EXISTS staff_preferences (
    staff_id     INTEGER PRIMARY KEY REFERENCES staff_accounts (id) ON DELETE CASCADE,
    revision     INTEGER NOT NULL CHECK (revision > 0),
    first_screen TEXT,
    density      TEXT CHECK (density IN ('compact', 'roomy')),
    opening_view TEXT CHECK (opening_view IN ('compact', 'full'))
) STRICT;
