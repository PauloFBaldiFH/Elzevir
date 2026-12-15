-- SPDX-License-Identifier: GPL-3.0-or-later
-- 191: order lines (docs/specs/acquisitions/orders.md, items 10, 11, 13 and 16). A line
-- belongs to a basket and names the record it buys and the fund that pays. It keeps its
-- terms as typed (quantity, list price in its currency, discount and tax rate in Koha's
-- scales, the replacement and unit prices when typed, whether the price is uncertain, two
-- notes and the expected day), the currency's rate and the vendor's tax setting when it was
-- saved, and the prices computed from them in millionths of the library's currency, as
-- Koha's `aqorders` keeps `rrp`, `ecost`, `unitprice` and their tax columns. A deleted
-- record leaves the line its number, as Koha's `deleted_biblionumber`; the writer keeps a
-- record with a line that is not cancelled. A fund or currency that lines name is not
-- deleted. Created only if missing, so the step can run again for fixtures that rebuild
-- an older schema.
CREATE TABLE IF NOT EXISTS order_lines (
    id                     INTEGER PRIMARY KEY,
    row_version            INTEGER NOT NULL DEFAULT 1,
    basket_id              INTEGER NOT NULL REFERENCES baskets (id),
    instance_id            INTEGER REFERENCES instances (id) ON DELETE SET NULL,
    deleted_instance_id    INTEGER,
    fund_id                INTEGER NOT NULL REFERENCES funds (id),
    quantity               INTEGER NOT NULL CHECK (quantity >= 0),
    received               INTEGER NOT NULL DEFAULT 0 CHECK (received >= 0),
    currency               TEXT REFERENCES currencies (code),
    rate                   INTEGER NOT NULL CHECK (rate BETWEEN 1 AND 9999999999),
    list_includes_tax      INTEGER NOT NULL CHECK (list_includes_tax IN (0, 1)),
    list_price             INTEGER NOT NULL CHECK (list_price >= 0),
    discount               INTEGER NOT NULL CHECK (discount BETWEEN 0 AND 999999),
    tax_rate               INTEGER NOT NULL CHECK (tax_rate BETWEEN 0 AND 9999),
    typed_replacement      INTEGER CHECK (typed_replacement >= 0),
    typed_unit             INTEGER CHECK (typed_unit >= 0),
    retail                 INTEGER NOT NULL CHECK (retail >= 0),
    replacement            INTEGER NOT NULL CHECK (replacement >= 0),
    estimated              INTEGER NOT NULL CHECK (estimated >= 0),
    unit                   INTEGER NOT NULL CHECK (unit >= 0),
    retail_tax_included    INTEGER NOT NULL CHECK (retail_tax_included >= 0),
    retail_tax_excluded    INTEGER NOT NULL CHECK (retail_tax_excluded >= 0),
    estimated_tax_included INTEGER NOT NULL CHECK (estimated_tax_included >= 0),
    estimated_tax_excluded INTEGER NOT NULL CHECK (estimated_tax_excluded >= 0),
    unit_tax_included      INTEGER NOT NULL CHECK (unit_tax_included >= 0),
    unit_tax_excluded      INTEGER NOT NULL CHECK (unit_tax_excluded >= 0),
    tax_value              INTEGER NOT NULL CHECK (tax_value >= 0),
    uncertain              INTEGER NOT NULL DEFAULT 0 CHECK (uncertain IN (0, 1)),
    note                   TEXT NOT NULL DEFAULT '' CHECK (length(note) <= 2000),
    vendor_note            TEXT NOT NULL DEFAULT '' CHECK (length(vendor_note) <= 2000),
    delivery_on            TEXT CHECK (delivery_on GLOB '[0-9][0-9][0-9][0-9]-[0-9][0-9]-[0-9][0-9]'),
    status                 TEXT NOT NULL DEFAULT 'new'
        CHECK (status IN ('new', 'ordered', 'partial', 'complete', 'cancelled')),
    creator_id             INTEGER REFERENCES staff_accounts (id) ON DELETE SET NULL,
    created_on             TEXT NOT NULL CHECK (created_on GLOB '[0-9][0-9][0-9][0-9]-[0-9][0-9]-[0-9][0-9]')
) STRICT;
CREATE INDEX IF NOT EXISTS order_lines_by_basket ON order_lines (basket_id);
CREATE INDEX IF NOT EXISTS order_lines_by_instance ON order_lines (instance_id);
CREATE INDEX IF NOT EXISTS order_lines_by_fund ON order_lines (fund_id);
CREATE INDEX IF NOT EXISTS order_lines_by_currency ON order_lines (currency);
