-- SPDX-License-Identifier: GPL-3.0-or-later
-- 140: the name each Koha currency had, beside the ISO 4217 code it became
-- (docs/specs/acquisitions/budgets.md, item 7), so the switch of vendors, order lines and
-- suggestions finds the currency Koha named. Kept at the edge; the core never reads it.
CREATE TABLE koha_currencies (
    koha_name TEXT PRIMARY KEY CHECK (length(koha_name) BETWEEN 1 AND 10),
    code      TEXT NOT NULL REFERENCES currencies (code) ON DELETE CASCADE
) STRICT, WITHOUT ROWID;
