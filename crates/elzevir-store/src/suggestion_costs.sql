-- SPDX-License-Identifier: GPL-3.0-or-later
-- 149: the fund, price and currency staff give a purchase suggestion, and the total the
-- writer computed when it was saved (docs/specs/acquisitions/budgets.md, item 21). A
-- table of its own keeps `suggestions` as it is; a row exists while the suggestion has a
-- fund or a price. Deleting a fund takes it off its suggestions, as Koha's foreign key
-- does; a currency a suggestion names is refused by the writer before its deletion.
CREATE TABLE suggestion_costs (
    suggestion_id INTEGER PRIMARY KEY REFERENCES suggestions (id) ON DELETE CASCADE,
    fund_id       INTEGER REFERENCES funds (id) ON DELETE SET NULL,
    price         INTEGER CHECK (price BETWEEN 0 AND 999999999999999999),
    currency      TEXT REFERENCES currencies (code),
    total         INTEGER CHECK (total BETWEEN 0 AND 999999999999999999),
    CHECK ((price IS NULL) = (total IS NULL)),
    CHECK (price IS NOT NULL OR currency IS NULL)
) STRICT;
CREATE INDEX suggestion_costs_by_fund ON suggestion_costs (fund_id);
CREATE INDEX suggestion_costs_by_currency ON suggestion_costs (currency);
