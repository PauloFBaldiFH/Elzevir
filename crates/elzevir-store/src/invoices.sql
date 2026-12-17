-- SPDX-License-Identifier: GPL-3.0-or-later
-- 199: vendors' invoices (docs/specs/acquisitions/receiving.md, items 1 to 5): a number of
-- 1 to 100 characters with its key for the warning of a repeated number (trimmed and
-- lowercased by the writer, since SQLite's NOCASE folds ASCII only), the shipment and
-- billing days, the shipping cost in millionths, zero or more, and the fund it is charged
-- to, and the day it was closed (Koha: `aqinvoices`). A vendor or a fund that invoices name
-- is not deleted (Koha's foreign keys delete the invoices with the vendor and set the fund
-- to NULL). The permissions `invoices`, `reopen_invoices` and `delete_invoices` go to every
-- account and profile with administration, as the order permissions did. Created only if
-- missing, so the step can run again for fixtures that rebuild an older schema.
CREATE TABLE IF NOT EXISTS invoices (
    id               INTEGER PRIMARY KEY,
    row_version      INTEGER NOT NULL DEFAULT 1,
    vendor_id        INTEGER NOT NULL REFERENCES vendors (id),
    number           TEXT NOT NULL CHECK (length(number) BETWEEN 1 AND 100),
    number_key       TEXT NOT NULL CHECK (length(number_key) BETWEEN 1 AND 400),
    shipped_on       TEXT CHECK (shipped_on GLOB '[0-9][0-9][0-9][0-9]-[0-9][0-9]-[0-9][0-9]'),
    billed_on        TEXT CHECK (billed_on GLOB '[0-9][0-9][0-9][0-9]-[0-9][0-9]-[0-9][0-9]'),
    shipping         INTEGER CHECK (shipping >= 0),
    shipping_fund_id INTEGER REFERENCES funds (id),
    closed_on        TEXT CHECK (closed_on GLOB '[0-9][0-9][0-9][0-9]-[0-9][0-9]-[0-9][0-9]')
) STRICT;
CREATE INDEX IF NOT EXISTS invoices_by_vendor ON invoices (vendor_id, number_key);
CREATE INDEX IF NOT EXISTS invoices_by_shipping_fund ON invoices (shipping_fund_id);
INSERT OR IGNORE INTO staff_permissions (staff_id, permission)
    SELECT staff_id, granted.permission FROM staff_permissions,
        (SELECT 'invoices' AS permission UNION ALL SELECT 'reopen_invoices'
         UNION ALL SELECT 'delete_invoices') AS granted
    WHERE staff_permissions.permission = 'administration';
INSERT OR IGNORE INTO staff_profile_permissions (profile_id, permission)
    SELECT profile_id, granted.permission FROM staff_profile_permissions,
        (SELECT 'invoices' AS permission UNION ALL SELECT 'reopen_invoices'
         UNION ALL SELECT 'delete_invoices') AS granted
    WHERE staff_profile_permissions.permission = 'administration';
