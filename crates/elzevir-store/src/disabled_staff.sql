-- SPDX-License-Identifier: GPL-3.0-or-later
-- 92: disabled staff accounts, which keep their permissions, profile and history but may
-- not log in or send commands (docs/specs/operations/staff-profiles.md, item 14).
CREATE TABLE disabled_staff (
    staff_id INTEGER PRIMARY KEY REFERENCES staff_accounts (id) ON DELETE CASCADE
) STRICT;
