-- SPDX-License-Identifier: GPL-3.0-or-later
-- 202: the permission `delete_baskets` (docs/specs/acquisitions/orders.md, item 7; Koha
-- `acquisition.delete_baskets`) goes to every account and profile with administration, as
-- the orders permissions did. Data only; `INSERT OR IGNORE` lets the step run again for
-- fixtures that rebuild an older schema.
INSERT OR IGNORE INTO staff_permissions (staff_id, permission)
    SELECT staff_id, 'delete_baskets' FROM staff_permissions
    WHERE permission = 'administration';
INSERT OR IGNORE INTO staff_profile_permissions (profile_id, permission)
    SELECT profile_id, 'delete_baskets' FROM staff_profile_permissions
    WHERE permission = 'administration';
