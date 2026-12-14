-- SPDX-License-Identifier: GPL-3.0-or-later
-- 186: the vendors' contracts (docs/specs/acquisitions/vendors.md, items 21 and 22): a name
-- of 1 to 50 characters as Koha's `aqcontract.contractname`, a description, and both days,
-- the end not before the start. Deleting a vendor deletes its contracts, as Koha's foreign
-- key does. The new contracts permission goes to every account and profile that had the
-- vendors permission. Created only if missing, so the step can run again for fixtures that
-- rebuild an older schema.
CREATE TABLE IF NOT EXISTS vendor_contracts (
    id          INTEGER PRIMARY KEY,
    vendor_id   INTEGER NOT NULL REFERENCES vendors (id) ON DELETE CASCADE,
    name        TEXT NOT NULL CHECK (length(name) BETWEEN 1 AND 50),
    description TEXT NOT NULL DEFAULT '' CHECK (length(description) <= 2000),
    start_day   TEXT NOT NULL CHECK (start_day GLOB '[0-9][0-9][0-9][0-9]-[0-9][0-9]-[0-9][0-9]'),
    end_day     TEXT NOT NULL CHECK (end_day GLOB '[0-9][0-9][0-9][0-9]-[0-9][0-9]-[0-9][0-9]'),
    CHECK (end_day >= start_day)
) STRICT;
CREATE INDEX IF NOT EXISTS vendor_contracts_by_vendor ON vendor_contracts (vendor_id);
INSERT OR IGNORE INTO staff_permissions (staff_id, permission)
    SELECT staff_id, 'contracts' FROM staff_permissions
    WHERE permission = 'vendors';
INSERT OR IGNORE INTO staff_profile_permissions (profile_id, permission)
    SELECT profile_id, 'contracts' FROM staff_profile_permissions
    WHERE permission = 'vendors';
