-- SPDX-License-Identifier: GPL-3.0-or-later
-- 214: kinds 29 and 30 of `koha_keys`: an invoice, by `aqinvoices.invoiceid`, and an
-- invoice's adjustment, by `aqinvoice_adjustments.adjustment_id`, so that switching
-- again adds neither twice (docs/specs/acquisitions/receiving.md, item 21).
CREATE TABLE koha_keys_new (
    kind     INTEGER NOT NULL
        CHECK (kind IN (1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19, 20,
                        21, 22, 23, 24, 25, 26, 27, 28, 29, 30)),
    koha_key TEXT NOT NULL,
    local_id INTEGER NOT NULL,
    PRIMARY KEY (kind, koha_key)
) STRICT, WITHOUT ROWID;
INSERT INTO koha_keys_new (kind, koha_key, local_id) SELECT kind, koha_key, local_id FROM koha_keys;
DROP TABLE koha_keys;
ALTER TABLE koha_keys_new RENAME TO koha_keys;
