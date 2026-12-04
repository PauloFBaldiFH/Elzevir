-- SPDX-License-Identifier: GPL-3.0-or-later
-- 90: staff profiles, named sets of permissions, and the profile each account follows
-- (docs/specs/operations/staff-profiles.md). `staff_permissions` keeps each account's
-- permissions; giving or editing a profile rewrites them in the same transaction.
CREATE TABLE staff_profiles (
    id          INTEGER PRIMARY KEY,
    name        TEXT NOT NULL UNIQUE COLLATE NOCASE,
    row_version INTEGER NOT NULL DEFAULT 1
) STRICT;
CREATE TABLE staff_profile_permissions (
    profile_id INTEGER NOT NULL REFERENCES staff_profiles (id) ON DELETE CASCADE,
    permission TEXT NOT NULL,
    PRIMARY KEY (profile_id, permission)
) STRICT, WITHOUT ROWID;
CREATE TABLE staff_profile_members (
    staff_id   INTEGER PRIMARY KEY REFERENCES staff_accounts (id) ON DELETE CASCADE,
    profile_id INTEGER NOT NULL REFERENCES staff_profiles (id)
) STRICT;
CREATE INDEX staff_profile_members_by_profile ON staff_profile_members (profile_id);
