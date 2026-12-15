-- SPDX-License-Identifier: GPL-3.0-or-later
-- 192: routing lists (docs/specs/serials/routing-lists.md, items 1 to 7). A subscription
-- has at most one list: its note and version here, its patrons in order beside it, each
-- at most once and at positions 1 to N (Koha: `subscriptionroutinglist`, and the
-- `routingnotes` it writes on every issue). Staff who may edit subscriptions may also
-- keep the lists, as no account held the permission before. New tables, so the step can
-- run again for fixtures that rebuild an older schema.
CREATE TABLE IF NOT EXISTS routing_lists (
    subscription_id INTEGER PRIMARY KEY REFERENCES subscriptions (id) ON DELETE CASCADE,
    note            TEXT CHECK (note IS NULL OR length(note) BETWEEN 1 AND 2000),
    row_version     INTEGER NOT NULL DEFAULT 1
) STRICT;
CREATE TABLE IF NOT EXISTS routing_list_patrons (
    subscription_id INTEGER NOT NULL REFERENCES routing_lists (subscription_id)
        ON DELETE CASCADE,
    patron_id       INTEGER NOT NULL REFERENCES patrons (id),
    position        INTEGER NOT NULL CHECK (position BETWEEN 1 AND 500),
    PRIMARY KEY (subscription_id, patron_id),
    UNIQUE (subscription_id, position)
) STRICT;
CREATE INDEX IF NOT EXISTS routing_list_patrons_by_patron
    ON routing_list_patrons (patron_id);
INSERT OR IGNORE INTO staff_permissions (staff_id, permission)
    SELECT staff_id, 'routing_lists' FROM staff_permissions
    WHERE permission = 'edit_subscriptions';
INSERT OR IGNORE INTO staff_profile_permissions (profile_id, permission)
    SELECT profile_id, 'routing_lists' FROM staff_profile_permissions
    WHERE permission = 'edit_subscriptions';
