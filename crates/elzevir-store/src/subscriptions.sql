-- SPDX-License-Identifier: GPL-3.0-or-later
-- 133: serial subscriptions, their irregular positions and their issues
-- (docs/specs/serials/subscriptions.md, items 1 to 19). A subscription keeps where
-- prediction stands (Koha's `lastvalue`, `innerloop` and `countissuesperunit`); an issue
-- keeps the counters' values that number it, and its own text only when staff typed one
-- (task 10.3). Every Koha status is allowed now so that receiving needs no rebuild.
CREATE TABLE subscriptions (
    id             INTEGER PRIMARY KEY,
    instance_id    INTEGER NOT NULL REFERENCES instances (id),
    branch_id      INTEGER NOT NULL REFERENCES branches (id),
    sublocation_id INTEGER REFERENCES sublocations (id),
    collection_id  INTEGER REFERENCES collections (id),
    call_number    TEXT CHECK (call_number IS NULL OR length(call_number) BETWEEN 1 AND 255),
    adds_items     INTEGER NOT NULL DEFAULT 0 CHECK (adds_items IN (0, 1)),
    frequency_id   INTEGER NOT NULL REFERENCES serial_frequencies (id),
    pattern_id     INTEGER NOT NULL REFERENCES serial_patterns (id),
    language       TEXT CHECK (language IN ('en', 'pt-BR')),
    value_x        INTEGER NOT NULL CHECK (value_x BETWEEN -999999 AND 999999),
    value_y        INTEGER NOT NULL CHECK (value_y BETWEEN -999999 AND 999999),
    value_z        INTEGER NOT NULL CHECK (value_z BETWEEN -999999 AND 999999),
    inner_x        INTEGER NOT NULL CHECK (inner_x BETWEEN 0 AND 999999),
    inner_y        INTEGER NOT NULL CHECK (inner_y BETWEEN 0 AND 999999),
    inner_z        INTEGER NOT NULL CHECK (inner_z BETWEEN 0 AND 999999),
    in_unit        INTEGER NOT NULL DEFAULT 1 CHECK (in_unit BETWEEN 1 AND 99),
    first_issue    TEXT NOT NULL,
    skip_numbers   INTEGER NOT NULL DEFAULT 0 CHECK (skip_numbers IN (0, 1)),
    start_date     TEXT NOT NULL,
    length_unit    TEXT CHECK (length_unit IN ('issues', 'weeks', 'months')),
    length         INTEGER CHECK (length BETWEEN 1 AND 9999),
    typed_end      TEXT,
    end_date       TEXT,
    grace_days     INTEGER NOT NULL DEFAULT 0 CHECK (grace_days BETWEEN 0 AND 365),
    note           TEXT CHECK (note IS NULL OR length(note) BETWEEN 1 AND 2000),
    staff_note     TEXT CHECK (staff_note IS NULL OR length(staff_note) BETWEEN 1 AND 2000),
    closed         INTEGER NOT NULL DEFAULT 0 CHECK (closed IN (0, 1)),
    row_version    INTEGER NOT NULL DEFAULT 1,
    CHECK ((length_unit IS NULL) = (length IS NULL))
) STRICT;
CREATE INDEX subscriptions_by_instance ON subscriptions (instance_id);
CREATE INDEX subscriptions_by_frequency ON subscriptions (frequency_id);
CREATE INDEX subscriptions_by_pattern ON subscriptions (pattern_id);
CREATE TABLE subscription_irregular (
    subscription_id INTEGER NOT NULL REFERENCES subscriptions (id) ON DELETE CASCADE,
    position        INTEGER NOT NULL CHECK (position >= 1),
    PRIMARY KEY (subscription_id, position)
) STRICT, WITHOUT ROWID;
CREATE TABLE serial_issues (
    id              INTEGER PRIMARY KEY,
    subscription_id INTEGER NOT NULL REFERENCES subscriptions (id) ON DELETE CASCADE,
    status          TEXT NOT NULL CHECK (status IN ('expected', 'arrived', 'late', 'missing',
                        'missing_never_received', 'missing_sold_out', 'missing_damaged',
                        'missing_lost', 'not_issued', 'deleted', 'claimed', 'stopped')),
    planned         TEXT,
    published       TEXT,
    in_unit         INTEGER NOT NULL DEFAULT 1 CHECK (in_unit BETWEEN 1 AND 99),
    value_x         INTEGER NOT NULL,
    value_y         INTEGER NOT NULL,
    value_z         INTEGER NOT NULL,
    number          TEXT CHECK (number IS NULL OR length(number) BETWEEN 1 AND 255)
) STRICT;
CREATE INDEX serial_issues_by_subscription ON serial_issues (subscription_id);
CREATE UNIQUE INDEX serial_issues_one_expected ON serial_issues (subscription_id)
    WHERE status = 'expected';
INSERT OR IGNORE INTO staff_permissions (staff_id, permission)
    SELECT staff_id, value FROM staff_permissions,
        (SELECT 'create_subscriptions' AS value UNION ALL SELECT 'edit_subscriptions'
         UNION ALL SELECT 'delete_subscriptions')
    WHERE permission = 'serial_settings';
INSERT OR IGNORE INTO staff_profile_permissions (profile_id, permission)
    SELECT profile_id, value FROM staff_profile_permissions,
        (SELECT 'create_subscriptions' AS value UNION ALL SELECT 'edit_subscriptions'
         UNION ALL SELECT 'delete_subscriptions')
    WHERE permission = 'serial_settings';
