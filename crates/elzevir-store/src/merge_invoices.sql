-- SPDX-License-Identifier: GPL-3.0-or-later
-- 202: the permission `merge_invoices` (docs/specs/acquisitions/receiving.md, items 2 and 5;
-- Koha: `acquisition.merge_invoices`) goes to every account and profile with
-- administration, as the other invoice permissions did. Data only, so the step can run
-- again for fixtures that rebuild an older schema.
INSERT OR IGNORE INTO staff_permissions (staff_id, permission)
    SELECT staff_id, 'merge_invoices' FROM staff_permissions
    WHERE permission = 'administration';
INSERT OR IGNORE INTO staff_profile_permissions (profile_id, permission)
    SELECT profile_id, 'merge_invoices' FROM staff_profile_permissions
    WHERE permission = 'administration';
