-- SPDX-License-Identifier: GPL-3.0-or-later
-- 208: receipts of order lines (docs/specs/acquisitions/receiving.md, items 12 to 15). Beside
-- the line's received count, status, fund and unit prices, which `order_lines` keeps as
-- Koha's `aqorders` does, a receipt keeps the line it was split from, the day received,
-- the invoice, the tax rate and tax value on receiving, and the invoice price with its
-- currency, empty for the active one (Koha: `parent_ordernumber`, `datereceived`,
-- `invoiceid`, `tax_rate_on_receiving`, `tax_value_on_receiving`, `invoice_unitprice`,
-- `invoice_currency`). A line split from another and not received yet has no day or
-- invoice: only the invoice price a receipt left it. An invoice or a currency that
-- receipts name is not deleted. Created only if missing, so the step can run again for
-- fixtures that rebuild an older schema.
CREATE TABLE IF NOT EXISTS order_line_receipts (
    line_id          INTEGER PRIMARY KEY REFERENCES order_lines (id) ON DELETE CASCADE,
    parent_id        INTEGER REFERENCES order_lines (id),
    received_on      TEXT CHECK (received_on GLOB '[0-9][0-9][0-9][0-9]-[0-9][0-9]-[0-9][0-9]'),
    invoice_id       INTEGER REFERENCES invoices (id),
    tax_rate         INTEGER CHECK (tax_rate BETWEEN 0 AND 9999),
    tax_value        INTEGER CHECK (tax_value >= 0),
    invoice_price    INTEGER CHECK (invoice_price >= 0),
    invoice_currency TEXT REFERENCES currencies (code),
    CHECK ((received_on IS NULL) = (invoice_id IS NULL))
) STRICT;
CREATE INDEX IF NOT EXISTS order_line_receipts_by_invoice ON order_line_receipts (invoice_id);
CREATE INDEX IF NOT EXISTS order_line_receipts_by_parent ON order_line_receipts (parent_id);
