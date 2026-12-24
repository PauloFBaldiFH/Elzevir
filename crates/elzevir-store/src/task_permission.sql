-- SPDX-License-Identifier: GPL-3.0-or-later
-- 309: the permission `tasks`, to see and to run what the server does by itself
-- (docs/specs/operations/tasks.md, item 20). It goes to every account and profile that
-- already looks after the installation.
INSERT OR IGNORE INTO staff_permissions (staff_id, permission)
    SELECT staff_id, 'tasks' FROM staff_permissions WHERE permission = 'system';
INSERT OR IGNORE INTO staff_profile_permissions (profile_id, permission)
    SELECT profile_id, 'tasks' FROM staff_profile_permissions WHERE permission = 'system';
