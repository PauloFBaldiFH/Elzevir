-- SPDX-License-Identifier: GPL-3.0-or-later
-- 301: who gives or exchanges material with the library (docs/specs/acquisitions/gifts.md,
-- items 1 to 14). A donor who is a patron keeps only the link; one without a name and
-- without a link had the data erased. The permission `gifts` goes to who receives orders.
CREATE TABLE IF NOT EXISTS donors (
    id          INTEGER PRIMARY KEY AUTOINCREMENT,
    row_version INTEGER NOT NULL DEFAULT 1,
    kind        TEXT NOT NULL CHECK (kind IN ('person', 'institution')),
    patron_id   INTEGER UNIQUE REFERENCES patrons (id),
    name        TEXT CHECK (length(name) BETWEEN 1 AND 200),
    address     TEXT CHECK (length(address) BETWEEN 1 AND 1000),
    email       TEXT CHECK (length(email) BETWEEN 1 AND 254),
    phone       TEXT CHECK (length(phone) BETWEEN 1 AND 100),
    notes       TEXT CHECK (length(notes) BETWEEN 1 AND 2000),
    created_on  TEXT NOT NULL CHECK (created_on GLOB '[0-9][0-9][0-9][0-9]-[0-9][0-9]-[0-9][0-9]'),
    CHECK (patron_id IS NULL OR kind = 'person'),
    CHECK (name IS NOT NULL OR (address IS NULL AND email IS NULL AND phone IS NULL)),
    CHECK (patron_id IS NULL OR name IS NULL)
) STRICT;
INSERT OR IGNORE INTO staff_permissions (staff_id, permission)
    SELECT staff_id, 'gifts' FROM staff_permissions WHERE permission = 'receive';
INSERT OR IGNORE INTO staff_profile_permissions (profile_id, permission)
    SELECT profile_id, 'gifts' FROM staff_profile_permissions WHERE permission = 'receive';
