-- SPDX-License-Identifier: GPL-3.0-or-later
-- The permission to ask for a loan to be returned sooner (docs/specs/circulation/recall.md,
-- item 24). It goes to who may reorder a hold queue. Running the step again gives nothing twice.
INSERT OR IGNORE INTO staff_permissions (staff_id, permission)
    SELECT staff_id, 'manage_recalls' FROM staff_permissions
    WHERE permission = 'reorder_holds';
INSERT OR IGNORE INTO staff_profile_permissions (profile_id, permission)
    SELECT profile_id, 'manage_recalls' FROM staff_profile_permissions
    WHERE permission = 'reorder_holds';
