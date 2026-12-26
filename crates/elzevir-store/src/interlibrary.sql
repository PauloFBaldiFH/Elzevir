-- SPDX-License-Identifier: GPL-3.0-or-later
-- The partner libraries (docs/specs/circulation/interlibrary-loan.md, section 2). A number is
-- never given twice, for the History of a deleted partner stays under it.
CREATE TABLE IF NOT EXISTS partner_libraries (
    id           INTEGER PRIMARY KEY AUTOINCREMENT,
    name         TEXT NOT NULL CHECK (trim(name) <> ''),
    code         TEXT NOT NULL DEFAULT '',
    contact      TEXT NOT NULL DEFAULT '',
    email        TEXT NOT NULL DEFAULT '',
    phone        TEXT NOT NULL DEFAULT '',
    address      TEXT NOT NULL DEFAULT '',
    lends_books  INTEGER NOT NULL CHECK (lends_books IN (0, 1)),
    sends_copies INTEGER NOT NULL CHECK (sends_copies IN (0, 1)),
    loan_days    INTEGER CHECK (loan_days BETWEEN 1 AND 365),
    note         TEXT NOT NULL DEFAULT '',
    in_use       INTEGER NOT NULL DEFAULT 1 CHECK (in_use IN (0, 1)),
    row_version  INTEGER NOT NULL DEFAULT 1
) STRICT;

-- Who has the back office of circulation keeps them. Running it again gives nothing twice.
INSERT OR IGNORE INTO staff_permissions (staff_id, permission)
    SELECT staff_id, 'interlibrary_partners' FROM staff_permissions
    WHERE permission = 'circulation_back_office';
INSERT OR IGNORE INTO staff_profile_permissions (profile_id, permission)
    SELECT profile_id, 'interlibrary_partners' FROM staff_profile_permissions
    WHERE permission = 'circulation_back_office';
