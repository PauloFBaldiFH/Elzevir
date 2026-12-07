-- SPDX-License-Identifier: GPL-3.0-or-later
-- 144: receiving issues (docs/specs/serials/receiving.md, items 1 to 21). The issues
-- table is rebuilt for the shelf states Koha added later (circulating, out for binding,
-- bound), without Koha's "delete", which removes an issue instead of being a state, and
-- with the "published on" text, the note and a version for each issue. The received and
-- missing lists are Koha's `subscriptionhistory` texts.
CREATE TABLE serial_issues_receiving (
    id              INTEGER PRIMARY KEY,
    subscription_id INTEGER NOT NULL REFERENCES subscriptions (id) ON DELETE CASCADE,
    status          TEXT NOT NULL CHECK (status IN ('expected', 'arrived', 'circulating',
                        'out_for_binding', 'bound', 'late', 'missing',
                        'missing_never_received', 'missing_sold_out', 'missing_damaged',
                        'missing_lost', 'not_issued', 'claimed', 'stopped')),
    planned         TEXT,
    published       TEXT,
    in_unit         INTEGER NOT NULL DEFAULT 1 CHECK (in_unit BETWEEN 1 AND 99),
    value_x         INTEGER NOT NULL,
    value_y         INTEGER NOT NULL,
    value_z         INTEGER NOT NULL,
    number          TEXT CHECK (number IS NULL OR length(number) BETWEEN 1 AND 255),
    published_on    TEXT CHECK (published_on IS NULL OR length(published_on) BETWEEN 1 AND 255),
    note            TEXT CHECK (note IS NULL OR length(note) BETWEEN 1 AND 2000),
    row_version     INTEGER NOT NULL DEFAULT 1
) STRICT;
INSERT INTO serial_issues_receiving (id, subscription_id, status, planned, published, in_unit,
        value_x, value_y, value_z, number)
    SELECT id, subscription_id, status, planned, published, in_unit, value_x, value_y,
           value_z, number
    FROM serial_issues WHERE status <> 'deleted';
DROP TABLE serial_issues;
ALTER TABLE serial_issues_receiving RENAME TO serial_issues;
CREATE INDEX serial_issues_by_subscription ON serial_issues (subscription_id);
CREATE UNIQUE INDEX serial_issues_one_expected ON serial_issues (subscription_id)
    WHERE status = 'expected';
CREATE TABLE subscription_history (
    subscription_id INTEGER PRIMARY KEY REFERENCES subscriptions (id) ON DELETE CASCADE,
    received        TEXT NOT NULL DEFAULT '',
    missing         TEXT NOT NULL DEFAULT ''
) STRICT;
INSERT OR IGNORE INTO staff_permissions (staff_id, permission)
    SELECT staff_id, 'receive_issues' FROM staff_permissions
    WHERE permission = 'edit_subscriptions';
INSERT OR IGNORE INTO staff_profile_permissions (profile_id, permission)
    SELECT profile_id, 'receive_issues' FROM staff_profile_permissions
    WHERE permission = 'edit_subscriptions';
