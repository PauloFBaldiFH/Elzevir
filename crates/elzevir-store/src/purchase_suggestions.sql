-- SPDX-License-Identifier: GPL-3.0-or-later
-- 118: purchase suggestions and their two reason lists (docs/specs/acquisitions/suggestions.md,
-- items 1, 13 and 15 to 20). A suggestion is what a reader typed, kept apart from the
-- catalog; it keeps the reasons by name as they were when chosen. The purchase suggestions
-- permission leaves administration, so every account and profile with administration
-- keeps the work (item 23).
CREATE TABLE suggestions (
    id            INTEGER PRIMARY KEY,
    patron_id     INTEGER REFERENCES patrons (id),
    title         TEXT NOT NULL CHECK (length(title) BETWEEN 1 AND 255),
    author        TEXT CHECK (length(author) BETWEEN 1 AND 255),
    publisher     TEXT CHECK (length(publisher) BETWEEN 1 AND 255),
    place         TEXT CHECK (length(place) BETWEEN 1 AND 255),
    series        TEXT CHECK (length(series) BETWEEN 1 AND 255),
    isbn          TEXT CHECK (length(isbn) BETWEEN 1 AND 30),
    year          INTEGER CHECK (year BETWEEN 1 AND 9999),
    quantity      INTEGER CHECK (quantity BETWEEN 1 AND 999),
    format        TEXT,
    reader_reason TEXT,
    note          TEXT CHECK (length(note) BETWEEN 1 AND 2000),
    branch_id     INTEGER REFERENCES branches (id),
    instance_id   INTEGER REFERENCES instances (id) ON DELETE SET NULL,
    status        TEXT NOT NULL DEFAULT 'pending' CHECK (status IN
                      ('pending', 'checked', 'accepted', 'rejected', 'ordered', 'available')),
    suggested_on  TEXT NOT NULL,
    created_by    INTEGER REFERENCES staff_accounts (id),
    managed_on    TEXT,
    managed_by    INTEGER REFERENCES staff_accounts (id),
    accepted_on   TEXT,
    accepted_by   INTEGER REFERENCES staff_accounts (id),
    rejected_on   TEXT,
    rejected_by   INTEGER REFERENCES staff_accounts (id),
    changed_on    TEXT,
    changed_by    INTEGER REFERENCES staff_accounts (id),
    manager_id    INTEGER REFERENCES staff_accounts (id),
    staff_reason  TEXT,
    staff_note    TEXT CHECK (length(staff_note) BETWEEN 1 AND 2000),
    archived      INTEGER NOT NULL DEFAULT 0 CHECK (archived IN (0, 1))
) STRICT;
CREATE INDEX suggestions_by_patron ON suggestions (patron_id, suggested_on);
CREATE INDEX suggestions_by_status ON suggestions (status, archived);
CREATE TABLE suggestion_reasons (
    id   INTEGER PRIMARY KEY,
    list TEXT NOT NULL CHECK (list IN ('reader', 'staff')),
    name TEXT NOT NULL COLLATE NOCASE,
    UNIQUE (list, name)
) STRICT;
INSERT OR IGNORE INTO staff_permissions (staff_id, permission)
    SELECT staff_id, 'purchase_suggestions' FROM staff_permissions
    WHERE permission = 'administration';
INSERT OR IGNORE INTO staff_profile_permissions (profile_id, permission)
    SELECT profile_id, 'purchase_suggestions' FROM staff_profile_permissions
    WHERE permission = 'administration';
