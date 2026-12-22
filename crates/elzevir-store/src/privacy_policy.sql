-- SPDX-License-Identifier: GPL-3.0-or-later
-- The privacy policy (evolution roadmap item W2-05, PR 4;
-- docs/specs/operations/staff-profiles.md, item 43g): every account and profile that holds
-- the system gets the new permission, so that nobody loses what the broad permission gave.
-- The column of its first choice is added by `circulation_settings::add_service_columns`
-- when missing. Running the step again changes nothing.
INSERT OR IGNORE INTO staff_permissions (staff_id, permission)
    SELECT staff_id, 'privacy_policy' FROM staff_permissions WHERE permission = 'system';
INSERT OR IGNORE INTO staff_profile_permissions (profile_id, permission)
    SELECT profile_id, 'privacy_policy' FROM staff_profile_permissions
    WHERE permission = 'system';
