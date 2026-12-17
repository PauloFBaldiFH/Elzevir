-- SPDX-License-Identifier: GPL-3.0-or-later
-- 212: the subscription an order line pays for (docs/specs/acquisitions/orders.md, item
-- 25; Koha: `aqorders.subscriptionid`). A line names one subscription at most; a
-- subscription has a line for each period bought. Deleting the subscription deletes the
-- link and keeps the line, as Koha's `ON DELETE SET NULL` does. Created only if missing,
-- so the step can run again for fixtures that rebuild an older schema.
CREATE TABLE IF NOT EXISTS order_line_subscriptions (
    line_id         INTEGER PRIMARY KEY REFERENCES order_lines (id) ON DELETE CASCADE,
    subscription_id INTEGER NOT NULL REFERENCES subscriptions (id) ON DELETE CASCADE
) STRICT;

CREATE INDEX IF NOT EXISTS order_line_subscriptions_by_subscription
    ON order_line_subscriptions (subscription_id);
