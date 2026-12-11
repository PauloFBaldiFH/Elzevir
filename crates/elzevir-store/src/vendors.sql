-- SPDX-License-Identifier: GPL-3.0-or-later
-- 152: the vendor registry (docs/specs/acquisitions/vendors.md, items 1 to 8). Vendors and
-- their contacts are entities of their own, shared by serial claims (task 10.4) and
-- acquisitions (task 11.2, which adds its columns here). Contacts keep the order staff
-- give them and are replaced together when a vendor is saved, as Koha's
-- `Bookseller::contacts` does. The vendors permission leaves administration, so every
-- account and profile with administration keeps the work (item 8).
CREATE TABLE vendors (
    id          INTEGER PRIMARY KEY,
    name        TEXT NOT NULL CHECK (length(name) BETWEEN 1 AND 200),
    active      INTEGER NOT NULL CHECK (active IN (0, 1)),
    notes       TEXT NOT NULL CHECK (length(notes) <= 2000),
    row_version INTEGER NOT NULL DEFAULT 1
) STRICT;
CREATE INDEX vendors_by_name ON vendors (name COLLATE NOCASE);
CREATE TABLE vendor_contacts (
    vendor_id       INTEGER NOT NULL REFERENCES vendors (id) ON DELETE CASCADE,
    place           INTEGER NOT NULL CHECK (place >= 0),
    name            TEXT NOT NULL CHECK (length(name) <= 100),
    position        TEXT NOT NULL CHECK (length(position) <= 100),
    phone           TEXT NOT NULL CHECK (length(phone) <= 100),
    other_phone     TEXT NOT NULL CHECK (length(other_phone) <= 100),
    email           TEXT NOT NULL CHECK (length(email) <= 254),
    notes           TEXT NOT NULL CHECK (length(notes) <= 2000),
    serial_claims   INTEGER NOT NULL CHECK (serial_claims IN (0, 1)),
    serials_primary INTEGER NOT NULL CHECK (serials_primary IN (0, 1)),
    PRIMARY KEY (vendor_id, place),
    CHECK (serial_claims = 0 OR email <> '')
) STRICT, WITHOUT ROWID;
CREATE UNIQUE INDEX vendor_contacts_one_serials_primary
    ON vendor_contacts (vendor_id) WHERE serials_primary = 1;
INSERT OR IGNORE INTO staff_permissions (staff_id, permission)
    SELECT staff_id, 'vendors' FROM staff_permissions
    WHERE permission = 'administration';
INSERT OR IGNORE INTO staff_profile_permissions (profile_id, permission)
    SELECT profile_id, 'vendors' FROM staff_profile_permissions
    WHERE permission = 'administration';
