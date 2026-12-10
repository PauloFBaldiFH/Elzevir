-- SPDX-License-Identifier: GPL-3.0-or-later
-- 147: kinds 13 and 14 of `koha_keys`: a budget, by `aqbudgetperiods.budget_period_id`,
-- and a fund, by `aqbudgets.budget_id`, so that switching again finds the budgets it
-- brought and Koha's order lines, invoices and suggestions find their fund
-- (docs/specs/acquisitions/budgets.md, item 22).
CREATE TABLE koha_keys_new (
    kind     INTEGER NOT NULL CHECK (kind IN (1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14)),
    koha_key TEXT NOT NULL,
    local_id INTEGER NOT NULL,
    PRIMARY KEY (kind, koha_key)
) STRICT, WITHOUT ROWID;
INSERT INTO koha_keys_new (kind, koha_key, local_id) SELECT kind, koha_key, local_id FROM koha_keys;
DROP TABLE koha_keys;
ALTER TABLE koha_keys_new RENAME TO koha_keys;
