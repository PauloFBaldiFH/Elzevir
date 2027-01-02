-- SPDX-License-Identifier: GPL-3.0-or-later
-- EDIFACT with vendors: what was made of their quotes and invoices
-- (docs/specs/acquisitions/edifact.md, items 58 to 77). The columns of the connections are
-- in edi/orders.rs.

-- What the vendor calls an order line, which goes back to it in the order.
CREATE TABLE IF NOT EXISTS order_line_vendor_refs (
    line_id   INTEGER PRIMARY KEY REFERENCES order_lines (id) ON DELETE CASCADE,
    -- QLI its line of the quote, SLI its order line; empty when it gave neither.
    qualifier TEXT NOT NULL CHECK (qualifier IN ('', 'QLI', 'SLI')),
    number    TEXT NOT NULL,
    product   TEXT NOT NULL
) STRICT;

-- What applying a message made, while it is there.
CREATE TABLE IF NOT EXISTS edi_outcomes (
    message_id INTEGER PRIMARY KEY REFERENCES edi_messages (id) ON DELETE CASCADE,
    basket_id  INTEGER REFERENCES baskets (id) ON DELETE SET NULL,
    invoice_id INTEGER REFERENCES invoices (id) ON DELETE SET NULL
) STRICT;
CREATE INDEX IF NOT EXISTS edi_outcomes_by_basket ON edi_outcomes (basket_id);
CREATE INDEX IF NOT EXISTS edi_outcomes_by_invoice ON edi_outcomes (invoice_id);
