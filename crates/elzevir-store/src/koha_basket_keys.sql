-- SPDX-License-Identifier: GPL-3.0-or-later
-- 213: kinds 26, 27 and 28 of `koha_keys`: a basket, by `aqbasket.basketno`, a basket
-- group, by `aqbasketgroups.id`, and an order line, by `aqorders.ordernumber`, so that
-- switching again finds what it brought and task 11.5 maps Koha's invoices and receipts
-- to the lines (docs/specs/acquisitions/orders.md, item 27).
CREATE TABLE koha_keys_new (
    kind     INTEGER NOT NULL
        CHECK (kind IN (1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19, 20,
                        21, 22, 23, 24, 25, 26, 27, 28)),
    koha_key TEXT NOT NULL,
    local_id INTEGER NOT NULL,
    PRIMARY KEY (kind, koha_key)
) STRICT, WITHOUT ROWID;
INSERT INTO koha_keys_new (kind, koha_key, local_id) SELECT kind, koha_key, local_id FROM koha_keys;
DROP TABLE koha_keys;
ALTER TABLE koha_keys_new RENAME TO koha_keys;
