-- SPDX-License-Identifier: GPL-3.0-or-later
-- The permission to choose the due date of a loan (evolution roadmap item W2-16;
-- docs/specs/operations/staff-profiles.md, items 41 and 43). Whoever may open a desk
-- exception already goes past the loan period with a reason, so they get it, and nobody
-- else does. Running the step again changes nothing.
INSERT OR IGNORE INTO staff_permissions (staff_id, permission)
    SELECT staff_id, 'choose_due_date' FROM staff_permissions
    WHERE permission = 'desk_exception';
INSERT OR IGNORE INTO staff_profile_permissions (profile_id, permission)
    SELECT profile_id, 'choose_due_date' FROM staff_profile_permissions
    WHERE permission = 'desk_exception';
