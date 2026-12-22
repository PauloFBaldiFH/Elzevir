-- SPDX-License-Identifier: GPL-3.0-or-later
-- The split of the patrons permission (evolution roadmap item W2-06;
-- docs/specs/operations/staff-profiles.md, items 41, 43 and 43b). Every account and
-- profile that held patrons gets each permission it became: seeing patrons, registering
-- and editing them, merging, anonymizing, and privacy, so that nobody loses what they
-- could do; the broad name then goes. Running the step again finds no broad name and
-- changes nothing.
INSERT OR IGNORE INTO staff_permissions (staff_id, permission)
    SELECT staff_id, part.permission FROM staff_permissions
    JOIN (SELECT 'see_patrons' AS permission
          UNION ALL SELECT 'edit_patrons'
          UNION ALL SELECT 'merge_patrons'
          UNION ALL SELECT 'anonymize_patrons'
          UNION ALL SELECT 'patron_privacy') AS part
    WHERE staff_permissions.permission = 'patrons';
INSERT OR IGNORE INTO staff_profile_permissions (profile_id, permission)
    SELECT profile_id, part.permission FROM staff_profile_permissions
    JOIN (SELECT 'see_patrons' AS permission
          UNION ALL SELECT 'edit_patrons'
          UNION ALL SELECT 'merge_patrons'
          UNION ALL SELECT 'anonymize_patrons'
          UNION ALL SELECT 'patron_privacy') AS part
    WHERE staff_profile_permissions.permission = 'patrons';
DELETE FROM staff_permissions WHERE permission = 'patrons';
DELETE FROM staff_profile_permissions WHERE permission = 'patrons';
