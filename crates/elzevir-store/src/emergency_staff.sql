-- SPDX-License-Identifier: GPL-3.0-or-later
-- The staff accounts marked as emergency access
-- (docs/specs/operations/staff-profiles.md, items 62 to 67).
CREATE TABLE IF NOT EXISTS emergency_staff (
    staff_id INTEGER PRIMARY KEY REFERENCES staff_accounts (id) ON DELETE CASCADE
) STRICT;
