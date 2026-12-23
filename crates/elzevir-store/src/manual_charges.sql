-- SPDX-License-Identifier: GPL-3.0-or-later
-- The permission to post manual charges and credits (evolution roadmap item W2-12;
-- docs/specs/operations/staff-profiles.md, item 41). Every account and profile that may
-- both receive a payment and write off, which is what the fines permission was, gets it.
-- Running the step again changes nothing.
INSERT OR IGNORE INTO staff_permissions (staff_id, permission)
    SELECT staff_id, 'manual_charges' FROM staff_permissions
    WHERE permission IN ('receive_payments', 'write_off')
    GROUP BY staff_id HAVING count(DISTINCT permission) = 2;
INSERT OR IGNORE INTO staff_profile_permissions (profile_id, permission)
    SELECT profile_id, 'manual_charges' FROM staff_profile_permissions
    WHERE permission IN ('receive_payments', 'write_off')
    GROUP BY profile_id HAVING count(DISTINCT permission) = 2;
