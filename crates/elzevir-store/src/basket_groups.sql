-- SPDX-License-Identifier: GPL-3.0-or-later
-- 210: basket groups (docs/specs/acquisitions/orders.md, item 9; Koha `aqbasketgroups`):
-- closed baskets of one vendor sent together, with a name of 1 to 50 characters, the
-- branch billed, the delivery branch or a place typed out, a delivery comment, and whether
-- the group is closed. A basket is in at most one group; deleting the group, the basket or
-- the vendor takes the link, as Koha's foreign keys do. The permission `basket_groups`
-- (Koha `acquisition.group_manage`) goes to every account and profile with administration.
-- Created only if missing, so the step can run again for fixtures that rebuild an older
-- schema.
CREATE TABLE IF NOT EXISTS basket_groups (
    id                 INTEGER PRIMARY KEY,
    vendor_id          INTEGER NOT NULL REFERENCES vendors (id) ON DELETE CASCADE,
    name               TEXT NOT NULL CHECK (length(name) BETWEEN 1 AND 50),
    billing_branch_id  INTEGER REFERENCES branches (id) ON DELETE SET NULL,
    delivery_branch_id INTEGER REFERENCES branches (id) ON DELETE SET NULL,
    delivery_place     TEXT CHECK (length(delivery_place) BETWEEN 1 AND 1000),
    delivery_comment   TEXT NOT NULL DEFAULT '' CHECK (length(delivery_comment) <= 255),
    closed             INTEGER NOT NULL DEFAULT 0 CHECK (closed IN (0, 1)),
    row_version        INTEGER NOT NULL DEFAULT 1,
    CHECK (delivery_branch_id IS NULL OR delivery_place IS NULL)
) STRICT;
CREATE INDEX IF NOT EXISTS basket_groups_by_vendor ON basket_groups (vendor_id);
CREATE TABLE IF NOT EXISTS basket_group_baskets (
    basket_id INTEGER PRIMARY KEY REFERENCES baskets (id) ON DELETE CASCADE,
    group_id  INTEGER NOT NULL REFERENCES basket_groups (id) ON DELETE CASCADE
) STRICT;
CREATE INDEX IF NOT EXISTS basket_group_baskets_by_group ON basket_group_baskets (group_id);
INSERT OR IGNORE INTO staff_permissions (staff_id, permission)
    SELECT staff_id, 'basket_groups' FROM staff_permissions
    WHERE permission = 'administration';
INSERT OR IGNORE INTO staff_profile_permissions (profile_id, permission)
    SELECT profile_id, 'basket_groups' FROM staff_profile_permissions
    WHERE permission = 'administration';
