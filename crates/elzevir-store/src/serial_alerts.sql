-- SPDX-License-Identifier: GPL-3.0-or-later
-- 173: new-issue alerts (docs/specs/serials/history-and-alerts.md, items 18 and 19). A
-- subscription offers them when its box is on (off by default; Koha: a `letter` named on
-- the subscription). A request ties one patron to one subscription at most once, with
-- when it was made (Koha: an `alert` row with `type = 'issue'`). Deleting the
-- subscription or the patron deletes its requests. The table steps can run again, for
-- fixtures that rebuild an older schema.
ALTER TABLE subscriptions ADD COLUMN offers_alerts INTEGER NOT NULL DEFAULT 0
    CHECK (offers_alerts IN (0, 1));
CREATE TABLE IF NOT EXISTS serial_alerts (
    patron_id       INTEGER NOT NULL REFERENCES patrons (id) ON DELETE CASCADE,
    subscription_id INTEGER NOT NULL REFERENCES subscriptions (id) ON DELETE CASCADE,
    asked_at        INTEGER NOT NULL,
    PRIMARY KEY (patron_id, subscription_id)
) WITHOUT ROWID;
CREATE INDEX IF NOT EXISTS serial_alerts_by_subscription ON serial_alerts (subscription_id);
