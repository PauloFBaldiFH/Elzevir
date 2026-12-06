-- SPDX-License-Identifier: GPL-3.0-or-later
-- 125: kinds 9 and 10 of `koha_keys`: a serial frequency by `subscription_frequencies.id`
-- and a numbering pattern by `subscription_numberpatterns.id`, so subscriptions find
-- them and switching again finds the rows it brought
-- (docs/specs/serials/frequencies-and-patterns.md, items 21 and 25).
CREATE TABLE koha_keys_new (
    kind     INTEGER NOT NULL CHECK (kind IN (1, 2, 3, 4, 5, 6, 7, 8, 9, 10)),
    koha_key TEXT NOT NULL,
    local_id INTEGER NOT NULL,
    PRIMARY KEY (kind, koha_key)
) STRICT, WITHOUT ROWID;
INSERT INTO koha_keys_new (kind, koha_key, local_id) SELECT kind, koha_key, local_id FROM koha_keys;
DROP TABLE koha_keys;
ALTER TABLE koha_keys_new RENAME TO koha_keys;
