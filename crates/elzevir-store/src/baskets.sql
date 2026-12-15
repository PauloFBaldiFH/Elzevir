-- SPDX-License-Identifier: GPL-3.0-or-later
-- 190: baskets of orders (docs/specs/acquisitions/orders.md, items 1 to 4): a name of 1 to
-- 50 characters as Koha's `aqbasket.basketname`, two notes, three optional branches, whether
-- it is standing, when its Items are made (Koha's `create_items` names; NULL takes the
-- library's default), an optional contract of its vendor, who created it and when, and when
-- it was closed. A vendor or contract that baskets name is not deleted, as Koha's foreign
-- keys refuse it; a basket's users go with the basket or the account. The permissions
-- `orders` and `all_orders` go to every account and profile with administration, as the
-- budgets permissions did. Created only if missing, so the step can run again for fixtures
-- that rebuild an older schema.
CREATE TABLE IF NOT EXISTS baskets (
    id                 INTEGER PRIMARY KEY,
    row_version        INTEGER NOT NULL DEFAULT 1,
    vendor_id          INTEGER NOT NULL REFERENCES vendors (id),
    name               TEXT NOT NULL CHECK (length(name) BETWEEN 1 AND 50),
    note               TEXT NOT NULL DEFAULT '' CHECK (length(note) <= 2000),
    vendor_note        TEXT NOT NULL DEFAULT '' CHECK (length(vendor_note) <= 2000),
    billing_branch_id  INTEGER REFERENCES branches (id),
    delivery_branch_id INTEGER REFERENCES branches (id),
    managing_branch_id INTEGER REFERENCES branches (id),
    standing           INTEGER NOT NULL DEFAULT 0 CHECK (standing IN (0, 1)),
    items_made         TEXT CHECK (items_made IN ('ordering', 'receiving', 'cataloguing')),
    contract_id        INTEGER REFERENCES vendor_contracts (id),
    creator_id         INTEGER REFERENCES staff_accounts (id) ON DELETE SET NULL,
    created_on         TEXT NOT NULL CHECK (created_on GLOB '[0-9][0-9][0-9][0-9]-[0-9][0-9]-[0-9][0-9]'),
    closed_on          TEXT CHECK (closed_on GLOB '[0-9][0-9][0-9][0-9]-[0-9][0-9]-[0-9][0-9]')
) STRICT;
CREATE INDEX IF NOT EXISTS baskets_by_vendor ON baskets (vendor_id);
CREATE INDEX IF NOT EXISTS baskets_by_contract ON baskets (contract_id);
CREATE TABLE IF NOT EXISTS basket_users (
    basket_id INTEGER NOT NULL REFERENCES baskets (id) ON DELETE CASCADE,
    staff_id  INTEGER NOT NULL REFERENCES staff_accounts (id) ON DELETE CASCADE,
    PRIMARY KEY (basket_id, staff_id)
) STRICT, WITHOUT ROWID;
INSERT OR IGNORE INTO staff_permissions (staff_id, permission)
    SELECT staff_id, granted.permission FROM staff_permissions,
        (SELECT 'orders' AS permission UNION ALL SELECT 'all_orders') AS granted
    WHERE staff_permissions.permission = 'administration';
INSERT OR IGNORE INTO staff_profile_permissions (profile_id, permission)
    SELECT profile_id, granted.permission FROM staff_profile_permissions,
        (SELECT 'orders' AS permission UNION ALL SELECT 'all_orders') AS granted
    WHERE staff_profile_permissions.permission = 'administration';
