-- SPDX-License-Identifier: GPL-3.0-or-later
-- 91: holds and fines leave circulation, and staff accounts leave administration
-- (docs/specs/operations/staff-profiles.md, item 10). Every account and profile keeps
-- what it could do before the split.
INSERT OR IGNORE INTO staff_permissions (staff_id, permission)
    SELECT staff_id, split.name FROM staff_permissions
    JOIN (SELECT 'circulation' AS parent, 'holds' AS name
          UNION ALL SELECT 'circulation', 'fines'
          UNION ALL SELECT 'administration', 'staff_accounts') AS split
      ON split.parent = staff_permissions.permission;
INSERT OR IGNORE INTO staff_profile_permissions (profile_id, permission)
    SELECT profile_id, split.name FROM staff_profile_permissions
    JOIN (SELECT 'circulation' AS parent, 'holds' AS name
          UNION ALL SELECT 'circulation', 'fines'
          UNION ALL SELECT 'administration', 'staff_accounts') AS split
      ON split.parent = staff_profile_permissions.permission;
