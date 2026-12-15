-- SPDX-License-Identifier: GPL-3.0-or-later
-- 182: renewal and expiry of subscriptions (docs/specs/serials/renewal-and-expiry.md,
-- items 7 and 14). A subscription keeps the day of its last renewal (Koha:
-- `subscription.reneweddate`), and staff who may edit subscriptions may also renew them
-- and check their expiry. A table beside `subscriptions`, not a column, so the step can
-- run again for fixtures that rebuild an older schema.
CREATE TABLE IF NOT EXISTS subscription_renewals (
    subscription_id INTEGER PRIMARY KEY REFERENCES subscriptions (id) ON DELETE CASCADE,
    renewed_on      TEXT NOT NULL
) STRICT;
INSERT OR IGNORE INTO staff_permissions (staff_id, permission)
    SELECT staff_id, 'renew_subscriptions' FROM staff_permissions
    WHERE permission = 'edit_subscriptions';
INSERT OR IGNORE INTO staff_profile_permissions (profile_id, permission)
    SELECT profile_id, 'renew_subscriptions' FROM staff_profile_permissions
    WHERE permission = 'edit_subscriptions';
INSERT OR IGNORE INTO staff_permissions (staff_id, permission)
    SELECT staff_id, 'check_expiry' FROM staff_permissions
    WHERE permission = 'edit_subscriptions';
INSERT OR IGNORE INTO staff_profile_permissions (profile_id, permission)
    SELECT profile_id, 'check_expiry' FROM staff_profile_permissions
    WHERE permission = 'edit_subscriptions';
