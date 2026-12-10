-- SPDX-License-Identifier: GPL-3.0-or-later
-- 150: the Items of serial issues and the circulation policies a subscription gives them
-- (docs/specs/serials/receiving.md, items 22 and 23; Koha's `serialitems` and the
-- subscription's `itemtype` and `previousitemtype`). The policies live in their own table
-- so that a subscription without them needs no row.
CREATE TABLE subscription_policies (
    subscription_id INTEGER PRIMARY KEY REFERENCES subscriptions (id) ON DELETE CASCADE,
    new_items       INTEGER REFERENCES circulation_policies (id),
    previous_issues INTEGER REFERENCES circulation_policies (id),
    CHECK (new_items IS NOT NULL OR previous_issues IS NOT NULL)
) STRICT;
CREATE INDEX subscription_policies_by_new ON subscription_policies (new_items);
CREATE INDEX subscription_policies_by_previous ON subscription_policies (previous_issues);
CREATE TABLE serial_items (
    item_id  INTEGER PRIMARY KEY REFERENCES items (id) ON DELETE CASCADE,
    issue_id INTEGER NOT NULL REFERENCES serial_issues (id) ON DELETE CASCADE
) STRICT;
CREATE INDEX serial_items_by_issue ON serial_items (issue_id);
