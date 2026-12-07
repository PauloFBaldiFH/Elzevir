-- SPDX-License-Identifier: GPL-3.0-or-later
-- 141: kind 12 of `koha_keys`: a serial subscription, by `subscription.subscriptionid`, so
-- that switching again finds the subscriptions it brought, and Koha's issues, history and
-- routing lists find their subscription (docs/specs/serials/subscriptions.md, item 25).
CREATE TABLE koha_keys_new (
    kind     INTEGER NOT NULL CHECK (kind IN (1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12)),
    koha_key TEXT NOT NULL,
    local_id INTEGER NOT NULL,
    PRIMARY KEY (kind, koha_key)
) STRICT, WITHOUT ROWID;
INSERT INTO koha_keys_new (kind, koha_key, local_id) SELECT kind, koha_key, local_id FROM koha_keys;
DROP TABLE koha_keys;
ALTER TABLE koha_keys_new RENAME TO koha_keys;
