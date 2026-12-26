-- SPDX-License-Identifier: GPL-3.0-or-later
-- The permissions of the cash register (docs/specs/circulation/cash-register.md, item 32).
-- Each goes to who had the one asked for until then; closing what somebody else opened goes
-- to who keeps what the library charges. Running the step again gives nothing twice.
INSERT OR IGNORE INTO staff_permissions (staff_id, permission)
    SELECT staff_id, 'cash_sessions' FROM staff_permissions
    WHERE permission = 'receive_payments';
INSERT OR IGNORE INTO staff_permissions (staff_id, permission)
    SELECT held.staff_id, given.permission FROM staff_permissions held
    CROSS JOIN (SELECT 'close_cash_of_others' AS permission UNION ALL SELECT 'cash_registers') given
    WHERE held.permission = 'money_policy';
INSERT OR IGNORE INTO staff_profile_permissions (profile_id, permission)
    SELECT profile_id, 'cash_sessions' FROM staff_profile_permissions
    WHERE permission = 'receive_payments';
INSERT OR IGNORE INTO staff_profile_permissions (profile_id, permission)
    SELECT held.profile_id, given.permission FROM staff_profile_permissions held
    CROSS JOIN (SELECT 'close_cash_of_others' AS permission UNION ALL SELECT 'cash_registers') given
    WHERE held.permission = 'money_policy';
