-- SPDX-License-Identifier: GPL-3.0-or-later
-- 153: the vendor a subscription is bought through (docs/specs/acquisitions/vendors.md,
-- item 11; Koha's `subscription.aqbooksellerid`). It lives in its own table, as the
-- circulation policies do, so that a subscription without a vendor needs no row; the
-- vendor cannot go while a subscription names it (item 7).
CREATE TABLE subscription_vendors (
    subscription_id INTEGER PRIMARY KEY REFERENCES subscriptions (id) ON DELETE CASCADE,
    vendor_id       INTEGER NOT NULL REFERENCES vendors (id)
) STRICT;
CREATE INDEX subscription_vendors_by_vendor ON subscription_vendors (vendor_id);
