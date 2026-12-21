-- SPDX-License-Identifier: GPL-3.0-or-later
-- The split of the circulation and fines permissions (evolution roadmap item W2-06;
-- docs/specs/operations/staff-profiles.md, items 41 and 43). Every account and profile
-- that held circulation gets each permission it became (the desk exception came with
-- migration 225), and every one that held fines gets receiving a payment and writing
-- off, so that nobody loses what they could do; the broad names then go. Running the
-- step again finds no broad name and changes nothing.
INSERT OR IGNORE INTO staff_permissions (staff_id, permission)
    SELECT staff_id, part.permission FROM staff_permissions
    JOIN (SELECT 'circulation' AS broad, 'operate_desk' AS permission
          UNION ALL SELECT 'circulation', 'manage_restrictions'
          UNION ALL SELECT 'circulation', 'circulation_back_office'
          UNION ALL SELECT 'fines', 'receive_payments'
          UNION ALL SELECT 'fines', 'write_off') AS part
        ON staff_permissions.permission = part.broad;
INSERT OR IGNORE INTO staff_profile_permissions (profile_id, permission)
    SELECT profile_id, part.permission FROM staff_profile_permissions
    JOIN (SELECT 'circulation' AS broad, 'operate_desk' AS permission
          UNION ALL SELECT 'circulation', 'manage_restrictions'
          UNION ALL SELECT 'circulation', 'circulation_back_office'
          UNION ALL SELECT 'fines', 'receive_payments'
          UNION ALL SELECT 'fines', 'write_off') AS part
        ON staff_profile_permissions.permission = part.broad;
DELETE FROM staff_permissions WHERE permission IN ('circulation', 'fines');
DELETE FROM staff_profile_permissions WHERE permission IN ('circulation', 'fines');
