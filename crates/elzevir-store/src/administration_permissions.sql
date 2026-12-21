-- SPDX-License-Identifier: GPL-3.0-or-later
-- The split of the administration permission (evolution roadmap item W2-06;
-- docs/specs/operations/staff-profiles.md, items 41, 43 and 43c). Every account and
-- profile that held administration gets each permission it became: the system, the
-- circulation policy, money and patron blocks, the notices, the catalog policy, and the
-- portal and appearance, so that nobody loses what they could do; the broad name then goes. Running
-- the step again finds no broad name and changes nothing.
INSERT OR IGNORE INTO staff_permissions (staff_id, permission)
    SELECT staff_id, part.permission FROM staff_permissions
    JOIN (SELECT 'system' AS permission
          UNION ALL SELECT 'circulation_policy'
          UNION ALL SELECT 'money_policy'
          UNION ALL SELECT 'notices_policy'
          UNION ALL SELECT 'catalog_policy'
          UNION ALL SELECT 'opac_appearance') AS part
    WHERE staff_permissions.permission = 'administration';
INSERT OR IGNORE INTO staff_profile_permissions (profile_id, permission)
    SELECT profile_id, part.permission FROM staff_profile_permissions
    JOIN (SELECT 'system' AS permission
          UNION ALL SELECT 'circulation_policy'
          UNION ALL SELECT 'money_policy'
          UNION ALL SELECT 'notices_policy'
          UNION ALL SELECT 'catalog_policy'
          UNION ALL SELECT 'opac_appearance') AS part
    WHERE staff_profile_permissions.permission = 'administration';
DELETE FROM staff_permissions WHERE permission = 'administration';
DELETE FROM staff_profile_permissions WHERE permission = 'administration';
