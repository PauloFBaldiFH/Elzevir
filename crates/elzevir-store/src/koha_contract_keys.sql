-- SPDX-License-Identifier: GPL-3.0-or-later
-- 189: kind 25 of `koha_keys`: a vendor's contract, by `aqcontract.contractnumber`, so
-- that switching again finds the contracts it brought and task 11.4 maps Koha's baskets
-- to them (docs/specs/acquisitions/vendors.md, item 25.6).
CREATE TABLE koha_keys_new (
    kind     INTEGER NOT NULL
        CHECK (kind IN (1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19, 20,
                        21, 22, 23, 24, 25)),
    koha_key TEXT NOT NULL,
    local_id INTEGER NOT NULL,
    PRIMARY KEY (kind, koha_key)
) STRICT, WITHOUT ROWID;
INSERT INTO koha_keys_new (kind, koha_key, local_id) SELECT kind, koha_key, local_id FROM koha_keys;
DROP TABLE koha_keys;
ALTER TABLE koha_keys_new RENAME TO koha_keys;
