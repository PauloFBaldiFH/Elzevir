-- SPDX-License-Identifier: GPL-3.0-or-later
-- 167: a subscription's history keeps its dates and notes, and a subscription says
-- whether staff keep it by hand and how many latest issues each view shows
-- (docs/specs/serials/history-and-alerts.md, items 1, 2, 5 and 7).
ALTER TABLE subscription_history ADD COLUMN start_date TEXT;
ALTER TABLE subscription_history ADD COLUMN end_date TEXT;
ALTER TABLE subscription_history ADD COLUMN staff_note TEXT
    CHECK (staff_note IS NULL OR length(staff_note) BETWEEN 1 AND 2000);
ALTER TABLE subscription_history ADD COLUMN public_note TEXT
    CHECK (public_note IS NULL OR length(public_note) BETWEEN 1 AND 2000);
-- A history starts when its subscription starts (Koha's `NewSubscription` writes
-- `histstartdate` from `startdate`). A subscription without a row reads its start date
-- the same way, so the Koha switch of issues still finds no history to keep.
UPDATE subscription_history
    SET start_date = (SELECT start_date FROM subscriptions WHERE id = subscription_id)
    WHERE start_date IS NULL;
ALTER TABLE subscriptions ADD COLUMN manual_history INTEGER NOT NULL DEFAULT 0
    CHECK (manual_history IN (0, 1));
ALTER TABLE subscriptions ADD COLUMN staff_issue_count INTEGER
    CHECK (staff_issue_count IS NULL OR staff_issue_count BETWEEN 1 AND 100);
ALTER TABLE subscriptions ADD COLUMN opac_issue_count INTEGER
    CHECK (opac_issue_count IS NULL OR opac_issue_count BETWEEN 1 AND 100);
